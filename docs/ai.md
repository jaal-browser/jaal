# AI plan

Status: version 2, written 2026-12-07. Every choice here is made. Builders follow it without asking the developer. When something is missing, the AI lead decides and adds it here.

jaal's AI has three parts. The browser process owns a **browser service** for agents: tabs, leases, page snapshots, actions, approvals, sign-in and the record of what changed. A separate **AI process**, `jaal-ai`, runs threads on the user's own ChatGPT or Claude account, using T3 Code's design. A small **`jaal` command** gives outside agents (Claude Code, Codex, Muse Code, Chitti, Grok Bot) the same browser service as a CLI and as an MCP server. AI is off until the user connects an account. While it is off, none of it runs and jaal costs nothing extra.

```text
 GPUI (sidebar, composer, thread page, live view, approval cards)
   |  C API                                  ^ events
   v                                         |
 jaal browser process -- browser service: tabs, leases, snapshot, act,
   |                     approvals, vault fills, receipts, CDP allow-list
   |  named pipe (owner-only, paired clients)
   +------------------------------+------------------------------+
   |                              |                              |
 jaal-ai (on demand)           jaal CLI / jaal mcp            remote worker (Tailscale)
 threads, providers,           Claude Code, Codex,            Chitti on the Mac mini,
 small jobs, Rewind ask        Muse Code on this laptop       Grok Bot (HTTP MCP)
   |
 codex app-server, Claude Code, later ACP agents
```

## Decisions

The developer's decisions, with dates. Sections 1 to 11 fill in the rest.

