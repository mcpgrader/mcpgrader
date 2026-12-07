//! Size and token cost of the `tools/list` payload, as a client would inject it.
//!
//! Pure computation over a snapshot: the tokenizer data is embedded in
//! `mcpgrader-tokens`, so nothing here touches the network or the filesystem.

use std::cell::RefCell;
use std::rc::Rc;

use mcpgrader_core::Snapshot;
use mcpgrader_tokens::{Tokenizer, claude_estimate_from, count};
use serde_json::Value;

/// Token totals for one text, per tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenCounts {
    pub o200k_base: usize,
    pub cl100k_base: usize,
    /// Approximate: see [`mcpgrader_tokens::claude_estimate_from`].
    pub claude_est: usize,
}

/// Cost of the whole tool list, counted once and shared by grading, PERF004 and the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolsListMetrics {
    /// Bytes of the compact JSON array of tool definitions.
    pub bytes: usize,
    pub tokens: TokenCounts,
    /// `o200k_base` tokens of each tool definition, serialized compactly, in snapshot order.
    pub per_tool: Vec<usize>,
    /// True when the tokenizer failed on part of the text and that part was estimated.
    pub approximate: bool,
}

/// Compact JSON of the tools array, which is roughly what a client injects.
fn compact(value: &impl serde::Serialize) -> String {
    // Serializing a `Value` or a slice of them cannot fail.
    serde_json::to_string(value).unwrap_or_default()
}

fn measure(text: &str, tools: &[Value]) -> ToolsListMetrics {
    let o200k = count(text, Tokenizer::O200kBase);
    let cl100k = count(text, Tokenizer::Cl100kBase);
    let mut approximate = o200k.approximate || cl100k.approximate;
    let per_tool = tools
        .iter()
        .map(|tool| {
            let counted = count(&compact(tool), Tokenizer::O200kBase);
            approximate |= counted.approximate;
            counted.tokens
        })
        .collect();
    ToolsListMetrics {
        bytes: text.len(),
        tokens: TokenCounts {
            o200k_base: o200k.tokens,
            cl100k_base: cl100k.tokens,
            claude_est: claude_estimate_from(cl100k.tokens),
        },
        per_tool,
        approximate,
    }
}

/// Bytes and tokens of the compact `tools/list` tools array, and of each tool.
///
/// Tokenizing is the slow part of grading, and grading, PERF004 and the report
/// all need these numbers, so the result for the most recent tool list is
/// remembered (per thread) and handed out again while the tool list stays the same.
pub fn tools_list_metrics(snapshot: &Snapshot) -> Rc<ToolsListMetrics> {
    thread_local! {
        static LAST: RefCell<Option<(String, Rc<ToolsListMetrics>)>> = const { RefCell::new(None) };
    }
    let text = compact(&snapshot.tools);
    LAST.with_borrow_mut(|last| {
        if let Some((cached, metrics)) = last.as_ref()
            && *cached == text
        {
            return Rc::clone(metrics);
        }
        let metrics = Rc::new(measure(&text, &snapshot.tools));
        *last = Some((text, Rc::clone(&metrics)));
        metrics
    })
}

/// How the bytes of the tool list divide up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteSplit {
    pub total: usize,
    /// Bytes of `description` strings, as compact JSON.
    pub descriptions: usize,
    /// Bytes of `inputSchema` and `outputSchema` values, as compact JSON.
    pub schemas: usize,
}

pub fn byte_split(snapshot: &Snapshot) -> ByteSplit {
    let field_bytes = |tool: &Value, key: &str| tool.get(key).map_or(0, |v| compact(v).len());
    ByteSplit {
        total: compact(&snapshot.tools).len(),
        descriptions: snapshot
            .tools
            .iter()
            .map(|tool| field_bytes(tool, "description"))
            .sum(),
        schemas: snapshot
            .tools
            .iter()
            .map(|tool| field_bytes(tool, "inputSchema") + field_bytes(tool, "outputSchema"))
            .sum(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{good_tool, snapshot_with_tools};

    #[test]
    fn counts_are_shared_while_the_tool_list_is_the_same() {
        let snapshot = snapshot_with_tools(vec![good_tool("a"), good_tool("b")]);
        let first = tools_list_metrics(&snapshot);
        let second = tools_list_metrics(&snapshot);
        assert!(Rc::ptr_eq(&first, &second));
        assert_eq!(first.per_tool.len(), 2);
        assert!(!first.approximate);
    }

    #[test]
    fn a_huge_whitespace_run_is_counted_and_flagged_not_fatal() {
        let tool = serde_json::json!({ "name": "x", "description": " ".repeat(1 << 20) });
        let metrics = tools_list_metrics(&snapshot_with_tools(vec![tool]));
        assert!(metrics.tokens.o200k_base > 0);
    }
}
