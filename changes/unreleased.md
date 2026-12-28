# Unreleased

- Isolate worktree history operations and release cancelled AI tasks, including stops between preflight and execution. Resume interrupted commit drafts after chat and reuse valid suggestions.

- Recheck even small changes against concrete triggers and impact. Separate supported findings from missing evidence and optional improvements.
- Require confirmation for conflict candidates based on partial evidence. Refine summaries, branch comparisons, error diagnosis and Action drafts.

- Prioritize interactive AI requests over automatic commit drafts, show the first reply chunk immediately and ignore stale Codex turn events after resuming.
- Reuse the macOS login environment between requests and avoid rereading saved history after a reply.

- Keep MeiMei’s thinking bubble visible above the AI button for the duration of active AI tasks.
- Copy selected commit information with Command+C on macOS or Ctrl+C on Windows.
- Align virtual rows with the actual viewport when switching views or paging through history.
- Ask Agents to review merged conflict candidates for imports, types and behavior before application.
- Pre-commit review checks staged code for regressions and requests confirmation when risks or missing context remain.
