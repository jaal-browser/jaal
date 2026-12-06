# Agent sign-in: letting agents log in without seeing secrets

Researched on 2026-12-06 for jaal's agent tabs. The question: when an AI agent drives a jaal tab and reaches a sign-in page, how can jaal fill a saved login, a one-time code or a passkey without the secret ever reaching the agent, while working with the developer's 1Password and logging every use?

Agents in scope: jaal's own agent, Claude Code and Codex over jaal's MCP server or CLI, the developer's Chitti bots, SpaceXAI's Grok Bot and Meta's Muse Code.

Chromium paths are from the local checkout at `C:\src\chromium\src`, Chromium 156.0.8078.88 (commit `8954d185`), with line numbers at that commit. Vendor statements are marked **claim**: I read the vendor's docs, not its code. **Not checked** marks what I couldn't confirm.

## The short answer

1. **Chromium 156 already contains most of this, as Chrome's "actor login".** Gemini in Chrome's agent asks the browser to sign in, and the browser fills the saved password itself. `ActorLoginService::GetCredentials` returns accounts as a `Credential` struct with username, site and an ID, and no password field (`components/password_manager/core/browser/actor_login/actor_login_types.h`). `AttemptLogin` fills by credential ID and returns a status such as `kSuccessUsernameAndPasswordFilled` or `kErrorInvalidCredential`. The user picks the account in a dialog and chooses "once" or "always allow" (`chrome/common/actor_webui.mojom:45-53`, `:101-116`). The feature flag `kActorLogin` is on by default on desktop (`components/password_manager/core/browser/features/password_features.cc:14`). Google's help page says "Google Password Manager does not share your passwords with Gemini in Chrome" and that Gemini asks permission first ([support.google.com/chrome/answer/16821166](https://support.google.com/chrome/answer/16821166)). jaal should drive this service from `//jaal` with its own GPUI account picker, not write a new filler.
2. **The fill is the easy part. The leaks are the agent's read tools.** After a fill, the password sits in the page's `<input>` value. Chrome's AI page text and the accessibility tree mask it, but raw DevTools protocol (CDP) calls do not. `DOMSnapshot.captureSnapshot` returns every input's value unmasked (`third_party/blink/renderer/core/inspector/inspector_dom_snapshot_agent.cc:555`). `Runtime.evaluate` can read `input.value`. `Network.getRequestPostData` shows the submitted form. `WebAuthn.getCredentials` returns passkey private keys. `Network.getCookies` returns the session the login just created. **So jaal's agent API must be a fixed set of tools, never raw CDP**, or a raw CDP channel must pass through an allowlist in the browser process.
3. **1Password works three ways, in this order of effort.** (a) The user imports a 1Password CSV export into jaal's password store, and actor login fills from it. This works with code jaal already has (`import_passwords_csv`). (b) 1Password's partner "Agentic Autofill" API: jaal's browser process calls functions on the 1Password extension's service worker over CDP, the user approves in the 1Password app, and the extension fills ([1password.dev fill.md](https://www.1password.dev/agentic-autofill/partners/fill.md)). It needs an OAuth client that only a 1Password Business account can register, and 1Password has to enable it. (c) Firing 1Password's own fill shortcut. That fills, but 1Password picks the account and jaal learns nothing. Default: (a) now, apply for (b), skip (c).
4. **Two-factor.** The vault fills TOTP codes on the same approval as the password, and the seed never leaves the browser. This needs a vault that stores TOTP seeds. Chrome's store doesn't, so TOTP comes from 1Password through path (b) or from a jaal-owned field. Email and SMS codes and passkeys go to the user: the agent pauses, the tab asks the user to "take over", and the agent resumes after. Every shipped product I read does this for passkeys ([Grok Bot](https://docs.grok.com/grok-bot/troubleshooting), [1Password](https://support.1password.com/1password-claude/), [Manus](https://manus.im/docs/features/cloud-browser.md)).
5. **Keys and approval.** Keep secrets in Chrome's password store, which OSCrypt already encrypts (DPAPI and app-bound encryption on Windows, the Keychain on the Mac). Approve with Chrome's existing device re-auth, which calls Windows Hello's `UserConsentVerifier` on Windows (`chrome/browser/device_reauth/win/authenticator_win.cc`) and Touch ID on the Mac. A grant is a record the browser process keeps, scoped to agent, site, account and time.
6. **Build first:** the agent's `sign_in` tool on top of `ActorLoginService`, the GPUI account picker with Windows Hello, the CDP block list with a check that proves the password never reaches the agent, and a "Sign-ins" section in the Library page that lists every use. Details in [what to build first](#what-to-build-first).

## How shipped products do it

| Product | What the agent sees | Who approves, and how | What is logged | Where secrets live |
|---|---|---|---|---|
| Aside Vault | Account list (third-party skill says title, username, site); never the password (claim) | Per site policy; each prompt asks for Touch ID, Windows Hello or the system password (claim) | "Recent activity": fills, prompts, refusals, revocations, 30 days (claim) | Device key in Keychain or TPM; Secure Enclave on Mac (claim) |
| 1Password for Claude | Item title, username, websites, success or failure (claim) | User in a 1Password desktop prompt, per task | "Item usage history" (claim) | 1Password vault |
| 1Password partner API | A reference and a status like `fill_submitted` (claim) | User in the 1Password app | Not stated | 1Password vault |
| Grok Bot | Names of saved logins; never a saved password (claim) | Approval cards; Secure Form typed by the user | Audit log is Enterprise only (claim) | Bot's Vault; sessions on a US cloud computer |
| Gemini in Chrome | No password (claim; code confirms the API shape) | User picks account in a dialog; once or always | Revocable list of allowed sites | Google Password Manager |
| Bitwarden Agent Access | Credential injected as env vars, or printed raw | User in the CLI | Not stated | Bitwarden vault |
| Bitwarden MCP server | **Raw passwords and TOTP codes** | None per item | Not stated | Bitwarden vault, unlocked session |
| browser-use `sensitive_data` | Secret names only; screenshots not redacted | None | Not stated | Python dict in the agent's process |
| ChatGPT Atlas (retired) | Logged-in sessions; agent use of saved passwords not documented | Pauses on sensitive sites | Not documented | Local browser |
| Perplexity Comet | No passwords or autofill by default (claim) | Per domain and per action consent | Context kept 30 days | Local browser |
| Manus | Stored cookies; no passwords stored (claim) | User "takes over" for codes and CAPTCHAs | Browser history in settings | Manus cloud |

### Aside Vault

Aside is an AI browser for macOS and Windows. Its help center says: "At a sign-in page, Aside checks the open website's domain and your Agent access policy before filling the form" ([docs.aside.com/help/passwords](https://docs.aside.com/help/passwords)). Its homepage says "Credentials are autofilled into websites, not exposed to the agent" ([aside.com](https://aside.com)). All claims.

- **Account picker.** The marketing page shows an "All accounts" list with name, username and site ([aside.com/features/password-manager](https://aside.com/features/password-manager)). A third-party skill file describes an agent-side `listItems` call that returns "title, urls, category, username, oauth, primaryHost, vaultId, itemId", says the agent picks the item, and says the lookup "never exposes the secret values" ([claudskills.com](https://claudskills.com/skills/aside-password-manager/SKILL.md)). Aside's own developer page doesn't document this call, so the shape is unconfirmed.
- **Grants.** Agent access lives in Settings › Aside Vault › General › Agent access. Logins default to "Allow" (or "Ask first" per site), cards to "Always ask". Per item: "Always allow", "While unlocked", "Ask every time" or "Never". Scopes are "Once", "This task" (up to 2 hours) and "Always" (macOS only, expires after 30 days unused). "Each credential approval prompt requires device verification (Touch ID, Windows Hello, or your system password)." Incognito tasks get no credentials ([docs.aside.com/help/passwords](https://docs.aside.com/help/passwords)).
- **Log.** "Recent activity" covers "agent fills, approval prompts, refusals, and revocations from the last 30 days", filterable by agent, item, site or Refused (same page). The security page says "every task keeps a step-by-step record of what it did and which logins it used" ([aside.com/security](https://aside.com/security)).
- **Keys.** "Aside Vault is keyless: your computer creates a device-protected encryption key", kept in the Keychain on macOS. Windows "uses TPM-backed keys where supported" ([docs.aside.com/help/password-manager](https://docs.aside.com/help/password-manager), [aside.com/security](https://aside.com/security)). The Secure Enclave and ML-KEM wording is on the feature page; the homepage limits post-quantum protection to "supported Macs running macOS 26 or later".
- **Other password managers.** Aside fills from 1Password, Bitwarden, Dashlane, LastPass, NordPass and Proton Pass when their extension is installed in the Aside profile, and from Apple Passwords on macOS 26 ([docs.aside.com/help/passwords](https://docs.aside.com/help/passwords)). How Aside makes another manager's extension fill for its agent is **not documented**.
- **2FA.** "Aside Vault fills matching logins, generates 6-digit one-time codes, and signs passkey prompts", with OTP seeds and passkey keys kept out of model context (claim, same page). Everything else goes through a "handoff card".

### 1Password

There are three products, and they differ.

- **1Password for Claude** (Mac only). Claude sends a request; "1Password will show you an authorization prompt with a suggested Login item for the website", and the user authorizes it ([support.1password.com/1password-claude](https://support.1password.com/1password-claude/)). "The agent receives item metadata and success or failure statuses, but never passwords." If the submission fails, "1Password clears every filled value from the page before reporting the failure." "Every grant is also recorded in the account's item usage history." The extension talks to the desktop app over "a local loopback relay ... using a Noise-based protocol with mutual authentication and per-session keys" ([support.1password.com/1password-claude-security](https://support.1password.com/1password-claude-security/)). It fills usernames, passwords and one-time passwords; passkeys "aren't yet supported". All claims.
- **Agentic Mode** in the 1Password extension hides "inline suggestions, autosave prompts, and notifications" while an agent drives a tab, is "scoped to the tab the agent controls and ends when the agent session ends or the tab closes" (security page), and "triggers automatically when Claude takes control of your browser" (support page). The docs don't say how the extension detects Claude. Partners turn it on explicitly with `api.agenticMode.v1.enable()` ([docs.browser-use.com](https://docs.browser-use.com/cloud/guides/1password)).
- **1Password for Agents and the partner API.** The supported-agents list names ChatGPT Work, Dots, Grok Bot, Instinct, Muse and Town, for individual and family accounts only, and "All 1Password for Agents providers have signed an agreement ... and passed a security review" ([support.1password.com/1password-for-agents](https://support.1password.com/1password-for-agents/)). I didn't confirm that this "Muse" is Meta's. The partner mechanism matters for jaal:
  - The API is `globalThis.api` on the extension's background service worker, reached over CDP: "Web pages can't see it, so `page.evaluate` won't find it." The partner evaluates code in `chrome-extension://<id>/background/background.js` ([fill.md](https://www.1password.dev/agentic-autofill/partners/fill.md)).
  - `api.agenticAutofill.v1.createAccessRequest` takes a goal and 1 to 5 entries, each a website URL, reason and keywords. "You never specify a 1Password item." It returns an `appLink` that opens the 1Password app ([access-requests.md](https://www.1password.dev/agentic-autofill/partners/access-requests.md)).
  - The user approves in the 1Password app on Mac, Windows or Linux (Nightly channel), with Face ID, Touch ID or the account password ([approval.md](https://www.1password.dev/agentic-autofill/partners/approval.md)).
  - `fillCredential` takes the granted reference and a `chrome.tabs` tab ID. "Your code receives a status, never the values." It returns `websiteMismatch` when "the tab isn't on any of the login's websites" (fill.md). It fills username, password and one-time password ([partners](https://www.1password.dev/agentic-autofill/partners)).
  - "Only Business accounts can register OAuth clients" ([faq.md](https://www.1password.dev/agentic-autofill/partners/faq.md)), and OAuth apps "are not enabled by default" (browser-use guide).
- **Browserbase**, the first partner (October 2025), describes the same flow: approve in 1Password, then the extension fills ([1Password blog](https://1password.com/blog/closing-the-credential-risk-gap-for-browser-use-ai-agents), [Browserbase changelog](https://browserbase.com/changelog/1password-for-agents)).

### Grok Bot

Grok Bot runs on a cloud computer in the United States ([docs.grok.com/grok-bot/faq](https://docs.grok.com/grok-bot/faq), [security](https://docs.grok.com/grok-bot/security)). It "uses a login saved in Vault first, then a connected password manager such as 1Password, then asks you with a Secure Form" ([get-started](https://docs.grok.com/grok-bot/get-started)). "A Bot never sees a saved password" ([vault](https://docs.grok.com/grok-bot/vault)). A Secure Form is a form in the chat that names the site ("Never shown to your Bot. Filled directly to example.com."), and the user decides whether to save the value. Email codes are read from a connected Gmail or Outlook. Two-factor and passkeys go to the user with **Take over**, then **I'm done** ([computer-and-apps](https://docs.grok.com/grok-bot/computer-and-apps)). "Fingerprint, Face ID, Windows Hello, and passkeys saved on your laptop or phone don't work on the Bot's computer" ([troubleshooting](https://docs.grok.com/grok-bot/troubleshooting)). Sessions are shared by every Bot on the account: "Do not use separate Bots as a security boundary" (faq). Approvals are "Allow once", "Always allow" and "Deny"; background approvals "expire after about 30 minutes" (faq). Audit logs are Enterprise only (security). All claims.

For jaal this means Grok Bot doesn't drive jaal's tabs; it has its own browser. It could reach jaal only through jaal's CLI or MCP, using its "Execution on this computer" setting ([approvals](https://docs.grok.com/grok-bot/approvals-security-and-privacy)).

### Bitwarden

- **Guidance.** "Credentials must never be passed directly into the model context." "Tool descriptions are not security controls." "Agents inherit broader access than intended through existing session cookies and authentication state" ([bitwarden.com/resources/browser-webmcp-security](https://bitwarden.com/resources/browser-webmcp-security/)).
- **Agent Access SDK** (Apache-2.0, early preview). The user approves in the CLI, then `aac run` injects the credential as environment variables into a child process. `aac connect --output json` prints it raw ([github.com/bitwarden/agent-access](https://github.com/bitwarden/agent-access), [blog](https://bitwarden.com/blog/introducing-agent-access-sdk/)). Browser approval is "coming soon". No browser fill.
- **MCP server.** It returns raw vault items: the README warns it can "Read vault items including passwords" and "Expose credentials and vault contents through AI responses" ([github.com/bitwarden/mcp-server](https://github.com/bitwarden/mcp-server)). This is the pattern jaal must not copy.

### browser-use, WorkOS and Anchor

- **browser-use.** The model is told only secret names and types them with `type_secret('password')`; values are scoped by domain pattern. "Screenshots are not redacted. A typed value in a visible field reaches the model as an image." A key ending in `bu_2fa_code` holds a TOTP seed, and only the current code is typed. "This is not a sandbox." For logins the docs recommend a stored browser profile ([docs.browser-use.com/customize/sensitive-data](https://docs.browser-use.com/customize/sensitive-data)). browser-use's own write-up says "There's no native authentication framework for autonomous agents that's been widely adopted" ([browser-use.com/posts/web-agent-authentication](https://browser-use.com/posts/web-agent-authentication)).
- **WorkOS Agent Vault.** The agent calls a `browser_login` tool against a browser session it can't touch directly, and "never receives the password or session cookies". Screenshots mask passwords, one-time codes and credential-like fields, but "other fields may be visible". Codes go to the user through `browser_verification_code` ([workos.com/docs/agent-vault](https://workos.com/docs/agent-vault.md)). This is the closest published design to what jaal should build.
- **Anchor Browser** takes `secretValues` keyed by domain pattern and says they are "excluded from all logs and telemetry" ([docs.anchorbrowser.io](https://docs.anchorbrowser.io/agentic-browser-control/secret-values.md)).

### Atlas, Comet, Manus, BrowserOS, Muse Code

- **ChatGPT Atlas** is retired. Its launch post offered a "logged out mode to limit its access to sensitive data" and said the agent pauses "on specific sensitive sites such as financial institutions" ([openai.com](https://openai.com/index/introducing-chatgpt-atlas/)). Whether its agent could use saved passwords was never documented.
- **Perplexity Comet.** "By default, Comet Assistant does not access or upload" passwords, autofill data or cookies (claim, [Comet privacy](https://www.perplexity.ai/help-center/comet/en/articles/12867415-comet-assistant-privacy-data-use.md)). Admins set per-domain "Browser Control", "Read Only" or "No Access" ([permissions](https://www.perplexity.ai/help-center/en/articles/13531023-managing-comet-assistant-permissions.md)). Comet is also the main warning: Brave showed a hidden Reddit comment making Comet open Perplexity's login, request a one-time code, read it from the user's Gmail and post it back to Reddit ([brave.com/blog/comet-prompt-injection](https://brave.com/blog/comet-prompt-injection/)).
- **Manus.** "When Manus encounters complex verifications (SMS codes, CAPTCHA, multi-factor authentication), the system will prompt you to 'Take Over' the browser." It says "Manus doesn't store your passwords" but asks whether to save each site's login state ([cloud-browser](https://manus.im/docs/features/cloud-browser.md), [help](https://help.manus.im/en/articles/11711226-how-can-i-manage-the-login-information-that-manus-stores)).
- **BrowserOS.** I found no documentation of how its agent handles site passwords. Its only sign-in page covers its own account sync ([docs.browseros.com](https://docs.browseros.com/features/sync-to-cloud.md)).
- **Meta Muse Code** is a terminal coding agent released in beta on 2026-08-05 ([InfoWorld](https://www.infoworld.com/article/4206084/meta-launches-muse-code-for-complex-software-work-with-persistent-ai-agents.html)). I found nothing on browser sign-in. It would reach jaal the way Claude Code does, through jaal's MCP server or CLI, so it gets the same tools and the same rules.

### Chitti, the developer's own bots

Chitti's build brief already settles its own plan: "Passwords never enter a model's context: a `fill_login(site)` tool types them via CDP and returns only 'filled' or 'failed'." It reads them from a 1Password service account on a vault named `agent`, and keeps a per-site Chitti passkey in Chrome's CDP virtual authenticator with the key stored in that vault (`C:\Users\kaust\OneDrive\Documents\dev\chitti\docs\build-brief.md:52`). That matches the shape below. The difference is that Chitti's bots drive their own Chrome with remote debugging. When a Chitti bot drives jaal instead, it should call jaal's `sign_in` tool and let jaal fill, so the 1Password token stays out of the bot's process.

## Two-factor, one-time codes and passkeys

- **TOTP.** Aside (claim), 1Password's partner API and browser-use all keep the seed in the vault and fill only the current code. This is safe to automate after the login's own approval, because a code alone is worthless without the password and the fill is bound to the site. Chrome's password store has no TOTP seed field, so jaal needs one of: 1Password's partner fill, its CLI (see [third-party password managers](#third-party-password-managers)), or a seed field jaal stores next to the password.
- **Email codes.** Grok Bot reads a connected inbox ([computer-and-apps](https://docs.grok.com/grok-bot/computer-and-apps)), and Chitti reads Gmail through Executor. Chromium 156 has the same idea for Gemini: `components/one_time_tokens` ("SMS OTPs ... email OTPs, activation links", `README.md`) with a Gmail backend (`components/one_time_tokens/core/browser/gmail_otp_backend.h`) and an actor filler that ties a code to the login flow by origin and frame navigation count (`chrome/browser/autofill/actor/one_time_tokens/actor_login_context.h`). The Comet attack above is why the code must go from the inbox to the matching site's field inside the browser, and never into the agent's context. The Gmail backend most likely needs Google's servers (**not checked**). Default for jaal: no inbox reading in the first version; email codes go to the user.
- **SMS codes.** Chromium only reads SMS on Android (`components/one_time_tokens/android/backend/sms/`). On a laptop, SMS goes to the user.
- **Passkeys.** WebAuthn requires user presence and usually user verification on the user's own authenticator. No shipped product lets a desktop agent use the user's Windows Hello or phone passkeys. Aside says it "signs passkey prompts" for passkeys stored in its own vault (claim). Chitti plans per-site bot passkeys in a CDP virtual authenticator. Default for jaal: a passkey prompt in an agent tab pauses the agent and asks the user to take over; Windows Hello then shows its own system dialog.
- **Approval on another device.** For unattended runs, the approval prompt can go to the phone. Chitti already plans Android notifications with Approve and Deny and a fingerprint check (`build-brief.md:40`, `:58`). jaal's grant API should accept an approval from an outside approver like Chitti's, but the first version approves on the laptop only.

## The Chromium mechanics

### Filling a saved password for an agent

Chrome has two fill paths.

- **The user's dropdown.** `PasswordAutofillManager` shows suggestions; on accept, `ContentPasswordManagerDriver` calls the renderer's `PasswordAutofillAgent::FillPasswordSuggestion`, which needs the field the user focused (`components/autofill/content/renderer/password_autofill_agent.cc:867-894`). Fill-on-page-load goes through `FillFieldAutomatically`, which only sets a "suggested value" and waits for a user gesture before JavaScript can read it: "This is to make sure that we do not fill in the DOM with a password until we believe the user is intentionally interacting with the page" (`:2365-2381`, the `PasswordValueGatekeeper` at `:738-781`).
- **The actor path.** This is the one to use.
  1. `ActorLoginService::GetCredentials(client, ...)` returns `std::vector<Credential>` (`components/password_manager/core/browser/actor_login/actor_login_service.h`). Each `Credential` has `id`, `username`, `source_site_or_app`, `display_origin`, `type` (password or federated), `immediatelyAvailableToLogin` and `has_persistent_permission`. It has no password (`actor_login_types.h`).
  2. Chrome's `AttemptLoginTool` asks the user to pick one through `PromptToSelectCredential`, unless one already has a persistent permission (`chrome/browser/actor/tools/attempt_login_tool.cc:230-260`). The dialog request carries the credentials and their favicons; the reply carries the chosen ID and a duration, `kOneTime` or `kAlwaysAllow` (`chrome/common/actor_webui.mojom:45-53`, `:101-116`).
  3. `AttemptLogin(client, credential, should_store_permission, ...)` runs `ActorLoginCredentialFiller`. It refuses when filling is disabled for the origin (`internal/actor_login_credential_filler.cc:154`). It proceeds when the page's origin equals the credential's origin (`:163`), or when the affiliation service says they are strongly affiliated (`:171-186`). It never falls back to a public-suffix match (`:366-372`). It finds the sign-in form, asks for device re-auth if the user turned that on, and fills username and password through `PasswordManagerDriver::FillField` with the flag `kAutofilledActorLogin` (`:508-540`).
  4. In a background tab that needs re-auth it returns `kErrorDeviceReauthRequired` and retries when the user focuses the tab (`:337-348`; `attempt_login_tool.h`, `credential_awaiting_task_focus_`).
  5. The renderer's `FillField` sets the value directly with `SetAutofillValue`, not through the gatekeeper, and with `kActorLoginTreatFillingAsUserInput` it tells the password manager the fill counts as user input (`password_autofill_agent.cc:993-1010`, `:1069-1074`).
- **What jaal needs from it.** `ActorLoginServiceImpl` needs an `ActorLoginDelegateClient` per tab (`internal/actor_login_delegate_client.h`), and Chrome provides one in `chrome/browser/password_manager/actor_login/chrome_actor_login_delegate_client.cc`. Chrome creates the service inside its actor `ExecutionEngine` (`chrome/browser/actor/execution_engine.cc:1763`). **Not checked:** whether `//jaal` can construct the service and client directly without Chrome's actor task and Glic code, or whether it must create an actor task. That is the first spike.

### Keeping the value out of what the agent reads

After the fill the password is in the DOM, and the site's own JavaScript must be able to read it to submit. So the browser has to control what the agent can read.

| Agent read path | Leaks the filled password? | Source |
|---|---|---|
| Chrome's AI page text (annotated page content) | No. Redacts fields that have ever been `type=password` (so flipping the type to `text` doesn't help), plus CSS and JS custom-password heuristics; OTP and card redaction behind features | `third_party/blink/renderer/modules/content_extraction/ai_page_content_agent.cc:1069-1086`, `:1621`; `components/optimization_guide/content/browser/page_content_proto_util.cc:192-205` |
| Accessibility tree (`Accessibility.getFullAXTree`) | No. Password values are masked with bullets unless the `AccessibilityPasswordValuesEnabled` setting is on | `third_party/blink/renderer/modules/accessibility/ax_object.cc:3447-3452`, `ax_node_object.cc:4902` |
| `DOMSnapshot.captureSnapshot` | **Yes.** `inputValue` is `input_element->Value()`, unmasked | `third_party/blink/renderer/core/inspector/inspector_dom_snapshot_agent.cc:555` |
| `Runtime.evaluate`, `Runtime.callFunctionOn`, `Debugger.*` | **Yes.** Any script can read `input.value` | CDP |
| `Network.getRequestPostData`, `Fetch.requestPaused` (its `postData`) | **Yes.** The submitted form body | `third_party/blink/public/devtools_protocol/domains/Network.pdl:1107` |
| `Network.getCookies`, `Storage.getCookies` | Not the password, but the session it creates, which is as good | `Network.pdl:1085`, `Storage.pdl:125` |
| `WebAuthn.addVirtualAuthenticator`, `WebAuthn.getCredentials` | Passkey private keys. An agent could also register its own passkey on the signed-in account | `WebAuthn.pdl:101`, `:150`, `:191` |
| `HeapProfiler.takeHeapSnapshot`, `Tracing.*` | Likely: strings in the renderer's heap (**not checked**) | CDP |
| `Page.captureScreenshot`, `Page.startScreencast` | Masked bullets, unless the page switches the field to `type=text` | CDP; browser-use notes screenshots aren't redacted |
| `DOM.getAttributes`, `DOM.getOuterHTML` | Probably not; autofill sets the value property, not the `value` attribute (**not checked** with a test) | CDP |
| `Target.attachToTarget` on `chrome-extension://` workers | Reaches 1Password's or Bitwarden's background code | CDP |

The browser process controls this through `content::DevToolsAgentHostClient`: `MayAttachToURL`, `MayAttachToRenderFrameHost`, `IsTrusted`, `MayReadLocalFiles` and `AllowUnsafeOperations` (`content/public/browser/devtools_agent_host_client.h:35-60`). jaal's earlier research already planned the agent's tabs on an internal DevTools session with no debugging port ([2026-10-29 research](2026-10-29-ai-chromium-browser.html)). The rules that follow:

1. **Agents get tools, not CDP.** `snapshot` builds on the AI page text or the accessibility tree, both of which already mask passwords. `act`, `navigate` and `sign_in` are the write tools. jaal's client is untrusted, may not attach to `chrome://` or `chrome-extension://` URLs, and never forwards `Runtime`, `DOMSnapshot`, `Fetch`, `WebAuthn`, `Storage`, `HeapProfiler`, `Tracing` or the cookie and body methods of `Network`.
2. **If raw CDP is ever offered** (for Playwright users), it goes through an allowlist in the browser process, and a tab is "sealed" from the moment a fill starts until it navigates to a page without the filled fields: no script evaluation and no DOM snapshot while sealed.
3. **Screenshots.** Before sending a screenshot to the agent, the browser paints over the boxes of fields that have ever been password fields or held a filled value. **Not checked:** whether Chrome's actor already does this; I found no screenshot redaction in `chrome/browser/actor`.
4. **Clear on failure.** If the sign-in doesn't navigate or the site rejects it, clear the filled fields before the agent's next read, as 1Password does ([security page](https://support.1password.com/1password-claude-security/)).

### Third-party password managers

- **How 1Password fills today.** Its extension fills with its own content scripts and unlocks through the desktop app over native messaging. jaal's M5 plan already covers the host-file copy and the `chrome.action.openPopup()` fix ([engine.md](../engine.md), "1Password, with the desktop app").
- **The partner API.** jaal's browser process can open a DevTools session to the 1Password extension's service worker and call `createAccessRequest` and `fillCredential` exactly as 1Password's partner docs describe ([fill.md](https://www.1password.dev/agentic-autofill/partners/fill.md)). This gives jaal everything Aside offers for 1Password users: approval in the 1Password app, TOTP fill, a status back. The blockers are paperwork: a 1Password Business account, an OAuth client 1Password enables, and the partner agreement and security review.
- **The keyboard shortcut.** 1Password's browser fill shortcut is Ctrl+\ on Windows and Cmd+\ on the Mac ([support.1password.com/keyboard-shortcuts](https://support.1password.com/keyboard-shortcuts/)). jaal could fire an extension's command from the browser process, as `ExtensionKeybindingRegistry::CommandExecuted` does (`chrome/browser/extensions/extension_keybinding_registry.cc:227`). But 1Password then picks the account or shows its own menu, Agentic Mode may hide that menu, and jaal gets no result and no record. Not recommended.
- **The CLIs.** 1Password's `op` CLI unlocks through the desktop app with Windows Hello or Touch ID and can read an item's password and its `--otp` code ([support.1password.com/command-line](https://support.1password.com/command-line), community answers). jaal's browser process could run `op` after the user approves and fill the result through `FillField`. The value would pass through jaal's process, never the agent's. This is a fallback if the partner route stays closed. Bitwarden's `bw` CLI is the same idea (**not checked** against Bitwarden's docs).

## Key storage and approval

- **Where secrets live.** In Chrome's own password store. On Windows, OSCrypt protects the key with DPAPI and, in Chrome, with app-bound encryption through the elevation service, which checks the caller's executable (`chrome/elevation_service/caller_validation.cc`; see [browser import research](2026-12-04-browser-import.md)). **Not checked:** whether jaal's build gets app-bound encryption, which needs an elevation service registered under jaal's name. Without it, any program running as the user can decrypt the store with DPAPI. The same is true of Chrome before version 127. On the Mac, the key is in the Keychain under the Safe Storage name engine.md fixes once.
- **Approval.** Chrome's device re-auth calls Windows Hello through `UserConsentVerifier` (`chrome/browser/device_reauth/win/authenticator_win.cc`; desktop apps use `IUserConsentVerifierInterop::RequestVerificationForWindowAsync`, [Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/userconsentverifierinterop/nf-userconsentverifierinterop-iuserconsentverifierinterop-requestverificationforwindowasync)). It answers yes or no and unlocks no key. That is enough for the boundary that matters here, between the model and the secret. It doesn't stop malware running as the user, and nothing in user space would.
- **Stronger, later.** Chromium's `crypto/user_verifying_key_win.cc` wraps `KeyCredentialManager`: an RSA 2048 key that signs only after Windows Hello (`:655`), with a Mac version in `crypto/user_verifying_key_mac.mm`. jaal could sign each grant with it, so a grant written to disk by another program fails verification. Aside describes the same idea with the Secure Enclave on the Mac (claim). Apple's Secure Enclave keys are P-256 and are created inside the enclave ([Apple](https://developer.apple.com/documentation/security/protecting-keys-with-the-secure-enclave)).
- **Grants.** A grant names the agent, the site (origin), the account (credential ID), the scope and an expiry. Defaults, from Aside's and Grok Bot's choices:
  - **Once.** Used the first time for any site.
  - **This task.** Ends when the task ends or after 30 minutes without a sign-in, whichever comes first. Aside allows up to 2 hours; Grok Bot's background approvals expire after about 30 minutes.
  - **Always for this site.** Per agent and per site, expires after 30 days unused (Aside's rule), and maps to Chrome's `kAlwaysAllow` persistent permission.
  - Payments, and sites without a saved login, always ask.
- **The log.** One JSON line per event in the profile folder, kept 90 days:

  ```json
  {"time":"2026-12-06T14:03:11Z","agent":"claude-code","task":"t_81f2","event":"filled",
   "site":"https://github.com","account":"k…@example.com","label":"Personal",
   "source":"jaal","grant":"task","approved_by":"windows_hello","result":"signed_in"}
  ```

  Events: `requested`, `approved`, `denied`, `filled`, `failed`, `blocked` (with a reason such as `origin_mismatch`), `takeover`, `revoked`. The log holds no secrets, and the agent can't read it.

## Proposed design for jaal

### What the user sees

1. The agent reaches github.com's sign-in page and calls `sign_in`. It may pass a hint like `"work"`.
2. jaal checks that the main frame shows a sign-in form and lists the saved accounts that match the origin exactly or by affiliation.
3. With a live grant for this agent, site and account, jaal fills and the sidebar shows a small "Claude Code signed in to github.com as k…@example.com" note, which links to the log.
4. Otherwise a GPUI sheet drops from the tab's address field (ABI 1.7's prompt anchor): "Claude Code wants to sign in to **github.com**". Below it is the account list, one row per account with favicon, email, label (Personal, Work) and source (jaal, 1Password). The agent's hint preselects a row. Under the list are three scope choices (Once, This task, Always for this site) and Approve and Deny buttons. Approve shows Windows Hello.
5. The browser fills and submits. The agent gets a status.
6. A one-time code page gets the same treatment: a TOTP from the vault fills under the same grant. An SMS code, email code, passkey or CAPTCHA turns the tab's border to the "your turn" color and shows "Take over". The user finishes and presses "Give back", which ends the takeover and lets the agent continue.

The agent may see the account list (username, label, site) so it can say which account it wants, as in Aside. The user's first approval decides; a grant lets later picks fill without a prompt.

### What the agent API returns

```text
list_accounts(tab)   -> [{id, username, label, site, source}]
sign_in(tab, hint?)  -> {status: "signed_in" | "filled" | "needs_user" | "denied"
                          | "no_signin_form" | "no_account" | "wrong_site",
                         account: {username, label}}
request_takeover(tab, reason) -> {status: "given_back" | "cancelled"}
```

`signed_in` means the page navigated away from the form after submit. `filled` means the fields were filled but jaal couldn't tell. No tool returns a password, a TOTP seed, a code or a cookie. The same tools go to every agent, whether jaal's own, Claude Code and Codex over MCP, Chitti, or anything else through the CLI. Each agent gets its own identity so grants and log lines name it.

### Failure cases

- **Lookalike domains.** Chrome's filler fills only on an exact origin or a strong affiliation, never a public-suffix match (`actor_login_credential_filler.cc:163`, `:366-372`), so `github.com.evil.test` or a trailing-dot host gets `wrong_site`. The sheet shows the real origin, not the page title.
- **The agent asks the user for the password in chat.** No tool accepts or returns a password, so the agent has nowhere to use it. jaal's chat panel warns when a reply looks like a password or code, and its system prompt tells the agent to call `sign_in`. Grok Bot's docs tell users the same: "Do not send a password, one-time code, or API key in ordinary chat" ([approvals](https://docs.grok.com/grok-bot/approvals-security-and-privacy)).
- **Prompt injection from the page.** A page can tell the agent to sign in somewhere else: the origin check stops the fill. It can tell the agent to flip a field to `type=text` and read it: the "has been password" redaction and screenshot masking stop that. It can tell the agent to fetch a code from email, as in the Comet attack: codes never enter the agent's context. It can tell the agent to read cookies or run script: those methods aren't exposed. It can tell the agent to register a passkey: the `WebAuthn` domain isn't exposed, and passkey prompts go to the user.
- **The wrong form.** Chrome fills only fields it parsed as a sign-in form's username and password, so a comment box never receives a password.
- **Background tab.** Re-auth in an unfocused tab returns `needs_user`, and jaal shows a notification instead of stealing focus. Background checks must never take the foreground.
- **Failed sign-in.** jaal clears the fields before the agent's next read and returns `filled`.
- **Revocation.** Removing a grant in the Library ends it at once, including for a running task.

### What to build first

1. **Spike: `ActorLoginService` from `//jaal`.** Find out whether `//jaal` can create the service and a delegate client for a tab without Chrome's actor task and Glic. Add `agent_list_accounts` and `agent_sign_in` to `jaal_engine.h` (JSON in and out, like the other rare calls), returning only the fields above. Show the picker in GPUI, reusing ABI 1.7's prompt anchor.
2. **CDP rules and their check.** Add an agent DevTools client with the block list above, and a `check-agent-login.ts` that, in a fresh background profile, saves a password for a local fixture page, signs in through the agent API, then tries every read path in the table. It passes only if the password string appears nowhere in what the agent received.
3. **Log and Library.** Write the JSON lines, and add a "Sign-ins" section to the Library page with filters by agent, site and denied, and a revoke button.
4. **1Password.** Point the setup window's import at 1Password's CSV export now. Apply to 1Password's partner program for the Agentic Autofill API, which brings TOTP and in-app approval. Fall back to `op` if the application stalls.
5. **Takeover** for codes, passkeys and CAPTCHAs, then phone approval through Chitti.
6. **Mac port** with Touch ID, after the Windows milestones as usual.

## Defaults I picked

- jaal's own store (Chrome's password manager) is the vault. No new jaal vault format.
- Agents see usernames and labels, never values.
- First use of a site always asks. "This task" ends at task end or after 30 idle minutes. "Always" is per agent and site and lapses after 30 days unused.
- Windows Hello on every approval; no approval on the phone in version one.
- No inbox reading in version one; email and SMS codes go to the user.
- Passkeys in agent tabs always go to the user.
- No raw CDP for agents. If it comes later, it comes with an allowlist and tab sealing.
- The log lives in the profile, holds no secrets, is kept 90 days, and agents can't read it.

## Not checked

- Whether `//jaal` can construct `ActorLoginServiceImpl` and `ChromeActorLoginDelegateClient` without Chrome's actor `ExecutionEngine` or Glic.
- Whether Chrome's actor redacts filled fields in screenshots. I found no such code in `chrome/browser/actor`.
- Whether `DOM.getOuterHTML` or `DOM.getAttributes` can expose a filled value, and whether heap snapshots hold it. Both need a test.
- Whether jaal's build has app-bound encryption for its password store.
- Whether Chromium's Gmail one-time-code backend works without Google's servers.
- How the 1Password extension detects that Claude drives a tab, and whether it detects jaal's internal DevTools session.
- Whether 1Password will grant an individual developer or an open-source browser a partner OAuth client.
- Whether `op item get --otp` works through desktop-app integration on Windows, and the Bitwarden CLI equivalents.
- Aside's real agent-side account API. Only a third-party skill describes `listItems`.
- Whether "Muse" on 1Password's supported-agents list is Meta's Muse Code.
- Any vendor claim in this file against the vendor's actual code. None of these products is open source except Bitwarden's SDK and MCP server and browser-use.
- Comet's sign-in handling and Atlas's agent password use, which their docs don't describe.
