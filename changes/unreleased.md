# Unreleased

- Prioritize interactive AI requests over automatic commit drafts, show the first reply chunk immediately and ignore stale Codex turn events after resuming.
- Reuse the macOS login environment between requests and avoid rereading saved history after a reply.

- Keep MeiMei’s thinking bubble visible above the AI button for the duration of active AI tasks.
- Copy selected commit information with Command+C on macOS or Ctrl+C on Windows.
- Align virtual rows with the actual viewport when switching views or paging through history.
- Ask Agents to review merged conflict candidates for imports, types and behavior before application.
- Pre-commit review checks staged code for regressions and requests confirmation when risks or missing context remain.
