# AI plan

Status: a plan, written 2026-12-06. Nothing here is built. The developer picks the open decisions below and says go before any of it starts.

jaal's AI has three parts. The browser process owns a **browser service** for agents: tabs, leases, page snapshots, actions, approvals, sign-in and the record of what changed. A separate **AI process**, `jaal-ai`, runs threads on the user's own ChatGPT or Claude account, using T3 Code's design and provider code. A small **`jaal` command** gives outside agents (Claude Code, Codex, Muse Code, Chitti, Grok Bot) the same browser service as a CLI and as an MCP server. When the user doesn't turn AI on, none of it runs and jaal costs nothing extra.

```text
 GPUI (sidebar, command bar, thread view, approval cards)
   |  C API                                  ^ events
   v                                         |
 jaal browser process -- browser service: tabs, leases, snapshot, act,
   |                     approvals, sign-in, receipts, CDP allow-list
   |  named pipe (owner-only, paired clients)
   +------------------------------+------------------------------+
   |                              |                              |
 jaal-ai (on demand)           jaal CLI / jaal mcp            remote worker (Tailscale)
 threads, providers,           Claude Code, Codex,            Chitti on the Mac mini,
 tab cleanup, Rewind search    Muse Code on this laptop       Grok Bot (HTTP MCP)
   |
 codex app-server, Claude Code, later Grok Build, Muse Code, ACP agents
```

## Decisions

