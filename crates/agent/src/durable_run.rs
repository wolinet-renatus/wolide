use crate::crew::{CrewBudget, CrewPlan, CrewRole};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// High-level lifecycle phase of a crash-durable autonomous run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DurableRunPhase {
    Planning,
    Implementing,
    Verifying,
    PausedForApproval,
    Completed,
    Failed,
}

/// Execution status of an individual step inside a durable run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DurableStepStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
    Skipped,
}

/// Persisted state for one step in a `DurableRunCheckpoint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DurableRunStep {
    pub id: String,
    pub title: String,
    pub role: CrewRole,
    pub status: DurableStepStatus,
    #[serde(default)]
    pub target_files: Vec<String>,
    #[serde(default)]
    pub verification_command: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
}

/// Serialized checkpoint persisted inside `DbThread` so long-running
/// autonomous builds survive IDE restarts, crashes, or network drops.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DurableRunCheckpoint {
    pub run_id: String,
    pub goal: String,
    pub phase: DurableRunPhase,
    pub steps: Vec<DurableRunStep>,
    pub current_step_index: usize,
    pub budget: CrewBudget,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub resume_count: u32,
}

/// Deterministic state machine controller over `DurableRunCheckpoint`.
pub struct DurableRunController {
    checkpoint: DurableRunCheckpoint,
}

impl DurableRunController {
    pub fn start_from_plan(run_id: impl Into<String>, plan: &CrewPlan, budget: CrewBudget) -> Self {
        let now = Utc::now();
        let steps = plan
            .tasks
            .iter()
            .map(|task| DurableRunStep {
                id: task.id.clone(),
                title: task.title.clone(),
                role: task.role,
                status: DurableStepStatus::Pending,
                target_files: task.write_scope.clone(),
                verification_command: task.verification_command.clone(),
                summary: None,
            })
            .collect();

        Self {
            checkpoint: DurableRunCheckpoint {
                run_id: run_id.into(),
                goal: plan.goal.clone(),
                phase: DurableRunPhase::Implementing,
                steps,
                current_step_index: 0,
                budget,
                created_at: now,
                updated_at: now,
                last_error: None,
                resume_count: 0,
            },
        }
    }

    pub fn from_checkpoint(checkpoint: DurableRunCheckpoint) -> Self {
        Self { checkpoint }
    }

    pub fn checkpoint(&self) -> &DurableRunCheckpoint {
        &self.checkpoint
    }

    pub fn into_checkpoint(self) -> DurableRunCheckpoint {
        self.checkpoint
    }

    /// Marks the run as resumed after an interruption/restart and resets any
    /// half-finished `InProgress` step back to `Pending` so it executes cleanly.
    pub fn mark_resumed(&mut self) -> Option<&DurableRunStep> {
        self.checkpoint.resume_count = self.checkpoint.resume_count.saturating_add(1);
        self.checkpoint.updated_at = Utc::now();
        for step in &mut self.checkpoint.steps {
            if step.status == DurableStepStatus::InProgress {
                step.status = DurableStepStatus::Pending;
            }
        }
        self.next_pending_step()
    }

    /// Returns the next step that still needs execution, if any.
    pub fn next_pending_step(&self) -> Option<&DurableRunStep> {
        self.checkpoint
            .steps
            .iter()
            .find(|s| s.status == DurableStepStatus::Pending)
    }