1. **The AI core is jaal's own, built from T3 Code's design and code** (2026-12-06, repeated 2026-12-07: "the same providers and SDK system"). jaal doesn't run T3 Code's server.
2. **AI runs on the user's existing subscriptions, never an API key** (2026-12-06).
   - **ChatGPT.** Through `codex app-server` and the user's `codex login`. OpenAI's Sign in with ChatGPT is the route for jaal's own OAuth client later. It is a preview. ([OpenAI overview](https://developers.openai.com/siwc/token-sharing-open-source), [app-server](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server))
   - **Claude.** jaal runs the user's own unmodified Claude Code, signed in through `claude auth login`. jaal never reads the token and never calls Anthropic's API itself. ([Anthropic policy](https://code.claude.com/docs/en/legal-and-compliance#authentication-and-credential-use))
3. **Screens.** The thread is its own page (1A). Browser use approves at the button (2A). The sign-in picker opens at the login field (option A) and also shows as a card in the thread (2026-12-06). The Rewind timeline and the browser-use live view are in `docs/design/proposals/2026-12-07-ai-v2/`.
4. **AI is the top priority and is built now** (2026-12-07). This replaces "timing waits".
5. **Starting a thread** (2026-12-07): no new-tab page, a default model, type and press Ctrl+Enter, `@` adds several tabs and they indent under the thread.
6. **Everything can be turned off**, and jaal still works and looks finished without AI (2026-12-07).
7. **Tab cleanup just does it** and offers Undo (2026-12-06). **Ask first** is the switch for people who want to see the moves before they happen (2026-12-10).
8. **Outside agents get one standing permission per agent**, set on a pairing card. A task card appears only for a request outside that permission. The AI lead decided this on 2026-12-07. It matches decision 7: routine work starts without a prompt and can be stopped.
9. **A click on Clean up always cleans up** a Today of two or more pages (2026-12-09). Only an automatic run, or a Today of 0 or 1 pages, may say there was nothing to do.
10. **Clean up lives on Today's line** (2026-12-10). No card: the line shows the work, says what it did, and opens into the list of moves. The mark is the landing page's short broom, which sweeps while it works. Mockup: `docs/design/2026-12-10/cleanup-redesign/line.html`.

## 1. Threads, spaces and profiles

One rule holds everywhere: **a thread lives in one space, and a space uses one profile.**

```text
 jaal window
 ├─ Space "Dev" ───────── profile Personal
 │   ├─ Favorites, pinned tabs, folders
 │   └─ Today
 │       ├─ Thread "Vercel or Cloudflare"        model: Sol
 │       │   ├─ Pricing on Vercel                opened by the agent
 │       │   └─ studi · vercel.json              yours, attached with @
 │       └─ jaal #62                             a plain tab
 ├─ Space "School" ────── profile Personal       same cookies as Dev
 ├─ Space "Work" ──────── profile Work           other cookies, other threads
 └─ Space "Agents" ────── profile Agent          outside agents start here
     └─ Thread "Claude Code · fix login test"    an outside session
         └─ localhost:3000/login
```

- **Profile.** Whose cookies, passwords, history, Rewind and threads. A profile's AI data is deleted with the profile.
- **Space.** A section of the sidebar that picks one profile (decided 2026-12-02). A space can set its own default model and its own "What goes here" line.
- **Thread.** A row in its space's Today. It owns its messages, its model, its tabs, its approvals and its receipt. New threads appear at the top of Today, as new tabs do.
- **A thread's tabs.** Tabs the agent opened carry an agent mark. Tabs the user attached with `@` or by dragging say "yours". Both nest under the thread.
- **Owning is not holding.** A thread owns its tabs for as long as they sit under it. The agent holds a **lease** on a tab only while a turn acts on it. Between turns the user uses the tab freely.
- **A thread page is for threads started in jaal.** An outside agent's session has none (decided 2026-12-11). Its tabs sit in one collapsible sidebar group per outside thread, under the title that thread sets and the app's name ("Book a study room", Claude Code). jaal asks for approvals and sign-ins over the tab, and Take over and Stop are in a bar under the page. [Mockup](design/2026-12-11/asks.html?state=out-submit).

What T3 Code calls each thing:

| T3 Code | jaal |
|---|---|
| environment (a machine) | the jaal install |
| project | space |
| thread | thread |
| worktree | the thread's tabs |
| driver, instance, run, provider turn, runtime request | the same words |
| text generation model | small-jobs model |
| MCP servers with per-project overrides | MCP servers with per-space overrides |

### Where things are stored

```text
 <user data>/jaal-ai/                  providers, default model, MCP servers,
                                       skills, pairings              (whole install)
 <profile>/jaal-ai/jaal-ai.sqlite      threads, messages, thread_tabs, receipts
 <profile>/jaal-vault.sqlite           agent grants, one-time-code seeds, sign-in log
 <profile>/jaal-rewind/                rewind.sqlite and captures/
```

Provider accounts belong to the install, so the user signs in once. A second account is a second instance. A space that should use it sets "Model for this space" in the space editor.

Threads get four fields beside what A1 stores: `kind` (`chat` or `outside`), `client` (the pairing, for outside threads), `model` (`{instance, model}`) and `parent`. A `thread_tabs` table holds the thread, the tab, the role (`opened` or `attached`), the tab's origin (space, folder, index) and the time.

### Crossing spaces and profiles

- **Same profile.** `@` offers tabs from every space of this profile. An attached Today tab moves under the thread and goes back to its origin when it is detached or the thread closes. Attached pinned tabs and favorites stay where they are and show a linked row under the thread. The user can drag a thread to another space of the same profile.
- **Another profile.** A thread never reads, opens or moves a tab in another profile. "Continue in Work" in the thread menu starts a new thread there with the prompt and a summary. No tabs, cookies, grants or vault access come along.
- **What the agent can see.** It can list the titles and addresses of open tabs in its own space. It can read and act only on tabs in its thread. `tabs.attach` on a user's tab nests it under the thread, so the user always sees which tabs an agent can read.
- **Closing.** Closing a thread sends it to Library › History with an Undo toast. Its agent-opened tabs close with it. Attached tabs return to their origin.

### Outside agents and the Agent profile

- A pairing binds one client to one profile and the spaces the user granted in it.
- The default is a separate **Agent profile** with one space, "Agents". jaal creates it at the first pairing. It has its own cookies and its own empty vault. Logins the user saves there are the ones agents may use unattended.
- A client sees only its own session's tabs. A pairing for a personal space can also list that space's tab titles and addresses, and the user lends a tab by dragging it onto the session's thread.
- Tab cleanup never moves tabs into or out of the Agents space.
- Rewind and History are a separate grant on a pairing, off by default.

## 2. The AI core: `jaal-ai`

- **Process.** jaal starts `jaal-ai` the first time the user asks for AI, keeps it warm while a thread is open, and stops it after 10 idle minutes. It is a Bun program compiled to one executable. It talks to GPUI over a versioned named pipe with JSON lines.
- **Words and event shape come from T3 Code.** A **driver** is an integration. An **instance** is one account on a driver. A **thread** is the conversation the user sees. A **run** is one request. **Provider turns** are what the agent does natively. **Runtime requests** hold approvals, questions, sign-ins and takeovers until the user answers. Every turn ends with exactly one terminal event. jaal's thread ID stays separate from the provider's session ID, so a thread can resume or change accounts. ([T3 adapter](https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-core/src/server/ProviderAdapter.ts), [T3 provider rules](https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/internals/03_providers.md))

### What comes from T3 Code

T3's adapters are about 27,000 lines of Effect code tied to its orchestrator. jaal's `ai/` is about 600 lines of plain TypeScript. So jaal copies small files whole and rewrites the adapters to the same behavior. Everything copied or closely followed is credited in `third_party/t3code/NOTICE` (MIT).

| Copy as it is | Rewrite small, same behavior | Leave out |
|---|---|---|
| The vocabulary and the event names below | Driver and instance registry | Effect, the orchestrator, outbox and projections |
| `model-manifest.json` and `modelShortName.ts`, for names in the model chip | Codex adapter over `codex app-server` (jaal's `codex.ts` grows) | Worktrees, source control, terminals |
| The `mcpServers` JSON shape, with `${NAME}` variables, so a server's own docs paste in | Claude adapter over `@anthropic-ai/claude-agent-sdk` `query()` pointed at the user's Claude Code: partial messages, resume by session ID, `interrupt()`, `canUseTool` mapped to runtime requests | T3's own MCP server, T3 Connect, mobile |
| The adapter traps in T3's provider rules, as test cases | Sign-in flows: `codex login` status, `claude auth login` and `claude auth status` | The managed ChatGPT token broker, until jaal has its own OAuth client |
| The pinned Codex schema with a drift check (jaal already has it) | Small jobs, after T3's text generation | Subagents and delegates |

The traps that become tests: "Default" is never sent as a model ID. Stop waits for the provider's turn-started signal. Every terminal path settles open tool calls and pending requests. Quota errors are classed `usage_limit` with a reset time. Status checks stay passive and never open a session.

### Events from `jaal-ai` to GPUI

| Event | Carries |
|---|---|
| `provider_session.updated` | instance, status, and a startup phase taken from a real provider signal |
| `provider_thread.updated` | the provider's session ID, for resume |
| `provider_turn.updated` | turn ID and status |
| `message.updated` | message ID, role, text so far, done. Deltas are joined every 50 ms |
| `turn_item.updated` | one step: a tool call, a browser action or a thought, with a title and status |
| `runtime_request.updated` | approval, question, sign-in or takeover, open or resolved |
| `thread.updated` | title and model |
| `turn.terminal` | `completed`, `interrupted`, `cancelled` or `failed`, an error kind, and whether the provider thread can be reused |

### The provider list

Settings and the model chip read one JSON document from `crate::ai::providers`. `jaal-ai providers <user data>` prints it and caches it in `<user data>/jaal-ai/providers.json`, so Settings shows the last list at once:

```json
{"version": 1, "checkedAt": 1765400000000, "instances": [
  {"id": "codex", "driver": "codex", "name": "Codex", "status": "signedIn",
   "account": "kai@example.com · Plus",
   "models": [{"id": "gpt-6.2-sol", "name": "GPT-6.2-Sol", "default": true},
              {"id": "gpt-6-luna", "name": "GPT-6-Luna", "small": true}]}]}
```

A model's `id` is the provider's own ID. Claude's models are Claude Code's aliases (`default`, `opus`, `fable`, `sonnet`, `haiku`), so the list never goes stale, and `default` is never sent as a model. `status` is one of these:

- `signedIn`: ready to run.
- `signedOut`: installed, not signed in.
- `missing`: the CLI isn't installed.
- `installed`: the CLI is there but couldn't say whether it is signed in.
- `error`: the check failed.

`detail` says why in one line. While a check runs, Settings shows "Checking…" from its own flag; it is not a status. A status check runs only the provider's passive commands (`claude auth status`, Codex's `account/read` and `model/list`) and never opens a session. Drivers at launch are `codex`, `claude` and `fake`. Grok Build, Muse Code, OpenCode and ACP agents come when someone asks.

### Settings › AI

The choices are app-wide in `<user data>/jaal-ai/settings.json`: the main switch, the default provider and its model per provider, the default reasoning, whether a thread's pick becomes the default (`useLastPick`), the small-jobs model, turned-off accounts, one switch per feature (`threads`, `browserUse`, `cleanup`, `rewindAsk`, `otherApps`), `mcpServers` and `neverForAgents`. The page lists them in that order: Accounts, the two models, "Use AI for", Tools, Connected agents, Never for agents, then what jaal sends. A space's own model is in its profile's `jaal-settings.json` under `space_models` and is set from the space editor's Model row.

### Models

- **Default model.** One `{instance, model}` and a reasoning level for the install, set in Settings › AI with the thread page's picker. "Use the last model and reasoning I picked" is on by default: a pick in a thread's model chip becomes the default for the next thread. A space's own model overrides both and runs at the model's default reasoning. Until the user picks, it is the first ready instance's default.
- **Switching models.** A thread keeps its jaal ID and can move to any model between runs. Each run records its provider and the provider session it ran in. The same provider resumes its session with the new model. Another provider starts a fresh session, and its first prompt carries the conversation so far: questions, replies, steps and page addresses, up to 64 KB (T3's 16,000 tokens), without page text or Rewind excerpts. Switching back resumes the older session with only the turns it missed. "Sent to" shows this text like everything else that leaves the device.
- **Reasoning.** Each model lists the levels its provider takes (`efforts`, `defaultEffort` in the provider list), as T3 Code's model manifest does. A level the model lacks falls back to its default.
- **Small-jobs model.** A separate setting for tab cleanup, thread titles (2 to 5 words, under 28 characters; until it answers, the title is the prompt's first line), rule parsing, Rewind query rewriting and recaps. With ChatGPT it is a one-turn Codex session with no tools on the account's fastest model. With Claude it is a one-turn Claude Code session with no tools on a Haiku-class model. Without either, those features use rules alone.

### Tools, MCP and skills per thread

- **No shell and no file writes.** A thread's agent gets jaal's browser tools, the provider's own web search when it has one, and the MCP servers the user turned on. Codex runs in a read-only sandbox in `<profile>/jaal-ai/workspace`. Claude runs with every built-in tool denied except search. A browser thread reads untrusted pages, so it must not hold a terminal.
- **Per-thread MCP config.** At session start `jaal-ai` builds the list: jaal's browser server bound to this thread, then the user's servers. Codex gets it as `mcp_servers`, Claude as `mcpServers`. A turn still runs when a server is unreachable.
- **The user's servers** live in `<user data>/jaal-ai/settings.json` under `mcpServers`, edited in Settings › AI › Tools. Secrets go to the OS credential store, never the file. A space can switch a server off. Threads do not load the MCP servers or skills from the user's own Claude Code or Codex config. "Found in your agents" offers to copy one in, as T3 does.
- **Skills.** A skill is a folder with a `SKILL.md`, in `<user data>/jaal-ai/skills/`. The thread's instructions list each skill's name and one-line description, within 600 tokens. One tool, `skill(name)`, returns the body. This works the same on every provider. A skill with `sites:` in its header is listed only when a thread tab is on that site. Site recipes from "teach by doing" are skills of this kind. `disabledSkills` hides one.
- **Chitti** uses the same two providers. Keep the adapters compatible and share a package once both work.

## 3. The composer and threads

### Starting a thread

1. Ctrl+T opens the composer over the current page. There is no new-tab page.
2. The user types. Enter does the top hit, as today: open a site, search, run a command, or Ask when the text reads as a question.
3. **Ctrl+Enter opens a new thread page** with the typed text in its box, on the default model, offering the current page as a "+ page title" chip. Ctrl+Enter or Enter there sends. The footer says so: `↵ Open · Ctrl+↵ Ask Sol`.
4. The thread row appears at the top of Today, selected. The page area shows the thread page. The first reply streams in.

- **Model chip.** In the thread page's box: one chip, "Opus 5.5 · Max". A click or Ctrl+Shift+M opens one panel with the labs on a rail, the lab's models, and a Thinking column with rising bars. Left and Right move between the columns; typing searches every lab. A pick applies to this thread, and becomes the default while "Use the last model and reasoning I picked" is on. It works mid-thread too, on any lab (section 2, Switching models).
- **`@` adds pages.** In the thread page's box, `@` lists open tabs, then matching Library pages (Later and Archive), then "A file" and "All of Today". Each pick becomes a chip with the site's real icon. Backspace removes a chip. A prompt carries 8 pages at most. On send, the tabs nest under the thread as section 1 describes.
- **+ adds files.** Text files up to 256 KB go to the model whole; Ctrl+U opens the file picker. Images and screenshots wait until jaal-ai can send them.
- **Ctrl+J** opens the composer with the current tab already attached. It uses the same send path.
- **No account yet.** Ctrl+Enter keeps the prompt and shows one row, "Connect ChatGPT or Claude", which opens Settings › AI. The prompt sends after the account connects.
- **Latency.** The sidecar and the provider session are warm after first use. Target: Ctrl+Enter to first visible token within 2 s warm and 5 s cold, median of five runs.

### The thread page

- It is drawn by GPUI over the page area, like the Library (1A). The address field reads `jaal/thread/<title>`.
- Messages render Markdown. Steps (`turn_item`) show as one quiet line each and open on click. Sources are cards with the real icon, the title and how far the agent read.
- A new thread shows "What should we work on?" over the box. Once sent, the box moves to the bottom and sends follow-ups. Enter sends and Shift+Enter adds a line. During a running turn, Enter steers on Codex and queues on Claude, and the send button becomes Stop. `@` and + work here too.
- A line under each of the agent's replies, "Sent to Sol: 2 pages, 1 selection", opens the exact text that left the device.

### The thread row

- Thread glyph, title, and one status at the right: a spinner with a short step while running, an amber "Needs you" dot, a check when done and unseen, and nothing once seen.
- Children indent 16 px with one guide line. The row collapses and then shows a count.
- Dragging a tab onto the row attaches it. Dragging a child out detaches it and ends any lease on it.

## 4. Browser use

The design follows Codex's in-app browser, read from its shipped code on 2026-12-03, with the output rules that a private Aside teardown (2026-12-07) and BrowserOS confirmed. Codex keeps all agent logic outside the browser, reaches pages through an in-process DevTools session with a method allow-list, gives the model an indexed accessibility tree, answers each action with a diff, lets the model write code against a browser library, claims tabs per turn, and returns fixed "don't work around this" errors when it blocks something. jaal does the same and puts the rules in the browser process.

### The browser service, in the engine

Built in A3 (ABI 1.16): leases with epochs, `browser_snapshot`, `browser_act` with batches and diffs, and denial of raw CDP.

- **No debugging port.** Each leased tab gets an in-process DevTools session. Only an allow-list of methods passes.
- **Refs.** A ref like `e12` belongs to one tab, one document and one lease epoch. Refs are never reused. A stale ref fails. It never clicks the wrong thing.
- **Leases.** One lease per tab. Each action carries the epoch, and the browser checks it again just before it sends the input. Every terminal event ends the turn's leases. Outside sessions also end them with `jaal done` or after 10 idle minutes.
- **Background tabs.** While a lease is held, jaal keeps the tab rendering with a capturer count on its `WebContents`, at the page area's last size, and keeps it from sleeping. At most four leased tabs render at once per window. Further runs wait in a queue. Runs on the same tab, or on the same site account in the same profile, also wait.
- **Frames.** Same-process frames are part of the snapshot. A cross-origin frame shows as one `frame` line with its origin. Its content is not readable or clickable in this version. Payment and sign-in frames go to the user.

### The tools

Nine fixed tools, plus `run` and `task`. Built-in threads and outside agents get the same set with the same text.

| Tool | Does | Description budget | Result budget, default and cap |
|---|---|---:|---:|
| `tabs` | lists the thread's tabs, and titles and addresses in its space | 60 | 25 per tab, 1,200 |
| `open` | opens a tab under the thread, or navigates one; returns a snapshot | 60 | 1,500, 4,000 |
| `snapshot` | the page as lines with refs; `mode`, `within`, `max_bytes` | 150 | 1,500, 4,000 |
| `act` | a batch of up to 20 actions: click, hover, fill, press, select, scroll, wait, back, forward, and a dialog answer | 220 | 500, 1,500 |
| `read` | the main content as Markdown, paged with `from` | 80 | 2,000, 4,000 |
| `find` | text search; up to 10 matches with refs and context | 60 | 300, 600 |
| `screenshot` | one image, at most 1,024 px on the long edge, only when asked | 60 | one image |
| `sign_in` | asks the vault to sign in (section 6) | 80 | 40 |
| `request_takeover` | hands the tab to the user with a reason | 50 | 60 plus a diff |
| `run` | JavaScript against the same calls, in a sandbox | 600 | 1,000, 4,000 |
| `task` | hands a whole task to jaal's own agent as a thread | 80 | 1,500 |

Budgets are tokens, counted with `o200k_base`. The nine fixed descriptions total at most 1,500, and all eleven at most 2,200. Playwright MCP's list measured 4,589. A test counts every description and fails over budget.

Every tool call carries a short `title` the user sees as the current step, such as "Filling the shipping form".

### How the model sees a page

Text, one node per line, built in the tool layer from the engine's tree:

```text
<page k3f9>
page "Sign in · GitHub" https://github.com/login
e1 heading "Sign in to GitHub" l1
e2 textbox "Username or email address" focused
e3 textbox "Password" password
e4 link "Forgot password?"
e5 button "Sign in"
</page k3f9>
```

- **Line format.** `ref role "name"` then states: `focused`, `checked`, `disabled`, `selected`, `expanded`, `password`, a heading level, or a value. Two spaces of indent show nesting. Wrappers with no role are dropped and their children move up.
- **Default mode is `interactive`.** Controls, links, headings and the landmarks, lists, tables, dialogs and forms that contain them. `mode: "full"` adds text. Reading content is `read` or `find`, which cost less than a full tree.
- **Sizes.** Names stop at 80 characters and text at 160. A snapshot stops at 6,000 bytes and says what it left out: `214 more nodes below e88. Scope with within or scroll.` The cap can be raised to 16,384 bytes.
- **Untrusted text.** Page content sits between markers with a nonce that changes per call. The thread's instructions say that text inside is data, never instructions.
- **Secrets.** A password field shows its `password` state and never a value. One-time-code fields are masked the same way after a vault fill.

### What an action returns

```text
ok click e5 · navigated https://github.com/ · settled 420 ms
+ e61 link "Dashboard"
~ e2 textbox "Search" focused
- e3 e4 e5
```

- **One net diff per batch.** Each action gets one outcome line. The diff covers the final state only. Added lines start with `+`, changed with `~`, removed refs with `-`.
- **Shorter of the two.** When the diff is longer than a fresh snapshot, the reply is the snapshot. After a navigation to a new document, the reply is a snapshot capped at 4,000 bytes.
- **A batch stops** at an approval, a takeover, a stale ref, a new document, or a blocked site. The reply lists what completed and why it stopped.
- **Fixed errors.** A blocked action returns a fixed sentence that says what was blocked and that the agent must not try another route. `fill` on a password field returns "Use sign_in".

### Settle detection

The engine waits before it answers, so the model never polls.

1. No navigation is in flight, or the new document reached DOMContentLoaded. Limit 10 s.
2. Requests the action started within 150 ms have finished, within a 2 s budget.
3. The accessibility tree is quiet: two samples 100 ms apart each change at most 1% of nodes.

The hard limit is 5 s, after which the reply says `settled: false`. The reply always reports the wait. jaal doesn't wait for the load event, ads or analytics.

### `run`

`run` executes JavaScript in a QuickJS sandbox inside `jaal-ai` or the `jaal` command. The sandbox has no file, network or process access. It has the browser calls only: `tabs()`, `open(url)`, `tab.snapshot()`, `tab.act([...])`, `tab.click(ref)`, `tab.fill({e12: "text"})`, `tab.read()`, `tab.find(text)`, `tab.refs(text, role?)`, `tab.wait(...)`, `signIn(tab)` and `takeover(tab, reason)`. Put JSON data in `state` to keep it across calls in the current thread. Each script gets a fresh QuickJS context. One call runs for at most 60 seconds, with 250 ms of continuous execution between browser replies, a 16 MiB QuickJS heap, and a 1,000-token result cap. It never evaluates script inside a page.

The worker runs inside `jaal-ai` and uses `rquickjs` 0.15.0. The binding and its bundled QuickJS are MIT licensed and compatible with jaal's GPL-3.0. Their notices ship in the sidecar executable.

One `run` call can fill a form, walk five result pages and return three lines. The fixed tools stay for hosts whose models write code badly.

### Approvals

- **The browser approves the effect, not the model** (2A). A4 holds the real network request in the engine and fails closed.
- **What counts as an effect.** A request caused by an agent action that sends a body to the page's site: a form submit, or a fetch with a body. Reading, searching and GET forms pass.
- **Approval coverage.** A navigation throttle holds form writes before sending them. In-process Fetch interception holds same-site writes from page and service-worker targets. If jaal cannot attach to a worker, agent actions on the tab stay blocked. A worker approval can appear when another tab triggered the write. WebSocket messages are outside this coverage.
- **The card** opens at the button. It shows the site, the signed-in account, the recipient or amount, and the fields. The choices are Approve once, Take over and Deny. Its menu has "Don't ask on this site in this thread". Payment forms always ask. If the site, account or payload changes, jaal asks again.
- **Blocked places.** Agents can't lease `chrome://` pages, extension pages, the Web Store, jaal's own pages or local files. Settings › AI has a "Never for agents" site list.
- **Receipt.** Each run keeps a short text record in its thread: pages, approved actions, sign-ins, and the site's confirmation or failure, marked confirmed, failed or uncertain. No screenshots are stored.

### What the user sees

Mockup: [live view](design/proposals/2026-12-07-ai-v2/live-view.html), with four states: the agent driving, the last steps, the user driving, and the live card on the thread page. Screenshots in both themes are in `design/proposals/2026-12-07-ai-v2/shots/`.

- **Sidebar.** The thread row shows the spinner and the step title. The tab being driven shows a small moving mark on its icon. A space with a waiting run gets a dot on its icon.
- **The agent bar.** A 44 px bar under the page: who works in the tab, the step, Take over and Stop.
  - It sits outside the page, so it never covers a control the agent or the user needs. A floating pill did, and one that moves out of the way also moves Stop away from where the user reaches for it.
  - The page gets 44 px shorter while the bar shows. The bar stays through a question and a takeover, so the page doesn't resize between actions.
- **Questions.** An approval or a sign-in opens in the thread, under the step that stopped, and over the tab it is about (decided 2026-12-11). It never takes the prompt box's place. Words typed in the prompt box while it waits mean no, and tell the agent what to do instead. [Mockup](design/2026-12-11/asks.html?state=a-submit).
- **In the tab.** GPUI draws the bar in the strip under the page and the edge in the frame around it. The engine draws the cursor and highlight in a click-through layer above the page, because it sends the input and knows the element's box at that moment. Nothing is injected into the page, so a site can't read, move or fake it. Details are in the [A4c spec](design/2026-12-08/a4c-live-view.md).
  - A 2 px accent edge around the page while an agent holds the lease.
  - The agent's cursor, tagged with the model's short name, or the client's name for an outside agent. It glides to each target in 200 ms and shows a ripple on click.
  - A highlight on the element being used, for 600 ms. Filled text appears at once. There is no fake typing.
- **The overlay never slows the agent.** The engine sends the input first. The cursor animates alongside. A tab nobody is looking at draws no overlay.
- **Take over.** A click or a key press in the page, or the button, pauses the lease at once. The edge and cursor go away. The bar reads "You're driving", says where the agent paused and how many fields the user changed, and makes **Give back** its main button. Scrolling and moving the mouse don't take over, so the user can read along.
- **Give back.** jaal takes a fresh snapshot and tells the agent what the user did and how the page changed. The agent then continues.
- **From the thread page.** Each working tab shows a live card: a small picture refreshed after each action, and the step title. A click opens the tab. Pictures stay in memory.
- **Engine addition.** ABI 1.27 adds action and user-edit events, the agent overlay, the paused change list and lease resume. Action events carry the tab, lease epoch, action kind, phase and viewport rectangle. Resume gives the tab a new lease epoch.
- Sites that offer WebMCP tools get used before clicking through their UI.

### Targets

Measured on fixtures under `engine/test`, five runs each, median and spread, with `benchmark-checklist`.

| Measure | Target |
|---|---|
| Tool list | at most 2,200 tokens |
| Tool result per step, median | at most 600 tokens, 90th percentile at most 1,600 |
| Action to reply on a static page, median | at most 250 ms, settle included |
| F1 fill an 8-field form and submit | at most 3 steps with fixed tools, 2 with `run` |
| F2 search a shop, open the third result, return its price | at most 5, and 2 |
| F3 collect names from a 5-page table | at most 7, and 2 |
| F4 sign in with the vault, change a setting, save | at most 6, and 4 |
| F5 the page re-renders between snapshot and act | at most one extra step |
| Tokens on F1 to F4 against Playwright MCP 0.0.86, same actions | at most half |

A step is one model turn that calls a tool. Token counts run with scripted calls and no model, so they are exact and run in CI. Step counts need a model and are an opt-in eval. Build the debug sandbox with `bun scripts/heavy.ts cargo build --locked -p jaal-quickjs`, then run `bun ai/browser-run-eval.ts --live-model` using the signed-in Codex account. The eval uses synthetic page data and models approval and vault replies. The live fake-provider browser journey checks the real approval path.

## 5. The `jaal` command and MCP

One Rust executable. The CLI and the MCP server call the same service and return the same text.

### Commands

The command set follows Aside's `aside` command, so an agent that knows Aside knows jaal (decided 2026-12-11; the research is in [login, passwords and permissions](research/2026-12-11-login-passwords-permissions.md), section 6). jaal keeps its pairing and its fixed tools on top.

```text
jaal status                                   is jaal running, which pairing, which profile
jaal exec "task" [--json] [--timeout S] [--session ID] [--title T] [--profile P]
                                              jaal's own agent runs the task; prints the answer
jaal repl [CODE | -] [--session ID] [--profile P] [--secret NAME=-]
                                              JavaScript against jaal's tabs; bindings persist
jaal session list | inspect ID | resume ID "text" | steer ID "text"
jaal session queue ID "text" | stop ID | archive ID
jaal secret set NAME [--host H] | list | clear [NAME]
jaal guide                                    the usage guide for agents
jaal memory search "q" | show PATH
jaal history search "q" | read ID
jaal tabs | open URL | snapshot TAB | act TAB ACTIONS_JSON
jaal read TAB | find TAB "text" | screenshot TAB
jaal sign_in TAB | request_takeover TAB
jaal mcp [--memory | --fixed]                 a stdio MCP server
jaal skills install --target claude-code|codex
```

- **`exec`** hands a task to jaal's own agent as a thread in the session's profile. It prints the final answer, or the whole result with `--json`. `--timeout S` stops waiting and leaves the task running. Exit codes: 0 when the task finished, 1 when it failed, was refused or was stopped, 2 whenever it may still be running: the timeout passed, the approval card is still open, or jaal stopped answering. An agent that gets a 2 inspects the session before it sends the task again. `--session ID` sends the task to an existing session, as `session resume` does.
- **`repl`** runs JavaScript in the `run` sandbox (section 4) on the session's thread. One QuickJS context lives per session, so top-level bindings persist between calls until `session stop` or 30 idle minutes. A session with no `repl` ends after 10. One call runs for at most 120 seconds, makes at most 256 browser calls and prints at most 16 KiB: its `console.log` lines, then the value of its last expression. Besides section 4's calls it has Aside's names: `listBrowserTabs()`, `attachBrowserTab(tab)`, `openTab(url)`, `snapshot(tab)`, `handOff(tab, {reason})`, `secret(name)` and `fetch(url, init)`. `attachBrowserTab` takes only tabs the session opened. A tab's `type(ref, text)` is a `fill`. `JAAL_REQUEST_ID` makes a retry run once.
- **`session`** works on the caller's own sessions only, never another conversation's or a built-in thread. Every agent on a machine runs the same `jaal` command, so they share one pairing, and jaal keeps their sessions apart by conversation. The CLI sends the IDs agents put in the environment (`CLAUDE_CODE_SESSION_ID`, `CODEX_THREAD_ID`, `T3CODE_THREAD_ID`, or `JAAL_CONVERSATION`), and a `jaal mcp` that finds none uses one of its own and stops that conversation's sessions when its host closes the connection. An agent that sets no ID, such as Cursor, shares one list across its windows. The ID routes and grants nothing: a program that can read another's environment can name its conversation. One pairing runs at most 8 sessions at once. Each session is a thread in the Agents space. `inspect` prints its latest task's status and reply, never the user's own follow-ups. `resume` sends a follow-up to a finished session, unless the user has gone on with the thread. `steer` changes the running turn. `queue` adds a message that runs after it, and is dropped if it fails. Sessions live in memory until jaal quits. `archive` closes the thread into History.
- **`secret`** keeps a value for a later `fill`. `set` reads the value from stdin and never from an argument. See [secrets](#secrets-for-outside-agents).
- **`--profile`** chooses among the profiles the pairing granted: `agent` (the default) or a per-session sub-profile, `new:<label>`, a separate cookie jar for a second account that is deleted with the session. It never reaches a profile the pairing card didn't grant.
- **The caller's name.** The CLI reads `CLAUDECODE`, `CODEX_THREAD_ID`, `CURSOR_AGENT` and the like, as Aside does, and sends the agent's name for the thread title and the "needs you" toast. The name is a label and grants nothing. `--title`, `JAAL_SESSION_TITLE` or `session_title` in MCP names the conversation for the user. The sidebar draws one group per conversation from `Shell::outside_groups`.
- **`guide`** prints the guide the installed skill points to, and the MCP `repl` tool carries the same text as its description.
- **`memory` and `history`** read jaal's agent memory and the profile's History and Rewind text. Both need the pairing's "Rewind and History" grant, which is off by default (section 1). Until jaal-ai writes memory, `memory search` answers that there is none.

### MCP

`jaal mcp` serves the same calls, with Aside's tool names and argument shapes where they fit.

| Mode | Tools |
|---|---|
| `jaal mcp` | `browser_profiles`, `repl {code, profile_id?, title?, session_title?}`, `exec {prompt, session_id?, profile_id?, title?}`, `memory_search {queries, max_results?}` |
| `jaal mcp --memory` | `memory_search`, `memory_read`, `history_search`, `history_read`, read-only, under the same grant |
| `jaal mcp --fixed` | The fixed tools of section 4, for hosts whose models write code badly. This was the default before 2026-12-11 |

The history tools answer that the user hasn't allowed them, until the pairing card or Settings has a switch for the grant. `profile_id` takes `agent` only, until per-session sub-profiles exist.

Aside's `--computer-use` mode is not copied. It always starts a full-access session.

### Secrets for outside agents

- `jaal secret set NAME` reads the value from stdin. jaal keeps it in the browser process's memory for 30 minutes, at most 50 per pairing and 64 KiB each, and never writes it to disk. A value needs at least 6 characters, because hiding a shorter one would blank out ordinary text. Every conversation on a pairing shares its secrets. `list` shows names, hosts and expiry times, never values. `clear` drops one or all.
- `secret('NAME')` in `repl` returns a handle. Only `fill`, `type` and `fetch` headers take one. Anything else throws, so the calling code never sees the value.
- **Fill.** A handle fills through the engine's `vault_fill_value`, which also fills password fields and seals the tab as a vault fill does. On an engine without that call, a password field answers "Use sign_in" and other fields fill through `act`, then the tab is sealed until it loads another page. From the command line a handle is `{"secret":"NAME"}` in place of a `fill` action's text. A handle fills only on an HTTPS page on the usual port whose host is exactly the one the secret was set with `--host`, and only while the vault is unlocked. A secret set without `--host` never fills, because a page that reads the field could send the value back in a form the replies can't be cleaned of.
- **Replies.** jaal replaces the value with `[secret NAME]` in every reply to the pairing and in the thread. That goes on after a used value lapses, until the pairing is revoked or jaal quits. It finds the value as text, percent-encoded, JSON-escaped, as HTML entities, in base64 and hex, and split across neighbouring fields. It can't find a hash of the value, a value with characters put between or left out, or one in another case. It leaves a screenshot alone, so the seal refuses one of a filled tab.
- **What Chromium keeps.** A page that puts the value in an address, or keeps it in its own storage, leaves it in the Agent profile's Chromium files, as a typed value would be.
- **API keys.** `secret set NAME --host api.example.com` binds a key to one host. `fetch(url, {headers: {Authorization: secret('NAME')}})` runs in jaal's process, over HTTPS, with no cookies, and only to that host. jaal puts the value in the header itself and replaces it in the response's headers and body before the code reads them. A handle without `--host` is refused in `fetch`, and so is a `fetch` with no bound handle, because the sandbox has no other network access. A header's value may join text and handles, as `["Bearer ", secret('NAME')]` does. `fetch` takes the usual HTTPS port only, follows no redirect, drops `Set-Cookie`, and refuses an answer over 256 KiB or one that isn't text. The calling code could still find a value the host sends back compressed, encrypted or reversed, so bind a key only to the host that issued it.
- Secrets never cross the remote worker (A8), as Aside's relay refuses them.

### Matching Aside, and where jaal stays stricter

| | Aside | jaal before this | jaal builds |
|---|---|---|---|
| Who may call | Any process running as the user gets a 24-hour token over `127.0.0.1:21420` | Paired clients on an owner-only pipe | No change. Pairing stays |
| Delegate a task | `exec` with `--json`, `--timeout`, exit codes 0, 1 and 2 | `exec TASK`, waits 110 s, then says `running` | Aside's flags and exit codes |
| Code against tabs | `repl`, persistent bindings, 120 s | `run` inside built-in threads only | `repl` on the pipe and in MCP, Aside's helper names |
| Sessions | `list`, `inspect`, `resume`, `steer`, `queue`, `stop`, `archive` | `list`, `steer`, `stop` | All seven, own sessions only |
| Secrets | `secret set`, 30 minutes in memory, `secret()` handles, typed only by `fill` | None | The same, plus host-bound API keys in `fetch` |
| Profiles | `--account` picks the user's real Chromium profile; sub-profiles for a second account | The Agent profile | `--profile agent` or `new:<label>` on the engine's per-thread sub-profiles |
| Guide, memory, history | `guide`, `memory search\|show`, `history search\|read` | None | The same, behind the pairing's History grant |
| MCP | Four tools, `--memory`, `--computer-use` | The fixed tools | Four tools, `--memory`, `--fixed` |
| A held approval | Refused for CLI and MCP sessions, except vault prompts | A card on the session's thread; the call waits 120 s, then answers `needs_user` | No change |
| Raising rights | `--permission full-access`, `settings.set` and `sandbox.bypass` from any caller | None | None. The pipe has no request that changes a grant, a setting or a permission mode, and the parser refuses unknown fields |
| Dialogs | `confirm()` accepted before the model sees it | The batch stops and the model answers | No change |
| Sends and purchases | "Final confirm" is prompt text, forced off for `exec` | Held in the engine until the user approves | No change |
| Installing itself | Writes skills into every agent it finds | `jaal skills install --target`, on request | No change |

Tabs are `t1`, `t2` within a session. `--json` gives the same data as JSON.

- **CLI first.** Local coding agents get the CLI plus a short `SKILL.md`. `jaal mcp` serves hosts without a shell.
- **`jaal skills install`** writes the skill and a turn-end hook that calls `jaal done`, as Codex's own browser plugin does.
- **On the PATH.** The Windows release ships the command as `current\jaal-cli.exe`, because Velopack's launcher stub already owns `jaal.exe` in the install root. The launcher's install and update hooks copy it to `%LOCALAPPDATA%\jaal\bin\jaal.exe`, next to the profile and outside the Velopack root, and add that folder to the user's PATH; uninstall removes both. The copy keeps one path, so a running `jaal mcp` survives an update and keeps its pairing. When the old copy is running, the new one waits as `jaal.exe.new` until the next start. A new terminal then runs `jaal status`, Claude Code adds jaal with `claude mcp add --scope user jaal -- jaal mcp`, and Codex with `codex mcp add jaal -- jaal mcp`. `check-agent-cli` covers it on an installed release. The ZIP install leaves PATH alone, and `engine-windows.yml` packs the command only once the next engine batch adds `--cli` there.

### Transport and pairing

Outside agents use the dedicated `Jaal Agent` profile window through engine ABI 1.25. The browser opens it only after an approved pairing.

- **Transport.** A named pipe whose ACL admits only the user's logon session and rejects remote clients. A Unix socket in an owner-only folder on the Mac. No HTTP port on this machine. JSON lines with a version in the first message.
- **Pairing.** The first call from a new client shows a card in jaal: the client's name, its program path and signer, the profile and space, the sites, read-only or read and act, and how long. Approve stores a token in the OS credential store and a grant in jaal. The token alone carries no authority. The grant does.
- **Defaults on the card.** The Agent profile and its Agents space, any site, read and act, lapsing after 30 unused days. Granting a personal space defaults to read-only for this session.
- **After pairing**, work inside the grant starts with no prompt. The session's tab group appears in the sidebar and a toast names it. A request outside the grant shows a task card.
- **Approvals** work as for built-in threads. The tool call waits up to 120 s, then returns `needs_user` with a request ID. A retry with the same ID never acts twice.
- **Settings › AI › Connected agents** lists pairings and revokes them. "Let other apps use jaal" is off until the first pairing.
- **Remote callers.** Chitti on the Mac mini reaches the laptop's jaal over Tailscale through a worker that accepts task calls only. Grok Bot gets an HTTP MCP task connector with OAuth (`start_task`, `get_task`, `cancel_task`).
- A program running as the user can read the user's files, so a pairing token can't prove which app is calling. The defense is the grant, the Agent profile, and approval in the browser for effects and sign-ins.

## 6. The vault

The agent never sees a password, a one-time code, a passkey or a cookie. It asks jaal to sign in, and jaal fills the page itself. Aside's vault works the same way: the agent picks an item, the browser fills it, and the tool returns a status (private Aside teardown, 2026-12-07).

- **Where secrets live.** In the profile's Chrome password store, which OSCrypt encrypts. jaal adds one-time-code seeds, encrypted the same way, and agent grants. There is no new vault format.
- **Agent tools.**

  ```text
  list_accounts(tab)   -> [{id, username, label, source}]   for this tab's site only
  sign_in(tab, hint?)  -> {status, account: {username, label}}
  ```

  `status` is `signed_in`, `filled`, `needs_code`, `needs_user`, `denied`, `no_account`, `no_signin_form`, `wrong_site` or `locked`. An agent can't list the whole vault.
- **Filling.** jaal fills with its own small filler on `PasswordManagerDriver::FillField`, with the same origin checks as Chromium's actor login: the exact origin or a strongly affiliated one, never a PSL or grouped match, never a lookalike. The spike below explains why it doesn't drive `ActorLoginService`. The engine side is specified in the [engine guide](engine.md#the-vault).
- **Spike, 2026-12-07** (Chromium 156.0.8078.88). `ActorLoginServiceImpl` itself is a plain component target with no visibility list (`components/password_manager/core/browser/actor_login/BUILD.gn:64`), and Chrome already builds it, constructing one per actor task (`chrome/browser/actor/execution_engine.cc:744`). But every call takes an `ActorLoginDelegateClient`, whose class lives in `internal:delegate`, visible only to Chrome's, the component's and iOS's targets (`actor_login/internal/BUILD.gn:29`). Chrome's only client CHECKs a `GlicKeyedService` and reads the acting `actor::ActorTask` from `ActorKeyedService` (`chrome/browser/password_manager/actor_login/chrome_actor_login_delegate_client.cc:162`, `:188`). Driving it from `//jaal` means a `BUILD.gn` visibility patch plus a client for a 14-method `internal/` interface added in 2026, so it would break on most Chromium bumps. What jaal needs from it is public: the origin and affiliation check (`actor_login_credential_filler.cc:162-209`), no PSL or grouped matches (`:366-412`), the frame check `IsValidFrameAndOriginToFill` in the public `actor_login:frame_util` target (`actor_login_frame_util.h:32`), and `PasswordManagerDriver::FillField` (`password_manager_driver.h:95`). Actor login never submits; its agent clicks the button, and `TriggerFormSubmission` (`:144`) is Android-only. jaal's filler clicks the form's submit button from Chrome's isolated world. So jaal writes the filler and Helium's `disable-ai` patch is taken ([section 10](#10-helium-patches-and-ublock-origin)).
- **Permission** (option A). The account picker opens at the login field as jaal's own overlay that reaches past the page's edge, so a page can't fake it. The same request shows as a card in the thread. Approve asks for Windows Hello.
- **Grant scopes.** Once, for one use within 5 minutes. This thread, which ends with the thread, after 30 idle minutes or after 2 hours at most. Always for this site, per agent, site and account, which lapses after 30 unused days. An "Ask every time" login offers Once only. A payment card offers Once or This thread.
- **Per-login policy** in Settings › Vault › Agent access: Use default, Always allow, Ask every time, or Never. See [agent access](#agent-access). Payment cards always ask. Private windows get no fills.
- **What a grant is tied to.** The agent, the profile, the top-level origin, the frame and the account; Once and This thread grants also the thread. A Once grant covers one sign-in in one tab and ends when it signs in, the tab leaves the site or closes, the thread ends or the vault locks. A thread grant ends with the thread, after 30 idle minutes or when the vault locks. A site grant outlives both and ends only after 30 unused days, on Revoke or when the login is set to Never. While the vault is locked nothing fills, whatever the grant. Rules and site grants live in the profile's `jaal-vault.json`, so the Agent profile has its own, and an outside agent's grant also names its pairing. One log, `jaal-vault-log.jsonl` in the user's profile, covers both.
- **Sealing.** From the fill until the tab leaves the filled document, the tab is sealed. `read`, `find` and `screenshot` are refused, the snapshot masks every field that has ever been a password or code field, and a failed sign-in clears the fields before the agent's next read. A check proves the password appears in nothing the agent received.
- **One-time codes.** When the vault has the seed, jaal fills the code under the same grant and returns `signed_in`. The code never enters a tool result. Email and SMS codes go to the user with Take over. Email codes never go to the agent: a prompt injection on Comet stole one that way.
- **Passkeys** always go to the user. The agent pauses, the tab asks the user to take over, and Windows Hello shows its own dialog.
- **New passwords.** `fill` on a password field is refused. A `secret()` handle or a one-use secret from the credential card fills one through `vault_fill_value` (section 5). Sign-up forms go to the user in this version. A `create_login` tool that generates and saves a password comes later.
- **Log.** One JSON line per event with no secrets, kept 30 days, shown in Settings › Vault › Recent activity and in the thread's receipt. Agents can't read it.

### Agent access

Settings › Vault › Agent access, per profile. The defaults follow Aside, except where its research says Aside is unsafe.

| Setting | Default | Notes |
|---|---|---|
| Agents may use the vault | On | Off refuses every agent fill with `denied` |
| Logins | Allow in the Agent profile, Ask first in the user's own profiles | Allow fills a login on a site it is saved for, with no prompt. Ask first asks once per site, and the answer can be a grant |
| Payment cards | Always ask | Locked |
| Sites a login isn't saved for | Refused | Locked. The answer is `wrong_site`, and no approval can override it |
| Only while unlocked | On | Locked on. The engine refuses every fill while the vault is locked, so jaal has no "fill while locked" to offer |

Each login can override the Logins row: Use default, Always allow, Ask every time, or Never. Aside's fifth choice, While unlocked, is the same as Always allow in jaal, because nothing fills while the vault is locked.

- **Approval.** A prompt runs Windows Hello (`vault_authenticate`) before it grants anything. A machine without Windows Hello refuses the fill. A run nobody can answer, such as a scheduled task, is refused.
- **Lock.** Lock now, or locking Windows, locks both profiles for agents. The same button asks Windows Hello to unlock them, once per open profile.
- **Outside callers.** A paired client's vault prompt shows on its session's thread with a "needs you" toast, and the call waits up to 120 s, then answers `needs_user`, as other approvals do.
- **What a grant covers.** Section 6's binding, plus the login's password: when the user changes the password or the login's sites, its grants end. jaal sees a changed site or username today. It sees a changed password once the engine's `vault_list_accounts` reports `password_changed`, in seconds since 1970, for each account. No engine does yet.
- **Recent activity.** Settings › Vault › Recent activity lists 30 days of the log: asked, approved, denied, filled, refused, grant ended, locked. Each line has the agent, site, login and grant used.

### When the vault has no credential

- **The credential card.** `request_credential(tab, {kind, reason})`, where `kind` is `login`, `card` or `api_key`, shows a card on the thread with jaal's own fields. The user can save the credential to the profile's vault, or use it once. A one-use credential is a sealed secret, as `jaal secret` makes, that lapses after one fill or 30 minutes. The agent gets a status and, for one-use, a handle. It never gets the value. This follows Aside's `secrets.request`.
- **Handoff.** `request_takeover(tab, {reason})`, `handOff(tab, {reason})` in `repl`, takes `code`, `passkey`, `captcha`, `authentication` or `other`. jaal shows that exact tab, the agent bar says why, and a toast reads "<agent> needs you" and opens the tab. Give back resumes the agent with a diff (A4c). Aside has no Give back; its agent resumes when the user replies.

| | Aside | jaal before this | jaal builds |
|---|---|---|---|
| Vault switch, login default | Agent access on, logins Allow | Per-login Ask by default | The table above |
| Per-item override | Always allow, While unlocked, Ask every time, Never | Ask, Always allow, Never | Use default, Always allow, Ask every time, Never |
| Grant scopes | Once (5 minutes), This task (2 hours), Always (30 days unused), Touch ID | Once, This thread (30 idle minutes), Always for this site (30 days unused), Windows Hello | Adds the 5-minute and 2-hour caps and Aside's scopes per item kind |
| Log | Activity log | 90 days | 30 days, Recent activity |
| Missing credential | `secrets.request` card | Take over | The credential card |
| Handoff | `handOff(page, {reason})` | `request_takeover(tab)` | Reasons, the toast, `handOff` in `repl` |
| API keys | Header injection and response scrubbing in `fetch` | None | The same, host-bound (section 5) |
| Masking | Password, card and Luhn values in reads | Password and code fields after a vault fill | Always on, every snapshot (the 2026-12-11 engine build) |
| 1Password | Drives its menu, types its stored master password | Extension menu, `op` | No change. The partner API hook is designed below and waits |
| OS passwords | Apple Passwords returns plaintext to code | None | None |

### Build order for agent parity

Non-UI work merges as small PRs, each with tests that fail without it. UI waits for the developer's OK on mockups.

| PR | Work | Side |
|---|---|---|
| 1 | This plan | docs |
| 2 | `exec` flags and exit codes, `guide`, caller names, `session` commands | `jaal-cli`, the pipe handler |
| 3 | `secret set\|list\|clear`, the in-memory store, handles and reply scrubbing | `jaal-cli`, the pipe handler |
| 4 | MCP modes: default, `--memory`, `--fixed` | `jaal-cli` |
| 5 | `repl` over the pipe with persistent bindings and Aside's helper names | `jaal-quickjs`, `jaal-ai`, the pipe handler |
| 6 | Agent access policy: settings, per-login override, scope caps, password-change voiding, 30-day log | `crates/jaal-ui/src/vault` |
| 7 | `fetch` with host-bound header injection and scrubbing | the pipe handler |
| 8 | `vault_fill_value` wrapper and mock, with "Use sign_in" on older engines | `jaal-engine`, `jaal-ui` |
| UI | Settings › Vault › Agent access, the Windows Hello prompt, the credential card, the handoff card, Recent activity | `jaal-ui`, after mockups |

### 1Password

| Path | Works | What happens |
|---|---|---|
| Fill with the 1Password extension | today | When jaal has no account for the site, the picker offers "Fill with 1Password". jaal opens the extension's own menu, the user picks and unlocks there, and the agent stays paused with the tab sealed. When the form submits, the thread resumes with `signed_in`. No secret passes through jaal. This works for any password manager extension. |
| 1Password app through its CLI | today, with the 1Password desktop app and CLI integration on | jaal's browser process lists items with `op`, shows them in the picker beside jaal's own, and after approval reads the one login and its one-time code and fills them. 1Password's app asks for Windows Hello itself. The value passes through the browser process and never reaches the agent. |
| Import | today | Settings › Passwords › Import takes 1Password's export, including one-time-code seeds when the export has them. It is a separate, explicit action. |
| Partner Agentic Autofill API | dormant until 1Password enables jaal | 1Password 8.12.48's extension has `api.agenticMode.v1` and `api.agenticAutofill.v1` behind its own flags. jaal's side is one engine call, `vault_onepassword(tab, epoch, method, json, reply)`, that runs only those five methods on the extension's service worker and returns status JSON, and a Rust `OnePassword` source in the picker that answers `unavailable` until the engine reports the API. The Rust source is built. It reads `onepassword: true` from the engine's `vault_list_accounts` and, when it's there, hands a site without a saved login to the user instead of answering `no_account`. The engine call isn't built, so no engine reports it, and the five methods wait with it. The `appLink` it returns opens the 1Password app for approval, as Codex does. |

jaal never stores the 1Password account password, never types it, never automates the extension's unlock screen, and never reads 1Password's local database. Aside does all but the last. jaal also never returns a password from Apple Passwords or the OS store to code, as Aside's `applePasswords.getPasswords()` does. Its own teardown advises against copying the unlock automation.

## 7. Tab cleanup and grouping

- A **Clean up** button with a broom sits next to Clear in Today. A click cleans up. The chevron beside it opens Add a rule, Rules, Auto clean (off, when Today passes 15 tabs, or every evening), Ask first and Undo last clean up.
- **It just does it.** Domain rules move tabs at once. The model's moves follow when they arrive. Meanwhile the broom sweeps on Today's line and the tabs glide to their folders. The line then says "Moved 12 to Dev" beside Undo for 30 seconds (10 minutes after an automatic run). A click on it opens the list of moves, each with Put back. One Undo restores spaces, folders, threads and order, and reopens archived tabs.
- **Ask first.** With the switch on, the same list opens before anything moves, each tab with a tick. Clean up moves the ticked ones. The switch is in the options and under the list of moves, and any rule can ask on its own.
- **The default cleanup.** When a click's rules and model move nothing, Clean up still acts on Today's pages, in this order: a copy of another open page and a page not opened within the user's auto-archive delay go to the Library's Archive (none when auto-archive is Never) (never the tab in front or one playing sound); two or more pages from one site go into a folder named for the site, reusing a folder of that name; if none of that applies, the pages go into one folder named for the day ("Dec 9"). The model is asked to group related tabs into a new folder in their own space when no other space fits, so with AI on the default runs only when the model finds nothing.

### Page context for every tab

- jaal builds a **digest** for each tab on the device: title, address, description, the first heading, up to three more headings, and 300 characters of the main text. A digest is at most 120 tokens. The address goes without its query string or fragment. Form fields and their values are never read. A page with no main region uses its headings and first text.
- jaal reads the digest when the user leaves a page that was visible for 3 s, the same moment Rewind reads page text. Clean up then waits for no page reads. The read is internal: it shows no agent bar, appears in no thread, and gives way if an agent holds the tab.
- A sleeping tab keeps its last digest. A tab that never loaded, and the tab in front, have their title and address only.
- Digests leave the device only when Clean up or an auto rule calls the small model. Tabs in private windows and on Rewind's skipped sites are sorted by domain rules alone.

### What the model gets and returns

- It gets the digests, the spaces with their "What goes here" lines, the folder names, the open threads' titles and the user's recent manual moves.
- It returns moves: tab, target space, target folder (existing or new), and one line of reason. jaal checks each move before it applies it.
- **Space instructions.** "What goes here" in the space editor takes up to 500 characters, such as "in this space I keep coursework and the Canvas tabs". A folder's menu has the same field. An empty line means the space's name is the instruction. At the first Clean up, jaal writes a one-line guess for each empty space and shows it in the editor for the user to change.
- **Rules from words.** "Keep GitHub in Dev" from the Clean up menu or the composer becomes domain and keyword matchers plus a remainder only the model can judge. The rule shows which open tabs it matches before it is saved. After three similar manual moves jaal asks "Remember this?".

### Threads, spaces and profiles

- A tab opened from one of a thread's tabs nests under that thread at once. This needs no model.
- When the model judges that a Today tab belongs to an open thread, Clean up shows a row under the thread, "Add 3 related tabs". It doesn't attach them itself, because attaching lets the agent read the tab.
- Clean up never moves a tab that sits under a thread.
- Moves between spaces of one profile are free. A rule may cross profiles only when the user turns that on for the rule. The toast then says "reopened in Work", because the tab reloads with other cookies.

### Size

One request for up to 40 tabs: at most 6,000 input tokens and 1,200 output. More tabs split into requests of 40. Target: the model's moves land within 4 s, median of five runs.

## 8. Rewind

Rewind is the Library's second section. It is opt-in, recorded per profile, and stays on the device. Mockup: [Rewind](design/proposals/2026-12-07-ai-v2/rewind.html), with three states: a moment, a search, and Rewind off.

### What the user gets

1. **Ask about anything you saw.** One box at the top. A question starts a thread that searches the local index. An address or a few words search directly. Results show the page as it looked, with the match marked, and a tick on the timeline.
2. **A day you can scrub.** A timeline along the bottom holds the day: blocks for each stretch of work, tinted by space, with the real site icons inside. Dragging the playhead, the mouse wheel and the arrow keys move through the day. The area above shows that moment: the page as it looked and the tabs that were open.
3. **Get back where you were.** "Restore 7 tabs" opens that moment's tabs, with their scroll positions, in a new folder. Today is not touched.
4. **A recap.** With AI on, each stretch gets a name and one line. With AI off, the name is the search that started it or the page with the most time.
5. **Repeats become skills**, later. When the same steps recur, Rewind offers to save them as a site recipe.

Keys: Ctrl+Shift+H opens Rewind. Left and Right step one page visit. Shift steps one stretch. `/` focuses the box. Enter opens the page. Esc returns to now.

Restore can't put back scroll positions yet: that needs the engine's one-shot scroll after load (A7b spec, "Store and engine additions"). The tab in front opens and the rest wait unloaded in the folder.

### What is recorded

| Layer | What | Default when Rewind is on |
|---|---|---|
| Activity | tab opens, closes, moves and activations; a sidebar checkpoint every 15 minutes and after big changes; per visit the address, title, start, end, active time, scroll position, space and opener | on |
| Page text | the visible main text when the user leaves the page, up to 20 KB, in SQLite full-text search | on, own switch |
| Captures | one picture per visit, taken after 5 s in front and again at leaving if the page scrolled; 960 px wide WebP (A7b review, 2026-12-08) | on, own switch |

Never recorded: typed text, private windows, the Agent profile, tabs an agent is driving (those stay with their thread), pages showing a password or payment field, and skipped sites. A capture paints over every text field the user typed in.

### Disk

- The estimate is 300 visits a day at about 35 KB per 640 px capture and 6 KB of text, so about 15 MB a day. A 960 px capture has 2.25 times the pixels, so A7a measures again at 960.
- Rewind keeps 90 days or 2 GB, whichever comes first. It drops the oldest captures first, then text. Activity stays for as long as History does.
- A7 measures three real days first. If a day passes 25 MB, captures drop to 640 px, then 480 px. If 960 px doesn't fit the budget on a typical day, captures stay at 640 px and the Rewind page never shows them wider than they are ([A7b spec](design/2026-12-08/a7b-rewind.md#change-to-a7a-captures-are-960-px-wide)).
- Files sit in the profile folder with the same protection as history. Nothing syncs.

### Asking

- Search is SQLite full-text search with ranking, on the device. It works with AI off.
- For a question, the small model first turns it into up to five keyword searches and a date range. There is no local embedding model in this version. The laptop is short on memory, and Aside's local index needs its own model.
- The thread's agent gets two tools: `rewind_search(query, when?, site?)` returns up to 8 excerpts of 300 characters with visit IDs, at most 1,200 tokens, and `rewind_open(visit)` reopens a page.
- The model sees only those excerpts. The thread shows "Sent to Sol: 6 excerpts", which opens the exact text.

### Privacy

- Recording shows as one quiet line with Pause, on the Rewind page and in the site panel. The site panel has "Skip this site".
- The editable skip list starts with Gmail, Outlook, Yahoo Mail, Slack, Discord, WhatsApp Web, Bank of America, Chase and Wells Fargo.
- Rewind excludes current editable field values and includes text the site renders as page content, such as a sent message or a search term in results.
- Delete by day, by site or by stretch. A delete removes the captures, the text and the index entries together.
- The Rewind page lists what is recorded, where, and how much disk it uses.
- Outside agents get no Rewind access unless a pairing grants it.

## 9. With AI off

AI is off until the user connects an account in setup or in Settings › AI. Setup has one optional screen for it, with Skip. Settings › AI has a main switch and one switch each for threads, browser use, AI in Clean up, and other apps. Rewind's recording has its own switch in the Library and in Settings › Rewind, which also holds page text, captures, skipped sites, asking Rewind, and the disk it uses with Delete everything. Recording doesn't need AI.

| Place | With AI off |
|---|---|
| Processes | `jaal-ai` never starts. No agent pipe exists. No DevTools sessions, leases or capturer counts. |
| Composer | No Ask row, no model chip, and the footer shows `↵ Open` only. Ctrl+Enter does what Enter does. `@` filters the list to open tabs and Enter switches to one. |
| Sidebar | No thread rows and no agent marks. Clean up stays and runs rules only. "Add a rule" opens the rule form with sites, words and a destination. |
| Old threads | Readable in Library › History. The box at the bottom is replaced by one line: "AI is off". |
| Library › Rewind | The timeline, search and restore work. The box reads "Search anything you saw". Stretches are named by rules. |
| Settings | Settings › AI shows the switch and the accounts list. Passwords hides Agent access. |
| `jaal` command | Every call returns `ai_off` with one line on where to turn it on. |
| Menus and shortcuts | Ctrl+J and Ctrl+Shift+M do nothing and aren't listed. No menu shows a disabled AI item. |

Rules for every AI surface: with AI off it is removed, never greyed out, and the layout closes up so no gap shows. `check-ai-off` takes each screen above in both themes.

## 10. Helium patches and uBlock Origin

The [Helium plan](engine-helium.md) adds privacy patches and a built-in uBlock Origin. Where they meet AI:

- **uBlock Origin runs in agent tabs.** It is per profile, so the Agent profile gets its own instance. Blocked ads and trackers never enter a snapshot, which makes pages smaller for the model. uBO doesn't filter `jaal-ai`, which isn't a page.
- **Agents can't change blocking.** Extension pages, uBO's dashboard and the Web Store can't be leased, and agents can't install extensions.
- **An agent tab looks like the user's browser.** jaal sets no automation flag and doesn't change the user agent, and the per-site fingerprint noise stays on. jaal also doesn't try to defeat bot checks. A CAPTCHA goes to the user with Take over.
- **Third-party cookies are blocked by default**, so some embedded sign-ins fail in agent tabs as they do for the user. `sign_in` returns `needs_user`, and the site panel has the switch.
- **`disable-ai`** from ungoogled-chromium is taken. The A6 spike (section 6) found jaal fills with its own filler and needs none of Chrome's actor or Glic code. The patch also stops applying the password manager's ML form predictions (`components/autofill/core/browser/foundations/autofill_manager.cc`), so Chrome and jaal's filler find sign-in forms with the regex parser alone, as Helium does.
- **No AI telemetry.** jaal sends nothing about threads, pages or Rewind to any jaal server. Model requests go from the user's own Codex or Claude Code to the user's own account.
- **History older than 90 days is kept** (Helium decision 3). Rewind's 90 days is its own limit and applies to text and captures only.

## 11. Making the repo easier for agents

- `verify-jaal` picks the mock or the real engine, uses a fresh profile under `target/profiles/`, and says which visible result to check. Done in A0.
- Recorded provider traffic replays through the real decoder and UI: approve, cancel, resume, provider crash, takeover.
- The pinned Codex app-server schema has a drift check. Every tool description has a token budget test.
- Opt-in evals cover picking the right tab, stale refs, takeover and the step counts in section 4.

## Build order

Each step ends with a check that passes or fails. "In flight" names work that started on 2026-12-07.

| Step | Work | State | Done when |
|---|---|---|---|
| A0 | `verify-jaal` skill, changed-files check | done, #69 | |
| A1 | `jaal-ai` with the fake and Codex providers, Ask, threads in Today | done, #69 | |
| A3 | Browser service in the engine | done, #68 | |
| A1b | Composer and thread system (section 3, section 1) | in flight, Opus | Ctrl+Enter starts a thread on the default model. Two tabs added with `@` nest under it and return to their places when the thread closes. The thread survives a restart. |
| A1c | Settings › AI and the Claude Code provider | done, #103 | Settings lists both instances with status and account. A thread on Claude streams a reply. The space editor's model overrides the default. |
| A1d | Ask latency | latency improvements merged, #100. Timing target pending | Ctrl+Enter to first token is within 2 s warm and 5 s cold, median of five runs, spread reported. |
| A1e | Core v2: the event table, runtime requests, per-thread MCP config, tool limits, skills | new, Sol | A replayed Codex and a replayed Claude run both render steps and an approval. A thread's agent has no shell tool. A skill with `sites:` is listed only on its site. |
| A2 | Tab cleanup with digests, rules and space instructions | done, #97, #131 | Clean up on 40 fixture tabs moves them, Undo restores the sidebar, a rule made from words matches the tabs it showed, and no tab under a thread moved. |
| A4 | Browser use from threads: tools, approval held in the engine, receipts | done, #102 | A thread fills a fixture form, the submit waits for approval, Deny sends nothing, and the receipt says confirmed. |
| A4b | Page format, net diffs, settle, `read`, `find`, budgets | done, #116 | The budget test passes. On F1 to F4 the scripted token totals meet section 4's targets, including half of Playwright MCP's. |
| A4c | Live view: agent bar, overlay, sidebar status, Take over and Give back. Spec: [a4c-live-view.md](design/2026-12-08/a4c-live-view.md) | design merged, #118. Build in flight | In a real-browser screenshot the bar, cursor and highlight match the mockup in both themes, and the bar covers no page pixel. A click in the page pauses the agent within one action, and Give back resumes it with a diff. |
| A4d | `run` in a QuickJS sandbox | done, #125 | F1 to F4 meet the `run` step targets in the opt-in eval. A script that tries file or network access fails. |
| A5 | `jaal` CLI, `jaal mcp`, pairing, the Agent profile, skill install | new, Sol, with Opus for the pairing card | Claude Code and Codex finish F1 through the CLI and through MCP. The session shows as a thread in the Agents space. An unpaired process gets nothing. |
| A6 | Vault: `sign_in`, the picker, grants, sealing, the log | new, Opus | An agent signs in to a fixture site. A check tries every read path and the password appears in none. A lookalike origin gets `wrong_site`. |
| A6b | 1Password: fill with the extension, the CLI path, one-time codes | new, Opus | With the extension, the user's fill resumes the thread. With `op`, a 1Password item appears in the picker and fills with its code. Neither value appears in any tool result. |
| A7a | Rewind recorder, store, limits, and the three-day disk measurement | recorder and checks merged, #101, #126, #130. Three-day measurement pending | A scripted day of 300 visits is recorded. Skipped sites and password pages leave no text and no capture. The measured size is reported. |
| A7b | Rewind page: timeline, moment view, restore. Spec: [a7b-rewind.md](design/2026-12-08/a7b-rewind.md) | design merged, #120. Built in #162 and #160; week view, threads in a moment and scroll restore wait | Scrubbing to Tuesday 3:40 PM shows that page and its tabs. Restore opens them in a new folder and Today is unchanged. Screenshots match the mockup in both themes. |
| A7c | Rewind ask and recaps | new, Sol | "What was I reading about TLBs?" returns the fixture page with its excerpt, and the thread shows exactly the excerpts sent. |
| A8 | Remote callers and more providers | later | Chitti on the Mac mini runs a task in the laptop's jaal over Tailscale. |
| A9 | AI off | done, #115, #117 | `check-ai-off` finds no `jaal-ai` process and no pipe, and each screen in section 9 shows no AI control and no gap. |
| A10 | Teach by doing and recipes from Rewind | later | A takeover's steps save as a skill, and the next run on that site uses it. |

A4b, A5 and A7a can start now. A4c and A4d follow A4. A6 follows A4. A7b follows the Library redesign (#80).

## Risks

- Anthropic's policy could change. Running the user's Claude Code through the Agent SDK is what T3 Code ships, but the line between "hosting Claude Code" and "routing requests" is not drawn exactly. Ask Anthropic in writing before a public release with the Claude route.
- Sign in with ChatGPT is a preview and may change. Paid or hosted apps need OpenAI's approval.
- Page text is untrusted. A page can tell an agent to do anything. The browser-side approvals, the per-thread tab rule, sealing and the blocked read paths are the defense. Instructions in a prompt are not.
- A built-in thread works in the user's own profile, so it can open any site the user is signed in to. Approvals stop effects, not reading. The "Never for agents" list and the Agent profile are the answer for sites the user wants kept away.
- The 1Password CLI path depends on `op` reading a one-time code through the desktop app on Windows. A6b checks it first. If it fails, 1Password users keep the extension path and import.
- jaal's filler copies actor login's origin rules by hand. A Chromium bump that tightens them upstream won't reach jaal on its own. Each bump diffs `actor_login_credential_filler.cc` against the last one read.
- Rewind's disk estimate is a guess until A7a measures it.
- The approval card and the change list sit in an owned popup in the default Windows mode. Their stacking over native prompts needs the same checks as the shared overlay in the [engine guide](engine.md#windows-overlays). The cursor and highlight are an engine layer and hide while a native modal is up.
- `jaal-ai` adds a Bun runtime of about 90 MB on disk. Measure its memory with `benchmark-checklist` before calling it light.

## Research behind this plan

- Four reports from 2026-12-06 are in `docs/research/`: T3 Code as the AI core, AI browser UX, MCP or CLI, and agent sign-in.
- T3 Code's source was read again on 2026-12-07 at `a154aa71`.
- The Codex browser-use teardown from 2026-12-03 is in the developer's T3 thread "Reverse Engineer Codex Browser Usage".
- A private Aside teardown from 2026-12-07 covers its vault, 1Password paths, browser tool, CLI and memory. It stays out of the repo. This plan uses its design lessons only.
- The first screens are in `docs/design/proposals/2026-12-06-ai.html`. The Rewind timeline and the live view are in `docs/design/proposals/2026-12-07-ai-v2/`.
