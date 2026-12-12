// 4. Sign-ins: the vault, 1Password, a missing login, codes, and secrets from a terminal.
const ghLogin = (o = {}) => login({ host: "github.com", title: "Sign in to GitHub", userLabel: "Username or email", user: `kai-agent${TAG("jaal")}`.replace('class="fld"', 'class="fld" style="margin-left:auto"'), pass: `${HIDDEN}${TAG("jaal")}`.replace('class="fld"', 'class="fld" style="margin-left:auto"'), button: "Sign in", color: "#1f883d", on: "#fff", top: 78, ...o });
const SEAL_BAR = (step) => bar({ chip: ic("eyeoff"), chipCls: "seal", step, acts: [TAKE, STOP] });

FRAMES.sealed = () => win({
  space: "Agents", url: pageUrl("github.com", "/login"), list: agentList({ line: "Signing in to GitHub · sealed", state: "sealed", host: "github.com", tab: "Sign in to GitHub" }),
  page: at(true, ghLogin()),
  over: `${SEAL_BAR("<b>Sealed.</b> jaal filled your login, and Claude Code can't see this page")}<div class="edge seal"></div>
  <div class="seen" style="right:26px;top:68px;width:342px"><h3>What Claude Code gets</h3><p>A status, and nothing from the page.</p>
    <div class="code">&gt; jaal.sign_in(tab)
{ <b>"status"</b>: "filled",
  <b>"account"</b>: { "username": "kai-agent" } }

&gt; jaal.screenshot(tab)
<i>refused: sealed until the page changes</i></div>
    <p style="margin-top:10px;font-size:12px;color:var(--ink-3)">Allowed by Settings › Vault: logins fill without asking in the Agent profile.</p></div>`,
});

const sol = (line, host, tab, need) => `
  ${row({ icon: LOGO.codex, t: "Compare my usage", thread: true, tail: need ? NEED : SPIN })}
  <div class="say${need ? " need2" : ""}">${line}</div>
  <div class="kids">${row({ icon: tabIcon(host, need ? "held" : "busy"), t: tab, on: true })}</div>
  ${row({ icon: fv("canvas.instructure.com"), t: "Lecture 14: Paging" })}
  ${row({ icon: fv("github.com"), t: "Fix flaky login test" })}
  ${row({ icon: fv("notion.so"), t: "Spring plan" })}`;
const mid = 236 + (W - 244) / 2;
const acct = (on, name, sub) => `<div class="opt${on ? " on" : ""}"><span class="radio"></span><div><b>${name}</b><small>${sub}</small></div><span class="tag">${on ? "Last used" : "Saved Aug 3"}</span></div>`;
const picker = () => ask({
  cls: "pop", style: `left:${mid - 170}px;top:366px;width:420px`, icon: ic("key"), title: "Sign in to supabase.com for Sol?", sub: "jaal fills it. Sol gets “signed in” and nothing else.",
  extra: `<div style="padding:14px 18px 0"><div class="box">${acct(true, "kai@example.com", "jaal's vault, Personal")}${acct(false, "team@studi.app", "jaal's vault, Personal")}</div></div>`,
  scope: [["Once", "This task", "Always"], "Once"], scopeNote: "Ends once it signs in",
  note: "", acts: [btn("ghost", "Deny"), btn("raised", "Take over", "hand"), btn("primary", "Use Windows Hello", "finger")],
}).replace('<div class="ask-head">', '<i class="tipx" style="left:40px;top:-6px"></i><div class="ask-head">');
const supa = () => at(true, login({ host: "supabase.com", title: "Welcome back", user: '<span class="ph">you@example.com</span>', pass: '<span class="ph">Password</span>', button: "Sign in", color: "#3ecf8e", on: "#0f2a1d", top: 60 }));
const vaultAsk = (extra = "") => win({
  url: pageUrl("supabase.com", "/dashboard/sign-in"), list: sol("Needs you · sign in to Supabase", "supabase.com", "Sign in · Supabase", true), page: supa(),
  over: `${bar({ chip: LOGO.codex, title: "Compare my usage", step: "Needs you: <b>sign in to Supabase</b>", n: "Step 3", acts: [TAKE, STOP] })}<div class="edge"></div>${picker()}${extra}`,
});
FRAMES.vaultask = () => vaultAsk();
FRAMES.hello = () => vaultAsk(`<div class="scrim" style="z-index:30"></div>
  <div class="hello"><div class="hb"><div class="hh">Windows Security</div><h2>Making sure it's you</h2><p>jaal wants to fill your supabase.com login for Sol.</p>
    <svg class="face" viewBox="0 0 64 64"><path d="M8 20V12a4 4 0 0 1 4-4h8M44 8h8a4 4 0 0 1 4 4v8M56 44v8a4 4 0 0 1-4 4h-8M20 56h-8a4 4 0 0 1-4-4v-8M23 25v4M41 25v4M32 25v9h-3M23 42c5 5 13 5 18 0"/></svg>
    <p style="text-align:center">Looking for you…</p></div><div class="hf"><span>Use a PIN</span><span>Cancel</span></div></div>`);

