use collections::HashSet;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Role of an autonomous agent within a Wolide crew.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrewRole {
    /// Decomposes goals into concrete, disjoint tasks. Read-only.
    Planner,
    /// Implements a bounded slice of files without colliding with sibling coders.
    Coder,
    /// Independently runs build/test/lint checks and blocks completion on failure.
    Verifier,
}

impl CrewRole {
    pub fn as_str(self) -> &'static str {
        match self {
            CrewRole::Planner => "planner",
            CrewRole::Coder => "coder",
            CrewRole::Verifier => "verifier",
        }
    }

    /// Whether this role is permitted to modify workspace files.
    pub fn can_write_files(self) -> bool {
        matches!(self, CrewRole::Coder)
    }
}

/// Shared token/cost budget across a multi-agent crew run, aligned with Lango's
/// per-user/per-key quota governance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrewBudget {
    pub max_tokens: u64,
    pub used_tokens: u64,
    pub max_cost_usd: Option<f64>,
    pub spent_cost_usd: f64,
}

impl CrewBudget {
    pub fn new(max_tokens: u64, max_cost_usd: Option<f64>) -> Self {
        Self {
            max_tokens,
            used_tokens: 0,
            max_cost_usd,
            spent_cost_usd: 0.0,
        }
    }

    pub fn record_usage(&mut self, tokens: u64, cost_usd: f64) {
        self.used_tokens = self.used_tokens.saturating_add(tokens);
        if cost_usd.is_finite() && cost_usd > 0.0 {
            self.spent_cost_usd += cost_usd;
        }
    }

    pub fn remaining_tokens(&self) -> u64 {
        self.max_tokens.saturating_sub(self.used_tokens)
    }

    pub fn is_exhausted(&self) -> bool {
        if self.used_tokens >= self.max_tokens {
            return true;
        }
        if let Some(max_cost) = self.max_cost_usd
            && self.spent_cost_usd >= max_cost
        {
            return true;
        }
        false
    }
}

/// A single scoped task assigned to a crew member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrewTask {
    pub id: String,
    pub title: String,
    pub role: CrewRole,
    pub instructions: String,
    /// Disjoint set of workspace paths this task is allowed to write (for `Coder`).
    #[serde(default)]
    pub write_scope: Vec<String>,
    /// Required verification command (e.g. `cargo test -p agent`) for `Verifier`.
    #[serde(default)]
    pub verification_command: Option<String>,
}

/// A multi-agent execution plan enforcing disjoint write scopes and a final
/// independent verification gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrewPlan {
    pub goal: String,
    pub tasks: Vec<CrewTask>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrewPlanValidationError {
    EmptyTasks,
    OverlappingWriteScope {
        path: String,
        first_task: String,
        second_task: String,
    },
    MissingVerifierGate,
}

impl std::fmt::Display for CrewPlanValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CrewPlanValidationError::EmptyTasks => {
                write!(f, "Crew plan must contain at least one task")
            }
            CrewPlanValidationError::OverlappingWriteScope {
                path,
                first_task,
                second_task,
            } => write!(
                f,
                "Overlapping write scope on '{path}' between tasks '{first_task}' and '{second_task}'"
            ),
            CrewPlanValidationError::MissingVerifierGate => {
                write!(
                    f,
                    "Crew plan with Coder tasks must include at least one Verifier gate"
                )
            }
        }
    }
}

impl std::error::Error for CrewPlanValidationError {}

impl CrewPlan {
    /// Validates that parallel `Coder` tasks have disjoint write scopes and that
    /// any plan containing code edits includes an independent `Verifier` task.
    pub fn validate(&self) -> Result<(), CrewPlanValidationError> {
        if self.tasks.is_empty() {
            return Err(CrewPlanValidationError::EmptyTasks);
        }

        let mut claimed_paths: Vec<(&str, &str)> = Vec::new();
        let mut has_coder = false;
        let mut has_verifier = false;

        for task in &self.tasks {
            match task.role {
                CrewRole::Coder => {
                    has_coder = true;
                    let mut seen_in_task: HashSet<&str> = HashSet::default();
                    for raw_path in &task.write_scope {
                        let norm = raw_path.trim().trim_end_matches('/');
                        if norm.is_empty() || !seen_in_task.insert(norm) {
                            continue;
                        }
                        for &(existing_path, existing_task) in &claimed_paths {
                            if paths_overlap(norm, existing_path) {
                                return Err(CrewPlanValidationError::OverlappingWriteScope {
                                    path: norm.to_string(),
                                    first_task: existing_task.to_string(),
                                    second_task: task.id.clone(),
                                });
                            }
                        }
                        claimed_paths.push((norm, task.id.as_str()));
                    }
                }
                CrewRole::Verifier => {
                    has_verifier = true;
                }
                CrewRole::Planner => {}
            }
        }

        if has_coder && !has_verifier {
            return Err(CrewPlanValidationError::MissingVerifierGate);
        }

        Ok(())
    }
}

