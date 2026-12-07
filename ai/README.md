# jaal AI on Windows

Run `bun run build:ai` before mirroring the browser engine. The mirror copies `jaal-ai.exe` alongside `chrome.exe`. The Windows app packages put it in the same directory.

Ask in the command bar opens a thread in Today. Use the box at the bottom to send a follow-up, or Stop to interrupt a running turn. Closed threads are in the Library's Journal. The browser starts the sidecar on demand and the sidecar disconnects after ten minutes without an active reply.

Sign in with ChatGPT using `codex login` first. jaal asks Codex for the sign-in mode and uses its existing ChatGPT session. The sidecar runs Codex in a read-only sandbox rooted at `<profile>/jaal-ai/workspace`. Codex's command and file approvals appear in the thread.

The browser creates an owner-only Windows pipe whose name starts with `jaal-ai-v1-`. The sidecar connects to it, then exchanges versioned JSON lines. The sidecar writes the transcript to `<profile>/jaal-ai/jaal-ai.sqlite`, which GPUI reads as the reply arrives. A local thread has its own ID and stores Codex's separate thread ID for resuming.

Use `bun run check:codex-schema` to compare the installed Codex CLI's generated schema against the pinned hashes for the methods jaal uses. Review schema changes before updating the pin. `fixtures/codex-sidebar.jsonl` contains a recorded Codex reply with its IDs replaced. The fake provider sends the frames through the Codex decoder before jaal renders them.
