//! Token counting for mcpgrader.
//!
//! Wraps `tiktoken-rs` for the two OpenAI encodings (`o200k_base` and
//! `cl100k_base`), and adds a rough Claude estimate. The BPE vocabularies are
//! embedded in the `tiktoken-rs` crate with `include_str!`, so counting needs
//! no network access and no files on disk.

use std::sync::OnceLock;

use tiktoken_rs::CoreBPE;

/// Multiplier applied to the `cl100k_base` count for [`claude_estimate`].
const CLAUDE_FACTOR: f64 = 1.1;

/// An exact tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tokenizer {
    /// Encoding used by the GPT-4o family.
    O200kBase,
    /// Encoding used by GPT-4 and GPT-3.5.
    Cl100kBase,
}

fn encoder(tokenizer: Tokenizer) -> &'static CoreBPE {
    static O200K: OnceLock<CoreBPE> = OnceLock::new();
    static CL100K: OnceLock<CoreBPE> = OnceLock::new();
    match tokenizer {
        Tokenizer::O200kBase => O200K.get_or_init(|| {
            tiktoken_rs::o200k_base().expect("the o200k_base vocabulary is embedded in the crate")
        }),
        Tokenizer::Cl100kBase => CL100K.get_or_init(|| {
            tiktoken_rs::cl100k_base().expect("the cl100k_base vocabulary is embedded in the crate")
        }),
    }
}

/// Longest piece of input given to the encoder in one call.
///
/// The encoder's regex recurses on long runs of whitespace, and a run of about
/// a megabyte overflows the stack. Short pieces keep every match small.
const CHUNK_BYTES: usize = 32 * 1024;

/// A token count, and whether any part of it is an estimate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenCount {
    pub tokens: usize,
    /// True when the encoder failed on part of the text and that part was counted as bytes / 4.
    pub approximate: bool,
}

/// Split `text` into pieces of at most [`CHUNK_BYTES`] bytes at char boundaries.
///
/// A piece ends right after a non-whitespace character when it can, so a run of
/// whitespace is never one huge regex match (it stays attached to the text before it).
fn chunks(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let mut end = rest.len().min(CHUNK_BYTES);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        if end < rest.len()
            && let Some((index, c)) = rest[..end]
                .char_indices()
                .rev()
                .find(|(_, c)| !c.is_whitespace())
        {
            end = index + c.len_utf8();
        }
        let (chunk, tail) = rest.split_at(end);
        rest = tail;
        Some(chunk)
    })
}

/// Number of tokens in `text`. Special-token markers such as `<|endoftext|>`
/// count as ordinary text, so server-controlled strings cannot change the count.
///
/// The text is counted in pieces (see [`CHUNK_BYTES`]) and the counts added, so
/// a count can differ from a single pass by a token at a piece boundary. If the
/// encoder panics on a piece, that piece counts as its byte length divided by 4
/// and the result is marked approximate.
pub fn count(text: &str, tokenizer: Tokenizer) -> TokenCount {
    let bpe = encoder(tokenizer);
    let mut total = TokenCount {
        tokens: 0,
        approximate: false,
    };
    for chunk in chunks(text) {
        match std::panic::catch_unwind(|| bpe.encode_ordinary(chunk).len()) {
            Ok(tokens) => total.tokens += tokens,
            Err(_) => {
                total.tokens += chunk.len() / 4;
                total.approximate = true;
            }
        }
    }
    total
}

/// **Approximate** number of Claude tokens for a text that has `cl100k_tokens`
/// `cl100k_base` tokens.
///
/// Anthropic's tokenizer is not available offline, so this is the exact
/// `cl100k_base` count times 1.1, rounded to the nearest whole token. Treat it
/// as a ballpark figure, never as a billing number.
pub fn claude_estimate_from(cl100k_tokens: usize) -> usize {
    (cl100k_tokens as f64 * CLAUDE_FACTOR).round() as usize
}

/// [`claude_estimate_from`] for `text`.
pub fn claude_estimate(text: &str) -> usize {
    claude_estimate_from(count(text, Tokenizer::Cl100kBase).tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_a_known_string() {
        // "hello world" is two tokens in both encodings.
        assert_eq!(count("hello world", Tokenizer::O200kBase).tokens, 2);
        assert_eq!(count("hello world", Tokenizer::Cl100kBase).tokens, 2);
        assert_eq!(count("", Tokenizer::O200kBase).tokens, 0);
    }

    #[test]
    fn special_markers_are_plain_text() {
        assert!(count("<|endoftext|>", Tokenizer::Cl100kBase).tokens > 1);
    }

    #[test]
    fn claude_estimate_is_cl100k_times_1_1() {
        let text = "The quick brown fox jumps over the lazy dog. ".repeat(10);
        let exact = count(&text, Tokenizer::Cl100kBase).tokens;
        assert_eq!(
            claude_estimate(&text),
            (exact as f64 * 1.1).round() as usize
        );
        assert_eq!(claude_estimate(""), 0);
    }

    #[test]
    fn a_megabyte_of_whitespace_does_not_panic() {
        let text = format!("{}x", " ".repeat(1 << 20));
        for tokenizer in [Tokenizer::O200kBase, Tokenizer::Cl100kBase] {
            let counted = count(&text, tokenizer);
            assert!(counted.tokens > 0);
        }
    }

    #[test]
    fn chunks_cover_the_text_at_char_boundaries() {
        let text = format!("{}é{}", "a ".repeat(40_000), "\u{1f600}".repeat(20_000));
        let parts: Vec<&str> = chunks(&text).collect();
        assert!(
            parts
                .iter()
                .all(|p| p.len() <= CHUNK_BYTES && !p.is_empty())
        );
        assert_eq!(parts.concat(), text);
        assert!(parts.len() > 2);
    }

    #[test]
    fn chunks_end_after_non_whitespace_when_they_can() {
        let text = format!("ab{}c", " ".repeat(CHUNK_BYTES * 2));
        let parts: Vec<&str> = chunks(&text).collect();
        assert_eq!(parts[0], "ab");
        assert_eq!(parts.concat(), text);
    }
}
