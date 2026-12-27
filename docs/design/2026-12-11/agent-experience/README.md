# How an agent uses jaal, frame by frame

One job runs through the whole story. The contact form on `studi` stopped sending, and Claude Code, started from T3 Code, fixes it in Vercel while you study. These are mockups. Nothing here is built.

The plan behind it is [docs/ai.md](../../../ai.md) with PR #192. "This task" in the frames is the plan's "This thread". Captions and images come from `story.js`. Render them again with `bun docs/design/2026-12-11/agent-experience/shots.ts`. These were rendered on the Mac mini, which has no Segoe UI, so the text is in Apple's system font. A run on Windows uses Segoe.

## 1. Connect an agent

### 1. Add jaal to Claude Code, T3 Code or Codex

You add one command, and the agent's first call waits until you connect it in jaal.

![Add jaal to Claude Code, T3 Code or Codex](shots/01-connect-light.png)

- **Taken from:** Aside's `repl` tool over MCP, and T3 Code's Add MCP server form.
- **Where jaal is stricter:** Aside lets any program running as you call it. jaal has no port or token to find, and the first call has to be paired.
- [Dark](shots/01-connect-dark.png) · 1920 [light](shots/01-connect-light-1920.png), [dark](shots/01-connect-dark-1920.png)

### 2. The pairing card

A toast says Claude Code wants to connect. This card opens when you click it, and Enter connects with the safe choices.

![The pairing card](shots/02-pair-light.png)