FRAMES.onepassword = () => win({
  url: pageUrl("figma.com", "/login"), list: sol("Needs you · pick a login in 1Password", "figma.com", "Sign in to Figma", true),
  page: at(true, login({ host: "figma.com", title: "Sign in to Figma", user: '<span class="ph">Email</span>', pass: '<span class="ph">Password</span>', button: "Log in", color: "#0d99ff", on: "#fff", top: 60 })),
  over: `${bar({ chip: LOGO.codex, title: "Compare my usage", step: "Needs you: <b>pick a login in 1Password</b>. Sol is paused and can't see this page", acts: [btn("fillb", "Skip"), STOP] })}<div class="edge seal"></div>
  <div class="osw pm" style="left:${mid - 170}px;top:290px;width:340px;background:var(--s-bg);color:var(--s-ink);z-index:12;border-radius:12px">
    <div style="display:flex;align-items:center;gap:8px;height:40px;padding:0 14px;border-bottom:1px solid var(--s-line);font-size:12.5px;color:var(--s-ink-2)"><img src="fav/1password.com.png" width="18" height="18" style="border-radius:4px" alt="">1Password<span style="margin-left:auto">2 logins</span></div>
    <div style="display:flex;gap:12px;align-items:center;padding:10px 14px;background:rgb(13 99 255 / .1)"><img class="fv" style="width:28px;height:28px" src="fav/figma.com.png" alt=""><div><b style="font-weight:600">Figma</b><div style="font-size:12.5px;color:var(--s-ink-2)">kai@example.com</div></div><span style="margin-left:auto;font-size:12.5px;color:${dark ? "#7aa7ff" : "#0d63ff"};font-weight:600">Fill</span></div>
    <div style="display:flex;gap:12px;align-items:center;padding:10px 14px"><img class="fv" style="width:28px;height:28px" src="fav/figma.com.png" alt=""><div><b style="font-weight:600">Figma, studi team</b><div style="font-size:12.5px;color:var(--s-ink-2)">team@studi.app</div></div></div>
  </div>
  <div class="seen" style="right:28px;top:68px;width:290px"><h3>Not in jaal's vault</h3><p>jaal opened the 1Password extension's own menu. Pick there, and Sol carries on once you're signed in.</p>
    <p style="margin-top:8px;font-size:12px;color:var(--ink-3)">jaal never types your 1Password password and never sees the login.</p></div>`,
});

const outSteps2 = [outStep.logs, outStep.code, step("shield", `You let it open <b>resend.com</b>`, "This task")];
FRAMES.credential = () => win({
  space: "Agents", url: threadUrl("fix-the-contact-form"), list: agentList({ line: "Needs you · a login for Resend", need: true, on: "thread", state: "held", host: "resend.com", tab: "Log in · Resend" }),
  page: threadPage({
    you: outYou, ran: RAN_OUT, sum: "Working for 1m 20s · 3 tabs", steps: [...outSteps2, liveStep("Waiting for a login jaal doesn't have")],
    body: ask({
      icon: fv("resend.com"), title: "Claude Code needs a login for resend.com", sub: "None is saved in the Agent profile. What you type goes to jaal, and Claude Code never sees it.",
      extra: `<div style="display:grid;grid-template-columns:1fr 1fr;gap:12px;padding:14px 18px 0"><div class="fl">Email<div class="inp">agents@studi.app</div></div><div class="fl">Password<div class="inp focus"><span style="letter-spacing:2px">••••••••••</span><span class="caret"></span><span class="grow"></span>${ic("eye")}</div></div></div>
      <div class="scope"><span>Afterwards</span>${seg(["Save to the vault", "Use once"], "Save to the vault")}<em>Fills on resend.com for your agents</em></div><i hidden></i>`,
      scope: null, note: `<a style="display:inline-flex;gap:6px;align-items:center">${ic("hand")}Sign in on the page instead</a>`, acts: [btn("ghost", "Deny"), btn("primary", "Sign in", "", "Enter")],
    }).replace('<div style="height:16px"></div>', ""),
    foot: outFoot,
  }),
});