    /// Transitions the next pending step to `InProgress` unless the shared
    /// token/cost budget is exhausted.
    pub fn begin_next_step(&mut self) -> anyhow::Result<Option<&DurableRunStep>> {
        if self.checkpoint.budget.is_exhausted() {
            self.checkpoint.phase = DurableRunPhase::Failed;
            self.checkpoint.last_error = Some("Crew token/cost budget exhausted".into());
            self.checkpoint.updated_at = Utc::now();
            anyhow::bail!("Crew token/cost budget exhausted");
        }

        let Some(idx) = self
            .checkpoint
            .steps
            .iter()
            .position(|s| s.status == DurableStepStatus::Pending)
        else {
            self.checkpoint.phase = DurableRunPhase::Completed;
            self.checkpoint.updated_at = Utc::now();
            return Ok(None);
        };

        self.checkpoint.current_step_index = idx;
        self.checkpoint.steps[idx].status = DurableStepStatus::InProgress;
        self.checkpoint.phase = match self.checkpoint.steps[idx].role {
            CrewRole::Planner => DurableRunPhase::Planning,
            CrewRole::Coder => DurableRunPhase::Implementing,
            CrewRole::Verifier => DurableRunPhase::Verifying,
        };
        self.checkpoint.updated_at = Utc::now();
        Ok(Some(&self.checkpoint.steps[idx]))
    }

    pub fn complete_step(
        &mut self,
        step_id: &str,
        summary: impl Into<String>,
        tokens_used: u64,
        cost_usd: f64,
    ) {
        self.checkpoint.budget.record_usage(tokens_used, cost_usd);
        if let Some(step) = self.checkpoint.steps.iter_mut().find(|s| s.id == step_id) {
            step.status = DurableStepStatus::Completed;
            step.summary = Some(summary.into());
        }
        let all_done = self.checkpoint.steps.iter().all(|s| {
            matches!(
                s.status,
                DurableStepStatus::Completed | DurableStepStatus::Skipped
            )
        });
        if all_done {
            self.checkpoint.phase = DurableRunPhase::Completed;
        }
        self.checkpoint.updated_at = Utc::now();
    }

    pub fn fail_step(&mut self, step_id: &str, error: impl Into<String>) {
        let msg = error.into();
        if let Some(step) = self.checkpoint.steps.iter_mut().find(|s| s.id == step_id) {
            step.status = DurableStepStatus::Failed;
            step.summary = Some(msg.clone());
        }
        self.checkpoint.last_error = Some(msg);
        self.checkpoint.phase = DurableRunPhase::Failed;
        self.checkpoint.updated_at = Utc::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crew::CrewTask;

    #[test]
    fn test_durable_run_checkpoint_resume_and_completion() {
        let plan = CrewPlan {
            goal: "Build module".into(),
            tasks: vec![
                CrewTask {
                    id: "step-1".into(),
                    title: "Implement".into(),
                    role: CrewRole::Coder,
                    instructions: "Write code".into(),
                    write_scope: vec!["src/lib.rs".into()],
                    verification_command: None,
                },
                CrewTask {
                    id: "step-2".into(),
                    title: "Verify".into(),
                    role: CrewRole::Verifier,
                    instructions: "Run tests".into(),
                    write_scope: vec![],
                    verification_command: Some("cargo test".into()),
                },
            ],
        };
        let mut ctrl =
            DurableRunController::start_from_plan("run-1", &plan, CrewBudget::new(50_000, None));
        let first = ctrl.begin_next_step().unwrap().unwrap().id.clone();
        assert_eq!(first, "step-1");

        // Simulate crash mid-step and serialize/deserialize roundtrip.
        let json = serde_json::to_string(ctrl.checkpoint()).unwrap();
        let restored: DurableRunCheckpoint = serde_json::from_str(&json).unwrap();
        let mut resumed = DurableRunController::from_checkpoint(restored);
        let next = resumed.mark_resumed().unwrap().id.clone();
        assert_eq!(next, "step-1");
        assert_eq!(resumed.checkpoint().resume_count, 1);

        resumed.begin_next_step().unwrap();
        resumed.complete_step("step-1", "Done", 1200, 0.0);
        resumed.begin_next_step().unwrap();
        assert_eq!(resumed.checkpoint().phase, DurableRunPhase::Verifying);
        resumed.complete_step("step-2", "Tests passed", 800, 0.0);
        assert_eq!(resumed.checkpoint().phase, DurableRunPhase::Completed);
    }
}
