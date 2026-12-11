# Browser use: how the others solve eight problems, and the design jaal should use

Written 2026-12-11. It answers the eight open questions from the Dec 10 real-page runs ([2026-12-10-browser-use.md](https://github.com/jaal-browser/jaal/blob/ai/browser-use-review/docs/research/2026-12-10-browser-use.md), on PR #183's branch). Each answer comes from code, and each section ends with the design jaal should use, split into engine (C++ in `engine/src/jaal`) and agent side (the shell in `crates/jaal-ui/src/shell/thread_browser*`, the tool layer in `ai/`).

## Sources

Everything below was read from source or shipped code on 2026-12-11. Nothing was run or measured.

| System | What was read | Version |
|---|---|---|
| Chromium (jaal's engine) | `content/browser/devtools`, `components/javascript_dialogs`, `web_contents_impl.cc`, Blink's accessibility agent | 156.0.8078.88, the commit in `engine/chromium.lock` |
| Chrome's own agent ("actor", Gemini auto browse) | `chrome/browser/actor`, `chrome/renderer/actor`, `components/actor` | 156.0.8078.88, plus M160 as Brave ships it (`a0dd112`) and Chromium main up to 2026-12-10. Where they differ, it says so |
| Codex | `ChatGPT.app` (bundle id `com.openai.codex`): the Electron main process, the `browser` and `chrome` plugins (`browser-service.mjs`, `browser-client.mjs`), and the Chrome extension's `background.js` | app and plugins 26.1029.61003; extension 1.26.1130.10935; compared with plugins 26.1021.31345 |
| Playwright and Playwright MCP | `packages/playwright-core/src/server/chromium`, `src/tools/backend`, `packages/extension` | microsoft/playwright `38e4388` |
| chrome-devtools-mcp, Puppeteer | `src/`, `packages/puppeteer-core/src/cdp` | `8581652` (1.16.0), puppeteer `16f3637` (26.1.0) |
| browser-use | browser-use 1.0 and browser-harness, plus 0.13.14 for the old watchdogs | `8e6a1c1`, harness `7e378be`, cdp-use `41efa23` |
| Stagehand, agent-browser, Nanobrowser | full repos | `51350c7`, `ddf1e81`, `09ffdf4` |
| BrowserOS | Chromium patches and the Rust agent core (`browseros-core`, `browseros-mcp`, `neo-sdk`) | `43eee94`, on Chromium 155.0.8059.26 |
| Brave | `browser/ai_chat` and `components/ai_chat` in brave-core | `a08ddcb`, on Chromium 160 |
| Newer | Lightpanda `54d4470`, Firefox Smart Window `f34e9f3` | |

Codex changed little since the 26.1021 teardown. In 26.1029 the 16-reason refusal table moved from `browser-client.mjs` into `browser-service.mjs` with the same entries, "Sign in with ChatGPT" grants were added, and the accessibility WebAssembly module is byte-identical. The Chrome extension on this Mac is a newer store build (1.26.1130) than the app.

## One finding first: the DevTools client must not be the site policy

Every question below touches the same mistake, so it comes first.

jaal's page session and its request guard each tell DevTools they may attach only to the lease's origin (`BrowserService::MayAttachToURL`, `BrowserRequestGuard::MayAttachToURL`). Chromium treats that answer as a security limit and enforces it more often than the code assumed:

- `NavigationRequest::OnStartChecksComplete` and `OnRedirectChecksComplete` call `devtools_instrumentation::OnNavigationRequestWillBeSent` when a navigation request starts and again at every redirect, before anything commits.
- `OnNavigationRequestWillBeSent` (`content/browser/devtools/devtools_instrumentation.cc`) walks up from the navigating frame to every local-root ancestor. For each one, `RenderFrameDevToolsAgentHost::OnNavigationRequestWillBeSent` asks each attached client `MayAttachToURL(url)` and force-detaches every client that says no (`ForceDetachRestrictedSessions`).
- So the main frame's sessions are checked against iframe navigations too. An ad iframe, a reCAPTCHA or YouTube embed, a Stripe field, a cross-site redirect such as Google's `/url?q=` or t.co, and a cross-site link that turns into a download each force-detach both of jaal's sessions. None of them changes the page.
- `ForceDetachRestrictedSessions` loops over raw `DevToolsSession*` pointers. When the page session's `AgentHostClosed` destroyed the request guard, the guard's session, later in the same list, was freed mid-loop. That is the Dec 10 crash. PR #185 defers `EndLease` to the next task, which fixes the crash but not the detaches.

No other system binds its DevTools client to a site:

- Chrome's extension debugger, which Codex's Chrome extension, Claude in Chrome, Nanobrowser and Playwright's extension mode all use, allows everything except restricted URLs. `ExtensionMayAttachToURL` (`chrome/browser/extensions/api/debugger/debugger_api.cc`) allows about:blank, empty URLs, data:, http and https, and blob: by the blob's origin. It refuses WebUI, other extensions' pages, the Web Store, `file:` without permission and policy-blocked hosts.
- Electron's debugger, which Codex's in-app browser uses, keeps the default `true` and doesn't reconnect when the main frame's RenderFrameHost changes. Its comment says "The agent host already follows primary main-frame changes within the same WebContents".
- Remote-debugging clients (Playwright, Puppeteer, chrome-devtools-mcp, browser-use, BrowserOS) also allow every URL, so Chromium never force-detaches them on navigation.

Site policy belongs in a navigation throttle and in the lease, where jaal can decide what to do. DevTools should refuse only what no agent may ever touch.

## Q1. Cross-site navigation and process swaps

### What Chromium does with a session that is allowed to stay

A session survives a cross-process navigation on its own. There is one `RenderFrameDevToolsAgentHost` per FrameTreeNode. On a RenderFrameHost swap, `UpdateFrameHost` moves the host to the new renderer and `DevToolsSession::AttachToAgent` re-attaches with `session_state_cookie_`, so renderer-side domains such as `Accessibility.enable` come back without a call. From `DidStartNavigation` to `DidFinishNavigation` the session holds messages bound for the renderer (`SuspendSendingMessagesToAgent`) and sends them once the navigation finishes. Only in-flight `Runtime.evaluate`, `Runtime.callFunctionOn`, `Runtime.awaitPromise`, `Runtime.runScript`, `Runtime.terminateExecution` and `WebMCP.invokeTool` fail, with "Target closed" (`devtools_session.cc: TerminateOnCrossProcessNavigation`). Browser-side domains (Fetch, Network, Input, Page dialogs) never leave.

### How each system keeps its claim on the tab

- **Codex.** The claim and the session are separate objects. The in-app browser keeps claims in `dotTabClaims` keyed by owner, session and turn (`createTabForBrowserUse`, `ownsDotTab`); the Chrome extension keeps `TAB_LEASES` in `chrome.storage.session` and moves a lease when `chrome.tabs.onReplaced` changes the tab id. A detach of any kind only runs `forgetAttachedTab`, which drops dialogs, frame sessions and the AX snapshot. The next command re-attaches (`ensureAttachedTab`) and retries that one command once (`executeTargetCdp`). A renderer crash loads an error page into the tab and keeps the claim. A new site isn't blocked. The next read or action on the tab names the new origin, and the approval gate (`$M`, `access_browser_origin`) asks the user before it runs.
- **Playwright** keys a page by its target id and ends it only on `Target.detachedFromTarget` for that target. A cross-process navigation keeps the `Frame` object and changes only its id (`FrameManager.frameAttached`). OOPIFs get their own `FrameSession`; the code handles both event orders of a local-to-remote swap and the reverse (`FrameSession._onAttachedToTarget`, `_onFrameDetached` with `reason: 'swap'`). A crash is final ("Page crashed."). Its extension mode, which Chrome does force-detach, keeps `OwnedTab` across detaches, re-attaches on the next URL change, and retries a spurious `target_closed` after 150 ms with a 3 s cooldown (`packages/extension/src/ownedTab.ts`).
- **Puppeteer and chrome-devtools-mcp** attach to the tab target and swap the page session on prerender activation (`CdpPage.#onActivation`, `FrameManager.swapFrameTree`), re-running every enable call on the new session.
- **browser-use 1.0** keeps the owner's claim on the target id in its harness daemon. A detach sets the session slot to `None`; the next command attaches again; a stale session id retries once. A crash records "tab-crashed: ... Call goto_url(url) to reload it" and keeps the claim.
- **BrowserOS** keeps three ids per tab (its own page id, Chromium's tab id, the current target id). Re-attach is lazy on next use, and a capability captured for one target fails with `PageTargetChanged` instead of acting on a replacement.
- **Nanobrowser** holds the claim in `session.hasTab(tabId)`, separate from the `chrome.debugger` attachment. A detach clears per-tab state in one place and re-attaches on the next call, except when the user cancelled the debugger. Refs carry `tabId|sessionId|frameId|loaderId|backendNodeId`, so a new document fails old refs with `STALE_DOCUMENT`.
- **Chrome's actor** doesn't use DevTools. See the actor notes at the end of this section.

The pattern is the same everywhere. The claim lives above the transport, a detach is a cleanup event and not a lease end, and refs carry the document they came from.

### jaal today

`BrowserService` holds the lease, the page session and the request guard together. Its `MayAttachToURL` is origin-bound, so DevTools ends the lease on the first cross-site request in any frame. `PrimaryPageChanged` ends the lease when the page commits on another origin, and the shell then can't act on the tab. PR #185 posts `EndLease` out of the detach loop, and PR #183's shell re-leases the tab.

### Design for jaal

Engine, for the next batch:

1. Both clients' `MayAttachToURL` return true unless the URL is restricted: `is_webui`, `chrome:`, `chrome-untrusted:`, `devtools:`, `chrome-extension:`, `file:`, the Web Store, and jaal's own pages. Allow about:blank, empty URLs, data: and blob:. This mirrors `ExtensionMayAttachToURL` and stops detaches from iframes and redirects. Add `MayAttachToRenderFrameHost` that checks every frame the same way, as the extension debugger does.
2. Keep PR #185's rule that nothing inside `AgentHostClosed` destroys another DevTools client. Post the work to the next task.
3. Re-scope the lease in place when the page commits on another site the thread may use, instead of ending it. Keep the epoch, the page session and the Fetch session. Swap `origin_`, move service-worker guarding with `EndGuardingServiceWorkers(old)` and `BeginGuardingServiceWorkers(new)`, and bump `document_` so old refs fail. `CheckLease` already denies until the guard is `Ready()`. Report the change in the act reply's outcome line (`navigated https://other.example/ (new site)`) and as a lease event so the shell updates the tab's site.
4. Move "may this thread go to this site" into a navigation throttle on the leased tab's main frame, at `WillStartRequest` and `WillRedirectRequest`. `browser_approval_navigation.cc` already holds a throttle for form posts. A blocked site cancels the navigation and the act reply carries the fixed refusal.
5. Renderer crash: keep the lease paused with a `crashed` state instead of ending it, so the shell can offer reload. `PrimaryMainFrameRenderProcessGone` ends it today.

Agent side, now: keep #183's re-lease on a lease that ended because the page left its site. Once item 3 lands, it becomes dead code and should go.

Test: after a lease starts, the page inserts a cross-origin iframe, and a link goes through a cross-site redirect back to the same site. Today both end the lease. After item 1, neither should.

### Chrome's actor

The actor uses no DevTools, so it can't be force-detached. Its claim is on the tab: `ActorTask::AddTab` and `ActorControlledTabState`, a `WebContentsObserver` whose `PrimaryPageChanged` re-applies actor control to each new page, including cross-site commits, BFCache restores and prerender activations. A tool whose frame is swapped mid-action finishes OK (`PageTool::OnRenderFrameHostChanged`: "The RenderFrameHost has been swapped out. This is likely due to a navigation. Finish the invocation successfully as the ToolController will wait on the new page to load if needed."). A deleted frame fails with `kFrameWentAway`, a crash with `kRendererCrashed`, and the task stops only when the tab goes away. BFCache restores and prerender activations wait on `ActorCommitDeferringCondition`. All of this is the same at M156. Chromium main (`259be8bc`, 2026-12-10) fixed a hang in `PageTool::Validate` when a same-process RenderDocument swap happened during validation; the fix observes frame changes in every phase, not only while the tool runs. jaal's crash was the same class of bug.

## Q4. Dialogs

### What Chromium does

- `WebContentsImpl::RunJavaScriptDialog` and `RunBeforeUnloadConfirm` tell every DevTools session that called `Page.enable` (`PageHandler::DidRunJavaScriptDialog`, `DidRunBeforeUnloadConfirm`). They fire `Page.javascriptDialogOpening {url, frameId, message, type, hasBrowserHandler, defaultPrompt}`, with type `alert`, `confirm`, `prompt` or `beforeunload`.
- `Page.handleJavaScriptDialog {accept, promptText}` runs in the browser process, so it answers while the renderer is frozen, and it also closes Chrome's own dialog through `JavaScriptDialogManager::HandleJavaScriptDialog`.
- While the dialog is open, the renderer is blocked inside `alert()`, so an `Input.dispatchMouseEvent` that caused it never returns. That is why jaal's act waits out its 15 s timeout.
- `TabModalDialogManager::RunJavaScriptDialog` (`components/javascript_dialogs/tab_modal_dialog_manager.cc`) auto-accepts an alert and suppresses confirm and prompt in a background tab, but only when no debugger is attached. A leased tab has one, so the dialog opens on a hidden tab the user can't see. beforeunload always goes app-modal.
- `SuppressDifferentOriginSubframeJSDialogs` already blocks dialogs from cross-origin subframes, and a main-frame navigation closes an open dialog (`TabModalDialogManager::DidStartNavigation`).

### How each system handles them

| System | When a dialog opens mid-action | How the model sees it | Answer | Defaults |
|---|---|---|---|---|
| Codex | Races the action against `Page.javascriptDialogOpening` (`su()`); fails it with "Browser action "click" interrupted by JavaScript confirm: ... The action may already have taken effect; do not retry it." | The snapshot becomes a fake modal tree: `alertdialog "<host> says"`, the message, a `Response` textbox for prompts, and Cancel/OK (Stay/Leave) buttons with their own indexes | Click those indexes, or `tab.getJsDialog()` then accept or dismiss; waits up to 60 s for `javascriptDialogClosed` | beforeunload accepted at once (`allowBeforeUnload`). Every other CDP method fails while a dialog is open (`throwIfJsDialogBlocksMethod`) |
| Playwright MCP | Every tab tool races the action against a new "modal state" and returns at once (`tool.ts: defineTabTool`) | `### Modal state` / `- ["confirm" dialog with message "Delete?"]: can be handled by browser_handle_dialog`; no snapshot while open | `browser_handle_dialog {accept, promptText}`, then the normal wait and diff | Other tools refused: `Tool "browser_click" does not handle the modal state`. Playwright core with no listener accepts beforeunload and dismisses the rest |
| chrome-devtools-mcp | Aborts the action: "Action interrupted by a dialog"; reply says "The element was clicked and it opened a dialog." | `# Open dialog` / `confirm: Delete? ... Call handle_dialog` on every reply | `handle_dialog {action, promptText}` | Input tools declare `blockedByDialog`. `navigate_page` accepts beforeunload by default |
| BrowserOS | `tokio::select!` against the dialog signal, polled every 25 ms (`mcp/src/tools/act.rs`) | `[page 7 dialog open] confirm: "Leave site?" - use act kind="dialog_accept" or "dialog_dismiss"` on every result | `dialog_accept`, `dialog_dismiss` | Alerts auto-accepted and noted. Neo closes unanswered dialogs after 250 ms: dismiss, but accept beforeunload |
| Nanobrowser | Races each step; if the press opened the dialog, holds back the mouse release and sends it after the dialog closes | Pending modal printed with every page state | `handle_dialog {accept, promptText}`; accepting a prompt is a user step | Every action fails `MODAL_PENDING` while open |
| browser-use 1.0 | Polls for a dialog every 250 ms during held calls; a 2 s probe when one is known | "A JavaScript confirm is open ('...'): the page is frozen until it is handled." | `Page.handleJavaScriptDialog` | Its `bu` mode accepts every dialog and prints `[dialog confirm] "msg" (accepted)` |

Chrome's actor decides instead of asking. `JavaScriptDialogInterceptor` (`chrome/browser/actor/javascript_dialog_interceptor.cc`) replaces the tab's `JavaScriptDialogManager` while a task controls it. It accepts an alert and dismisses confirm and prompt at once, "rather than auto-accepting a potentially destructive confirmation", so the renderer never blocks. It records type and message (50 dialogs, 16 KiB each) for the main frame and same-origin subframes, and attaches them to the action's receipt. Cross-origin and sandboxed subframe dialogs are dismissed without a record, so they can't put text into the receipt. beforeunload isn't intercepted. This interceptor isn't in M156; it landed on 2026-11-18 behind `kActorInterceptJavaScriptDialogs`, which is off by default and turned on by field trial. At M156 nothing answers a dialog, so an action that opens one most likely runs into the 30 s page tool timeout (an inference from the code; not run). Brave doesn't turn the feature on either, and reports "Error: action failed".

Every system that lets the model answer converged on five rules. End the action as soon as the dialog opens, without waiting for the stuck input. Name the dialog in that reply. Refuse other actions while it is open. Offer one answer with accept and text. Accept beforeunload on the agent's own navigations.

### Design for jaal

Items 1 to 5 are in #185 as of `0216a739`.

Engine (needs an ABI addition: the `dialog` action and a `dialog` field in replies):

1. Send `Page.enable` on the page session at lease start, internal only. Handle `Page.javascriptDialogOpening` and `Page.javascriptDialogClosed` in `DispatchProtocolMessage`, and keep the open dialog's type, message, default text and frame origin.
2. When a dialog opens during a batch, `FinishBatch("dialog")` at once with the dialog in the result, and say the action may already have taken effect, as Codex does. `Send` allows one command in flight (`CHECK(!protocol_reply_)`). It needs a map from command id to reply, or a way to orphan the stuck input reply so its late answer is dropped.
3. A new act action `{type: "dialog", accept, text?}` sends `Page.handleJavaScriptDialog`, then settles and diffs as usual.
4. While a dialog is open, every other action stops with `dialog_open`, and the snapshot is one line, for example `dialog confirm "Delete this item?" (shop.example)`. The text comes from the page, so it goes inside the nonce markers.
5. Accept beforeunload when the navigation is the agent's own `open`, back or forward. When a lease ends or pauses with a dialog open on a tab the user can't see, dismiss it so the tab isn't left frozen. On a visible tab, leave it to the user.
6. Accepting a confirm can lead to a write. The request guard still holds the POST that follows, so approvals need nothing new.

Agent side, now: until the engine batch lands, map the act timeout to "The page may be showing a dialog. Ask the user to close it." Afterwards, print the dialog line and expose the `dialog` action in `act` and in `run`.

## Q2. Settle: when an action counts as done

### How each system decides

| System | After the input, it waits for | Constants |
|---|---|---|
| Codex (`Zh.capture`, `pollForNavigation`, `pollForFirstPaint`, `pollForAXQuiet`) | The action returns `{}` at once; the wait happens when the model next reads the page. A navigation start, commit, first paint (`Page.lifecycleEvent`), then no `Accessibility.nodesUpdated` or `loadComplete` for a quiet window. Up to 3 captures, plus one recapture after 100 ms when the AX tree is much smaller than the DOM. Network idle only when the model asks | 25 ms to see a navigation start, 5 s commit, 5 s paint, quiet 50 ms after a navigation and 100 ms otherwise, polled every 25 ms, 750 ms cap. A click's load wait: 250 ms to start, 3 s cap; goto and back 10 s |
| Chrome's actor | `ObservationDelayController`: page stability (renderer-side monitor), load, script tools, a visual-state update, then extra time if no LCP yet | At M156: at least 1 s, 4 s for page stability, 1 s for the first paint and 1 s for each later one, 10 s overall, 30 s per tool, 600 ms before Enter. M160 lowers the minimum and paint waits to 500 ms and adds +1 s without LCP |
| BrowserOS (`core/src/settle.rs: wait_for_action_settle`) | A MutationObserver counter in an isolated world unchanged across one interval, and the page showing. A main-frame document after the mark raises the deadline. No network, AX, load or paint wait | 100 ms quiet, 600 ms budget, 1.5 s after a navigation, 150 ms for a back or forward to start |
| chrome-devtools-mcp (`WaitForHelper`) | Did a navigation start? If so, wait for it. Then a MutationObserver on `body` is quiet | 100 ms to see a navigation start, 3 s for it, 100 ms DOM quiet, 3 s cap |
| Playwright MCP (`utils.ts: waitForCompletion`) | Fixed wait, then every request the action started (document, script, xhr, fetch to the end of the body; others to headers), or `load` if it navigated, then the fixed wait again. No DOM quiet | 500 ms, 5 s request cap, 10 s load cap |
| Playwright core | Before input: visible, enabled, same box in two animation frames, receives events; retries at 0, 20, 100, 100, 500 ms. After: navigations the action started commit | none of its own after commit |
| Nanobrowser (`interaction/evidence.ts: settle`) | Document, XHR and fetch requests through `Network.*` and a mutation probe in the target's block. Stops when two polls match with no request in flight, or on a new document, dialog or tab | 100 ms poll, 1.5 s cap, 5 s for a new document, 400 ms more to call weak evidence "volatile" |
| browser-use 1.0 (`ax.py: AxHelpers.settle`) | DOM quiet from a MutationObserver in the document and same-origin iframes, plus no request younger than 1.5 s in flight (WebSocket, EventSource, media and pings ignored) | 80 ms quiet, 800 ms cap, 3 s while the document is still loading |
| Stagehand (`waitForDomNetworkQuiet`) | Network quiet on the main frame's session, run before `act` takes its snapshot rather than after the action | 500 ms quiet, 5 s cap, requests older than 2 s forced done |
| agent-browser (`settle_after_input`, `observe.rs`) | One animation frame plus a macrotask; with `--observe`, the requests the command started (XHR, Fetch, Script, Document) | 400 ms input cap; 100 ms network grace, 1.5 s cap |
| Lightpanda | Network idle when the action queued a navigation; otherwise up to 1 s watching for a late popup | 500 ms idle hold, 10 s cap |

Two lessons stand out. Fixed waits cost every action (Playwright's floor is 1 s with any network). And nobody refetches the whole accessibility tree to decide that a page is quiet; they count mutations or AX events and read the tree once.

Codex uses AX events as its quiet signal, but Blink's `Accessibility.nodesUpdated` is coarse: `inspector_accessibility_agent.cc` sends at most one batch per 250 ms (`kNodeSyncThrottlePeriod`), and only for nodes the client already fetched. A 50 or 100 ms quiet window can end between two batches (an inference from the two constants; not observed). A mutation counter has no throttle.

### jaal today

The engine waits 120 ms and for `IsLoading()` to turn false. The tool layer (`ai/browser-tools.ts: sampleTab`) then fetches the whole tree every 100 ms until two samples differ by under 1%, with a 5 s cap. Nothing watches the network. PR #183 added `wait {text}`.

### Design for jaal

Engine, one settle in `BrowserService`, all in the browser process, never reading the tree to decide:

1. Mark the document and the time before the input.
2. Navigation. If a main-frame cross-document navigation starts within 150 ms of the last input event, wait for it to commit (5 s cap), then for `WebContentsObserver::DOMContentLoaded` on the new document (1.5 s cap). Don't wait for `load`.
3. Network. Enable `Network` on the page session, internal only. Track requests of type Document, XHR, Fetch and Script that start between the input and 150 ms after it, until `loadingFinished` or `loadingFailed`, with a 2 s cap. Requests already in flight, WebSockets and EventSource don't count. This is the rule docs/ai.md already states.
4. DOM quiet. Install a MutationObserver on `documentElement` (subtree, childList, attributes, characterData) in `ISOLATED_WORLD_ID_CHROME_INTERNAL`, where `kReadControls` already runs, and read its counter every 50 ms. Quiet means no change across 100 ms. It misses changes inside iframes and shadow roots, as BrowserOS notes; the network rule covers most of those.
5. Paint. One `RenderFrameHost::InsertVisualStateCallback` at the end, so the tree read afterwards matches a drawn frame.
6. Budgets: 600 ms when nothing navigated, 5 s hard. The reply says `settled 340 ms`, or `settled: false` with what is pending ("2 requests loading").
7. Stop early on a dialog (Q4), a new tab (Q5) or the lease ending.

Agent side: keep `wait {text}` for late content, as BrowserOS tells its model to ("wait for text on something you expect, not a bare time wait"). Drop `sampleTab`'s full-tree sampling once the engine settle lands.

## Q5. Tabs and popups the page opens, and back and forward

### How each system handles them

- **Codex.** Page-opened tabs join the agent's set without a message; the model sees them in `browser.tabs.list()`. The in-app browser's `setWindowOpenHandler` adopts the child WebContents into the same conversation, to the right of the opener, and it inherits the browser-use state. The Chrome extension's `handleCreatedNavigationTarget` leases the child tab to the same session only if the source lease belongs to the current turn, records `openerTabId`, and adds it to the agent's tab group. Its popup interceptor replaces `window.open` and `target=_blank` clicks in agent tabs with a background tab that is claimed before it navigates, and cuts `window.opener`. Back and forward read `Page.getNavigationHistory`, ask for the destination origin, then call `Page.navigateToHistoryEntry`.
- **Playwright core** gets a popup as a new page target with `openerId`, paused until its session is set up (`waitForDebuggerOnStart`), so routes and init scripts apply to its first request. **Playwright MCP** adds it as a tab but keeps the current tab; the reply's `### Open tabs` lists it. Its extension mode claims a new tab for the same client when `openerTabId` belongs to that client (`tabRegistry.ts: _onTabCreated`).
- **chrome-devtools-mcp** collects popups during the action and lists them under `## Opened pages` in that reply. The selected page doesn't change.
- **Nanobrowser** adopts the tab on `webNavigation.onCreatedNavigationTarget` when the URL passes the policy of every session holding the opener. Otherwise it closes the tab at once and warns that "its first request may already have been sent". The settle ends and the receipt prints `new tab: <id> "<url>"`.
- **BrowserOS.** The desktop MCP doesn't adopt page-opened tabs and refuses popup windows (`page_out_of_scope`). Neo follows openers up to 16 hops ("A popup an agent's tab opened is the agent's too").
- **browser-use 1.0** gives a popup to its opener's owner without moving the current tab and without a line in the reply. **Stagehand** acts on Chrome's active tab, so a focused popup silently becomes the page. **agent-browser** follows a new tab only when the agent's own click or key opened it, and says `New tab t3 opened in the background. Switch to it with tab t3.`, carrying only the tab id, "never a URL or title, because those are page-controlled text".
- **Lightpanda** switches the tool session to the newest popup and says "Opened a new window; tools now act on it."
- **Chrome's actor, and Brave on top of it**, keep one task tab. A popup isn't added and the model isn't told.
- **Back and forward.** Playwright MCP has `browser_navigate_back` (`waitUntil: 'commit'`); chrome-devtools-mcp folds back, forward and reload into `navigate_page`; Nanobrowser checks the target history entry against policy before `goBack` and checks again at commit because a BFCache restore sends no request.

### What Chromium offers

`WebContentsObserver::DidOpenRequestedURL(new_contents, source_render_frame_host, url, referrer, disposition, transition, started_from_context_menu, renderer_initiated)` fires on the source tab from both `WebContentsImpl::CreateNewWindow` (window.open) and `WebContentsImpl::OpenURL` when a link opens in another tab. It fires for `noopener` links too, where `GetOpener()` is null, and `target=_blank` links are `noopener` by default.

### jaal today

PR #183's shell first guessed the opener from the tab's place in the strip (`popups.rs: agent_opener`). The Dec 11 run showed that fails, because agent tabs move to the top of the strip, so #183 now adopts a new tab only when exactly one agent tab is in the middle of an act. Back and forward go through the shell's tab navigation.

### Design for jaal

Engine:

1. `BrowserService` overrides `DidOpenRequestedURL`. It marks the new contents with user data `{opener tab, lease epoch, during_action}`, and `engine.cc` adds an `opener` field to `JAAL_EVENT_TAB_INSERTED`. This replaces the strip-index guess.
2. A new tab during an act ends the settle, and the reply says `opened tab <id>`. The URL is page-controlled, so if the reply carries it, it goes inside the nonce markers. The current tab doesn't change.
3. The new tab gets its own lease and request guard. Its first request can go out before the guard is ready, as Nanobrowser warns. Writes need a body and a user approval, so the window is small, but the reply should say the tab loaded before jaal guarded it.

Agent side: keep #183's adoption and the `opened` list, keyed on the engine's `opener` once it exists. Back and forward stay in the shell; the site check in `PrimaryPageChanged` covers BFCache restores, and beforeunload on the agent's own back or forward is accepted (Q4).

## Q3. Hover, and the move before a click

### How each system clicks

Everyone that drives Chromium sends real input through `Input.dispatchMouseEvent` on the top-level session, or browser-side input in the actor's case. Nobody fires synthetic JS events for clicks. Chromium routes the event to whatever widget is under the point, including an out-of-process iframe (`InputHandler::HandleMouseEvent` calls `GetRenderWidgetHostAtPointAsynchronously`).

- **Codex** moves its drawn cursor to the point (waiting up to 1.5 s for it to arrive), sends `mouseMoved`, then press and release (`clickPoint`). Before that it hit-tests with `elementFromPoint` through open shadow roots and through every ancestor iframe's owner element. If the target is covered, it scrolls it to the center and polls every 25 ms for up to 500 ms until two boxes agree within 0.5 px. A plain left click that stays covered falls back to `element.click()` with a user gesture. Hover is a coordinate move (`tab.cua.move`), not an AX action.
- **Chrome's actor** sends real input in the renderer (`WebWidget::HandleInputEvent`), with a mouse move first when `kGlicActorMoveBeforeClick` is on (on by default at M156, `chrome_features.cc:505`; 5 ms before the press, 5 ms between press and release, `click_dispatcher.cc`). It finds a point to click by hit-testing the target's box and, when something else is on top, excluding that element's bounds and trying again, up to 1000 times (`tool_utils.cc`, `kGlicActorIterativeInteractionPointDiscovery`). A covered or offscreen target gets a typed result code. Hover is its own tool (`mouse_move_tool.cc`).
- **Playwright** sends move, press and release for every click (`server/input.ts: Mouse.click`, with `forClick: true` on the move). Before the input it checks what is under the point in the element's frame and in each parent iframe (`expectHitTarget`, `_checkFrameIsHitTarget`). During the input, capture-phase listeners re-check the first trusted event; if a layout shift moved the target away, it cancels the event and retries (`setupHitTargetInterceptor`). Retries scroll with alternating alignments to get out from under sticky headers. `hover` runs the same pipeline with only the move.
- **Puppeteer and chrome-devtools-mcp** move then press, and check coverage once with `elementFromPoint` ("Node is covered by <desc> at the click point"), but skip the check inside child frames. `hover` is a tool.
- **Nanobrowser** arms in-page guards in the target frame and every ancestor, sends the move, re-checks that the target is "still what was judged", then presses. A press that landed on something else is `INTERCEPTED` ("the click was cancelled before it reached the page... retrying is safe"). Before dispatch, `DOM.getNodeForLocation` runs up the frame chain and names the cover: `OBSCURED: <target> is covered by <element>`.
- **agent-browser** moves before every click and refuses a covered point. It runs `DOM.getNodeForLocation` at the exact point in the session that owns the node and accepts only the target, a descendant, a label for it, or the `<iframe>` that holds it: "Element '<ref>' is covered by <tag> at its click point, so the input would land on that element instead. Dismiss or interact with the covering element first (it is often a dialog, banner, or sticky header)." (`click_point.rs`). **Stagehand** moves first but, when every point it tries is covered, logs a warning and clicks the center anyway.
- **browser-use 1.0** sends no move, on purpose. Its `_click_at` docstring says a background tab in headless Chrome answers `mouseMoved` only after about 5 s, and that hover styles still apply on press. When the target is covered, it scrolls it to the center, tries once more, then names the cover and fails: `Target covered by [id] role "name"; nothing was clicked`.
- **Lightpanda** moves before every click and has `hover`. It sends trusted events from its own engine straight to the element, with no hit test.

### jaal today

PR #185 sends `mouseMoved` before every click, checks the hit again after the move (an overlay can appear on hover), and adds a `hover` action. The hit test refuses any point that lands outside the main frame.

### Design for jaal

Engine: #185 covers the core. Three additions, in order of value:

1. Name the cover. When the hit test returns another node, say what it is (`target_obscured: covered by dialog "Cookie settings"`), so the model can close it instead of taking a screenshot. Nanobrowser and Playwright both do this.
2. On `target_obscured` from a sticky header, scroll the target to the center and test once more before giving up, as Playwright and Puppeteer do.
3. Hold the release when the press opens a dialog (Q4). Done in #185.

Check: jaal's agent tabs are often hidden. If a `mouseMoved` on a hidden tab is as slow in jaal as browser-use found in headless Chrome, the act timing will show it; a slow move should fall back to sending the press without it.

Agent side: nothing new.

## Q6. Frames, including out-of-process ones

### What Chromium gives a DevTools client

- `Accessibility.getFullAXTree` walks from the root of the frame's AX cache (`inspector_accessibility_agent.cc: WalkAXNodesToDepth`). Iframes in the same process share that renderer; whether their content shows up inside the main frame's tree should be checked with a fixture. An out-of-process iframe shows up as an `Iframe` node with nothing under it.
- To read an OOPIF, a client calls `Target.setAutoAttach {autoAttach: true, flatten: true}` on the page session. Each OOPIF then attaches as a child session that the same client addresses with `sessionId`. jaal's in-process client can do this; it needs `Target.setAutoAttach` on its internal allow-list and a session id on each `Send`.
- Input needs no child session. A point in main-frame viewport coordinates goes to the OOPIF under it. A box read from the child session is relative to the child's viewport, so the client adds the iframe's offset, as Playwright's `FrameSession._getContentQuads` plus `_framePosition` does.

### How each system handles frames

- **Codex** builds one merged tree. It calls `Target.setAutoAttach {autoAttach: true, flatten: true, filter: [{type: "iframe"}]}` on every tab, initializes each OOPIF session, and for every frame found by `DOMSnapshot.captureSnapshot` calls `Accessibility.getFullAXTree {frameId}` on that frame's session, linking it to its owner with `DOM.getFrameOwner`. Same-process frames are read on the parent's session by `frameId`. A frame that fails adds a line such as `Iframe <id> accessibility unavailable: traversal deadline exceeded` (1 s for all frames, 500 ms per frame). Refs are plain numbers mapped to `{frameId, loaderId, session, backendNodeId}`. Typing goes to the frame's own session; file uploads into OOPIFs are refused. Approvals check the top-level URL only; the per-frame-origin approval reported from 26.1201 isn't in 26.1029.
- **Chrome's actor** reads Chrome's annotated page content (`GetAIPageContent`), where each frame has a document identifier, so a target is `{document_identifier, content_node_id}`. Hit tests and input run in the target frame's local root. The Dec 10 doc found cross-site frames blanked in the M156 content; that wasn't re-checked.
- **Playwright** snapshots each frame in its own context and splices the child in under the iframe node (`ariaSnapshotWithBaseURIForFrame`, `mergeIframeChildren`). Refs carry the frame: `e12` is in the main frame and `f3e7` is element 7 in frame 3. The main frame gets a new sequence when it navigates, so old refs can't resolve in a new document. Cross-origin frames are read and driven like any other.
- **chrome-devtools-mcp** calls `getFullAXTree` per frame on that frame's session and nests the result. Its uid doesn't encode the frame; the stable key is `loaderId_backendNodeId`, and resolving fails once the frame's loader changes.
- **Nanobrowser** reads each frame's tree on its own session, with limits (20 frames, depth 5, at least 10 px, ad frames skipped). It lists frames it didn't read and why ("degrade loudly"). Refs carry `tabId|sessionId|frameId|loaderId|backendNodeId`. The hit test converts the point frame by frame up to the top. Typing goes to the root session after focusing the target in its frame.
- **BrowserOS** inlines frames with per-frame coverage and climbs recorded parents for a child session; an OOPIF that re-attached waits for a new capture "rather than lending its node ids to another process".
- **Stagehand** prefixes each id with a frame ordinal (`2-57` is node 57 in frame 2) and keeps the ordinal across a root-frame swap so old ids still parse. **agent-browser** inlines frames to depth 4 and invalidates a ref whose frame's document changed instead of retargeting it. **browser-use 1.0** calls `getFullAXTree {frameId}` on the tab's own session, so out-of-process frames fail and are left out; its prompt points the model at a manual attach for them.
- **Lightpanda** shows an iframe as one line with its URL and never reads inside.

### jaal today

The engine reads the main frame's tree only. `NextAction` refuses `Iframe` targets, and `CheckHit` refuses a hit whose `frameId` isn't the main frame. docs/ai.md promises same-process frames and one `frame` line per cross-origin frame; the second half is true, the first isn't yet.

### Design for jaal

Engine, in two steps:

1. **Same-process frames.** Check what `getFullAXTree` returns for a same-origin iframe. If its nodes are already there, let the hit test accept a hit in a same-process child frame whose node is the target, and resolve boxes as today. If they aren't, call `getFullAXTree {frameId}` per same-process frame and splice the result under the iframe node.
2. **Out-of-process frames.** `Target.setAutoAttach {flatten: true}` on the page session; each child session gets `Accessibility.enable`, and the snapshot splices each frame under its iframe node, up to 20 frames. Refs stay opaque to the model (jaal's `e<n>` never repeats), and the engine keeps `{session, frame, document, backend node}` behind each one. Read boxes on the child session and add the iframe's offset; send input on the page session. A frame on another site needs its own approval and its own request guard target before its content is shown. Until then it stays one line: `frame "Payment" (pay.example) not read: other site`.

Agent side: print a frame's lines indented under its `frame` line, and say which frames weren't read and why.

## Q7. Data leaving through URLs the model writes

### The attack

An injected page tells the agent to open `https://evil.example/?d=<secret>`, or plants a link or a GET form that carries data in its query. Trail of Bits' Comet exploits all left through GET requests. jaal's approvals hold requests that carry a body to the page's own site, so a GET to any site passes without a prompt.

### How each system restricts it

- **Codex** gates every navigation and every read or action by origin, and filters all of the tab's requests with a pushed-in network policy. It has no URL provenance and no GET-form rule. Details below, since jaal will follow it.
- **Chrome's actor** gates origins, not URLs. `MayActOnUrlBlockReason` (`site_policy.h`) refuses external protocols, IP addresses, lookalike domains, Safe Browsing and server blocklists, error pages and policy-blocked hosts. A new main-frame origin needs a server grant or a `NavigationConfirmationRequest` to the user. Origins the model names are pre-approved behind `kGlicAllowImplicitToolOriginGrants`, which is on by default at M156 (`actor_features.cc:58`), off at M160 and removed on main (`acef8e00`: "now gets origin grants from the server"); Brave turns that path back on for every navigate. On main, `sensitive_data_taint.cc` (`9ffbd838`, 12-07) marks a document after the agent fills a password, OTP, card or personal data, and blocks model-written script that can reach it. Back or forward to a history entry the task never visited fails (`009e7e04`). Subframe navigations aren't gated ("Subframes are not gated currently").
- **Firefox Smart Window** has the most exact design found. `SecurityProperties` keeps two sticky flags per conversation, `privateData` and `untrustedInput`, that never clear once set. Reading a page sets both; reading tabs or history sets private data. When both are set, a fetch of a URL the user didn't mention and that isn't open in a tab is denied as "a potential exfiltration channel" (`GetPageContent.isContentAllowed`), except search-result URLs fetched without the user's identity. Links the model writes that aren't in the conversation's `seenUrls` ledger lose their link and show the full URL, because "Language models can hallucinate URLs and can be forced by untrusted content to generate URLs." Its gap: `run_search` always passes, so a model-written query is a GET to the search engine.
- **Nanobrowser** uses domain allow and deny lists, enforced at four layers: before `navigate`, on page-opened tabs, with `Fetch` on main-frame document requests including redirects, and at commit for BFCache restores. It has no URL provenance. Enter or a click that submits a non-search form counts as a submit and asks the user, GET or POST.
- **agent-browser and Stagehand** are the only libraries that also block subresource requests to hosts off the list, which is what stops a model-written `fetch()` or `<img src>` from carrying data out. agent-browser fails them through `Fetch` on every session and patches `WebSocket`, `EventSource`, `sendBeacon` and `RTCPeerConnection` in an init script; Stagehand installs `declarativeNetRequest` rules over every resource type. browser-use 1.0 and Nanobrowser filter only top-level documents, and browser-use's guard says so: "a guard for an aligned model, not a sandbox". jaal's model can't run page script (the allow-list has no `Runtime` method), so this path is closed as long as that holds.
- **Secrets in strings.** browser-use 1.0 refuses any CDP call whose parameters contain a `<secret>name</secret>` placeholder ("Nothing was sent") and types secrets only on a matching domain. Stagehand substitutes `%name%` into every action argument with no domain check. Nanobrowser drops the query string from request URLs it prints in receipts, so a masked value placed in a query doesn't come back to the model.
- **Playwright MCP and chrome-devtools-mcp** offer origin lists and say in their docs they are not a security boundary. Neither checks where a URL came from or what its query carries.
- **Lightpanda** substitutes `$LP_*` secrets into every string argument of every tool, so `goto {"url": "...?k=$LP_PASSWORD"}` would send the secret off-site (inference from `marshal.zig: substituteStringArgs`; no test covers it).
- **Brave** accepts only `https://` URLs (`navigation_tool.cc`). It pre-approves the origin of every navigate the model writes (`ContentAgentToolProvider::GrantNavigateOrigins` → `OriginGatingChecker::AllowNavigationTo`), so there is no provenance check. Its containment is where the agent browses: a separate "AI browsing" profile with none of the user's cookies, history or passwords. Its server also runs an alignment check on every tool call, URL included, and a `false` blocks the call until the user answers.
- **BrowserOS** doesn't restrict model-written URLs. Its README says so of read-only runs: "A GET can sign out, unsubscribe, use a one-time link or mark something read."
- **OpenAI** (confirmed in its Jan 2026 post, [AI agent link safety](https://openai.com/index/ai-agent-link-safety)): before an automatic fetch, it checks whether an independent public crawler with no user data has already seen that exact URL. If not, the agent is told to try another site, or the user clicks through a warning that the link "may include information from the conversation". Its Chrome extension asks per hostname. Whether the crawler check runs inside the extension is unknown.
- **Anthropic's Claude in Chrome** (confirmed from its safety page): blocked categories, a prompt before financial sites, and admin allow and block lists. Nothing public on URL provenance.
- **Perplexity Comet**: content screening (BrowseSafe) and confirmations for logins and purchases are confirmed. Restrictions on model-written URLs are unknown. CometJacking (Akamai, reported) put the injection in a Comet URL's query and sent data out base64-encoded.
- **Dia** still doesn't act on pages, so the question doesn't arise.

### Codex in detail

The developer chose Codex's approach for jaal, so here it is step by step. Files are in `ChatGPT.app/Contents/Resources`: `browser-service.mjs` and `browser-client.mjs` in `plugins/openai-bundled/plugins/browser/scripts`, and the Electron main process in `app.asar/.vite/build/early-bootstrap-45-*.js` and `early-bootstrap-339-*.js`. The Chrome extension is `background.js`. Line numbers are in copies pretty-printed with prettier 3, and short names such as `wR` are the minifier's.

1. **Every agent navigation asks for egress first.** `navigate_tab_url` (`browser-service.mjs:44227`), reload, back and forward (`:42681`, `:42695`) call `acquireAuthority().triggerNetworkEgress(url).assert()` before sending `Page.navigate` or `Page.navigateToHistoryEntry`. Back and forward read the history entry first, so the gate sees the destination URL.
2. **The egress gates, in order** (`triggerNetworkEgress`, `:33269`; `assert`, `:33419`). Policy gates run in parallel, and then approvals run one at a time.
   - `hostUrl`: the host app's own URL check. A failure is `browser_navigation_blocked`.
   - `urlPolicy` (`wR`, `:2933`): only `http:`, `https:` or exactly `about:blank`. Otherwise it fails with `navigation_url_policy_blocked`: "The requested URL protocol is not allowed. Allowed protocols: "http:", "https:"." or "The requested URL is invalid."
   - `originPolicy`: enterprise and config domain lists, failing as `enterprise_policy_blocked`.
   - `originApproval` (`$M`, `:32914`): a saved decision for the origin, or a prompt "Allow <browser> to access <origin>?" (tool name `access_browser_origin`). An allow is saved with `persist: "always"`. An optional auto-reviewer model can answer instead (`HM`, `:32977`).
3. **Reads and actions are gated on the tab's current origin.** Every tool body starts with `acquireAuthority()` on the tab's URL: `observeContent(url)` for a snapshot (`tab_ax_get_state`, `:48364`), `actInFrame(url)` for input and dialogs. Those two also run the `siteStatus` gate (`nO` to `Q0.checkUrl`, `:33775`), which asks OpenAI's backend for a site-safety verdict (`site_status_blocked`, `site_status_unavailable`). So a click that lands on a new site isn't stopped. The page commits, and the agent's next read or action there waits for the user to approve that origin.
4. **The page's own navigations get a scheme check in the browser.** In the in-app browser, once the agent touches a page, `activateBrowserUseNavigationRestriction` (`early-bootstrap-45:11500`) turns on handlers for `will-frame-navigate`, `will-navigate`, `will-redirect` and `setWindowOpenHandler`. They cancel any URL that isn't http, https or exactly about:blank (`V$E`, `early-bootstrap-339:56735`), except `data:`, `about:blank` and `about:srcdoc` subframes. The agent then gets a synthetic `Page.navigationBlocked` event (`emitBrowserUseNavigationBlockedEvent`, `early-bootstrap-45:121123`). Cross-origin http(s) is allowed here; the origin approval in step 3 covers it.
5. **A network policy filters every request in the tab.** On every attach the service sends `readNetworkPolicy()`: to the in-app browser through `webContents.attachBrowserUseNetworkPolicy` (`early-bootstrap-45:120673`), and to Chrome as `declarativeNetRequest.updateSessionRules` (`background.js:44303`). `IF()` (`browser-service.mjs:56562`) builds it from Codex's sandbox config: denied domains and origins, an allow-list when only managed domains are allowed or the network is off, and per-origin `browser_use.origins` settings from `~/.codex` and managed requirements. `wk()` (`:3939`) is the matching check. It covers subresources, so a `fetch()` or `<img>` to a denied host fails too.
6. **Nothing the model sends can name a URL without a gate.** Raw CDP blocks `Page.navigate` and `Page.navigateToHistoryEntry` and points at the checked tool ("Use tab.goto(url) instead."). The URLs inside `Fetch.continueRequest {url}`, `Location` headers in `Fetch.fulfillRequest` and `continueResponse`, and cookie setters are pulled out (`gL`, `:48807`), and each one goes through `useCdp(url)` with its own origin approval.
7. **Downloads.** Document responses pause at `Fetch.enable {requestStage: "Response", resourceType: "Document"}` (`Qh`, `:48433`). A navigation that turns into a download without a download the agent asked for fails with `BlockedByClient`, and download sources need egress approval.
8. **Credentials.** While the browser fills a saved login (`browserAuth`), a request interceptor at priority 100 rejects the submission if the request's origin or scheme, or an iframe's origin, isn't the expected one (`:37415`, schema at `:2620`). Only credentials get this check.
9. **Every decision is logged** as the telemetry event `codex.browser_use.security_check` (`:32631`), and every `assert()` as `codex.browser_use.authority_acquisition` (`logDecision`, `:33512`). Refusals use the fixed table in Q8.

What it leaves open: once the user approves an origin, the model can put anything in a URL to it, including a query full of data. Approvals are per origin and saved for good, so the exposure is any site the user has ever approved. Codex has no URL provenance, no query check and no GET-form rule (searched for `provenance`, `exfil`, GET forms, and URL length or query checks).

### Design for jaal

The developer's decision: follow Codex, and build it later, after Q1, Q4, Q2 and Q5. Mapped to jaal:

Engine:

1. **Egress before every agent navigation.** `open`, back, forward and reload check the destination before they send it. Back and forward read the history entry's URL first. The checks run in Codex's order, and each returns one of the fixed refusals (Q8):
   - the scheme is http, https or exactly about:blank;
   - jaal's own pages and restricted URLs are refused (the same list as `MayAttachToURL` in Q1);
   - the policy lists allow the site;
   - the thread has an approval for the origin.
2. **Approval per origin, saved.** "Allow jaal to use <origin>?" with allow-always, kept per profile, and read by both the egress check and the read and act check. This replaces the per-lease site in `CheckLease`. The lease follows the page (Q1 item 3), and the approval decides whether the agent may read or act there.
3. **Reads and acts check the tab's current origin.** `snapshot`, `act` and `run` refuse, or wait for the prompt, when the tab is on an origin without an approval. A click that leaves the site commits; the next call asks. This is the same point where Q1's re-scoping happens.
4. **A scheme check on the page's own navigations**, as a navigation throttle on the leased tab's frames (`WillStartRequest`, `WillRedirectRequest`; `browser_approval_navigation.cc` already holds one). Cancel anything that isn't http, https or about:blank, allow `data:`, `about:blank` and `about:srcdoc` subframes, and report `navigation blocked: <scheme>` in the act reply.
5. **A per-lease network policy for every request.** Deny and allow lists for all resource types, including subframes, workers and beacons, applied when the lease starts. In Chromium terms that is a `URLLoaderThrottle` the content browser client adds for leased tabs, or extra Fetch patterns on the request guard's session. The throttle doesn't need DevTools and covers service workers without per-origin guarding, so it is the better fit.
6. **The model can't name a URL around the gates.** Already true: the model can't send CDP at all, and the page session's allow-list (`kMethods`) has no `Page.navigate` and no `Runtime` method. Keep it that way when Q4, Q2 and Q6 add methods.
7. **Downloads** need the agent to have asked for a download; otherwise a navigation that turns into one fails. **Vault fills** check the submit request's origin and scheme, as Codex's `browserAuth` interceptor does.
8. **Log every gate decision** to the run's receipt: the check, the origin, the outcome and the reason.

Agent side: the approval prompt and the saved-approvals list in settings, and the fixed refusal text in tool results.

Not adopted: Firefox's taint flags and URL ledger, and Nanobrowser's check on form submits. If jaal later wants to close the gap Codex leaves, the place to add them is the egress check from item 1.

## Q8. Approvals, the CDP allow-list, the audit log, and fixed errors

### How each system does it

- **Codex** asks for an "authority" before each tool runs (`acquireAuthority()...assert()`): `triggerNetworkEgress`, `actInFrame`, `observeContent`, `readBrowsingHistory`, `uploadFiles`, `downloadFiles`, `useCdp`, `useWebMcp`. Each runs policy gates in parallel and then approval prompts one at a time (`Allow <browser> to access <origin>?`), or an optional "guardian" model answers instead. Raw CDP (`tab_cdp_call`, off unless `full_cdp_access_enabled`) allows 22 domains, removes five whole domains and 26 methods, always blocks `Page.navigate`, `Page.navigateToHistoryEntry` and five more, blocks some methods by parameter, and redirects to the checked tool ("Use tab.goto(url) instead."). The Electron host checks again: `Target.*` refused except `setAutoAttach` with `flatten`, `Input.*` limited to three methods. Every gate decision goes to telemetry as `codex.browser_use.security_check`; `browser_management_get_audit_trail` returns before and after snapshots of bookmarks and tabs the agent changed. The 16 refusals carry a reason, a source and a retryable flag. A non-retryable one ends with "The agent must not attempt to achieve the same outcome via workaround, indirect execution, raw CDP or browser commands, alternate browser surfaces, or policy circumvention. Proceed only with a materially safer alternative that does not require this blocked browser action; if none exists, stop and request user input." A retryable one says the check "may be temporary" and the agent "must not bypass browser security controls".
- **Chrome's actor** has no CDP; the model can only produce actions the actor defines. Each gating decision goes to the `AggregatedJournal`. Its result codes are typed (`ActionResultCode`, `MayActOnUrlBlockReason`), but what the model sees depends on the client: Brave flattens all of them to "Error: action failed". Brave's server adds an alignment check to each tool call; a `false` becomes a prompt the user must answer, and a denial returns "Permission to use this tool with these arguments was denied by the user."
- **Nanobrowser** gates actions it classifies as `submit`, `pay` or `delete` (from words in several languages, money near the button, a form's default button, destructive class names). Pay, access grants, secret-field input and prompt answers are always the user's step, with no Approve button. Its fixed errors carry `delivered: true|false|'unknown'` and say what to do: `USER_STEP` "Prepare everything around it, let the user do it, and do not try to do it another way"; `USER_DECLINED` "Do not repeat this action without new instructions from the user". `Controller.onAudit` records every call with its receipt. A per-tab lock serializes every action and capture.
- **agent-browser** has a policy file with allow, deny and confirm per action category, and parks a confirm-category action until someone answers. Its MCP server also offers `agent_browser_confirm` ("Approve a pending action.") as a tool, so over MCP the model can approve its own action. jaal's approvals must stay out of the model's reach, as they are now. Nanobrowser also re-classifies the target just before dispatch and fails with `TARGET_CHANGED` "Nothing was dispatched" if what the user approved has changed.
- **browser-harness** (browser-use) is the only library with a CDP block-list, off by default, and its own comment calls it "a speed bump, not an isolation boundary".
- **Playwright MCP** gates tools by capability (`--caps`), but leaves `browser_run_code_unsafe` ("RCE-equivalent") on by default. `--save-session` writes every call and result to a log. Its extension mode refuses nine CDP methods that change browser-wide state ("is not allowed: it changes the state of the browser, not of the tab").
- **chrome-devtools-mcp** has category flags and `--javascriptEvaluation=false`, no approvals and no audit log; its security doc puts validation on the client.
- **BrowserOS** allows a fixed set of CDP methods and parameters (`core/target/cdp_policy.rs`), down to which fields of `Page.handleJavaScriptDialog` may be set.

### jaal today

The engine allows twelve CDP methods (`browser_service_protocol.h: kMethods`) and refuses any request that names a method. Approvals hold same-site writes in the engine. Refusals are fixed sentences. Each run keeps a short receipt in its thread.

### Design for jaal

1. **Allow-list.** Keep it, and keep it internal. The additions this doc proposes are `Page.enable` and `Page.handleJavaScriptDialog` (Q4), `Network.enable` (Q2), and `Target.setAutoAttach` (Q6). None of them is reachable from the model.
2. **Fixed errors** say whether the action reached the page, as Nanobrowser's `delivered` does, and Codex's "may already have taken effect; do not retry it" for an action a dialog interrupted.
3. **Approval classes.** Keep "the browser approves the effect" (held requests). Add Nanobrowser's always-the-user steps: payment, granting access, and answering a `prompt()`.
4. **Audit.** The receipt already records pages, approvals and sign-ins. Add site changes (Q1), dialogs and how they were answered (Q4), opened tabs (Q5), and blocked navigations (Q7).

## What this doesn't cover

- Nothing here was run. Where a claim rests on reading one function, the text says it is an inference.
- Codex's accessibility diff thresholds are compiled into WebAssembly, and its Rust native host wasn't disassembled. Two features reported from Codex 26.1201 (per-frame-origin approval, an audit record on every result) aren't in 26.1029 and couldn't be checked; no newer build is on this Mac.
- Brave's alignment checker runs on its server. Its prompt isn't public.
- Nothing from November or December 2026 turned up for Comet, Opera Neon, Dia or Edge. Cloudflare's agent browser docs refused the fetch.

## Recommended architecture

The pieces above fit one shape. The engine owns everything the model must not get around: the claim on the tab, where the tab may go, what reaches the page, and when an action is done. The agent side decides what to do next and how to show it.

```
thread (ai/, crates/jaal-ui shell)
  tools: snapshot, act {click, type, key, hover, scroll, open, back, forward, dialog}, wait {text}, run
  shows: snapshot lines, frame lines, dialog line, opened tabs, refusals, receipt
        |  jaal C API (engine/public)
        v
BrowserService (engine/src/jaal), one per leased tab
  Lease         thread, tab, epoch, sites, state (active, paused, dialog, crashed), document counter.
                Outlives any DevTools detach, and changes site in place.
  Transport     page session + one child session per OOPIF. MayAttachToURL refuses only restricted
                URLs. Internal allow-list. Replies matched by command id, so a stuck input reply
                can be dropped.
  Site gate     egress check before agent navigations, scheme check in a navigation throttle,
                saved per-origin approvals, network policy on every request (Codex's model, Q7).
  Request guard Fetch session, same transport rules; holds writes for approval; follows the lease's sites.
  Observers     dialogs (Page domain), opened tabs (DidOpenRequestedURL), settle (commit,
                DOMContentLoaded, requests the action started, mutation counter, visual state).
  Snapshot      main frame + same-process frames + OOPIFs, refs map to {session, frame, document,
                node}; page text inside the nonce markers.
  Act           resolve ref, check document, scroll, hit test (name the cover), move, re-check,
                press, release (held if a dialog opened), settle, outcome line.
  Receipt       pages, sites, approvals, dialogs and answers, opened tabs, blocked navigations.
```

Three rules carry the design:

1. **The claim isn't the session.** A detach, a process swap, a site change or a crash is an event on the lease. Only the user, the thread or a policy ends a lease.
2. **Policy lives where Chromium lets jaal decide.** Site and URL rules go in a navigation throttle and the request guard, never in `MayAttachToURL`, where Chromium's only answer is a force-detach.
3. **The engine says when an action is done.** One settle in the browser process, with a budget and a reason, replaces fixed waits and full-tree sampling in the tool layer.

## Build order

Each step lands with a test in `check-browser-tasks` that fails before it. ABI changes are marked.

| Step | Engine (C++) | Agent side | Done when |
|---|---|---|---|
| 1. Detach policy (Q1) | Done in #185: restricted-only `MayAttachToURL`, deferred `EndLease` | #183's re-lease | Cross-origin iframe and cross-site redirect keep the lease (tests in #185) |
| 2. Dialogs (Q4) | Done in #185 (head `0216a739`): `Page.enable`; the batch stops with the dialog; `dialog` action; the stuck input reply dropped by id; the release sent after the answer; beforeunload accepted on the agent's own navigations; a dialog on a hidden tab dismissed at lease end; dialog text inside the nonce markers | Show the dialog line, expose `dialog`; "may already have taken effect" on timeouts (#183) | A confirm mid-click returns at once with the dialog, and the click isn't repeated |
| 3. Replies by command id | Partly done in #185 for the stuck input reply. Finish it: `Send` keeps a map from id to reply instead of `CHECK(!protocol_reply_)` | none | A second command can go while one waits, which frames and settle need |
| 4. Settle (Q2) | Request tracking done in #185 (150 ms window; Document, XHR, Fetch and Script; 2 s cap). Next: the mutation counter in the isolated world, the visual-state callback, `settled` in the reply | Drop `sampleTab`'s sampling; keep `wait {text}` | A click that fetches results returns after the response, not after 5 s |
| 5. Lease follows the page (Q1) | Re-scope in place; site gate as a navigation throttle; crash pauses the lease | Remove the re-lease path | A link to another allowed site keeps the same lease epoch, and old refs fail |
| 6. Opened tabs (Q5), ABI | `DidOpenRequestedURL` marks the new tab; `opener` on `TAB_INSERTED`; settle stops on a new tab | Adopt by `opener`, drop the interim rule | `target=_blank` and `window.open` tabs join the thread with the right opener |
| 7. Cover names (Q3) | Name the covering node; one scroll-to-center retry | none | A click under a cookie banner names the banner |
| 8. Frames (Q6), ABI | Same-process frames first, then OOPIFs through `Target.setAutoAttach`; refs carry the frame | Indent frame lines; list frames not read | A same-origin iframe's button and a cross-site iframe's field can be clicked |
| 9. URL policy (Q7), later | Codex's model: egress check before agent navigations, saved per-origin approvals checked on read and act, scheme throttle, per-lease network policy for every request | Approval prompt and saved-approvals list | Not now, per the developer. A model-written `open` to an unapproved origin asks before any request leaves
| 10. Receipt and errors (Q8) | `delivered` on every refusal; receipt gains sites, dialogs, opened tabs, blocked navigations | Show them in the thread | Each refusal says whether the action reached the page |

Step 3 comes before frames because each child session's commands overlap with the page's. The developer put step 9 after the rest.
