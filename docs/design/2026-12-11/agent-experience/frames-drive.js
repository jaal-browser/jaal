// 2. An agent drives jaal while you browse something else.
const studying = (strip, over = "") => win({
  url: pageUrl("canvas.school.edu", "/cs3410"), list: personal(true), badge: true, strip, page: at(false, lecture()), over,
});
FRAMES.background = () => studying(stripRow("Filling in a key · step 6"));

const envUrl = pageUrl("vercel.com", "/kai/studi/settings/environment-variables");
FRAMES.watch = () => win({
  space: "Agents", url: envUrl, list: agentList({ line: "Filling in RESEND_API_KEY · step 6" }),
  page: at(true, vercelEnv({ value: '<span class="ph">Value</span>', hlValue: true })),
  over: `${bar({ step: "Filling in <b>RESEND_API_KEY</b>", n: "Step 6", acts: [TAKE, STOP] })}<div class="edge"></div>${cursor(W / 2 + 385, 300, "Claude Code")}`,
});

FRAMES.takeover = () => win({
  space: "Agents", url: envUrl,
  list: agentList({ line: "Paused · you're driving", state: "held", tail: `<svg class="ic" style="width:14px;color:var(--ink-3)" viewBox="0 0 16 16"><path d="M5.5 4v8M10.5 4v8"/></svg>` }),
  page: at(true, vercelEnv({ value: '<span class="ph">Value</span>', envs: "Production only", focusEnv: true })),
  over: `${bar({ chip: ic("hand"), chipCls: "hand", title: "You're driving", step: "Claude Code paused at step 6", n: '<span class="tag" style="height:22px;border-radius:11px;padding:0 9px;font-size:12px">1 change</span>', acts: [btn("primary", "Give back"), STOP] })}
  <div class="seen" style="left:${236 + 190}px;top:48px;width:400px"><h3 style="font-size:12px;color:var(--ink-3)">Since Claude Code paused, you changed</h3>
    <div style="display:flex;gap:10px;align-items:center;margin-top:10px">${ic("pencil")}<b style="font-weight:600">Environments</b><s style="color:var(--ink-3)">All environments</s><span style="background:var(--accent-fill);border-radius:4px;padding:0 5px">Production only</span></div>
    <p style="margin:12px -16px -12px;padding:10px 16px;border-top:1px solid var(--pg-line);font-size:12px">Claude Code gets this list and a fresh look at the page.</p></div>`,
});

const toast = (title, text, primary, tail = "") => `
<div class="toast"><span class="ask-fv">${LOGO.claude}</span><div><h3>${title}</h3><p>${text}</p></div><span class="x">${ic("x")}</span>
  <div class="acts">${btn("primary", primary)}${btn("ghost", "Later")}<em>${tail}</em></div></div>`;
FRAMES.needs = () => studying(stripRow("Needs you on vercel.com", true),
  toast("Claude Code needs you", "It wants to save a key to studi's production environment on vercel.com.", "Review", "Nothing is sent until you do"));

FRAMES.outside = () => {
  const big = W >= 1920;
  return `<div class="desk">${term({
    style: big ? "left:300px;top:110px;width:1100px;height:800px" : "left:70px;top:36px;width:920px;height:692px", icon: "logo/claude.svg", tab: "Claude Code",
    body: `<span class="run k"></span><span class="w">jaal - repl</span> <span class="d">(MCP)(title: "Fill in the new key")</span>
  <span class="d">⎿</span>  filled <span class="w">Value</span> with <span class="w">[secret RESEND_API_KEY]</span>

<span class="run k"></span><span class="w">jaal - repl</span> <span class="d">(MCP)(title: "Save it")</span>
  <span class="d">⎿</span>  {
       "status": <span class="y">"needs_user"</span>,
       "request": "req_7f3",
       "waiting_for": "approve Save on vercel.com",
       "note": "jaal is showing this to the user. Nothing was sent.
                Retry with this request id. It runs once."
     }

<span class="run k"></span>jaal is holding the save until you approve it, so I'll keep
  that request open and check the rest of the form code.

<span class="run k"></span><span class="w">Read</span> <span class="d">(api/contact.ts)</span>
  <span class="d">⎿</span>  Read <span class="w">48</span> lines

<span class="run"></span><span class="w">jaal - repl</span> <span class="d">(MCP)(request: "req_7f3")</span>
  <span class="d">⎿</span>  <span class="y">Waiting for you in jaal: approve Save on vercel.com</span> <span class="d">(38s of 2m)</span>

<span class="o">✻</span> <span class="d">Working… (3m 12s · esc to interrupt)</span>`,
    input: `&gt; <span style="background:#d6d6da;color:#16161a"> </span>`,
  })}
  ${wtoast("Claude Code needs you", "Approve saving a key to studi on vercel.com.", "Review in jaal", "Later")}</div>`;
};