fn paths_overlap(a: &str, b: &str) -> bool {
    a == b
        || a.strip_prefix(b).is_some_and(|rest| rest.starts_with('/'))
        || b.strip_prefix(a).is_some_and(|rest| rest.starts_with('/'))
}

/// Builds a crisp, role-bounded system prompt for a Wolide crew subagent.
pub fn build_role_system_prompt(role: CrewRole, task: &CrewTask) -> String {
    let mut out = String::new();
    writeln!(
        out,
        "You are operating as a Wolide autonomous `{}` agent.",
        role.as_str()
    )
    .unwrap();
    writeln!(out, "Task ID: {}", task.id).unwrap();
    writeln!(out, "Title: {}", task.title).unwrap();
    match role {
        CrewRole::Planner => {
            writeln!(
                out,
                "Constraints: Read-only exploration. Do NOT edit files. Produce concrete, disjoint implementation steps and exact verification commands."
            )
            .unwrap();
        }
        CrewRole::Coder => {
            writeln!(
                out,
                "Constraints: Implement only your assigned slice. Keep edits strictly within your write scope: {:?}. Do not self-approve without running local checks.",
                task.write_scope
            )
            .unwrap();
        }
        CrewRole::Verifier => {
            writeln!(
                out,
                "Constraints: Independent test-gated reviewer. Do NOT edit production code. Run the verification command ({}) and report exact pass/fail evidence.",
                task.verification_command
                    .as_deref()
                    .unwrap_or("project test suite")
            )
            .unwrap();
        }
    }
    writeln!(out, "\nInstructions:\n{}", task.instructions).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crew_plan_validates_disjoint_scopes_and_verifier_gate() {
        let valid = CrewPlan {
            goal: "Implement feature".into(),
            tasks: vec![
                CrewTask {
                    id: "coder-1".into(),
                    title: "Edit auth".into(),
                    role: CrewRole::Coder,
                    instructions: "Update auth".into(),
                    write_scope: vec!["crates/auth/src".into()],
                    verification_command: None,
                },
                CrewTask {
                    id: "coder-2".into(),
                    title: "Edit ui".into(),
                    role: CrewRole::Coder,
                    instructions: "Update UI".into(),
                    write_scope: vec!["crates/ui/src".into()],
                    verification_command: None,
                },
                CrewTask {
                    id: "verify-1".into(),
                    title: "Run tests".into(),
                    role: CrewRole::Verifier,
                    instructions: "Verify".into(),
                    write_scope: vec![],
                    verification_command: Some("cargo test".into()),
                },
            ],
        };
        assert!(valid.validate().is_ok());

        let overlapping = CrewPlan {
            goal: "Overlap".into(),
            tasks: vec![
                CrewTask {
                    id: "c1".into(),
                    title: "A".into(),
                    role: CrewRole::Coder,
                    instructions: "".into(),
                    write_scope: vec!["crates/agent/src".into()],
                    verification_command: None,
                },
                CrewTask {
                    id: "c2".into(),
                    title: "B".into(),
                    role: CrewRole::Coder,
                    instructions: "".into(),
                    write_scope: vec!["crates/agent/src/crew.rs".into()],
                    verification_command: None,
                },
                CrewTask {
                    id: "v1".into(),
                    title: "Verify".into(),
                    role: CrewRole::Verifier,
                    instructions: "".into(),
                    write_scope: vec![],
                    verification_command: None,
                },
            ],
        };
        assert!(matches!(
            overlapping.validate(),
            Err(CrewPlanValidationError::OverlappingWriteScope { .. })
        ));
    }

    #[test]
    fn test_crew_budget_exhaustion() {
        let mut budget = CrewBudget::new(1000, Some(0.50));
        budget.record_usage(400, 0.20);
        assert_eq!(budget.remaining_tokens(), 600);
        assert!(!budget.is_exhausted());

        budget.record_usage(100, 0.35);
        assert!(budget.is_exhausted());
    }
}
