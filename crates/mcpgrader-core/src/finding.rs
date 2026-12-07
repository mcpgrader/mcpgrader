use serde::{Deserialize, Serialize};

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Error,
    Warn,
    Info,
}

/// Which part of the rubric a finding belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Spec,
    Quality,
    Security,
    Performance,
    /// 2026-07-28 migration readiness (MIG rules).
    Migration,
}

/// One problem (or note) a check found in a [`Snapshot`](crate::Snapshot).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// Rule id, e.g. `QUAL001`.
    pub id: String,
    pub severity: Severity,
    pub category: Category,
    /// Name of the tool the finding is about, if it is about one.
    pub tool: Option<String>,
    pub message: String,
    /// Suggested fix, if there is a concrete one.
    pub fix: Option<String>,
    /// Link to the relevant part of the MCP spec.
    pub spec_url: Option<String>,
    /// RFC 6901 JSON pointer into the snapshot, e.g. `/tools/3/description`.
    pub json_pointer: Option<String>,
    /// Points taken off the quality score by this finding. Only quality findings set it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deduction: Option<u32>,
    /// Positions in `tools` of the tools one grouped finding is about. When set, `deduction`
    /// comes off each of these tools, not off the server. Not serialized: reports carry
    /// `affected_tool_names` instead.
    #[serde(skip)]
    pub affected_tools: Vec<usize>,
    /// The names of `affected_tools`, cleaned, filled in when a report is built. Serialized
    /// as `affectedTools`.
    #[serde(
        rename = "affectedTools",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub affected_tool_names: Vec<String>,
    /// The severity the rule has by default. Only set when a config override changed `severity`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_severity: Option<Severity>,
}

impl Finding {
    /// Start a finding with just the required parts; add the rest with the builder methods.
    pub fn new(
        id: &str,
        severity: Severity,
        category: Category,
        message: impl Into<String>,
    ) -> Self {
        Self {
            id: id.to_string(),
            severity,
            category,
            tool: None,
            message: message.into(),
            fix: None,
            spec_url: None,
            json_pointer: None,
            deduction: None,
            affected_tools: Vec::new(),
            affected_tool_names: Vec::new(),
            default_severity: None,
        }
    }

    // The builder methods take `self` by value and return it, so calls chain:
    // `Finding::new(..).with_tool("x").with_fix("y")`.
    pub fn with_tool(mut self, tool: impl Into<String>) -> Self {
        self.tool = Some(tool.into());
        self
    }

    pub fn with_fix(mut self, fix: impl Into<String>) -> Self {
        self.fix = Some(fix.into());
        self
    }

    pub fn with_spec_url(mut self, url: impl Into<String>) -> Self {
        self.spec_url = Some(url.into());
        self
    }

    pub fn with_pointer(mut self, pointer: impl Into<String>) -> Self {
        self.json_pointer = Some(pointer.into());
        self
    }

    pub fn with_deduction(mut self, points: u32) -> Self {
        self.deduction = Some(points);
        self
    }

    /// Points this finding takes off in all: `deduction` for each affected tool of a grouped finding.
    pub fn points_lost(&self) -> Option<u32> {
        let each = u32::try_from(self.affected_tools.len().max(1)).unwrap_or(u32::MAX);
        self.deduction.map(|points| points.saturating_mul(each))
    }

    /// Make this one finding stand for several tools: `deduction` then applies to each of them.
    pub fn with_affected_tools(mut self, tools: Vec<usize>) -> Self {
        self.affected_tools = tools;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding_uses_camel_case_keys() {
        let finding = Finding {
            id: "QUAL001".into(),
            severity: Severity::Warn,
            category: Category::Quality,
            tool: Some("echo".into()),
            message: "missing description".into(),
            fix: None,
            spec_url: Some("https://modelcontextprotocol.io".into()),
            json_pointer: Some("/tools/0".into()),
            deduction: Some(40),
            affected_tools: Vec::new(),
            affected_tool_names: Vec::new(),
            default_severity: Some(Severity::Error),
        };
        let value = serde_json::to_value(&finding).unwrap();
        assert_eq!(value["severity"], "warn");
        assert_eq!(value["category"], "quality");
        assert_eq!(value["specUrl"], "https://modelcontextprotocol.io");
        assert_eq!(value["jsonPointer"], "/tools/0");
        assert_eq!(value["deduction"], 40);
        assert_eq!(value["defaultSeverity"], "error");
        let back: Finding = serde_json::from_value(value).unwrap();
        assert_eq!(back, finding);
    }

    #[test]
    fn deduction_is_omitted_when_absent() {
        let finding = Finding::new("SPEC002", Severity::Error, Category::Spec, "bad");
        let value = serde_json::to_value(&finding).unwrap();
        assert!(value.get("deduction").is_none());
    }
}
