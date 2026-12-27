// 6. The same task as a jaal thread, on the approved thread page.
const composer = ({ ph = "Steer the agent, or ask a follow-up", model = "GPT-6.2 Sol", logo = LOGO.codex, open = false, pip = false }) => `
<div class="cbox${open ? " open" : ""}"><div class="ctext">${ph}</div><div class="foot-row"><span class="tb sq">${ic("plus")}${pip ? '<span class="pip"></span>' : ""}</span><span class="grow"></span>
  <span class="tb${open ? " open" : ""}">${logo.replace('class="lg"', "")}<b>${model}</b><span class="bars"><i class="on"></i><i class="on"></i><i class="on"></i><i></i></span>${ic("down", "ic sm")}</span><span class="csend stop"><i></i></span></div></div>`;
const solList = (line, need, host, tab) => `
  ${row({ icon: LOGO.codex, t: "Fix the contact form", thread: true, on: true, tail: need ? NEED : SPIN })}
  <div class="say${need ? " need2" : ""}">${line}</div>
  <div class="kids">${row({ icon: tabIcon(host, need ? "held" : "busy"), t: tab, who: "Sol" })}${row({ icon: fv("github.com"), t: "contact.ts", who: "yours" })}</div>
  ${personal(false)}`;
const ME = `<span class="chip2">${fv("github.com")}studi/api/contact.ts</span>`;
const solThread = ({ need = true, line, host = "vercel.com", tab = "Env variables", steps, sum, body, foot }) => win({
  url: threadUrl("fix-the-contact-form"), list: solList(line, need, host, tab),
  page: threadPage({ you: `The contact form on studi stopped sending. Look at ${ME} and fix it in Vercel.`, ran: `${LOGO.codex}GPT-6.2 Sol · High · 2:14 PM`, sum, steps, body, foot: `<div class="dock">${foot}</div>` }),
});
const S = {
  read: step(fv("github.com"), "Read <b>studi/api/contact.ts</b>", "48 lines"),
  logs: step(fv("vercel.com"), "Read studi's function logs", "12 errors"),
  key: step(fv("resend.com"), "Made a sending key on resend.com", "You approved"),
  fill: step(fv("vercel.com"), "Filled in <code>RESEND_API_KEY</code>", "3 fields"),
};

FRAMES.thread = () => solThread({
  line: "Needs you · approve Save", sum: "Working for 1m 48s · read 2 pages, signed in once",
  steps: [S.read, S.logs, S.key, S.fill, liveStep("Waiting for your OK")],
  body: `${ask({
    icon: fv("vercel.com"), title: `Press <span class="btnname">Save</span> on vercel.com?`, sub: "Adds a key to <b>studi's production</b> environment. The next deploy uses it.",
    rows: [["Account", "kai <small>Personal</small>"], ["Key", "<code>RESEND_API_KEY</code>"], ["Value", "<code>re_8f••••••••••••x7</code><small>The key it made on resend.com</small>"]],
    scope: [["Once", "This task"], "Once"], scopeNote: "Asks again if the site, account or key changes",
    note: `<a style="display:inline-flex;gap:6px;align-items:center;color:var(--accent-ink);font-weight:600">${ic("eye")}See the tab</a>`, acts: [btn("ghost", "Deny"), btn("raised", "Take over", "hand"), btn("primary", "Approve", "", "Enter")],
  })}`,
  foot: composer({}),
});

const lv = (n, label, on, tag = "") => `<div class="lv${on ? " sel" : ""}"><span class="bars">${[1, 2, 3, 4].map((i) => `<i${i <= n ? ' class="on"' : ""}></i>`).join("")}</span><span>${label}${tag}</span>${on ? ic("check", "ic check") : ""}</div>`;
const mrow = (logo, name, note, on) => `<div class="mrow${on ? " sel" : ""}">${logo}<b>${name}</b><span class="mn">${note}</span>${on ? ic("check", "ic check") : "<span></span>"}</div>`;
const chipGlyph = `<svg class="lg ic" viewBox="0 0 16 16"><rect x="4" y="4" width="8" height="8" rx="1.6"/><path d="M6.2 1.8v2M9.8 1.8v2M6.2 12.2v2M9.8 12.2v2M1.8 6.2h2M1.8 9.8h2M12.2 6.2h2M12.2 9.8h2"/></svg>`;
FRAMES.model = () => solThread({
  need: false, line: "Reading the function logs · step 2", sum: "Working for 24s · read 1 page", tab: "Logs · studi",
  steps: [S.read, `<div class="stp" style="color:var(--ink);font-weight:600">${SPIN}Reading studi's function logs ${fv("vercel.com")}</div>`], body: "",
  foot: `<div class="drawer pick">
    <div class="models">
      <div class="msearch">${ic("search")}<span>Find a model</span></div>
      <div class="mhead2">ChatGPT</div>${mrow(LOGO.codex, "GPT-6.2 Sol", "Default", true)}${mrow(LOGO.codex, "GPT-6 Luna", "Fast")}
      <div class="mhead2">Claude</div>${mrow(LOGO.claude, "Opus 5.5", "")}${mrow(LOGO.claude, "Sonnet 5.5", "")}
      <div class="mhead2">On this computer</div>${mrow(chipGlyph, "Qwen 3.5 30B", "Ollama · pages stay here")}
    </div>
    <div class="think"><h4>Thinking</h4>${lv(1, "Low")}${lv(2, "Medium")}${lv(3, "High", true)}${lv(4, "Max")}<span class="grow"></span><p>A switch takes effect on your next message. The thread, its tabs and what you approved stay.</p></div>
  </div>${composer({ open: true })}`,
});

FRAMES.inhandoff = () => solThread({
  line: "Needs you · GitHub texted a code", host: "github.com", tab: "Two-factor · GitHub", sum: "Working for 58s · read 1 page",
  steps: [S.read, S.logs, step("key", "Signed in to <b>github.com</b> with your login", "You approved"), liveStep("Waiting for a code only you have")],
  body: ask({
    icon: ic("hand"), title: "GitHub texted you a code", sub: "Type it in the tab. Sol is paused, can't see the code, and carries on when you give the tab back.",
    extra: `<div style="display:flex;gap:14px;align-items:center;margin:14px 18px 0;padding:12px;border-radius:10px;background:var(--sunk);box-shadow:inset 0 0 0 1px var(--pg-line)">
      <div class="thumb"><img src="fav/github.com.png" width="16" height="16" alt=""><i></i><span>${"<u></u>".repeat(6)}</span><em></em></div>
      <div style="flex:1"><div style="font-weight:600">Two-factor authentication</div><div style="font-size:12.5px;color:var(--ink-3)">github.com · held since 2:16 PM</div></div><span class="st need" style="margin-right:6px"><i></i>Your turn</span></div>`,
    note: `${ic("shield")}The code never reaches the thread.`, acts: [btn("ghost", "Skip"), btn("primary", "Open the tab", "", "Enter")],
  }),
  foot: composer({}),
});
