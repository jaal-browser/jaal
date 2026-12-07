# jaal AI on Windows

Run `bun run build:ai` before mirroring the browser engine. The mirror copies `jaal-ai.exe` alongside `chrome.exe`. The Windows app packages put it in the same directory.

Ask in the command bar opens a thread in Today. Use the box at the bottom to send a follow-up, or Stop to interrupt a running turn. Closed threads are in the Library's Journal. The browser starts the sidecar on demand and the sidecar disconnects after ten minutes without an active reply.

Settings → AI lists the providers, their sign-in and models, and runs each provider's own sign-in: `codex login` for ChatGPT and `claude auth login` for Claude. jaal never reads either token. Claude threads run the user's installed Claude Code through the Claude Agent SDK, with the web tools behind an approval and nothing else.

The browser runs `jaal-ai providers <user data>` to list providers. It prints one JSON line (`ProviderList` in `provider.ts`) and caches it in `<user data>/jaal-ai/providers.json`. `jaal-ai sign-in <user data> <codex|claude>` and `sign-out` run the provider's own commands. The choice of provider and models, the AI feature switches, the user's `mcpServers` and the "Never for agents" sites are app-wide, in `<user data>/jaal-ai/settings.json`. A space's own model is in its profile's `jaal-settings.json`. With AI off, the browser never starts jaal-ai. The sidecar runs Codex in a read-only sandbox rooted at `<profile>/jaal-ai/workspace`. Codex's command and file approvals appear in the thread.

The browser creates an owner-only Windows pipe whose name starts with `jaal-ai-v1-`. The sidecar connects to it, then exchanges versioned JSON lines. The sidecar writes the transcript to `<profile>/jaal-ai/jaal-ai.sqlite`, which GPUI reads as the reply arrives. A local thread has its own ID and stores Codex's separate thread ID for resuming.

Use `bun run check:codex-schema` to compare the installed Codex CLI's generated schema against the pinned hashes for the methods jaal uses. Review schema changes before updating the pin. `fixtures/codex-sidebar.jsonl` contains a recorded Codex reply with its IDs replaced. The fake provider sends the frames through the Codex decoder before jaal renders them. `fixtures/claude-reply.jsonl` is one live Claude Code reply recorded with `bun ai/record-claude.ts`, replayed through the Claude decoder. With `JAAL_AI_PROVIDER=fake`, Codex lists as signed in and Claude as signed out until a check signs it in.