const codeBoxes = `<div style="display:flex;gap:8px;justify-content:center">${["4", "1", "", "", "", ""].map((c, i) => `<span class="sf" style="width:46px;height:52px;padding:0;justify-content:center;font-size:20px;${i === 2 ? "box-shadow:inset 0 0 0 2px #0969da" : ""}">${c}</span>`).join("")}</div>`;
FRAMES.handoff = () => win({
  space: "Agents", url: pageUrl("github.com", "/sessions/two-factor/sms"), list: agentList({ line: "Needs you · type the texted code", need: true, state: "held", host: "github.com", tab: "Two-factor · GitHub" }),
  page: at(true, `<div style="padding-top:84px"><div class="login" style="width:360px"><img class="mk" src="fav/github.com.png" alt="" style="${dark ? "background:#e9e7e3;padding:4px" : ""}"><h1>Two-factor authentication</h1><p style="text-align:center;color:var(--s-ink-2);margin-top:-8px">We texted a code to the phone ending 41.</p><div class="bx" style="margin-top:6px">${codeBoxes}<span class="sb" style="background:#1f883d;color:#fff">Verify</span></div></div></div>`),
  over: `${bar({ chip: ic("hand"), chipCls: "hand", title: "Your turn", step: "GitHub texted you a code. Claude Code is paused and can't see it", acts: [btn("primary", "Give back"), STOP] })}
  <div class="seen" style="right:28px;top:68px;width:300px"><h3>Type the code, then Give back</h3><p>Claude Code stopped here because only you get the text. It picks up where it left off and hears “signed in”, not the code.</p></div>`,
});

const hand = (label, icon, title, sub, rows, note, acts) => mini(label, { icon, title, sub, rows, note, acts });
FRAMES.reasons = () => `<div class="win agents"><div class="board c3"${W >= 1920 ? ' style="padding:0 290px"' : ""}>
  ${hand("Passkey", ic("finger"), "Sign in with your passkey", "Windows Hello opens its own window. An agent can't press it for you.", [["Site", `${fv("github.com")}github.com`], ["Account", "kai-agent"]], "Claude Code is paused", [btn("primary", "Go to tab")])}
  ${hand("“Are you human?”", ic("shield"), "cloudflare.com wants a person", "Do the check yourself, or let Claude Code try this one box.", [["Site", `${fv("cloudflare.com")}dash.cloudflare.com`], ["If yes", "One check, 3 minutes"]], "", [btn("ghost", "Let it try"), btn("primary", "Go to tab")])}
  ${hand("New account or password", ic("pencil"), "Make an account on resend.com", "Agents don't choose passwords. Sign up, and jaal offers to save it.", [["Site", `${fv("resend.com")}resend.com`], ["Filled in", "Name, email"]], "Claude Code is paused", [btn("primary", "Go to tab")])}
  ${hand("The site wants a tap on your phone", ic("key"), "Tap 58 on your phone", "Google shows a number. Match it in the Gmail app.", [["Site", `${fv("google.com")}accounts.google.com`], ["Account", "kai@example.com"]], "Carries on by itself", [btn("raised", "Go to tab")])}
  ${hand("You left it waiting", ic("clock"), "Still waiting after 2 minutes", "Claude Code was told “needs you”. The tab stays as it is.", [["For", "The texted code"], ["Next", "Finish whenever. It can ask again"]], "", [btn("ghost", "Cancel it"), btn("primary", "Go to tab")])}
  ${hand("Nobody's there", ic("x"), "Refused while you were away", "A scheduled run asked at 3:00 AM. jaal says no when nobody can answer.", [["For", "Login on stripe.com"], ["Told", "<code>denied</code>"]], "In Recent activity", [btn("raised", "Run it now")])}
</div></div>`;

FRAMES.secret = () => {
  const big = W >= 1920;
  const inner = { w: big ? 1180 : 900, h: big ? 860 : 660 };
  return `<div class="desk">
  <div class="osw" style="right:${big ? 120 : 22}px;top:${big ? 80 : 24}px;width:${inner.w}px;height:${inner.h}px"><div style="--W:${inner.w}px;--H:${inner.h}px">${win({
    space: "Agents", url: pageUrl("vercel.com", "/kai/studi/settings"), list: agentList({ line: "Filled RESEND_API_KEY · step 6", state: "sealed" }),
    page: at(true, vercelEnv({ value: TAG("RESEND_API_KEY"), envs: "Production only", narrow: true })),
    over: `${SEAL_BAR("Filled <b>RESEND_API_KEY</b>")}<div class="edge seal"></div>`,
  })}</div></div>
  ${term({
    style: big ? "left:110px;top:500px;width:760px;height:470px" : "left:22px;top:318px;width:640px;height:428px", icon: "", tab: "PowerShell",
    body: `${PS} <span class="w">jaal secret set RESEND_API_KEY</span>
Paste the value, then press Enter: <span class="d">(hidden)</span>
<span class="g">Kept in jaal's memory for 30 minutes.</span> Never written to disk.

${PS} <span class="w">jaal secret list</span>
<span class="d">NAME             HOST   EXPIRES</span>
RESEND_API_KEY   any    in 30 min

${PS} <span class="w">claude "The new key is in jaal. Put it in Vercel."</span>
<span class="run k"></span><span class="w">jaal - repl</span> <span class="d">(MCP)</span>
  <span class="d">⎿</span>  <span class="b">await</span> tab.fill(<span class="g">"Value"</span>, secret(<span class="g">"RESEND_API_KEY"</span>))
     filled <span class="w">Value</span> with <span class="y">[secret RESEND_API_KEY]</span>`,
  })}
</div>`;
};
