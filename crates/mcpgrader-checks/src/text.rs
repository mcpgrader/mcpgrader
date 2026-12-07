//! Small text helpers shared by the quality checks.

use std::collections::HashSet;

/// Lowercased runs of letters and digits: `"Gets the User!"` becomes `["gets", "the", "user"]`.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Like [`words`] but also splits camelCase, for tool names: `"getUser_v2"` becomes `["get", "user", "v2"]`.
pub fn name_words(name: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(name.len() + 4);
    let mut previous: Option<char> = None;
    for c in name.chars() {
        if c.is_uppercase() && previous.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) {
            spaced.push(' ');
        }
        spaced.push(c);
        previous = Some(c);
    }
    words(&spaced)
}

/// Jaccard similarity: size of the intersection divided by size of the union.
pub fn jaccard(a: &HashSet<String>, b: &HashSet<String>) -> f64 {
    let union = a.union(b).count();
    if union == 0 {
        return 0.0;
    }
    a.intersection(b).count() as f64 / union as f64
}

/// Whether `a` can be turned into `b` with at most `max` single-character edits.
///
/// This is Levenshtein distance restricted to a diagonal band `max` cells wide
/// on each side, so it costs O(len * max) instead of O(len^2). Cells outside
/// the band cannot lead to a distance of `max` or less, so they stay at
/// `max + 1` ("too far").
pub fn within_distance(a: &str, b: &str, max: usize) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return false;
    }
    let too_far = max + 1;
    // `prev[j]` is the distance between the processed prefix of `a` and `b[..j]`.
    let mut prev: Vec<usize> = (0..=b.len()).map(|j| j.min(too_far)).collect();
    let mut current = vec![too_far; b.len() + 1];
    for i in 1..=a.len() {
        current.fill(too_far);
        let first = i.saturating_sub(max);
        let last = (i + max).min(b.len());
        if first == 0 {
            current[0] = i.min(too_far);
        }
        for j in first.max(1)..=last {
            let substitute = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let best = substitute.min(prev[j] + 1).min(current[j - 1] + 1);
            current[j] = best.min(too_far);
        }
        std::mem::swap(&mut prev, &mut current);
    }
    prev[b.len()] <= max
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words_and_camel_case() {
        assert_eq!(words("Gets the User!"), ["gets", "the", "user"]);
        assert_eq!(name_words("getUser_v2"), ["get", "user", "v2"]);
        assert_eq!(name_words("get-sum"), ["get", "sum"]);
    }

    #[test]
    fn checks_edit_distance_within_a_limit() {
        assert!(within_distance("kitten", "sitting", 3));
        assert!(!within_distance("kitten", "sitting", 2));
        assert!(within_distance("same", "same", 0));
        assert!(within_distance("", "abc", 3));
        assert!(!within_distance("", "abc", 2));
        assert!(within_distance("fetch_order", "fetch_orders", 2));
        assert!(!within_distance("abcdef", "uvwxyz", 2));
    }

    #[test]
    fn computes_jaccard() {
        let a: HashSet<String> = ["a", "b", "c"].map(String::from).into();
        let b: HashSet<String> = ["b", "c", "d"].map(String::from).into();
        assert!((jaccard(&a, &b) - 0.5).abs() < f64::EPSILON);
        assert_eq!(jaccard(&HashSet::new(), &HashSet::new()), 0.0);
    }
}