1. **The AI core is jaal's own, built from T3 Code's code** (developer, 2026-12-06: "whichever is best"). `jaal-ai` is a small Bun process that copies T3 Code's provider model and its MIT-licensed adapter code, credited in `third_party/t3code/NOTICE`. jaal doesn't run T3 Code's server: that would ship T3's whole Node server and SQLite projections, jaal would have to follow T3's internal WebSocket RPC as it changes, and T3's server would own a thread model that can't own tabs.
2. **AI runs on the user's existing subscriptions, never an API key, as in T3 Code** (developer, 2026-12-06).
   - **ChatGPT.** OpenAI's Sign in with ChatGPT lets "open-source and locally hosted apps" use the user's plan, including through `codex app-server`. jaal registers its own OAuth client and passes the token to app-server as `ACCESS_TOKEN`. It is a preview: no hosted computer use, `store: false` and `stream: true` only, and jaal must refresh the token itself. A user who already ran `codex login` can use that instead. ([OpenAI overview](https://developers.openai.com/siwc/token-sharing-open-source), [app-server](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server), [limits](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations))
   - **Claude.** jaal runs the user's own unmodified Claude Code, which the user signs in to through Anthropic's own flow (`claude auth login`). jaal never reads the token. This is what T3 Code does. Anthropic's terms allow "an end user [to sign] in to the unmodified Claude Code binary with their own Claude subscription" in a product that accepts Anthropic's Commercial Terms. The same page says Anthropic does not let developers "route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users", so jaal keeps every Claude call inside the user's Claude Code and never calls Anthropic's API itself. ([Anthropic policy](https://code.claude.com/docs/en/legal-and-compliance#authentication-and-credential-use))
3. **The screens** are in `docs/design/proposals/2026-12-06-ai.html`. Picked on 2026-12-06: the composer's thread is its own page (1A), and browser use approves at the button (2A). Tab cleanup, Rewind and sign-in went back for a second round with the developer's notes, which sections 4 to 6 follow. Outside agents (6) is still open.
4. **Timing** waits. Everything here is planning for now (developer, 2026-12-06).

## 1. The AI core: `jaal-ai`

- **Process.** jaal starts `jaal-ai` the first time the user asks for AI and stops it after 10 idle minutes. It is a Bun program compiled to one executable. It talks to GPUI over a versioned named pipe with JSON lines. Its data lives in the profile folder: `<profile>/jaal-ai/jaal-ai.sqlite`.
- **What comes from T3 Code.** T3 splits a provider into a **driver** (the integration) and an **instance** (one account). A **thread** is the conversation the user sees. A **run** is one request. **Provider turns** are what the agent does natively. **Runtime requests** hold approvals and questions until the user answers. Every turn ends with one terminal event: success, interrupted, cancelled or failed. jaal keeps these words and this event shape. jaal's thread ID stays separate from the provider's own session ID, so a thread can resume or switch accounts. ([T3 adapter](https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-core/src/server/ProviderAdapter.ts), [T3 provider rules](https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/internals/03_providers.md))
- **Providers, in order.**
  1. A fake provider that replays recorded traffic, for tests and UI work.
  2. Codex through `codex app-server` over stdio JSON-RPC: `initialize`, `thread/start` or `thread/resume`, `turn/start`, `turn/steer`, `turn/interrupt`, and the approval requests app-server sends back.
  3. Claude through the user's installed Claude Code. T3 drives it with `@anthropic-ai/claude-agent-sdk` pointed at the Claude Code executable and runs `claude auth login` for sign-in. jaal does the same.
  4. Grok Build, Muse Code, OpenCode and any ACP agent, copied from T3's adapters when someone asks for them.
- **Settings → AI** (built 2026-12-07). One row per instance with its logo, sign-in status and account, Sign in or Sign out (the provider's own command), Enable and Make default. A default model, a model per space and a small-jobs model, each from the signed-in instances' model lists. A master switch: with AI off, jaal-ai never starts and Ask is hidden. The choices are app-wide in `<user data>/jaal-ai.json`; a space's model is in its profile's `jaal-settings.json`. The browser reads instances from `jaal-ai providers` (`ProviderList` in `ai/provider.ts`, `crate::ai::providers` in Rust).
- **Tools for every provider.** Each thread's agent gets jaal's browser tools by MCP config that `jaal-ai` adds per thread (Codex `mcp_servers`, Claude `mcpServers`). Built-in and outside agents use one tool set.
- **Small jobs.** Tab cleanup, thread titles and rule parsing don't need a full agent, but they still run on the user's subscription. With ChatGPT, `jaal-ai` sends one Responses request with the plan's token and a fast model from the account's model list. jaal runs one real request before it offers this. With Claude, it runs a one-turn, no-tools Claude Code session on a Haiku-class model. Without either, tab cleanup falls back to the domain rules alone.
- **Chitti.** Chitti already planned the same harness over `codex app-server` and the Claude Agent SDK. Keep the two compatible, and share a package once both work.

## 2. The composer and threads

- **Composer.** The command bar (option B, one ranked list) gets route rows. As the user types, the top row says what Enter does: **Open** a site, **Search** the web, or **Ask**. Arrow keys switch the route, and the choice holds for that draft. jaal ranks routes on the device with the address parser in `jaal-shared`. Nothing is sent until the user presses Enter on Ask.
- **Thread.** Ask makes a thread in the space's Today. A thread is a sidebar item that can own tabs: pages it opens nest under it with an owner mark and a status. Context chips attach this tab, a selection, a folder or a Journal task. Threads stay in the Library after they close.
- **The thread is its own page** (1A), drawn by GPUI over the page area like the Library. Its tabs nest under it in the sidebar, so the user sees what the agent opened and what it is doing, and can take a tab over and give it back.

## 3. Browser use

### The browser service, in the engine

- **No debugging port.** Each agent-leased tab gets an in-process DevTools session (`DevToolsAgentHost::AttachClient`). Only an allow-list of CDP methods passes. Codex's in-app browser and T3's preview both work this way.
- **Observe.** The page becomes an accessibility tree with refs like `e12`. A ref belongs to one tab, one document and one lease epoch, so a stale ref fails instead of clicking the wrong thing. Every action returns a diff, not the whole tree. Text search and screenshots are fallbacks. Codex, Aside, BrowserOS, Playwright and T3 all converged on this.
- **Act.** Click, fill, press, select and scroll by ref. A batch of actions stops on an approval, a takeover, a navigation outside the grant or a stale ref. Waits for the page to settle run inside the browser.
- **Leases.** An agent holds a tab only while its task runs. Each action carries the lease epoch, and the browser checks it again just before it sends the input. When the user clicks or types in an agent tab, that is a takeover: the agent pauses and the tab shows **Give back**. This comes from T3's `SessionControl`.
- **Background tabs.** Chromium stops painting hidden tabs. While an agent holds a lease, jaal keeps the tab rendering with a capturer count on its `WebContents`.

### What agents call

Aside's CLI shows two levels, and jaal copies them:

- `exec`: the caller hands the whole task to jaal's own agent, which runs it as a thread and returns the result. This costs the caller the least context.
- `run`: the caller writes JavaScript against jaal's browser API (`tab.snapshot()`, `tab.fill({e12: "..."})`, `tab.click("e20")`). `jaal-ai` runs it in a QuickJS sandbox with no file or network access. One call can fill a form or walk several pages.
- Small fixed tools (`tabs`, `open`, `snapshot`, `act`, `screenshot`) wrap the same API for hosts that want them.

### What the user sees

- Agent tabs nest under their thread with a live status. Several runs can go at once. Runs on the same tab or the same account wait in a queue.
- **The browser approves the effect, not the model.** Before an agent submits a payment, sends a message or submits a form on an "ask first" site, the browser shows the site, the signed-in account, the recipient or amount, and the fields. The choices are Approve once, Take over and Deny. If anything changes, it asks again.
- **Receipt.** Each run keeps a short record in its thread: pages, approved actions, and the site's confirmation or failure, marked confirmed, failed or uncertain.
- **Teach by doing.** When the user takes over, jaal records their steps as actions on refs and hands them to the agent with Give back. It then offers to save them as a site recipe for next time. This is new: the other browsers' takeover only unblocks the agent.
- Sites that offer WebMCP tools get used before clicking through their UI.

## 4. Tab cleanup

- A **Clean up** button sits next to Clear in Today, as decided on 2026-12-05. Its small menu has Clean up now, Add a rule, Rules, and Auto clean (off, when Today passes 15 tabs, or every evening).
- jaal sends the small model each tab's title and origin, the spaces and their rules, the folder names and the user's recent manual moves. The model returns moves: tab, target space, target folder (existing or new), and one line of reason. jaal checks each move. The tab and target must exist, and a move never crosses profiles unless the user allows it.
- **It just does it by default.** The tabs visibly move to their spaces and folders, then a toast says "Moved 12 · Undo · See what moved". One Undo restores spaces, folders and order. "Show me first" is a setting that turns on the preview with a reason per move, and any single rule can be set to Ask first. (Developer, 2026-12-06: "show what it's doing, or just don't ask for confirmation".)
- **Setting rules has to be easy.** There are three ways, and all of them make the same rule:
  - Ask in words, from the Clean up menu or the command bar: "keep GitHub in Dev".
  - Fill in "What goes here" in a space's editor or a folder's menu, so the rule sits with the place it fills.
  - Accept a learned rule. After the user moves similar tabs by hand three times, jaal asks "Remember this?" and shows those moves.
- The model turns a rule into domain and keyword matchers plus a remainder only the model can judge. The rule shows which open tabs it matches before it is saved.
- **Teaching it.** The first Clean up shows one short hint in place: what it did, how to undo it, and how to tell it where things go. There is no tour.
- **Routing new tabs.** Domain matchers move a new tab at once, with no model call. A rule set to auto also runs the model after the page loads.

## 5. Rewind

Rewind builds on the Library's Journal. It is opt-in and stays on the device. The design starts from what it gives the user:

1. **Find anything you saw.** One search box, after Rewind.ai's "Search anything you've seen, said, or heard": results show the page as it looked, with the match highlighted, and filter by site.
2. **Get back where you were.** A timeline along the bottom scrolls back through the day. Scrubbing shows the page and the sidebar as they were, and the user restores the tabs, with their scroll positions, into a new folder.
3. **A recap of your day.** The small model groups the day into activities ("Prepared PS6: read OSTEP, Lecture 14, the TLB thread") with site icons, like a work log. It can make a daily recap on a schedule.
4. **Turn repeats into skills.** When the same steps show up again ("every Friday you download the Vercel invoice and send it to Chitti"), Rewind suggests saving them as a site recipe for agents or as an automation. This connects Rewind to browser use's teach by doing.

What it records:

- Tab events (open, close, move, activate) and a checkpoint of the sidebar every 15 minutes and after big changes. This part is cheap and on by default once Rewind is on.
- Per page visit, opt-in: the visible text (into SQLite full-text search) and a small capture of the page. Never typed text, password fields, private windows or excluded sites. Agent tabs are kept with their thread.
- Questions like "what was I reading Tuesday about PGO?" start a thread that searches the local index. The model sees only the results, and the thread shows exactly what was sent.
- **Privacy.** Pause, Exclude this site, delete by day, site or task. Settings list what is recorded, where, and how much disk it uses. Measure capture size per day before choosing the default.

## 6. Agent sign-in

- **Use Chrome's actor login.** Chromium 156 already has it for Gemini's agent. `ActorLoginService::GetCredentials` returns accounts with username, site and ID, and no password. `AttemptLogin` fills by ID, only on the exact or affiliated origin, never on a lookalike domain. jaal drives it from `//jaal` with its own GPUI account picker instead of writing a filler. (`components/password_manager/core/browser/actor_login/`)
- **What the user sees** (developer picked option A, 2026-12-06): the account picker opens at the login field, Aside-style, with accounts from 1Password and jaal and Windows Hello. jaal draws it as its own overlay that reaches past the page's edge with jaal's mark, so a page can't fake it. The same request shows as a card in the thread, so a user watching the thread can approve there too. In one line: the agent never sees the password; jaal fills it after the user picks the account.
- **Approval.** Windows Hello through Chrome's device re-auth (`chrome/browser/device_reauth/win/authenticator_win.cc`), and Touch ID on the Mac. A grant covers one agent, site, account and time: Once, This task (ends with the task or after 30 idle minutes), or Always for this site (lapses after 30 days unused).
- **Agent tools.** `list_accounts`, `sign_in` and `request_takeover`. They return "signed in as X" and a status, never a password, code or cookie.
- **Block the read paths.** The fill is safe. The leak risk is what the agent can read afterwards. The accessibility tree masks passwords, but `DOMSnapshot.captureSnapshot` returns them unmasked. `Runtime.evaluate`, `Network.getRequestPostData`, `Network.getCookies` and `WebAuthn.getCredentials` leak too. The CDP allow-list blocks them, and a check proves a filled password never reaches the agent.
- **1Password.** First, import its CSV export into jaal's password store, which works today. Then apply for 1Password's partner Agentic Autofill API: jaal's browser process calls the extension, and the user approves in the 1Password app. It needs a 1Password Business account and 1Password's go-ahead. Its fill shortcut isn't worth using, because 1Password picks the account and jaal learns nothing.
- **Two-factor.** TOTP codes fill under the same approval when the vault has the seed. Chrome's store has no seed field, so the codes come from 1Password's API or a seed field jaal adds. Email and SMS codes and passkeys go to the user with Take over. Email codes never go to the agent: a prompt injection on Comet stole one that way.
- **Log.** One JSON line per event with no secrets, shown in a **Sign-ins** section of the Library.
- **First spike.** Find out whether `//jaal` can build the actor login service without Chrome's own agent (Glic) code.

## 7. Outside agents: the `jaal` command

- **One executable, Rust.** `jaal exec "task"`, `jaal run` (the JS level), `jaal tabs`, `jaal snapshot`, `jaal act`, `jaal session list|steer|stop`, `jaal mcp` (a stdio MCP server) and `jaal skills install --target claude-code|codex|muse`.
- **CLI first.** Local coding agents get the CLI plus a short `SKILL.md`. A page snapshot costs the same tokens either way: in a five-run Playwright probe, both returned the same 389-token snapshot. But Playwright's MCP tool list alone was 4,589 tokens. `jaal mcp` serves hosts without a shell and hosts that want typed approvals. Both share one service, so behavior can't drift.
- **Transport.** A named pipe whose ACL admits only the user's logon session and rejects remote clients (a Unix socket in an owner-only folder on the Mac). No HTTP port on this machine.
- **Pairing.** The first call from a new client shows a card in jaal: who asks, which profile and space, which sites, read-only or may change, and when it expires. A pipe name or session ID carries no authority by itself.
- **Agent profile by default.** Outside agents work in a separate agent profile with its own logins. Lending a personal tab for one task is an explicit choice on the card.
- **Remote callers.** Chitti on the Mac mini reaches the laptop's jaal over Tailscale, through a scoped worker endpoint that only accepts task calls. Grok Bot runs on its own cloud computer, so it gets an HTTP MCP task connector with OAuth (`start_task`, `get_task`, `cancel_task`). MCP Tasks or A2A come later, when a caller supports them.
- **Incoming task card.** Each request names the caller, its source thread, the sites, the result it wants and an expiry. The user can narrow it to one tab or decline. Both sides see the same status: queued, running, needs you, done or stopped. jaal returns only the fields the user agreed to share. A retry with the same request ID never submits twice.

## 8. Making the repo easier for agents

From how T3 Code's repo is set up:

- A `verify-jaal` skill that picks the mock or the real engine, uses a fresh profile under `target/profiles/`, and says which visible result to check.
- A fast check for changed crates and scripts next to the full `bun run check`.
- With the first AI feature: recorded provider traffic replayed through the real decoder and UI (approve, cancel, resume, provider crash, takeover), a pinned Codex app-server schema with a drift check, a token budget test for every tool description, and opt-in evals for picking the right tab, stale refs and takeover.

## Build order

Each step ends with a check that passes or fails.

| Step | Work | Done when |
|---|---|---|
| A0 | `verify-jaal` skill, changed-files check | An agent proves a sidebar change with the skill alone |
| A1 | `jaal-ai` with the fake and Codex providers; composer routes; threads in Today | Ask in the command bar streams a Codex reply into a thread that survives a restart |
| A2 | Tab cleanup and plain-word rules | Clean up on 20 fixture tabs previews moves with reasons, applies them, and one Undo restores the sidebar |
| A3 | Browser service spike in the engine: DevTools session, allow-list, snapshot, act, leases | A script reads a fixture page's tree, clicks by ref and gets a diff, and a raw `DOMSnapshot` call is refused |
| A4 | Browser use from threads: agent tabs, takeover, approvals, receipts | A thread fills a fixture form, the user takes over and gives back, and the submit waits for approval |
| A5 | `jaal` CLI, `jaal mcp`, skill install, pairing | Claude Code and Codex finish the same fixture task through the CLI and through MCP |
| A6 | Agent sign-in on actor login, Windows Hello, Sign-ins log | An agent signs in to a test site and the password appears in no tool output, which a test asserts |
| A7 | Rewind | Restoring Tuesday's checkpoint brings back its tabs in a new folder without touching Today |
| A8 | Remote callers and more providers | Chitti on the Mac mini runs a task in the laptop's jaal over Tailscale, and a Claude Code thread runs |

A3 is engine work and can run beside A1 and A2.

## Risks

- Anthropic's policy could change. Running the user's Claude Code through the Agent SDK is what T3 Code ships, but the policy's line between "hosting Claude Code" and "routing requests" is not drawn exactly. Ask Anthropic in writing before a public release with the Claude route.
- Sign in with ChatGPT is a preview and may change. Paid or hosted apps need OpenAI's approval.
- Actor login may need Chrome's agent code that jaal doesn't build. If so, write a small filler on `PasswordManagerDriver::FillField` with the same origin checks.
- Page text is untrusted. A page can tell an agent to do anything. The browser-side approvals, site grants and blocked read paths are the defense. Instructions in a prompt are not.
- `jaal-ai` adds a Bun runtime of about 90 MB on disk. Measure its memory with `benchmark-checklist` before calling it light.

## Research behind this plan

Four reports written on 2026-12-06, with sources, are in `docs/research/`: T3 Code as the AI core, AI browser UX, MCP or CLI, and agent sign-in. The Codex browser-use teardown from 2026-12-03 is in the developer's T3 thread "Reverse Engineer Codex Browser Usage".
