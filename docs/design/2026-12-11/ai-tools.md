# Settings › AI, Tools and Skills

Mockup: [ai-tools.html](ai-tools.html). Renders: `ai-tools/shots/`, made by `bun docs/design/2026-12-11/ai-tools/shots.ts`.

## Jobs

- **Settings › AI** picks the accounts and models jaal's AI runs on. Primary action: Sign in, on the account that needs it.
- **Settings › AI › Tools** manages the MCP servers every thread gets. Primary action: Add server. A server that needs a sign-in takes the accent instead.
- **Settings › AI › Skills** manages the skills threads can load. Primary action: Add skill.
- **The + drawer's Tools group** shows what this thread has and points at the one tool that needs you.

## T3 Code, jaal now, and what jaal takes

| Topic | T3 Code | jaal now | jaal takes |
|---|---|---|---|
| Where tools live | Settings › Tools is its own page in the nav, next to Providers | One "Tools" group at the bottom of the long AI page, read-only | Tools and Skills become pages under AI in the nav. The AI page links to them with a one-line summary |
| MCP list | A row per server: icon, name, address or command, one short status ("Turned off", "Local", "Uses headers", "Unreachable"), Sign in, and a ⋯ menu with Edit and Remove | Name and URL only | The same row. The status shows only when it adds something; the address takes the width otherwise. jaal's own browser server is the first row, marked Built in and always on |
| Adding a server | A dialog: Name, URL or Command, headers or env vars with a Secret toggle, optional OAuth client fields | None | The same dialog, plus "Paste JSON from the server's docs", since jaal keeps T3's `mcpServers` shape. Secrets go to Windows Credential Manager |
| Sign-in | Signed in, Needs sign-in and Other as groups. Adding an HTTP server starts its sign-in at once | None | Needs sign-in shows as an accent Sign in button on the row and a dot on Tools in the nav. Adding a server starts its sign-in when it offers one |
| Per project or space | An inheritance icon on each row, with a popover listing the layers | None | Selecting a row opens it inline: a switch per space, the tools it offers, where its secret is kept, then Edit, Check again and Remove. A server that is off somewhere shows "Off in Work" |
| Found in your agents | Reads each agent's own config and lists servers with Add, "Added" and an agent filter | None | The same section under the user's servers, for Claude Code and Codex. Threads still never load those configs |
| Skills | Each provider finds its own skills. No settings page. `$` lists them in the composer, and `/` does too when a setting is on | None | jaal keeps one skills folder for every provider (docs/ai.md). The Skills page groups them into "On every site" and "Only on their sites" and shows the 600-token listing budget. Add skill: from a folder, from a link, write one, or teach by doing. "Found in your agents" copies a skill in |
| Providers | A two-pane list. Each row has a status line ("Authenticated · method", "Not found") and an enable switch. "Checked 5m ago" refreshes. Sign out asks first | Account rows with Sign in or Sign out and a switch | Same rows, with a Ready dot, "Checked 2 min ago", and "Add another account" for a second login |
| Search | Results replace the nav, each with its section name. Enter jumps to the row and pulses it | Filters rows in place | Out of scope here. Tools and Skills rows join the existing search |
| In a thread | No list of a thread's servers. Tool calls show the server's icon. An MCP sign-in shows as a card with Sign in | Nothing | The thread page has no header, so the tools live in the composer's + drawer, under the file and tab rows: "Tools in this thread" with each server's state, and a link to Settings › AI. The + carries an accent dot when a server needs you. Steps name the server with its icon, and a skill step reads "Used /research" with the Skill badge. A server that needs a sign-in mid-turn asks with a card: "Sign in to Linear?", with Skip and Sign in |
| Plugins | No plugin UI. Plugins only appear as a source of agent servers | None | Nothing separate. A plugin's servers or skills show up under "Found in your agents" |

## Skills in the `/` drawer

The `/` drawer belongs to the thread page work (ui/thread-rail). It lists skills as `/research` and `/compare-prices` with a cube icon and a Skill badge. The Skills page uses the same names and icon, and this change supplies the list the drawer reads.

## Open choices for the OK

1. Tools and Skills as two nav pages under AI. The alternative is one long AI page.
2. The tools list in the + drawer is read-only and points to Settings. A server's list is fixed when the thread's session starts, so a per-thread switch would only take effect on the next turn.
3. No per-server "ask before it acts" setting yet. Codex's `default_tools_approval_mode` could carry one later.
