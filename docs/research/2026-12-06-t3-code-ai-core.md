# What jaal should reuse from T3 Code

Build a small, on-demand AI process for jaal. Use Codex app-server for chat and browser agents, and use OpenAI's documented Sign in with ChatGPT flow for eligible users. T3 Code's headless server is a good prototype reference. jaal should own its browser commands, permissions, and thread state. [OpenAI app-server integration][siwc-codex] · [T3 architecture][t3-arch] · [jaal plan][jaal-plan]

Offer Claude through a Console API key or supported cloud provider. Anthropic permits users to sign in to the unmodified Claude Code binary under specific conditions. Its developer policy restricts using that subscription login to power jaal's own SDK features. Use a direct model call for optional tab sorting. [Claude Code policy][claude-legal] · [ChatGPT model discovery][siwc-models]

Sources checked on December 6, 2026. T3 Code was shallow-cloned at `645ab08c53204f41c628ccfcb7339aef2de80fa7`. This jaal worktree was at `871c7caf83bc37bd80ce35d2fc3e5d0aa9dcad39`. Its local `origin/main` ref had moved to `9ed944bf546cbd3bcc0da4825fa73e64ed2ad173`. Chitti was read at `d79a9f983edab27662a1b17e2381d328050ff9db`. The conclusions below come from source and published documentation. [T3 commit](https://github.com/pingdotgg/t3code/commit/645ab08c53204f41c628ccfcb7339aef2de80fa7) · [Chitti build brief][chitti-brief] · [Chitti design plan][chitti-plan]

## 1. How T3 Code runs providers

The T3 server runs the provider on the machine that owns the workspace. A provider **driver** defines the integration. An **instance** is a configured account and runtime for that driver. The UI reads the instance's models and capabilities. Credentials and native session IDs belong to that instance. [T3 `docs/internals/03_providers.md`][t3-providers] · [T3 architecture][t3-arch]

| Provider | What the pinned T3 server runs | Which account pays |
| --- | --- | --- |
| Codex CLI | Starts `codex app-server`, speaks bidirectional JSON-RPC on stdio, and shares the process across threads on an instance. Sends `initialize`, `thread/start` or `thread/resume`, then `turn/start`, `turn/steer`, or `turn/interrupt`. Handles server-initiated requests for command, edit, and permission approvals. | The CLI owns its credentials. T3 runs a short-lived app-server for `account/login/start`, using browser `chatgpt`, `chatgptDeviceCode`, or `apiKey`. Existing `codex login` also works. `CODEX_HOME` selects native state. A shadow home uses another file-based login with shared history. [Adapter][t3-codex] · [CLI auth][t3-codex-cli] · [T3 Codex guide][t3-codex-guide] · [OpenAI auth][codex-auth] · [OpenAI protocol][codex-protocol] |
| Codex managed ChatGPT | Starts a managed Codex binary with a separate Responses provider targeting `https://api.openai.com/v1`. T3 uses a local token broker, configures an auth command with refresh, and strips ambient OpenAI overrides. This path disables Codex's native multi-agent features in T3's launch config. | T3's own OAuth registration requests `chatgpt.tokens.use.direct`. It stores its plan credentials per instance and refreshes them through its broker. OpenAI's documented app-server example passes the access token at launch. [Managed runtime][t3-codex-managed] · [OAuth implementation][t3-codex-oauth] · [OpenAI app-server integration][siwc-codex] |
| Claude | Uses `@anthropic-ai/claude-agent-sdk` `query()` with a Claude Code executable. It consumes partial messages, resumes by native session ID, calls `interrupt()`, and maps `canUseTool` into permissions and questions. It passes MCP config to the SDK. Custom homes can require a worker to isolate `CLAUDE_CONFIG_DIR`. | Setup runs `claude auth login` and verifies `claude auth status`. T3 forwards the one-time code when needed. Claude Code owns its stored subscription, Console or SSO credentials. Instance settings can supply an API key or endpoint. Section 3 covers what that means for distribution. [Adapter][t3-claude] · [CLI authentication][t3-claude-auth] · [T3 Claude guide][t3-claude-guide] · [Anthropic Agent SDK][claude-sdk] |
| Grok Build | The current driver is still named `cursor`. T3 runs the bundled `@cursor/sdk` in a local worker. The previous xAI Grok ACP integration was retired. T3 documents limited Windows permission modes because the SDK has no Windows filesystem sandbox. | Paid Grok Build account through T3's browser sign-in, with a per-instance login, or explicit `CURSOR_API_KEY` which takes precedence. Existing Cursor SDK settings carry over. [T3 Grok guide][t3-grok] · [SDK worker runner][t3-grok-worker] · [November 30 upstream announcement](https://forum.cursor.com/t/cursor-is-now-grok-build/179623) · [SDK announcement](https://forum.cursor.com/t/cursor-sdk-cloud-agents-api-updates/159284) |
| OpenCode | Detects v1 or v2. Runs or connects to an OpenCode HTTP service and listens to its events. The managed v1 process uses `opencode serve`. The v2 client uses the OpenCode Effect client and shares one server process across an instance's directories. | The user authenticates OpenCode's model provider on the host or configures it on the external OpenCode server. The HTTP server password protects access to OpenCode. Model billing follows the upstream credentials. [T3 OpenCode guide][t3-oc] · [v1 runtime][t3-oc1] · [v2 server][t3-oc2] · [OpenCode provider docs](https://opencode.ai/docs/cli/providers/) · [v2 migration](https://opencode.ai/docs/migrate-v1/) |
| Antigravity / Gemini | Runs Google's `agy` ACP agent over stdio, with T3's dedicated Antigravity adapter. T3 can use a compatible installed CLI or manage a runtime and separate sign-in. | Google account browser sign-in, Gemini Enterprise with project and location, Gemini API key, or Agent Platform with a key or Google Cloud Application Default Credentials. The account or key determines the model catalog and quota. [T3 Antigravity guide][t3-agy] · [Adapter][t3-agy-adapter] · [Google ACP docs](https://antigravity.google/docs/ide/extensions/acp/) |
| Meta Muse Code | Uses `@muse-code/sdk` to spawn a local `muse` speaking Muse Session Protocol over stdio. T3 has Windows launcher handling. | `muse login` on the host shares its login across instances. An explicit instance `META_API_KEY` overrides it. T3 strips the inherited server key. T3's provider status does not prove a valid Muse login. [T3 Muse guide][t3-muse] · [SDK integration][t3-muse-sdk] · [Meta authentication](https://dev.meta.ai/docs/muse-code/auth) · [Meta MSP announcement](https://dev.meta.ai/resources/blog/muse-code-new-plans-and-features) |
| Pi | Starts the user's Pi CLI in RPC mode. JSON lines on stdio carry commands, responses, streamed events, and extension prompts. Pi owns its native session files, tools, skills, and extensions. | Run `pi` and `/login` on the host, or pass the model provider's API key in the instance environment. Each upstream plan has its own supported login and entitlement. [T3 Pi guide][t3-pi] · [Pi process client][t3-pi-rpc] · [Pi RPC](https://docs.pi.dev/latest/rpc) · [Pi subscriptions](https://docs.pi.dev/latest/subscriptions) |
| ACP registry and local ACP commands | Installs a registry entry for the host or starts an explicit executable with literal arguments. Negotiates ACP v2 preview with v1 fallback. ACP handles initialization, session creation or resume, prompts, streamed updates, permissions, and cancel. | Uses the agent's advertised browser or terminal sign-in or instance API credentials. The agent owns the credential store. Registry support does not grant a subscription. [T3 ACP guide][t3-acp] · [ACP runtime][t3-acp-runtime] · [ACP registry](https://agentclientprotocol.com/get-started/registry) · [ACP specification](https://agentclientprotocol.com/protocol/v1/overview) |

T3 also lists Kiro and fx. Each has its own provider setup. Those integrations are outside the initial jaal candidate set. [T3 Kiro guide][t3-kiro] · [T3 fx guide][t3-fx]

### Adapter and event flow

```text
Web / Electron / mobile
  |  authenticated commands and subscriptions
  v
Orchestrator -> EventSink -> SQLite projections and receipts
                    |  committed outbox
                    v
               EffectWorker -> ProviderAdapterV2 / session runtime
                                    |  native calls and replies
                                    v
                              Provider process / SDK
                                    |
                         tagged adapter events back to T3
```

`ProviderAdapterV2` supplies instance and driver IDs, capabilities, model transition planning, and scoped `openSession`. The session runtime supplies `events`, `ensureThread`, `resumeThread`, `startTurn`, `steerTurn`, `interruptTurn`, `respondToRuntimeRequest`, `readThreadSnapshot`, `rollbackThread`, and `forkThread`. Optional methods cover compaction, task and subagent control, unloading, model/title updates, feedback, MCP apps, and MCP sign-in. A method can report that the provider lacks a feature. [T3 `packages/provider-core/src/server/ProviderAdapter.ts`][t3-adapter] · [T3 provider rules][t3-providers]

The stream carries a tagged union with `type`, `driver`, and typed payloads. Examples are `message.updated`, `turn_item.updated`, `provider_turn.updated`, `runtime_request.updated`, `subagent.updated`, and `turn.terminal`. Terminal events identify the native turn and run ordinal, distinguish success, interrupt, cancel, and failure, and say whether the thread can be reused. Some progress, such as `command_output.delta`, is sent live. The corresponding final item can persist. [Adapter event schema][t3-adapter] · [Provider event ingestion][t3-ingest]

An app thread is the visible conversation. A provider thread points at native history under a provider instance. A run records app intent and attempts. Provider turns track the native execution under that run, including child work. Runtime requests hold approvals, user questions, or MCP interaction until the UI returns an answer to the owning provider call. The interrupt request and the eventual terminal event are separate. A child turn finishing cannot finish the parent. [Orchestration contracts][t3-contracts] · [Adapter][t3-adapter] · [Provider rules][t3-providers]

Provider-native children appear as read-only timelines. T3 delegates are full app child threads with their own provider selection, status, permissions, and approvals. MCP servers can come from provider config, T3 settings, or T3's injected tools. For example, Codex receives per-thread `mcp_servers` config and Claude receives SDK `mcpServers`. Optional adapter hooks support downstream MCP apps and sign-in. [T3 subagents][t3-subagents] · [MCP config resolver][t3-agent-mcp] · [Codex adapter][t3-codex] · [Claude adapter][t3-claude]

The normal T3 server stores SQLite state in `~/.t3/userdata/statev2.sqlite`, alongside `settings.json`, `secrets`, attachments, and browser artifacts. Explicit `--base-dir` selects another home with its own `userdata`. Native sessions also live with their provider, such as under the Codex or Claude home. SQLite holds app state, provider bindings, receipts, and projections. The event log has a bounded replay window, so projections must survive upgrades. The command transaction writes intent and an outbox before a worker calls the provider. [T3 server paths][t3-paths] · [Development runbook][t3-dev] · [Architecture and recovery][t3-arch] · [Codex and Claude homes][t3-codex-guide] · [Claude config directory][t3-claude-guide]

**Recommendation.** Start with a smaller adapter contract and one fake. Give jaal threads stable IDs, store provider session references per instance, and model approvals and terminal events explicitly. Add delegation and provider-specific features when a browser workflow needs them. [T3 adapter][t3-adapter] · [Chitti build brief][chitti-brief]

## 2. Three ways jaal could reuse it

| Option | Process layout and cost | Upstream work and platform fit |
| --- | --- | --- |
| **A. Run T3 headless** | Start `t3 serve` on loopback with an isolated base dir. GPUI talks to T3 over authenticated `/ws` RPC for rich state and subscriptions, or uses `t3 thread` or MCP for a smaller prototype. Node hosts T3's services and SQLite, then starts provider processes. T3's server preview can launch another Chromium when used. This has the widest service footprint of the options. Actual startup and memory are unknown. [Server CLI][t3-cli] · [RPC contracts][t3-rpc] · [WebSocket implementation][t3-ws] · [Outside agent docs][t3-outside] · [Headless preview][t3-preview-context] | Pin a T3 build, track RPC and migrations, ship its Node/native dependencies, and provision an environment and project for threads. The upstream builds for Windows and Mac, but jaal needs its own service packaging checks. The desktop preview channel is an Electron integration. jaal would still need to build and supply its own browser tools. [Server package][t3-package] · [Distribution scripts][t3-root-package] · [Desktop browser bridge][t3-desktop-channel] |
| **B. Copy T3 adapters** | Run copied TypeScript in a Node sidecar plus provider binaries. The narrow packages depend on Effect, contracts, and `ProviderHost`. The Codex and Claude implementations still live in the server and pull in orchestration and MCP services. Keeping those dependencies means keeping some of T3's host footprint. Trimming them means implementing that host contract. Actual startup and memory are unknown. [Provider rules][t3-providers] · [ProviderHost][t3-host] · [Codex adapter][t3-codex] · [Claude adapter][t3-claude] | The MIT license permits copying and redistribution with copyright and permission notices retained. T3 trademarks and dependencies carry their own terms. A fork owns updates to adapters, generated schemas, runtime quirks, and tests. Windows and Mac get the benefit of existing launch handling only where its dependencies come along. Bundled Node is closer to the tested arrangement than Bun. [T3 `LICENSE`][t3-license] · [T3 `TRADEMARK.md`][t3-trademark] · [Server dependencies][t3-package] · [Muse Windows launcher][t3-muse-sdk] |
| **C. Build a small jaal core** | Start one local sidecar when the user invokes AI. Use private IPC for commands and events, a jaal profile database, and one reusable Codex app-server for the active account. A Rust host avoids a second JS runtime for Codex and direct API calls. A Bun or Node TypeScript host fits the Claude SDK. A Rust host can add an isolated SDK worker later. These are process-layout estimates. Memory and latency need measurement. [jaal engine boundary][jaal-engine] · [OpenAI app-server][codex-protocol] · [Anthropic SDK setup][claude-sdk] · [Chitti build brief][chitti-brief] | Track the official RPC and OAuth docs, pin provider versions, and replay recorded traffic across upgrades. Keep Windows process ownership and cancellation behind the same interface used on Mac. Test the Claude SDK under Bun before committing to that runtime. Keep tool execution and network calls off Chromium's UI thread. [jaal engine boundary][jaal-engine] · [T3 wire generation][t3-codex-gen] · [T3 scenario docs][t3-testing] |

Chitti already chose a Bun server, SQLite events, a small `Harness` interface, Codex app-server, Claude Agent SDK, and a fake. It also planned a tool gateway and tab leases. Chitti's routing between providers uses summaries when a bot switches native sessions. Its browser plan relies on a Mac host and existing Codex Chrome and computer-use tools. jaal owns the native tab, so route browser actions through jaal and keep the provider's model separate from the tab authority. Chitti is a local design precedent. Its brief is not evidence for Claude subscription permission or for Windows behavior. [Chitti build brief][chitti-brief] · [Chitti design plan][chitti-plan] · [jaal engine design][jaal-engine] · [Claude Code policy][claude-legal]

For the first jaal slice, have the new-tab composer create a jaal thread and stream the first reply from Codex. Persist an app conversation ID, the selected provider instance, the native thread ID, and completed messages. Reopening the conversation should resume the same provider thread. Browser tasks can request a tab capability on that route. Tab sorting can call the direct inference path with a structured input and return suggested groups for local validation. These are proposed boundaries based on the existing Chromium and provider lifecycles. [jaal engine boundary][jaal-engine] · [Codex app-server lifecycle][codex-protocol] · [OpenAI direct inference][siwc-models]

**Recommendation.** Use A only if a prototype needs T3's existing thread UI and orchestration. Borrow small MIT-licensed pieces selectively under B. Ship C. Start with a Rust process for Codex and direct inference, plus a versioned IPC boundary that can host a TypeScript Claude worker. Keep jaal's existing AI-last milestone order. [T3 server CLI][t3-cli] · [MIT license][t3-license] · [jaal plan][jaal-plan]

## 3. Subscription terms and tab sorting

### Claude

Anthropic's *Legal and compliance* docs, checked December 6, say developers may not **“offer Claude.ai login into their own applications”** or **“route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users.”** They direct SDK product developers to Console API keys or a supported cloud provider. The same page permits an end user to sign in to an unmodified Claude Code binary. A product preinstalling or running that binary must agree to the Commercial Terms, keep built-in auth methods available, and leave authentication and billing with the user and provider. The page has no visible publication date. The linked Consumer Terms list October 8, 2025, and Commercial Terms list June 17, 2025. [Claude Code policy][claude-legal] · [Anthropic Consumer Terms](https://www.anthropic.com/legal/consumer-terms) · [Anthropic Commercial Terms](https://www.anthropic.com/legal/commercial-terms)

Anthropic's October 30, 2026 help article says signed-in Agent SDK and `claude -p` usage **“still draw from your subscription limits.”** Its June 15 update says the announced change to third-party usage accounting was paused. The October 7 update says Max, Ultra, and Team include monthly API credits when requests use a key from the linked Console organization. Usage accounting and developer permission answer different questions. The docs leave uncertainty about where a GUI around a user-run, unmodified binary becomes a product routing requests. The likeliest reading is that an integrated jaal SDK feature falls under the developer restriction. T3's CLI sign-in code establishes what T3 does. Any private agreement would be separate. [Anthropic October 30 help article][claude-help] · [Claude Code policy][claude-legal] · [T3 Claude authentication][t3-claude-auth]

For tab sorting, use a Haiku-class model through the Claude Messages API with Console or cloud credentials. Claude Haiku 5.5 is available through the Claude API. A Max user may fund eligible API calls with linked monthly credits. Pro is absent from the monthly credits list in the October 7 update. A user running their own legitimate Claude Code session can draw from their subscription where the model is available. That personal route gives jaal no separate background quota. [Claude Haiku 5.5](https://platform.claude.com/docs/en/models/haiku-5-5/overview) · [Anthropic plan billing][claude-help] · [Claude Code policy][claude-legal]

### ChatGPT and Codex

OpenAI's U.S. Terms of Use, effective January 1, 2026, prohibit **“Automatically or programmatically extract data or Output”** and bar sharing account credentials or bypassing limits. The company separately documents approved programmatic integration. Its August 19 Codex platform post recommends app-server for persistent conversations, streaming, and approvals. Its September 28 cookbook says eligible users can **“use their ChatGPT plan to power its AI features.”** The documented preview covers local open-source and personal tools. For paid or remotely hosted products, OpenAI directs developers to request access. [OpenAI Terms of Use](https://openai.com/policies/terms-of-use/) · [August 19 Codex platform post](https://developers.openai.com/blog/codex-as-a-platform) · [September 28 cookbook][siwc-cookbook] · [Sign in with ChatGPT overview][siwc-overview]

That is a documented yes for an eligible local, open-source jaal distribution. Register jaal as its own OAuth client and request explicit plan-use consent. Use app-server with the documented Responses provider configuration, or use the public Responses API directly. A user's ordinary `codex login` is a distinct CLI sign-in and entitlement path. It can operate the official Codex binary, while Sign in with ChatGPT is the published route for jaal to consume the user's plan as jaal. [OpenAI app-server integration][siwc-codex] · [Plan usage and scopes][siwc-overview] · [Codex CLI auth][codex-auth]

For a small text-only job, a direct Responses request can use the user's plan without an API key when that account exposes an eligible fast model and the request succeeds. Query the account catalog with the same OAuth credential and confirm a real turn. `model/list` from app-server can return a bundled catalog. A particular mini or Luna entitlement is a guess until the account proves it. The published preview omits the API `background` field, so a job queued by jaal still sends a normal streamed request. Use an API key if the required model or request is unavailable on the plan. Plan requests count toward the user's limits and available credits. [Model discovery and inference][siwc-models] · [Preview limitations][siwc-limits] · [Account limits](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)

**Recommendation.** Make ChatGPT plan use opt-in under the documented preview. Offer a separate key-backed Claude connection. Give tab sorting a deterministic local baseline, then add optional inference against tab titles and origins. For an OpenAI connection, test live model entitlement before enabling it. Ask Anthropic for a written answer before offering browser-integrated subscription access. [OpenAI integration and eligibility][siwc-cookbook] · [OpenAI model discovery][siwc-models] · [Claude Code policy][claude-legal]

## 4. T3's MCP server and browser preview

T3 exposes a bearer-authenticated MCP endpoint at `/mcp`. Outside agents can get scoped OAuth access to list projects and threads, launch and send work with `t3_thread_launch` and `t3_thread_send`, and follow it with `t3_thread_wait`, `t3_thread_read`, or MCP events. The local `t3 thread` CLI has start, send, show, and list commands. A provider session inside T3 gets additional session-scoped tools, including `orchestrator_capabilities`, `delegate_task`, `task_status`, `task_cancel`, and `preview_*`. `delegate_task` starts a child from the task text, can select another provider or linked host, and can request a separate worktree. Children inherit a permission ceiling. The task result can wake the parent after child work settles. Tool search defers large catalogs for clients with that capability. [Outside agent guide][t3-outside] · [MCP server][t3-mcp] · [Orchestrator toolkit][t3-orch-tools] · [Delegation service][t3-orch-service] · [Tool exposure][t3-mcp-exposure]

On desktop the web client renders an Electron `<webview>`. The main process attaches to that tab's `webContents` debugger. T3 relays Chromium DevTools Protocol frames over bootstrap file descriptors and presents a secret loopback WebSocket so `playwright-core` can `connectOverCDP`. On the server path, Playwright can launch a separate headless Chromium and manage browser contexts. Both paths feed T3's browser service. Viewer streaming and control run through the broker and browser host. [Desktop webview][t3-webview] · [Desktop window attach hooks][t3-desktop-window] · [Desktop browser host][t3-desktop-host] · [Desktop CDP bridge][t3-desktop-channel] · [Server browser contexts][t3-preview-context]

`preview_status` reports visible tabs, the selected tab, owner, loading state, viewport, and dialogs. `preview_open` and `preview_navigate` manage navigation. `preview_snapshot` returns page state, capped visible text, a YAML-like accessibility tree, screenshot dimensions or an image, and diagnostics from the console, network, and action timeline. T3 calls Playwright `ariaSnapshot` in `ai` mode with boxes. It replaces Playwright references with generation-bound `t3-…` references, including references in frames. `preview_act` accepts `aria-ref=<ref>` for input. References expire on navigation, a new snapshot, or handoff. The snapshot masks password values and strips embedded data payloads. The toolkit also has waits, evaluation, dialogs, and recording. [Preview tools][t3-preview-tools] · [Snapshot implementation][t3-preview-page] · [Playwright ARIA snapshots](https://playwright.dev/docs/aria-snapshots)

`SessionControl` arbitrates human and agent input per tab. It increments an epoch on control changes, checks ownership before dispatch, and drains in-flight work during handoff. An agent can inspect a tab while the person drives it. Mutating actions need a usable lease. [Session control][t3-session-control] · [Preview tool rules][t3-preview-tools]

**Recommendation.** Put a typed browser service on jaal's existing tab IDs and Chromium profile boundary. Start with list, open, navigate, snapshot, act, close, and take or release control. Bind element refs to the tab, document generation, and control epoch. Give internal agents and an opt-in external MCP/CLI the same commands and per-tab capabilities. Keep generic JavaScript evaluation, broad profile access, shell tools, and a public debug port outside that first interface. Start with a test page in a fresh profile and prove that Take Over stops queued input. OpenAI's ChatGPT plan route supports local MCP but omits native hosted computer use, so a jaal-owned browser service matters even with Codex. [jaal engine design][jaal-engine] · [T3 session control][t3-session-control] · [OpenAI preview limitations][siwc-limits]

## 5. What makes the T3 repo easier to work in

jaal already has a repo map, a `CLAUDE.md` pointer, an engine ABI guide, a mock browser, and real Windows checks with separate test profiles. T3 adds a map from task area to internal doc, isolated dev setup and replay data, a changed-file gate, and checks for the context it gives agents. Those are the useful differences for jaal. [jaal `AGENTS.md`][jaal-agents] · [jaal `CLAUDE.md`](../../CLAUDE.md) · [T3 `AGENTS.md`][t3-agents] · [T3 `CLAUDE.md`][t3-claude-md]

| Change for jaal | T3 Code example |
| --- | --- |
| Put a short **read first** table in `AGENTS.md`. Map C ABI changes to `docs/engine.md`, UI changes to the design and native checks, and future AI/provider work to one boundary doc. Put the reason behind a cross-component decision there. Keep implementation details next to the code. | T3's `AGENTS.md` maps areas to `docs/internals`, names the relevant source trees, and uses `CLAUDE.md` as a pointer. The glossary keeps IDs and roles consistent. [T3 `AGENTS.md`][t3-agents] · [Glossary][t3-glossary] |
| Add a worktree check for Bun, Rust, Chromium pin, and engine mirror. Print the actual paths. Add a `verify-jaal` skill that picks the existing mock and real-engine entry points, uses disposable profiles, and tells the agent what observable result to inspect. | T3 has setup markers, isolated state and automatic port selection, plus web and mobile verification skills. [Development runbook][t3-dev] · [Web verification skill][t3-test-app] · [Mobile verification skill][t3-test-mobile] |
| When AI lands, replay sanitized provider traffic through the real decoder and UI. Include approval, cancel, resume, provider exit, and tab handoff. Keep a separate Windows scenario that exercises the built browser and new-tab composer. | T3 has recorded provider fixture scripts, `Replay (dev)`, and `scenarios:prove` for real clients. Its testing guide distinguishes proof from tests worth retaining. [Server scripts][t3-package] · [Web verification skill][t3-test-app] · [Testing guide][t3-testing] · [Scenario runner][t3-prove] |
| Keep `bun run check` as the full gate. Add a fast local path that selects the changed Rust crate or TypeScript scripts, plus an explicit full check for shared contracts and engine changes. Keep the existing Windows browser checks as the source of native behavior evidence. | T3 uses `vp run check:changed` locally and wider path-aware lint, typecheck, build, and test gates in CI. It also keeps a Windows workflow. [Changed check script][t3-changed] · [CI workflow][t3-ci] · [Windows workflow][t3-ci-win] |
| Keep the provider wire schema in one place. Pin the Codex version and check generated bindings or schema fixtures for drift. Expose browser behavior as service methods shared by GPUI, the built-in agent, and the MCP/CLI. | T3 puts wire contracts in `packages/contracts`, provider code behind service interfaces, and generates Codex and ACP protocol bindings. `.repos/` provides pinned references that agents can search. Internal docs explain decisions without duplicating generated field catalogs. [T3 repo map][t3-agents] · [T3 architecture][t3-arch] · [Codex generator][t3-codex-gen] · [ACP generator][t3-acp-gen] |
| Give model-facing tool text a small context budget. Add an eval for picking the right tab, handling stale refs, and recognizing when the user takes over. Keep paid evals opt-in and put deterministic graders in CI when they exist. | T3 checks a committed context budget against main. Its evals import live tool text and use explicit cases and baselines. [Context budget workflow][t3-context] · [Budget test][t3-context-test] · [Eval guide][t3-evals] |

**Recommendation.** Start with the read-first map and a real-browser verification skill using jaal's current scripts. Add provider replay, schema drift checks, and model evals with the first AI feature. Keep the existing Git and release workflow. [jaal `AGENTS.md`][jaal-agents] · [T3 testing guide][t3-testing] · [T3 eval guide][t3-evals]

[jaal-agents]: ../../AGENTS.md
[jaal-plan]: ../plan.md
[jaal-engine]: ../engine.md
[chitti-brief]: <C:/Users/kaust/OneDrive/Documents/dev/chitti/docs/build-brief.md>
[chitti-plan]: <C:/Users/kaust/OneDrive/Documents/dev/chitti/docs/design/plan.html>
[claude-legal]: https://code.claude.com/docs/en/legal-and-compliance#authentication-and-credential-use
[claude-sdk]: https://code.claude.com/docs/en/agent-sdk/quickstart
[claude-help]: https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan
[codex-auth]: https://learn.chatgpt.com/docs/auth
[codex-protocol]: https://learn.chatgpt.com/docs/app-server
[siwc-overview]: https://developers.openai.com/siwc/token-sharing-open-source
[siwc-cookbook]: https://developers.openai.com/cookbook/articles/sign-in-with-chatgpt
[siwc-codex]: https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server
[siwc-models]: https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference
[siwc-limits]: https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations

[t3-adapter]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-core/src/server/ProviderAdapter.ts
[t3-host]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-core/src/server/ProviderHost.ts
[t3-codex]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/orchestration-v2/Adapters/CodexAdapterV2.ts
[t3-codex-cli]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/provider/CodexCliAuth.ts
[t3-codex-managed]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/provider/CodexManagedRuntime.ts
[t3-codex-oauth]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/provider/CodexChatGptAuth.ts
[t3-codex-guide]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-codex.md
[t3-claude]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/orchestration-v2/Adapters/ClaudeAdapterV2.ts
[t3-claude-auth]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/provider/ClaudeAuth.ts
[t3-claude-guide]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-claude.md
[t3-grok]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-grok.md
[t3-grok-worker]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-cursor/src/server/CursorAgentSdkProcessRunner.ts
[t3-oc]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-opencode.md
[t3-oc1]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-opencode/src/server/OpenCodeRuntime.ts
[t3-oc2]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-opencode/src/server/v2/OpenCode2Server.ts
[t3-agy]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-antigravity.md
[t3-agy-adapter]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/orchestration-v2/Adapters/AntigravityAdapterV2.ts
[t3-muse]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-muse.md
[t3-muse-sdk]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-muse/src/server/sdk.ts
[t3-pi]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-pi.md
[t3-pi-rpc]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-pi/src/server/rpc.ts
[t3-acp]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-acp.md
[t3-acp-runtime]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/provider-acp/src/server/AcpSessionRuntime.ts
[t3-kiro]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-kiro.md
[t3-fx]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/providers-fx.md
[t3-arch]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/internals/01_architecture.md
[t3-providers]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/internals/03_providers.md
[t3-contracts]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/contracts/src/orchestrationV2.ts
[t3-rpc]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/contracts/src/rpc.ts
[t3-ws]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/ws.ts
[t3-ingest]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/orchestration-v2/ProviderEventIngestor.ts
[t3-subagents]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/subagents.md
[t3-agent-mcp]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/mcp/AgentMcpServers.ts
[t3-paths]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/config.ts
[t3-dev]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/operations/00_development.md
[t3-cli]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/cli/server.ts
[t3-outside]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/user/outside-agents.md
[t3-package]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/package.json
[t3-root-package]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/package.json
[t3-license]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/LICENSE
[t3-trademark]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/TRADEMARK.md
[t3-mcp]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/mcp/McpHttpServer.ts
[t3-orch-tools]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/mcp/toolkits/orchestrator/tools.ts
[t3-orch-service]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/mcp/OrchestratorMcpService.ts
[t3-mcp-exposure]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/mcp/McpToolExposure.ts
[t3-webview]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/web/src/browser/HostedBrowserWebview.tsx
[t3-desktop-window]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/desktop/src/window/DesktopWindow.ts
[t3-desktop-host]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/desktop/src/preview/DesktopBrowserHost.ts
[t3-desktop-channel]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/preview/DesktopBrowserChannel.ts
[t3-preview-context]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/preview/ServerBrowserContexts.ts
[t3-preview-tools]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/mcp/toolkits/preview/tools.ts
[t3-preview-page]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/preview/ServerBrowserPage.ts
[t3-session-control]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/preview/SessionControl.ts
[t3-agents]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/AGENTS.md
[t3-claude-md]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/CLAUDE.md
[t3-glossary]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/internals/00_glossary.md
[t3-testing]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/docs/internals/15_testing.md
[t3-test-app]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/.agents/skills/test-t3-app/SKILL.md
[t3-test-mobile]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/.agents/skills/test-t3-mobile/SKILL.md
[t3-prove]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/scripts/prove-scenario.ts
[t3-changed]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/scripts/check-changed.ts
[t3-ci]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/.github/workflows/ci.yml
[t3-ci-win]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/.github/workflows/windows-tests.yml
[t3-codex-gen]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/effect-codex-app-server/scripts/generate.ts
[t3-acp-gen]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/packages/effect-acp/scripts/generate.ts
[t3-context]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/.github/workflows/agent-context-budget.yml
[t3-context-test]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/apps/server/src/provider/AgentContextBudget.test.ts
[t3-evals]: https://github.com/pingdotgg/t3code/blob/645ab08c53204f41c628ccfcb7339aef2de80fa7/evals/README.md

## Not checked

- Live T3 server startup, the installed T3 build and user data, a native preview session, and provider sign-in or inference. No T3 server was started.
- Cold or warm startup, idle or active memory, packaging, and cleanup for any candidate on Windows or Mac. The report compares process layout only.
- Current model entitlements on a specific ChatGPT plan, actual Haiku charges and credits, and T3's managed token broker in a live session.
- Private provider agreements, legal approval for a wrapped Claude Code UI, and distribution rights for each copied dependency.
- A working jaal tab bridge, handoff under real input, and Chitti's runtime. Chitti was inspected as a design.
