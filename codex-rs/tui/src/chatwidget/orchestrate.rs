//! Prompt expansion for the experimental `/orchestrate` slash command.

use std::path::Path;

use crate::chatwidget::user_messages::UserMessageHistoryOverride;

use super::*;

pub(super) const ORCHESTRATE_USAGE: &str =
    "Usage: /orchestrate <objective|status|continue|pause|review>";
pub(super) const ORCHESTRATE_USAGE_HINT: &str = "Example: /orchestrate finish this PR using docs, tests, implementation, and validation streams";

enum OrchestrateRequest<'a> {
    Start(&'a str),
    Status,
    Continue,
    Pause,
    Review(&'a str),
}

impl<'a> OrchestrateRequest<'a> {
    fn parse(args: &'a str) -> Option<Self> {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return None;
        }

        let (command, rest) = trimmed
            .split_once(char::is_whitespace)
            .map_or((trimmed, ""), |(command, rest)| (command, rest.trim()));
        match command.to_ascii_lowercase().as_str() {
            "status" => Some(Self::Status),
            "continue" => Some(Self::Continue),
            "pause" => Some(Self::Pause),
            "review" => Some(Self::Review(rest)),
            _ => Some(Self::Start(trimmed)),
        }
    }
}

impl ChatWidget {
    pub(super) fn submit_orchestrate_command(
        &mut self,
        args: String,
        local_images: Vec<LocalImageAttachment>,
        remote_image_urls: Vec<String>,
        mention_bindings: Vec<MentionBinding>,
    ) {
        let Some(request) = OrchestrateRequest::parse(&args) else {
            self.add_info_message(
                ORCHESTRATE_USAGE.to_string(),
                Some(ORCHESTRATE_USAGE_HINT.to_string()),
            );
            return;
        };

        let prompt = orchestrate_prompt(request, &self.config.cwd);
        let history_text = format!("/orchestrate {}", args.trim());
        let user_message = UserMessage {
            text: prompt,
            local_images,
            remote_image_urls,
            text_elements: Vec::new(),
            mention_bindings,
        };
        let _accepted = self.submit_user_message_with_history_record(
            user_message,
            UserMessageHistoryRecord::Override(UserMessageHistoryOverride {
                text: history_text,
                text_elements: Vec::new(),
            }),
        );
    }
}

fn orchestrate_prompt(request: OrchestrateRequest<'_>, cwd: &Path) -> String {
    let state_dir = cwd.join(".codex").join("orchestrations");
    let request_block = match request {
        OrchestrateRequest::Start(objective) => format!(
            "Start a new orchestration for this objective:\n\n{objective}\n\nIf the objective names a plan file, read it and use it as the initial plan source."
        ),
        OrchestrateRequest::Status => {
            "Report the current orchestration status from durable state. Do not edit code.".to_string()
        }
        OrchestrateRequest::Continue => {
            "Resume the active orchestration from durable state and run only the next ready scheduled action or review gate.".to_string()
        }
        OrchestrateRequest::Pause => {
            "Pause the active orchestration in durable state. Do not start new child work.".to_string()
        }
        OrchestrateRequest::Review("") => {
            "Review completed orchestration streams together, identify contradictions or blockers, refine downstream steps, and pause before integration unless the next action is clearly non-destructive.".to_string()
        }
        OrchestrateRequest::Review(notes) => format!(
            "Review completed orchestration streams together using these review notes:\n\n{notes}\n\nIdentify contradictions or blockers, refine downstream steps, and pause before integration unless the next action is clearly non-destructive."
        ),
    };

    format!(
        r#"You are running the experimental `/orchestrate` coordinator.

The user explicitly invoked `/orchestrate`, which authorizes coordinated child-agent work for this project. Treat yourself as the parent coordinator, not as a single linear task runner.

Request:
{request_block}

Durable state:
- Store orchestration state under `{state_dir}`.
- For a new orchestration, create a human-editable Markdown state file before launching child work.
- For status, continue, pause, and review, read the latest state from that directory first.
- Keep the state current with objective, streams, steps, statuses, dependencies, review decisions, child thread ids when available, worktree paths when available, summaries, and next action.

Plan format:
- Prefer Markdown with these sections: Objective, Streams, Schedule, Review Gates, Safety Constraints, State.
- Streams are ordered lines of related work.
- Steps have ids, goals, inputs, outputs, dependencies, status, and completion criteria.
- The scheduler status vocabulary is: pending, ready, running, blocked, needs_review, approved, done, failed, skipped.

Execution rules:
- Derive or load the plan, then execute the next ready scheduled work. Do not stop after planning unless the plan itself needs user review.
- Use child agents when independent streams can run in parallel and the available tools support it. Give each child a narrow step-specific prompt.
- If child-agent tools are unavailable, continue sequentially while preserving the same stream/step/review-gate structure in state.
- Discovery steps must not edit code. Edit steps must stay within their assigned stream and completion criteria.
- At review gates, compare stream results, identify contradictions, refine downstream goals, update state, and pause when approval is needed.
- Before integration, summarize candidate patches and request approval for destructive or cross-stream reconciliation.

Safety constraints:
- Default to local, conservative execution.
- Do not run package managers, dependency installs, network fetches, `curl`, `wget`, `sudo`, `git push`, or similarly risky commands without an explicit approval gate.
- Do not expose secrets to child agents.
- Prefer one stream per worktree when worktree support is available; otherwise keep edits serialized and clearly marked in state.

Child step prompt shape:
```text
You are running Stream <id>, Step <id>.

Goal:
<specific step goal>

Inputs:
- orchestration state
- relevant upstream summaries
- review decisions

Constraints:
- <edit/no-edit rule>
- <safety constraints>

Output:
- findings or patch summary
- confidence
- recommended next step
- state update summary
```

Start now by reading or creating the orchestration state, then run the next appropriate action."#,
        state_dir = state_dir.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_prompt_includes_objective_and_state_dir() {
        let prompt = orchestrate_prompt(
            OrchestrateRequest::Start("finish this feature with docs and tests"),
            Path::new("/tmp/project"),
        );

        assert!(prompt.contains("finish this feature with docs and tests"));
        assert!(prompt.contains("/tmp/project/.codex/orchestrations"));
        assert!(prompt.contains("child-agent work"));
        assert!(prompt.contains("pending, ready, running, blocked, needs_review"));
    }

    #[test]
    fn status_prompt_is_read_only() {
        let prompt = orchestrate_prompt(OrchestrateRequest::Status, Path::new("/tmp/project"));

        assert!(prompt.contains("Report the current orchestration status"));
        assert!(prompt.contains("Do not edit code"));
    }
}
