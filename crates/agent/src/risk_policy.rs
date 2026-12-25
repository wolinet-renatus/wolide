use crate::extract_commands;
use serde::{Deserialize, Serialize};

/// Risk classification for autonomous tool execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolRiskLevel {
    /// Pure inspection, search, diagnostics, or skill loading. Safe to auto-allow.
    ReadOnly,
    /// Creating or editing files within the active workspace.
    WorkspaceWrite,
    /// Running non-destructive build, test, or inspection commands.
    LowRiskExecution,
    /// File deletion, shell pipelines, force-pushes, or system-level mutations.
    Destructive,
}

/// Resulting gate decision for an autonomous agent loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskPolicyDecision {
    AutoAllow,
    RequireApproval,
}

const DESTRUCTIVE_COMMANDS: &[&str] = &[
    "rm", "rmdir", "dd", "mkfs", "fdisk", "sudo", "su", "chown", "chmod", "kill", "killall",
    "pkill", "shutdown", "reboot",
];

const READ_ONLY_OR_TEST_COMMANDS: &[&str] = &[
    "ls", "cat", "head", "tail", "grep", "rg", "find", "fd", "pwd", "which", "echo", "wc",
    "cargo", "rustc", "npm", "pnpm", "yarn", "pytest", "go", "git",
];

/// Classifies a tool invocation by name and optional terminal command string.
pub fn classify_tool_risk(tool_name: &str, terminal_command: Option<&str>) -> ToolRiskLevel {
    match tool_name {
        "read_file"
        | "grep"
        | "find_path"
        | "list_directory"
        | "diagnostics"
        | "go_to_definition"
        | "find_references"
        | "get_code_actions"
        | "web_search"
        | "fetch"
        | "skill"
        | "list_agents_and_models" => ToolRiskLevel::ReadOnly,

        "edit_file"
        | "write_file"
        | "create_directory"
        | "copy_path"
        | "move_path"
        | "rename"
        | "apply_code_action" => ToolRiskLevel::WorkspaceWrite,

        "delete_path" => ToolRiskLevel::Destructive,

        "terminal" => terminal_command
            .map(classify_terminal_command)
            .unwrap_or(ToolRiskLevel::Destructive),

        _ => ToolRiskLevel::WorkspaceWrite,
    }
}

/// Inspects parsed shell commands to separate safe test/build/status commands
/// from destructive mutations (`rm -rf`, `git push --force`, `sudo`, etc.).
pub fn classify_terminal_command(command: &str) -> ToolRiskLevel {
    let lower = command.to_ascii_lowercase();
    if lower.contains("git push --force")
        || lower.contains("git push -f")
        || lower.contains("git reset --hard")
        || lower.contains("git clean -f")
        || lower.contains("| sh")
        || lower.contains("| bash")
    {
        return ToolRiskLevel::Destructive;
    }

    let Some(extracted) = extract_commands(command) else {
        return ToolRiskLevel::Destructive;
    };
    if extracted.is_empty() {
        return ToolRiskLevel::Destructive;
    }

    let mut level = ToolRiskLevel::ReadOnly;
    for cmd in extracted {
        let bin = cmd
            .split_whitespace()
            .next()
            .unwrap_or("")
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        if DESTRUCTIVE_COMMANDS.contains(&bin.as_str()) {
            return ToolRiskLevel::Destructive;
        }

        if READ_ONLY_OR_TEST_COMMANDS.contains(&bin.as_str()) {
            if level < ToolRiskLevel::LowRiskExecution {
                level = ToolRiskLevel::LowRiskExecution;
            }
        } else {
            return ToolRiskLevel::Destructive;
        }
    }
    level
}

/// Evaluates whether a tool call can auto-run given a maximum allowed risk threshold.
pub fn evaluate_risk_policy(
    level: ToolRiskLevel,
    max_auto_allow: ToolRiskLevel,
) -> RiskPolicyDecision {
    if level <= max_auto_allow {
        RiskPolicyDecision::AutoAllow
    } else {
        RiskPolicyDecision::RequireApproval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_risk_classification_and_thresholds() {
        assert_eq!(classify_tool_risk("read_file", None), ToolRiskLevel::ReadOnly);
        assert_eq!(
            classify_tool_risk("edit_file", None),
            ToolRiskLevel::WorkspaceWrite
        );
        assert_eq!(
            classify_tool_risk("delete_path", None),
            ToolRiskLevel::Destructive
        );
        assert_eq!(
            classify_tool_risk("terminal", Some("cargo test -p agent")),
            ToolRiskLevel::LowRiskExecution
        );
        assert_eq!(
            classify_tool_risk("terminal", Some("rm -rf /tmp/foo")),
            ToolRiskLevel::Destructive
        );
        assert_eq!(
            classify_tool_risk("terminal", Some("git push --force origin main")),
            ToolRiskLevel::Destructive
        );

        assert_eq!(
            evaluate_risk_policy(ToolRiskLevel::LowRiskExecution, ToolRiskLevel::LowRiskExecution),
            RiskPolicyDecision::AutoAllow
        );
        assert_eq!(
            evaluate_risk_policy(ToolRiskLevel::Destructive, ToolRiskLevel::LowRiskExecution),
            RiskPolicyDecision::RequireApproval
        );
    }
}
