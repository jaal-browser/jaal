# Logins, password managers and permissions: what Aside, Codex and 1Password do, and what jaal should do

Written 2026-12-11. This follows [the browser-use teardown](2026-12-11-browser-use-architecture.md), which covers how Codex sees and drives pages, and [the agent sign-in research](2026-12-06-agent-auth.md), which covers Chromium's actor login and vendor claims. This round reads shipped code for four questions:

1. How Aside's agent uses the browser end to end.
2. What Aside and Codex do at a sign-in page, and how a signed-in session reaches the agent.
3. How each works with 1Password and the browser's own password store.
4. Permissions: what needs approval, how the user takes over, and what the model never sees.

Every claim below is marked **fact** (read in shipped code, with the file and symbol) or **guess** (with the reason). Nothing was run against a real account. No app was signed in.

## Sources

| Target | Version | What was read |
|---|---|---|
| Aside | 2.0.2650.118, arm64 Mac build from `releases.aside.com/dev-updater/Aside-2.0.2650.118-arm64.dmg` (aside.com's download link) | The app bundle's built-in agent extension, vault extension, daemon and the skill files the agent is given. Pretty-printed copies under `target/aside-dmg/pretty/` (gitignored) |
| Codex | `ChatGPT.app` 26.1029.61003 (bundle id `com.openai.codex`), browser plugin 26.1029.61003, ChatGPT Chrome extension 1.26.1130.10935 | The same pretty-printed copies the earlier teardown used: `browser-service.mjs`, `browser-client.mjs`, the Electron main process (`early-bootstrap-*.js`) and the extension's `background.js`. Line numbers are in copies pretty-printed with prettier 3 |
| 1Password | Mac app 8.12.48 (`downloads.1password.com/mac/1Password-latest-aarch64.zip`), Chrome extension `aeblfdkhhhdcdjpifhhbdiojplfjncoa` 8.12.48.25 (Chrome Web Store CRX) | The extension's `background/background.js` pretty-printed with prettier 3.3.3, and strings in the native messaging host `1Password.app/Contents/Library/LoginItems/1Password Browser Helper.app/Contents/MacOS/1Password-BrowserSupport` |
| jaal | `main` at `ff077f3` | `engine/src/jaal/browser_service.cc`, `vault.cc`, docs/ai.md sections 4 and 6, docs/engine.md "The vault" |

## The short answer

- **Neither Aside nor Codex lets the model touch a secret.** Both give the model a call that names an item or describes the form, and a trusted component fills the page. Codex goes furthest: the user types or picks the credential in a ChatGPT form, OpenAI's server encrypts it to a one-use key the browser extension made, and only the extension can decrypt it. The model gets a status.
- **Codex redacts every credential-looking field in every read, fill or no fill.** Its snapshot script and its element wrapper return `"<redacted>"` for any input whose type, autocomplete, id, name, placeholder, aria-label or title matches a pattern that covers usernames, emails, phone numbers, one-time codes and passwords (policy `go`, `browser-service.mjs:26328`; applied in the accessibility snapshot at `:46206`, the injected page snapshot at `:49308`, the DOM listing at `:38897` and the element wrapper at `:53527`). jaal masks only while the vault's own fill is on the page, so a code the user types during a takeover, or one Chrome's dropdown or 1Password fills, reaches the model. That is the main engine fix this doc recommends.
- **Aside drives 1Password's own page UI.** Its 1Password skill tells the agent to click the field, read 1Password's inline menu from the snapshot and click an item. When 1Password is locked, Aside fills the 1Password account password it stored itself into the extension's unlock page. jaal's plan already rejects this.
- **1Password ships an agent API, but jaal can't use it yet.** The extension installs `api.agenticMode.v1` and `api.agenticAutofill.v1` on its service worker only behind server-side pre-registration flags. A second, message-based API answers only three hard-coded extension ids. Its desktop link checks the browser's code signature and accepts an unknown browser only from the user's approval list.
- **Both stop at the same places.** Passkeys, 2FA codes the vault can't produce, CAPTCHAs and account creation go to the user, who takes over the tab and gives it back.

## 1. How Aside's agent uses the browser

*This section is filled from the Aside teardown helper's findings. See [Aside details](#aside-details) at the end.*

## 2. Logins

### Aside

- **Fact.** The agent's sign-in tools are REPL globals described in the bundled skill `skills/password-manager/SKILL.md`: `passwordManager.listAccounts()`, `listVaults`, `listItems(pwmAccountId, {text, category, url, vaultId})`, `autofillItem(page, pwmAccountId, itemId)`, `generatePassword` (returns an opaque `GeneratedPasswordRef`), `fillPassword(page, pwmAccountId, fieldRef, ref)`, `createItem`, `updateItem`, `savePendingPassword`/`confirmPendingPassword`/`discardPendingPassword`, `enrollTotpFromPage` and `fillOneTimeCode`.
- **Fact.** `listItems` returns `{title, urls, category, username, oauth, primaryHost, vaultId, itemId, loginType, hasTotp, passkeyRpIds}`. The skill says it "never exposes the secret values". This confirms the shape the Dec 6 doc took from a third-party copy.
- **Fact.** The agent picks the item itself: "If one candidate clearly matches the user's task, use it and continue browsing." Asking the user is a "last resort". The user's approval comes from Aside's per-site agent-access policy, not from a picker per sign-in (the policy lives in the vault extension; see Aside details).
- **Fact.** Aside does more than fill. The agent may sign up for accounts and save the new login, generate passwords it can't read, rotate a password with a pending-then-confirm step so a refused change never loses the new one, enroll a site's authenticator QR code into the vault, and type TOTP codes with `fillOneTimeCode`. The skill says: "NEVER read the QR image or the manual setup key yourself and NEVER type a code you obtained any other way".
- **Fact.** Passkeys stored in Aside Vault sign in without the user: "choose the site's passkey option ... and Aside Vault answers the prompt". The vault extension carries `fido2-page-script.js`.
- **Fact.** When nothing is saved, the agent calls `secrets.request(page, {kind, title, reason})` (`skills/secure-form/SKILL.md`). The user saves a new item, picks a saved one or gives an API key for one turn, and the agent gets a reference. "NEVER ask for a password, API key, card number, address, or file through chat." `secrets` is undefined in subagents, scheduled or CLI runs, incognito tasks and tasks from a chat channel.
- **Fact.** Steps only the user can do: "For a 2FA code, passkey or CAPTCHA, call `handOff(page, { reason })` so the user sees that tab, tell them what to do there and end your Turn. When they reply, take a fresh snapshot." On the user's own computer, a sign-in with no saved login is "ask them in one short sentence to sign in in that tab and end your Turn".
- **Fact.** OAuth account choosers and consent screens for an account that's already signed in are not a handoff: the agent clicks them "unless it asks for access the task doesn't need".

### Codex

- **Fact.** One capability, `browserAuth`, does all sign-ins (`browser-service.mjs:2262-2560`, the model's guide; schema `qI` at `:24370`). The model inspects the form and calls `browserAuth.request({origin, fields: [{id, label, type, autocomplete, required, selector}], options?, submit?, qr_code?, account_identifier?})`. It never passes a value. The result is a status: `submitted`, `declined`, `cancelled`, `unavailable`, `expired`, `origin_changed`, `page_changed`, `locator_invalid` or `submission_failed`, plus `reason: "user_took_over"` and diagnostics that carry no values.
- **Fact.** The values come from the user, in a "secure ChatGPT form" the service raises as an MCP elicitation (`createElicitation`, `:39627`). The form offers the sign-in methods the model listed ("Continue with {label}") and the fields it found. "Users can select an available password manager such as 1Password in the secure form" (`:2272`).
- **Fact.** Before the form opens, the service validates the model's selectors against the live page (`Xa`, `kh`, `Rh`, `Qee`): every field must be visible and enabled, the form must belong to the claimed origin, and a cross-origin iframe is named in the form (`cross_origin_iframe`). An optional automated safety precheck reviews a screenshot and the targets first (`QO`, `:39638`).
- **Fact.** In the ChatGPT Chrome extension, delivery is end-to-end encrypted to the tab. `L0.createKey` (`background.js:2312`) generates a non-extractable RSA-OAEP 2048 key bound to one tab, one document id, the submission origin and the field ids. The extension registers its public key with OpenAI (`/browser/auth/register-challenge`), the user approves, and the server returns an envelope from `/browser/auth/local/apply-credential` (`:34739`). `L0.deliver` (`:2443`) unwraps an AES-GCM key with the private key, decrypts with the challenge id as additional data, rechecks that the document hasn't changed, and only then releases the fields. Each step re-reads the frame's `documentId` and fails `page_changed` if the page moved.
- **Fact.** The credential is stored on OpenAI's side: the approved selection is a `credential_id` (`recordApprovedSelection`, `background.js:33399`), and the apply call sends `credential_id`, not a value. The form can also save a new login (`manual_credential_save`) and deliver an emailed code (`email_otp_delivery`) (`browser-service.mjs:60298-60330`).
- **Fact.** While credentials are in flight, the service hardens the tab: it bypasses service workers (`Network.setBypassServiceWorker`, `protectBrowserAuthServiceWorkerBypass`, `:42963`), holds new targets the page opens (`protectBrowserAuthNewTargets`, `:42906`), suppresses raw network events that would carry the body (`protectBrowserAuthCredentialDiagnostics`, `:42891`), and rejects the submission if the request's origin or scheme, or an iframe's origin, isn't the expected one (reasons `request_origin`, `iframe_origin`, `child_frame_origin` in schema `qy`, `:24401`).
- **Fact.** The capability is gated. In the Chrome extension it needs the feature gate `codex-app-chrome-extension-browser-auth` (`Vr`, `background.js:34391`). In the service, the broker exists only in the hosted browser environment (`gaas-browser-environment` with `BROWSER_AUTH_BROKER_SOCKET_PATH`, `uhe`/`lhe`, `:68842-68880`). When it's missing, the model is told: "If `browserAuth` returns `unavailable`, stop automated credential entry ... Never tell the user to sign in and come back; signing in in their browser does not sign in this browser."
- **Fact.** QR sign-ins: `browserAuth.request({origin, fields: [], qr_code: true})` makes the service capture and decode the QR itself; the model is told never to read it. Number-matching prompts ("Tap 37 on your phone") are relayed by the model.
- **Fact.** Account creation is not a sign-in: "Do not use `browserAuth` to create accounts. If the flow requires new account creation, offer manual handoff."
- **Fact.** Takeover in the hosted browser is `tab.requestUserTakeover(reason)` with `"authentication" | "captcha" | "user_requested" | "other"` and `tab.markHandoff()` to keep a tab for the next turn (`:411-442`, `ManualHandoff`, `:41418`).
- **Fact.** How a session reaches the agent: the Chrome extension drives the user's own Chrome profile, so the user's cookies are already there. The in-app browser is an Electron `webContents` with Electron's Chromium password manager context menu wired in (`_executePasswordManagerContextMenuCommand` with `select-password` and `suggest-password`, `early-bootstrap-45:124783`, `:126410`). That menu is for the user, not the agent.

### What's the same

Both route "only the user can do this" steps the same way: passkeys on the user's device, codes neither vault holds, CAPTCHAs, account creation (Codex) and changing a password's final step (Codex's policy puts it in "Hand-off required"). Aside goes further than Codex on TOTP and its own passkeys, because its vault holds the secrets locally.

## 3. Password managers

### 1Password, as shipped

**The desktop link (fact, Mac).** The extension talks to `1Password-BrowserSupport`, the native messaging host inside the app bundle. That host:

- accepts only the 1Password extension ids `aeblfdkhhhdcdjpifhhbdiojplfjncoa`, `hjlinigoblmkhjejkmbegnoaljkphmgo`, `bkpbhnjcbehoklfkljkkbbmipaphipgl`, `gejiddohjgogedgjnonbofjigllpkmbf`, `khgocmkkpikpnmmkgmdnfckapcdkgfaf`, `dppgmdbiimibapkepcbdbmkaabgiofem` and three Firefox ids (strings in the binary);
- walks to the browser process that launched it and checks its code signature (`native-messaging/op-browser-support/src/browser_verification/apple.rs`; log strings "encountered unsupported browser, attempting to check for a helper", "no possible browser subprocesses matched the users approval list", "BrowserSupport was not part of the main browser's tree");
- lets the desktop app decide ("Delegating signature check to Desktop app", "Desktop app denied connecting app's signature. Refusing connection.");
- reads two allow lists from settings: `browsers.other-trusted-apps` (the user's) and `browsers.admin-trusted-apps` (an admin's), and has a `browser_addition` path (`2BUA8C4S2C.com.1password.browser-addition`, "browser authorization succeeded").

So a signed jaal can link to 1Password on the Mac once the user approves it. An unsigned or ad-hoc-signed build can't (guess: an ad-hoc signature has no team id to approve; not tested).

**The agent API inside the extension (fact).**

- `globalThis.api.agenticMode.v1 = {enable, disable}` and `globalThis.api.agenticAutofill.v1 = {createAccessRequest, getAccessRequestStatus, fillCredential}` (`background.js` pretty lines 150623-150628, installed at :163370). They're installed only when `uw()` is true, which reads the pre-registration flag `prereg-b5x-credential-brokering-agentic-autofill-remote-browser`; the external API needs `...-local-browser` (`Ape`, `uw`, :149838-149850). Both default to off (:79799). Every call also checks a `credentialBroker` feature (log "credential broker feature is disabled").
- `fillCredential` refuses unless agentic mode is on for that tab, loads the login, refuses when "tab is not on the login's websites" (`allowedDomainsForUrl(...).includes(nakedDomain)`), fills, auto-submits, and returns `{status: "fill_submitted"}`. If the auto-submit fails, it clears the fill and returns `AutosubmitFailed` (:150395-150510).
- Agentic mode is per tab and per calling agent. `AgentManager` keeps `controlledTabs` with the caller's extension id, refuses a tab another agent controls ("tab already controlled by another agent"), extends control to tabs the controlled tab opens (`enableAgenticModeForDerivedTab`), and pushes `update-frame-manager-configuration {agenticModeEnabled: true}` to the tab's frames (:99511-99800). The partner path passes the caller as `"CDP_INSTANCE"` (`GpA`, :146231), so a caller on the service worker's DevTools session counts as one agent.
- A second, message-based API (`chrome.runtime.onMessageExternal`) offers `enableAgenticMode`, `disableAgenticMode`, `isAgenticModeEnabled`, `requestCredentialAccess`, `listGrantedCredentials`, `autofillCredential` and `releaseCredentialAccess` (:146261, :146326, :146954). It answers only senders `fcoeoabgfenejglbffodgkkbkcdhcgfn`, `dihbgbndebgnbjfmelmegjepbnkhlgni` and `dngcpimnedloihjnnfngkgjoidhnaolf` (:146034). Guess: these are Claude's Chrome extensions; the first is the published Claude extension id. The grants travel over 1Password's relay ("mycelium", `/api/v2/mycelium/u/reconnect`), keyed by a `channelScope` and `reconnectBundle`.
- The extension also has a `NativeAutofill*` message family to the desktop app (`NativeAutofillItemCredentialsRequest` answering `Credentials` or `OneTimeCode`, `NativeAutofillPasskeyAuthenticate...`). Guess: that serves macOS system AutoFill, not agents.

### Aside with 1Password

- **Fact.** `skills/1password/SKILL.md` tells the agent to click the form field, wait up to a second, take a snapshot, find `iframe [origin="1Password"]` at the bottom, and click a suitable item in 1Password's inline menu. So the agent reads 1Password's item list (titles and usernames) from the page and picks one.
- **Fact.** When 1Password is locked, the agent opens `chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/popup/index.html` and calls `externalPasswordManagers.autofillUnlockPassword(page, '1password', ref)`, which fills the 1Password account password that Aside stores ("the unlock password saved in Aside ... under Settings > Passwords, in the 1Password row's menu > Edit"). Then it closes that tab and reloads the sign-in page.
- **Fact.** Aside's password-manager skill tries a "connected external provider" first when the user's memory file names one, then Aside Vault. Skills exist for 1Password, Bitwarden, Dashlane, LastPass, NordPass, Proton Pass and Apple Passwords (`skills/*`).
- **Guess.** Aside doesn't use 1Password's agentic API in this build; the skill drives the page UI. The helper's search for `agenticAutofill` in Aside's code settles this (see Aside details).

### Codex with 1Password

- **Fact.** The Codex app accepts the deep link `onepassword://grant-brokered-access?access_request_reference=<id>` and nothing else on that scheme (`early-bootstrap.js:4990-5010` in the pretty-printed copy, opened by the link handler with the error "Failed to open password manager app", `early-bootstrap-45:104108`). That is the `appLink` 1Password's `createAccessRequest` returns, which opens the 1Password app for the user to approve.
- **Fact.** The secure form offers "an available password manager such as 1Password" (`browser-service.mjs:2272`). The form itself is ChatGPT's, outside the files read here.
- **Guess.** OpenAI is a 1Password for Agents partner (the Dec 6 doc lists "ChatGPT Work" on 1Password's page), and the brokered grant goes from 1Password to OpenAI's broker, which then delivers through the same encrypted envelope as any other credential. Not traced past the deep link.

### The browser's own password store

- **Aside.** Its own vault, not Chrome's store (fact: a separate vault extension and REPL API). Whether it imports from Chrome's store wasn't checked.
- **Codex.** The agent never uses Chrome's store. The user can use it in the in-app browser through the context menu (fact, above).
- **jaal today.** ABI 1.24 fills from Chrome's store with its own filler and the actor-login origin rules (docs/engine.md, "The vault"). Nothing here changes that choice.

## 4. Permissions and takeover

### Codex

- **Fact.** The model is given an "Agent Confirmations Policy" (`browser-service.mjs:2716-2810`) with four levels:
  - *Hand-off required:* the final step of a password change, and bypassing an HTTPS interstitial or a paywall.
  - *Always confirm at action time, even if pre-approved:* deleting data, editing permissions, the final step of creating an account, creating API or OAuth keys, saving passwords or cards in the browser, solving CAPTCHAs, installing software or extensions, messages and form posts to third parties, subscriptions, financial transactions, local security settings, medical actions, and transmitting sensitive data, where "Typing sensitive data into a form counts as transmission" and the confirmation must name the data and the destination.
  - *Pre-approval works:* logging in ("go to xyz.com" implies consent to log in to xyz.com), browser permission prompts, age verification, "are you sure?" dialogs, uploads, file management.
  - *No confirmation:* cookie banners, accepting ToS during signup, downloads.
- **Fact.** This policy is prompt text. The hard gates are the ones the earlier teardown found: per-origin approval before reads and actions (`access_browser_origin`), the egress check before navigations, the network policy, and the refusal table (2026-12-11-browser-use-architecture.md, Q7 and Q8). `browserAuth` adds its own: origin, frame, document and submission-target checks, enforced in code.
- **Fact.** "Never ask the user to paste passwords, one-time codes, auth codes, security answers, or other secret sign-in values into chat." "Never enter or submit sign-in credential values through Playwright, vision, or any other model-visible tool."

### Aside

- **Fact.** The skill-level rules match Codex's on secrets: never in chat, never read back a filled secret (`inputValue()`, `evaluate`), no secrets in incognito, subagent, scheduled or channel tasks.
- **Fact.** Takeover is `handOff(page, {reason})`, after which the agent ends its turn and resumes on the user's reply with a fresh snapshot.
- The per-site agent-access policy, grant scopes, device verification and the UI that shows the agent acting are in the Aside details section.

## 5. What the model never sees

| | Aside | Codex | jaal today |
|---|---|---|---|
| Saved password | Never; fill by item id (fact) | Never; encrypted envelope to the extension (fact) | Never; `vault_fill` by account id |
| Generated password | Opaque `GeneratedPasswordRef` (fact) | Not offered | Not offered |
| TOTP seed and code | Seed stays in vault, `fillOneTimeCode` returns nothing (fact) | Email codes delivered by the form (`email_otp_delivery`); TOTP not seen in this build | Seeds planned (A6b) |
| A value the user or another filler put in a credential field | Skill says never read back; enforcement in Aside details | Redacted in every snapshot and element read by a name pattern (fact) | **Reaches the model** unless the vault filled the page (`browser_service.cc:631`) |
| 1Password item list | Read from 1Password's inline menu in the page (fact) | Not seen; the user picks in the form (fact) | Not seen |
| 1Password account password | Stored by Aside, filled into 1Password's unlock page (fact) | Never | Never |
| QR sign-in payload | Not covered | Decoded by the service, never shown (fact) | Not covered |
| Request bodies with credentials | Not checked | Raw network events suppressed during the fill (fact) | The model can't call `Network` methods |

## Design for jaal

jaal's vault (ABI 1.24) and live view (A4c) already cover most of this. The changes below close the gaps the teardown found. Each is marked engine (C++ in `engine/src/jaal`, a Chromium patch or the C API) or UI/Rust (`crates/jaal-ui`, `ai/`).

### Logins: fill or hand off

Keep the rule docs/ai.md section 6 has: the vault fills what it holds, and everything else goes to the user. Concretely:

| At the sign-in page | jaal does | Where |
|---|---|---|
| A saved login matches exactly or by affiliation | `sign_in` fills and submits under a grant | done (ABI 1.24) |
| Several methods offered (password, Google, passkey, email code) | The model lists them; the picker shows them as choices, like Codex's `options` | UI/Rust |
| TOTP and the vault has the seed | Fill the code under the same grant | engine, A6b (already planned) |
| Email or SMS code, passkey on the user's device, CAPTCHA, number matching | `request_takeover` with a reason; the model may relay a number-matching hint | UI/Rust (takeover exists in A4c) |
| No saved login | Take over, and offer to save what the user types (Chrome's own save bubble) | UI/Rust |
| Account creation, final step of a password change | Take over. Generated passwords for sign-up stay later, as docs/ai.md says | UI/Rust |
| QR sign-in | Take over; the user scans it | UI/Rust |

Not adopted: Aside's agent sign-ups and password rotation, and Codex's server-side credential store. Both move secrets or decisions somewhere jaal doesn't need them.

### Password managers

1. **Chrome's store** stays the vault (no change).
2. **1Password, now:** keep the two paths docs/ai.md lists. "Fill with 1Password" pauses the agent and lets the user pick in 1Password's own menu, with the tab sealed. The `op` CLI path runs in the browser process. Never copy Aside's stored unlock password.
3. **1Password, later:** the partner API is real code in 8.12.48, behind 1Password's flags. If 1Password enables jaal, the engine calls `api.agenticMode.v1.enable` and `api.agenticAutofill.v1.createAccessRequest`/`fillCredential` on the extension's service worker. That needs an engine hook (below). The `appLink` opens the 1Password app, as Codex does.
4. **The desktop link:** on the Mac, jaal must be signed with a team id, and the setup flow tells the user to approve jaal once in 1Password's settings. On Windows nothing is needed in the engine: Chromium 156 already falls back to `SOFTWARE\Google\Chrome\NativeMessagingHosts` when a host isn't under Chromium's key (`chrome/browser/extensions/api/messaging/launch_context_win.cc:60-83`, `GetManifestPathWithFlags`), and on the Mac jaal takes Helium's `scan-chrome-native-messaging-hosts`. Whether 1Password's Windows host accepts jaal's signature is not checked.
5. **Snapshot hygiene for any password manager's menu:** jaal's snapshot doesn't read cross-origin frames, so 1Password's inline menu iframe (a `chrome-extension://` frame) stays one `frame` line. Keep it that way: the model has no reason to read another manager's item list.

### Permissions and takeover

- Keep "the browser approves the effect" (held requests) as the hard gate. Copy Codex's confirmation levels into the thread instructions as guidance, with three changes for jaal: logins need no confirmation when the user named the site (Codex's rule), saving a password always asks (Chrome's save bubble is the user's), and "typing sensitive data counts as sending it" becomes a card when the field matches the secret-field rule below.
- Takeover and give-back stay as A4c designed them. Add Codex's reasons to `request_takeover` (`authentication`, `captcha`, `user_requested`, `other`) so the bar can say why. UI/Rust plus one string field in the existing call.
- While a sign-in is in flight, copy Codex's hardening where jaal's engine allows: hold tabs the page opens until the fill ends, and refuse a submission whose request origin or iframe origin differs from the login's. The vault's submit already checks the committed origin; the request-origin check is new. Engine.

### What the model never sees

Make the engine's rule independent of who filled the field:

1. **Mask secret fields on every snapshot**, not only while sealed. `MakeTree` (`browser_service.cc:631`) drops `sealed &&`, so `IsSecretField` (`vault.cc:484`) applies to every read. Add `2fa`, `mfa`, `cvc`, `cvv` and `card number` to its words. Match `pin`, `otp` and the short words as whole words first: today `lower.find(word)` is a substring match (`vault.cc:496-499`), harmless while it only runs on a sealed tab, but on every snapshot "pin" would mask "Shipping address" and "otp" would mask "Footprint". Leave username, email and phone readable: jaal's agent needs them to fill forms and choose accounts, and they aren't secrets. Codex masks them too, which this design deliberately doesn't copy.
2. **Mask by attribute too.** The AX tree has no `autocomplete`, so a field labelled "Code" is missed. The isolated-world script the snapshot already runs returns the backend node ids of inputs with `autocomplete` `one-time-code`, `current-password`, `new-password`, `cc-number` or `cc-csc`, or `type=password` (also after a page flips it to text), and `MakeTree` masks them.
3. **Seal after any takeover that touched a secret field.** On give-back, if the user's edits (A4c's user-edit event) touched a masked field, seal the tab as a vault fill does, so `read`, `find` and `screenshot` refuse until the document changes. UI/Rust, using events the engine already sends.
4. **Keep the model off raw CDP**, as today.

### Split: engine and C API versus UI and Rust

| Change | Side | Size | ABI |
|---|---|---|---|
| Mask secret fields on every snapshot (1) | engine, `browser_service.cc` | about 5 lines | none |
| Mask by `autocomplete` and `type` from the isolated-world read (2) | engine, `browser_service.cc` and the `kReadControls` script | 30 to 60 lines | none |
| Request-origin check on vault submissions | engine, `vault.cc` with the request guard | about 50 lines | none |
| 1Password partner API hook (dormant until 1Password enables jaal) | engine: an internal DevTools client on the extension's service worker that runs only the five `api.*` methods, maps the tab with `extensions::ExtensionTabUtil::GetTabId` and returns status JSON | 150 to 250 lines | one new call, for example `vault_onepassword(tab, epoch, method, json, reply)` |
| Takeover reasons, method choices in the picker, Codex-style confirmation guidance, seal after takeover (3), Mac signing and the 1Password approval step in setup | UI/Rust and docs | | none |
| TOTP seeds (A6b) | engine | already planned | already planned |

## Aside details

*Filled from the Aside teardown helper.*

## Not checked

- Aside's agent-access policy, grant scopes, device verification and activity log in code; see Aside details.
- Whether 1Password's Windows native host checks the browser's Authenticode signature the way the Mac host checks code signatures. Only the Mac binary was read.
- The ChatGPT secure form itself and OpenAI's credential store. Only the client side is in the app.
- Whether the three external sender ids in 1Password's extension are Claude's extensions. Only the first was matched from memory.
- Codex's TOTP handling. No TOTP path showed up in 26.1029 besides email codes.
- Nothing was run against a signed-in account, and no sign-in was attempted.