- **Taken from:** Codex checks who signed the calling program. jaal shows the signer and warns you when it changes.
- **Where jaal is stricter:** The agent starts in its own profile with none of your cookies. History, Rewind and memory are off. Aside runs in your real profile.
- **Not planned yet:** "A new profile for Claude Code" as a lasting choice (the plan only has sub-profiles that end with a session), and "Ask for new sites" as the suggested setting (the plan's default is any site).
- [Dark](shots/02-pair-dark.png) · 1920 [light](shots/02-pair-light-1920.png), [dark](shots/02-pair-dark-1920.png)

### 3. Settings › AI › Connected agents

Every agent you let in, what it may do, what it's doing now, and Revoke.

![Settings › AI › Connected agents](shots/03-connected-light.png)

- **Taken from:** Claude in Chrome saves its permissions per site. The layout follows the approved Tools page.
- **Where jaal is stricter:** An agent can't change any of this. Aside's `settings.set` and `--permission full-access` let the caller raise its own rights.
- **Not planned yet:** A per-agent site list, and "Show its threads".
- [Dark](shots/03-connected-dark.png) · 1920 [light](shots/03-connected-light-1920.png), [dark](shots/03-connected-dark-1920.png)

## 2. An agent drives while you do something else

### 4. You study, it works

Claude Code works in the Agents space. From Personal you see one line at the foot of the sidebar and a dot on the Agents icon.

![You study, it works](shots/04-background-light.png)

- **Taken from:** Claude in Chrome keeps Claude to its own orange tab group. jaal gives agents their own space.
- **Where jaal is stricter:** No tab of the agent's appears among yours, and no window or tab comes forward by itself.
- **Not planned yet:** The line at the foot of the sidebar. The plan only has the dot on the space icon.
- [Dark](shots/04-background-dark.png) · 1920 [light](shots/04-background-light-1920.png), [dark](shots/04-background-dark-1920.png)

### 5. Click in and watch

Click the line and you're looking at its tab live, with its cursor, the step it's on, Take over and Stop.

![Click in and watch](shots/05-watch-light.png)

- **Taken from:** The pointer and Stop button in Claude in Chrome, and jaal's own A4c live view.
- **Where jaal is stricter:** jaal draws the cursor and edge outside the page, so a site can't read, move or fake them. Claude in Chrome injects its indicator into every page.
- [Dark](shots/05-watch-dark.png) · 1920 [light](shots/05-watch-light-1920.png), [dark](shots/05-watch-dark-1920.png)

### 6. Take over, then Give back

Click or type in the page and it's yours at once. Give back hands Claude Code the tab and a list of what you changed.

![Take over, then Give back](shots/06-takeover-light.png)

- **Taken from:** Codex's takeover.
- **Where jaal is stricter:** Aside has no Give back; its agent resumes when you reply. Passwords and codes you type show up in the list as "changed", with no value.
- [Dark](shots/06-takeover-dark.png)

### 7. It needs you, and you're in jaal

A toast in the corner and an accent dot. The page you're reading stays where it is, and Review takes you to the tab.

![It needs you, and you're in jaal](shots/07-needs-light.png)

- **Taken from:** Claude in Chrome's "Claude needs your input".
- **Where jaal is stricter:** Nothing has been sent yet. jaal holds the real request until you answer.
- [Dark](shots/07-needs-dark.png)

### 8. It needs you, and you're in another app

Windows shows the notification and jaal stays in the background. The agent's call waits two minutes, then reads `needs_user` with a request id it can retry without acting twice.

![It needs you, and you're in another app](shots/08-outside-light.png)

- **Taken from:** Nobody. Aside refuses anything that needs asking when the caller is outside the app, except vault prompts.
- **Where jaal is stricter:** The agent can't answer for you, and a run with nobody there gets a no.
- **Not planned yet:** The Windows notification with its own buttons. The plan only names a toast.
- [Dark](shots/08-outside-dark.png) · 1920 [light](shots/08-outside-light-1920.png), [dark](shots/08-outside-dark-1920.png)

## 3. When jaal asks

### 9. A site it hasn't used

The session's page is a log of what the agent did. A new site asks there, with the agent's reason and how long the answer lasts.

![A site it hasn't used](shots/09-site-light.png)

- **Taken from:** Claude Desktop's `request_access`, which carries the address, the scope and the reason.
- **Where jaal is stricter:** Aside allows every site unless you add rules.
- **Not planned yet:** Asking per site for outside agents. Today's plan asks only for something outside the pairing.
- [Dark](shots/09-site-dark.png) · 1920 [light](shots/09-site-light-1920.png), [dark](shots/09-site-dark-1920.png)

### 10. A held save, at the button

Claude Code pressed Save. jaal stopped the request itself and shows what would be sent, from which account.

![A held save, at the button](shots/10-approve-light.png)

- **Taken from:** jaal's A4 approval. Codex asks for similar actions, but in its instructions to the model.
- **Where jaal is stricter:** Aside's "final confirm" is a line in the prompt, and `exec` turns it off. Here the request can't leave without you. Sends offer Once or This task, never Always.
- [Dark](shots/10-approve-dark.png) · 1920 [light](shots/10-approve-light-1920.png), [dark](shots/10-approve-dark-1920.png)

### 11. The other things that stop and ask

Send, buy, post, delete, download and upload use the same card, each with the facts you'd check.

![The other things that stop and ask](shots/11-kinds-light.png)

- **Taken from:** Claude Desktop holds downloads, refuses programs, and passes one file at a time with no file picker.
- **Where jaal is stricter:** Paying and deleting can only be allowed once, and paying always needs Windows Hello.
- **Not planned yet:** Held downloads, and uploads without a file picker. Both are recommended in the Claude teardown but aren't in the plan. Windows Hello on a purchase is new too.
- [Dark](shots/11-kinds-dark.png)

## 4. Signing in

### 12. jaal fills the login, and the tab is sealed

In the Agent profile a saved login fills without asking. The edge turns slate, and until the page moves on the agent gets a status and nothing else.

![jaal fills the login, and the tab is sealed](shots/12-sealed-light.png)

- **Taken from:** Aside's vault, including its default of filling agent logins without a prompt.
- **Where jaal is stricter:** Reads and screenshots are refused while sealed, and a login never fills on a site it isn't saved for.
- **Not planned yet:** The slate edge, and the panel that shows what the agent gets.
- [Dark](shots/12-sealed-dark.png) · 1920 [light](shots/12-sealed-light-1920.png), [dark](shots/12-sealed-dark-1920.png)

### 13. Your own login asks first

The same request in Personal, from a jaal thread. The card opens at the login field, and you pick the account and how long.

![Your own login asks first](shots/13-vaultask-light.png)

- **Taken from:** Aside's three scopes: Once, This task and Always.
- **Where jaal is stricter:** Aside fills here without asking unless you change a setting. jaal asks in every profile that's yours.
- [Dark](shots/13-vaultask-dark.png) · 1920 [light](shots/13-vaultask-light-1920.png), [dark](shots/13-vaultask-dark-1920.png)

### 14. Windows Hello

Saying yes runs Windows Hello before anything fills.

![Windows Hello](shots/14-hello-light.png)

- **Taken from:** Aside's Touch ID.
- **Where jaal is stricter:** A machine without Windows Hello refuses the fill.
- [Dark](shots/14-hello-dark.png)

### 15. 1Password

When jaal has no login for the site, it opens the 1Password extension's own menu. You pick there, and the agent waits without seeing the page.

![1Password](shots/15-onepassword-light.png)

- **Taken from:** Aside drives the same menu.
- **Where jaal is stricter:** Aside stores your 1Password password and types it to unlock. jaal never asks for it, stores it or types it.
- [Dark](shots/15-onepassword-dark.png)

### 16. A login jaal doesn't have

The agent says what it needs. You type the login into jaal's card and either save it for next time or use it once.

![A login jaal doesn't have](shots/16-credential-light.png)

- **Taken from:** Aside's `secrets.request`.
- **Where jaal is stricter:** A login used once disappears after one fill or 30 minutes, and the agent only learns that it signed in.
- [Dark](shots/16-credential-dark.png) · 1920 [light](shots/16-credential-light-1920.png), [dark](shots/16-credential-dark-1920.png)

### 17. A texted code

Only you get the text, so the tab comes to you with the reason. Type the code, press Give back, and the agent carries on.

![A texted code](shots/17-handoff-light.png)

- **Taken from:** Aside's `handOff` with a reason, and Codex's reasons.
- **Where jaal is stricter:** The code never reaches the agent. An injected page once tricked Perplexity's Comet into handing over an emailed code.
- [Dark](shots/17-handoff-dark.png) · 1920 [light](shots/17-handoff-light-1920.png), [dark](shots/17-handoff-dark-1920.png)

### 18. Passkeys, "are you human?" and the rest

Every other handoff says what to do and what happens next, including when you leave it waiting or aren't there.

![Passkeys, "are you human?" and the rest](shots/18-reasons-light.png)

- **Taken from:** Claude Desktop's CAPTCHA card, where a yes covers one check for three minutes, and Codex's number-matching hint.
- **Where jaal is stricter:** Agents don't make up passwords or finish sign-ups. Aside's do.
- **Not planned yet:** "Let it try" on a CAPTCHA, the number to tap, and "Run it now".
- [Dark](shots/18-reasons-dark.png)

### 19. A key from your terminal

You paste the key into `jaal secret set`. Claude Code fills it by name and only ever sees `[secret RESEND_API_KEY]`.

![A key from your terminal](shots/19-secret-light.png)

- **Taken from:** Aside's `secret set` and `secret()`, kept in memory for 30 minutes.
- **Where jaal is stricter:** The tab is sealed after the fill, and secrets never go to a remote machine. A key used in `fetch` is tied to one host.
- [Dark](shots/19-secret-dark.png) · 1920 [light](shots/19-secret-light-1920.png), [dark](shots/19-secret-dark-1920.png)

## 5. Vault and permissions in Settings

### 20. Settings › Vault › Agent access

Agents fill freely in their own profile and ask in yours. Cards always ask, and the wrong site is always refused.

![Settings › Vault › Agent access](shots/20-vault-light.png)

- **Taken from:** Aside's vault settings and their defaults.
- **Where jaal is stricter:** Your own profiles start at Ask first, and the locked rows can't be loosened. Aside has a setting that fills while its vault is locked. jaal has none.
- **Not planned yet:** "Vault" in place of today's Passwords page in Settings.
- [Dark](shots/20-vault-dark.png) · 1920 [light](shots/20-vault-light-1920.png), [dark](shots/20-vault-dark-1920.png)

### 21. One login's own rule

Open a login to see which agents can use it right now, and to set its own rule.

![One login's own rule](shots/21-vaultitem-light.png)

- **Taken from:** Aside's per-item override.
- **Where jaal is stricter:** Changing the password or the login's sites ends every permission it had.
- [Dark](shots/21-vaultitem-dark.png)

### 22. Recent activity

Thirty days of what agents asked for, what happened and why, with no secrets in it.

![Recent activity](shots/22-activity-light.png)

- **Taken from:** Aside's activity log.
- **Where jaal is stricter:** Refusals are listed with the reason, such as a lookalike site, and agents can't read the log.
- [Dark](shots/22-activity-dark.png)

## 6. The same job as a jaal thread

### 23. Asked in jaal

The approved thread page doing the same job on your own profile. The held save shows in the thread as well as at the button.

![Asked in jaal](shots/23-thread-light.png)

- **Taken from:** T3 Code's prompt box, as on the approved thread page.
- **Where jaal is stricter:** It's the same held request as frame 10, so a yes in either place counts once.
- [Dark](shots/23-thread-dark.png) · 1920 [light](shots/23-thread-light-1920.png), [dark](shots/23-thread-dark-1920.png)

### 24. Switch models mid-thread

The model chip opens on the prompt box. Your ChatGPT and Claude plans come first, then models running on this computer.

![Switch models mid-thread](shots/24-model-light.png)

- **Taken from:** T3 Code's model picker.
- **Where jaal is stricter:** With a local model, the pages it reads stay on this computer. The vault, approvals and sealing work the same for every model.
- **Not planned yet:** Local models. The plan has ChatGPT and Claude, with other agents later. Switching between the two mid-thread also needs a decision.
- [Dark](shots/24-model-dark.png)

### 25. A handoff inside the thread

When only you can do the next bit, the thread says so, shows the tab and takes you there.

![A handoff inside the thread](shots/25-inhandoff-light.png)

- **Taken from:** Aside's `handOff` with a reason.
- **Where jaal is stricter:** What you type in that tab stays out of the thread and out of the model.
- [Dark](shots/25-inhandoff-dark.png) · 1920 [light](shots/25-inhandoff-light-1920.png), [dark](shots/25-inhandoff-dark-1920.png)
