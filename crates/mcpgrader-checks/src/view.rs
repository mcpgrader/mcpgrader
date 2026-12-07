//! Read-only views over the raw JSON in a [`Snapshot`], so checks do not repeat
//! `value.get("x").and_then(Value::as_str)` everywhere.

use mcpgrader_core::{Finding, Snapshot};
use serde_json::{Map, Value};

use crate::Rule;

/// The schema keyword that mirrors a tool parameter into an `Mcp-Param-{name}` header.
pub const HEADER_KEYWORD: &str = "x-mcp-header";

/// Escape one JSON pointer segment (RFC 6901): `~` becomes `~0` and `/` becomes `~1`.
pub fn pointer_escape(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

/// One entry of `snapshot.tools`, with its position so findings can point at it.
#[derive(Clone, Copy)]
pub struct ToolView<'a> {
    pub index: usize,
    pub value: &'a Value,
}

/// All tools in the snapshot, in order.
pub fn tools(snapshot: &Snapshot) -> impl Iterator<Item = ToolView<'_>> {
    snapshot
        .tools
        .iter()
        .enumerate()
        .map(|(index, value)| ToolView { index, value })
}

impl<'a> ToolView<'a> {
    /// `name`, if the tool has a string one.
    pub fn name(&self) -> Option<&'a str> {
        self.value.get("name")?.as_str()
    }

    /// Name for display, falling back to the position.
    pub fn display_name(&self) -> String {
        match self.name() {
            Some(name) => name.to_string(),
            None => format!("tools[{}]", self.index),
        }
    }

    /// Pointer to this tool plus `rest`, e.g. `tool.pointer("/description")`.
    pub fn pointer(&self, rest: &str) -> String {
        format!("/tools/{}{rest}", self.index)
    }

    /// The description if it is a non-blank string.
    pub fn description(&self) -> Option<&'a str> {
        let text = self.value.get("description")?.as_str()?;
        (!text.trim().is_empty()).then_some(text)
    }

    pub fn input_schema(&self) -> Option<&'a Map<String, Value>> {
        self.value.get("inputSchema")?.as_object()
    }

    /// Top-level `inputSchema.properties`, if it is an object.
    pub fn properties(&self) -> Option<&'a Map<String, Value>> {
        self.input_schema()?.get("properties")?.as_object()
    }

    /// A finding for `rule` about this tool.
    pub fn finding(&self, rule: &Rule, message: impl Into<String>) -> Finding {
        let mut finding = rule.finding(message);
        finding.tool = self.name().map(str::to_string);
        finding
    }
}

/// Which tool a pointer like `/tools/3/description` is about.
pub fn tool_index(pointer: &str) -> Option<usize> {
    let rest = pointer.strip_prefix("/tools/")?;
    rest.split('/').next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_pointer_segments() {
        assert_eq!(pointer_escape("a/b~c"), "a~1b~0c");
    }

    #[test]
    fn finds_tool_index_in_pointers() {
        assert_eq!(tool_index("/tools/3/description"), Some(3));
        assert_eq!(tool_index("/tools/12"), Some(12));
        assert_eq!(tool_index("/tools"), None);
        assert_eq!(tool_index("/prompts/1/arguments"), None);
    }
}
