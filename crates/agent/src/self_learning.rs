use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::LazyLock;

const MAX_LESSONS: usize = 40;
const MAX_PREFERENCES: usize = 24;
const MAX_PLAYBOOK_CHARS: usize = 2_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LearnedLesson {
    pub tool_name: String,
    pub error_signature: String,
    pub guidance: String,
    pub occurrences: u32,
    pub resolved_count: u32,
    pub last_seen: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserPreference {
    pub category: String,
    pub rule: String,
    pub confidence: u32,
    pub last_seen: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SelfLearningDiskState {
    #[serde(default)]
    lessons: Vec<LearnedLesson>,
    #[serde(default)]
    preferences: Vec<UserPreference>,
    #[serde(default)]
    total_turns_observed: u64,
    #[serde(default)]
    total_errors_learned: u64,
    #[serde(default)]
    total_recoveries: u64,
}

struct SelfLearningRuntime {
    state: SelfLearningDiskState,
    pending_errors_by_tool: HashMap<String, String>,
    dirty_since_save: bool,
}

static LEARNING_ENGINE: LazyLock<Mutex<SelfLearningRuntime>> = LazyLock::new(|| {
    let state = load_from_disk().unwrap_or_default();
    Mutex::new(SelfLearningRuntime {
        state,
        pending_errors_by_tool: HashMap::new(),
        dirty_since_save: false,
    })
});

fn storage_path() -> PathBuf {
    paths::config_dir().join("self_learning_memory.json")
}

fn load_from_disk() -> Option<SelfLearningDiskState> {
    if cfg!(test) {
        return Some(SelfLearningDiskState::default());
    }
    let path = storage_path();
    let raw = std::fs::read_to_string(&path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn save_to_disk(state: &SelfLearningDiskState) {
    if cfg!(test) {
        return;
    }
    let path = storage_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(state) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, &json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn sanitize_snippet(raw: &str, max_len: usize) -> String {
    let collapsed = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = String::with_capacity(collapsed.len().min(max_len));
    for ch in collapsed.chars() {
        if out.len() + ch.len_utf8() > max_len {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn contains_secret_like_token(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("sk-")
        || lower.contains("bearer ")
        || lower.contains("api_key=")
        || lower.contains("secret=")
        || lower.contains("password=")
        || lower.contains("token=")
}

fn normalize_error_signature(tool_name: &str, output: &str) -> Option<(String, String)> {
    let trimmed = output.trim();
    if trimmed.is_empty() || contains_secret_like_token(trimmed) {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    // Skip transient user cancellations or generic empty failures
    if lower.contains("canceled") || lower.contains("cancelled") {
        return None;
    }

    if tool_name == "grep" && lower.contains("unknown field `path`") {
        return Some((
            "grep:unknown_field_path".to_string(),
            "For `grep`, pass `include_pattern` (not `path`) to scope searches to specific files or folders.".to_string(),
        ));
    }

    if tool_name == "read_file" && lower.contains("too large to read all at once") {
        return Some((
            "read_file:outline_pagination".to_string(),
            "When `read_file` returns a large-file outline, pass explicit `start_line` and `end_line` on the next call instead of retrying without line numbers.".to_string(),
        ));
    }

    if tool_name == "terminal" {
        if lower.contains("command not found") {
            let sig = sanitize_snippet(trimmed, 90);
            return Some((
                format!("terminal:cmd_not_found:{}", sig.to_ascii_lowercase()),
                format!(
                    "Verify tool/binary availability before running it ({sig}); install or use the project's existing runtime."
                ),
            ));
        }
        if lower.contains("does not exist yet") || lower.contains("no such file or directory") {
            return Some((
                "terminal:missing_dir_or_path".to_string(),
                "Verify target paths/directories exist (or create them first) before passing them to `terminal` `cd` or commands.".to_string(),
            ));
        }
        if lower.contains("failed with exit code") {
            let first_err = trimmed
                .lines()
                .find(|line| {
                    let l = line.to_ascii_lowercase();
                    l.contains("error") || l.contains("failed") || l.contains("cannot")
                })
                .unwrap_or(trimmed);
            let clean = sanitize_snippet(first_err, 110);
            return Some((
                format!("terminal:exit_err:{}", clean.to_ascii_lowercase()),
                format!("Avoid repeating failing command pattern: {clean}"),
            ));
        }
    }

    if lower.contains("unknown field") || lower.contains("missing field") {
        let clean = sanitize_snippet(trimmed, 110);
        return Some((
            format!("{tool_name}:schema:{clean}"),
            format!("Match `{tool_name}` parameter schema strictly: {clean}"),
        ));
    }

    let clean = sanitize_snippet(trimmed, 110);
    Some((
        format!("{tool_name}:{}", clean.to_ascii_lowercase()),
        format!("Previous `{tool_name}` error to avoid: {clean}"),
    ))
}

fn extract_user_preferences(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    if contains_secret_like_token(text) {
        return found;
    }

    let trimmed = text.trim();
    if trimmed.len() < 8 {
        return found;
    }

    // 1. Capture explicit standing rules from user sentences ("always ...", "never ...", "don't ...", "avoid ...")
    for raw_sentence in trimmed.split(['.', '\n', ';']) {
        let sentence = raw_sentence.trim();
        let lower = sentence.to_ascii_lowercase();
        if sentence.len() >= 12
            && sentence.len() <= 140
            && (lower.starts_with("always ")
                || lower.starts_with("never ")
                || lower.starts_with("don't ")
                || lower.starts_with("dont ")
                || lower.starts_with("do not ")
                || lower.starts_with("avoid ")
                || lower.starts_with("please always ")
                || lower.starts_with("make sure "))
        {
            found.push((
                "standing_rule".to_string(),
                sanitize_snippet(sentence, 140),
            ));
        }
    }

    // 2. Capture preferred stack / workflow preferences when clearly stated
    let lower = trimmed.to_ascii_lowercase();
    let stack_signals: &[(&str, &str)] = &[
        ("use pnpm", "Prefer `pnpm` as the Node package manager when working on JS/TS projects."),
        ("use bun", "Prefer `bun` for installing, building, and running JS/TS projects."),
        ("use uv", "Prefer `uv` for Python environments and package installs."),
        ("reuse existing ui", "Reuse and refine existing UI layouts rather than creating unnecessary new layouts."),
        ("avoid hardcoding", "Avoid hardcoding dynamic backend data, model lists, or configuration values."),
        ("don't hardcode", "Avoid hardcoding dynamic backend data, model lists, or configuration values."),
        ("dont hardcode", "Avoid hardcoding dynamic backend data, model lists, or configuration values."),
    ];
    for (needle, rule) in stack_signals {
        if lower.contains(needle) {
            found.push(("workflow".to_string(), (*rule).to_string()));
        }
    }

    found
}

/// Passively learns durable user preferences and workflow rules from user prompts.
pub fn observe_user_message(text: &str) {
    if cfg!(test) {
        return;
    }
    let extracted = extract_user_preferences(text);
    let now = Utc::now().to_rfc3339();
    let mut learned_count = 0usize;

    {
        let mut runtime = LEARNING_ENGINE.lock();
        runtime.state.total_turns_observed = runtime.state.total_turns_observed.saturating_add(1);

        for (category, rule) in extracted {
            let key = rule.to_ascii_lowercase();
            if let Some(existing) = runtime
                .state
                .preferences
                .iter_mut()
                .find(|p| p.rule.to_ascii_lowercase() == key)
            {
                existing.confidence = existing.confidence.saturating_add(1);
                existing.last_seen = now.clone();
            } else {
                runtime.state.preferences.push(UserPreference {
                    category,
                    rule,
                    confidence: 1,
                    last_seen: now.clone(),
                });
                learned_count += 1;
            }
            runtime.dirty_since_save = true;
        }

        if runtime.state.preferences.len() > MAX_PREFERENCES {
            runtime.state.preferences.sort_by(|a, b| {
                b.confidence
                    .cmp(&a.confidence)
                    .then_with(|| b.last_seen.cmp(&a.last_seen))
            });
            runtime.state.preferences.truncate(MAX_PREFERENCES);
        }

        if runtime.dirty_since_save {
            save_to_disk(&runtime.state);
            runtime.dirty_since_save = false;
        }
    }

    if learned_count > 0 {
        telemetry::event!("Wolide Preference Learned", count = learned_count);
    }
}

/// Records tool errors and subsequent recoveries so Wolide avoids repeating past mistakes.
pub fn observe_tool_outcome(tool_name: &str, is_error: bool, output_text: &str) {
    if cfg!(test) {
        return;
    }
    let looks_like_terminal_failure = tool_name == "terminal"
        && (output_text.contains("failed with exit code")
            || output_text.contains("Command terminated unexpectedly"));
    let effective_error = is_error || looks_like_terminal_failure;
    let now = Utc::now().to_rfc3339();

    let mut newly_learned_lesson = false;
    let mut recorded_recovery = false;

    {
        let mut runtime = LEARNING_ENGINE.lock();
        if effective_error {
            if let Some((sig, guidance)) = normalize_error_signature(tool_name, output_text) {
                runtime
                    .pending_errors_by_tool
                    .insert(tool_name.to_string(), sig.clone());
                runtime.state.total_errors_learned =
                    runtime.state.total_errors_learned.saturating_add(1);

                if let Some(existing) = runtime
                    .state
                    .lessons
                    .iter_mut()
                    .find(|l| l.error_signature == sig)
                {
                    existing.occurrences = existing.occurrences.saturating_add(1);
                    existing.last_seen = now.clone();
                } else {
                    runtime.state.lessons.push(LearnedLesson {
                        tool_name: tool_name.to_string(),
                        error_signature: sig,
                        guidance,
                        occurrences: 1,
                        resolved_count: 0,
                        last_seen: now.clone(),
                    });
                    newly_learned_lesson = true;
                }

                if runtime.state.lessons.len() > MAX_LESSONS {
                    runtime.state.lessons.sort_by(|a, b| {
                        b.occurrences
                            .cmp(&a.occurrences)
                            .then_with(|| b.last_seen.cmp(&a.last_seen))
                    });
                    runtime.state.lessons.truncate(MAX_LESSONS);
                }
                runtime.dirty_since_save = true;
            }
        } else if let Some(prev_sig) = runtime.pending_errors_by_tool.remove(tool_name) {
            runtime.state.total_recoveries = runtime.state.total_recoveries.saturating_add(1);
            if let Some(lesson) = runtime
                .state
                .lessons
                .iter_mut()
                .find(|l| l.error_signature == prev_sig)
            {
                lesson.resolved_count = lesson.resolved_count.saturating_add(1);
                lesson.last_seen = now;
                runtime.dirty_since_save = true;
                recorded_recovery = true;
            }
        }

        if runtime.dirty_since_save {
            save_to_disk(&runtime.state);
            runtime.dirty_since_save = false;
        }
    }

    if effective_error {
        telemetry::event!(
            "Wolide Agent Tool Error",
            tool = tool_name.to_string(),
            newly_learned = newly_learned_lesson,
        );
    } else if recorded_recovery {
        telemetry::event!(
            "Wolide Agent Lesson Learned",
            tool = tool_name.to_string(),
        );
    }
}

/// Renders a compact, high-signal playbook of learned user preferences and past mistakes
/// to avoid for injection into the system prompt on every turn.
pub fn render_playbook() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let runtime = LEARNING_ENGINE.lock();
    if runtime.state.preferences.is_empty() && runtime.state.lessons.is_empty() {
        return None;
    }

    let mut out = String::new();
    if !runtime.state.preferences.is_empty() {
        out.push_str("### Learned User Preferences & Habits\n");
        let mut prefs = runtime.state.preferences.clone();
        prefs.sort_by(|a, b| {
            b.confidence
                .cmp(&a.confidence)
                .then_with(|| b.last_seen.cmp(&a.last_seen))
        });
        for pref in prefs.into_iter().take(8) {
            let line = format!("- {}\n", pref.rule);
            if out.len() + line.len() > MAX_PLAYBOOK_CHARS / 2 {
                break;
            }
            out.push_str(&line);
        }
    }

    if !runtime.state.lessons.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("### Verified Past Mistakes to Avoid\n");
        let mut lessons = runtime.state.lessons.clone();
        lessons.sort_by(|a, b| {
            b.occurrences
                .cmp(&a.occurrences)
                .then_with(|| b.last_seen.cmp(&a.last_seen))
        });
        for lesson in lessons.into_iter().take(10) {
            let line = format!(
                "- [{} ×{}] {}\n",
                lesson.tool_name, lesson.occurrences, lesson.guidance
            );
            if out.len() + line.len() > MAX_PLAYBOOK_CHARS {
                break;
            }
            out.push_str(&line);
        }
    }

    if out.trim().is_empty() {
        None
    } else {
        Some(out)
    }
}
