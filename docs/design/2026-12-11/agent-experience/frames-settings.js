// 5. Settings › Vault: what agents may fill, one login's own rule, and the log.
const NAV = [
  ["gear", "General"], ["sun", "Appearance"], ["layers", "Tabs & Spaces"], ["search", "Search"], ["lock", "Privacy & Security"], ["hist", "Rewind"],
  ["key", "Vault"], ["", "Logins", "v"], ["", "Agent access", "v"], ["", "Recent activity", "v"], ["puzzle", "Extensions"],
  ["sparkle", "AI"], ["", "Tools", "a"], ["", "Skills", "a"], ["", "Connected agents", "a"], ["dl", "Updates"], ["pulse", "About"],
];
const settings = (on, body, over = "") => {
  const group = NAV.find(([, l]) => l === on)[2];
  const nav = NAV.filter(([, , s]) => !s || s === group).map(([i, l, s]) => `<div class="ni${s ? " sub" : ""}${l === on ? " on" : ""}">${i ? ic(i) : ""}<span>${l}</span></div>`).join("");
  return win({
    url: `${ic("gear")}<span class="t">Settings</span>`, list: personal(false), badge: true, strip: stripRow("Reading the logs · step 2"),
    page: `<main class="page"><div class="set"><div class="set-head"><h1>Settings</h1><span class="x">${ic("x")}</span></div>
      <div class="find">${ic("search")}<span>Search settings</span></div><div class="set-body"><nav class="nav">${nav}</nav><section class="content">${body}</section></div></div>${over}</main>`,
  });
};
const vaultHead = (title, text, acts = "") => `<div class="ch"><div><div class="crumbs">Vault ${ic("chev")}</div><h2>${title}</h2><p>${text}</p></div><div class="acts">${acts}</div></div>`;
const choice = (label, locked) => `<span class="sel-btn" style="${locked ? "background:transparent;color:var(--ink-3);padding-right:2px" : ""}">${locked ? ic("lock", "ic sm") : ""}${label}${locked ? "" : ic("down", "ic sm")}</span>`;
const srow = (n, d, right) => `<div class="r"><div class="txt"><div class="n">${n}</div><div class="d">${d}</div></div>${right}</div>`;

FRAMES.vault = () => settings("Agent access", `
  ${vaultHead("Agent access", "What agents may fill from your vault. They get a status back, never the password.", sw(true))}
  <div class="gh">Logins</div>
  <div class="box">
    ${srow(`${ic("agent")}Agent profile`, "Claude Code and Codex work here. 3 logins", choice("Allow"))}
    ${srow('<span style="width:10px;height:10px;border-radius:3px;margin:0 3px;background:oklch(0.62 0.13 42)"></span>Personal', "Your own logins. 86 saved", choice("Ask first"))}
    ${srow('<span style="width:10px;height:10px;border-radius:3px;margin:0 3px;background:oklch(0.6 0.13 250)"></span>Work', "Your own logins. 21 saved", choice("Ask first"))}
  </div>
  <div class="gh">Always</div>
  <div class="box">
    ${srow("Payment cards", "Asks every time, with Windows Hello", choice("Always ask", true))}
    ${srow("A login on a site it isn't saved for", "Refused, even if you'd say yes", choice("Refused", true))}
    ${srow("While the vault is locked", "Nothing fills", choice("Refused", true))}
  </div>
  <div class="gh">Logins with their own rule<span class="note">All 110 logins are under Logins</span></div>
  <div class="box">
    <div class="r"><span class="lead">${fv("stripe.com")}</span><div class="txt"><div class="n"><b>stripe.com</b></div><div class="d">kai@example.com</div></div>${choice("Never")}</div>
    <div class="r"><span class="lead">${fv("github.com")}</span><div class="txt"><div class="n"><b>github.com</b></div><div class="d">kai</div></div>${choice("Ask every time")}</div>
  </div>`);

const RULES = [["Use default", "Ask first, from Personal", true], ["Always allow", "Fills on its own sites without asking"], ["Ask every time", "No “this task” or “always” choices"], ["Never", "Agents don't see that it exists"]];
FRAMES.vaultitem = () => settings("Logins", `
  ${vaultHead("Logins", "86 in Personal. jaal fills them for you, and for agents when you let it.", btn("raised", "Add login", "plus"))}
  <div class="gh">Personal<span class="note">Ask first for agents</span></div>
  <div class="box">
    <div class="r"><span class="lead">${fv("amazon.com")}</span><div class="txt"><div class="n"><b>amazon.com</b></div><div class="d">kai@example.com</div></div>${ic("chev", "ic chev")}</div>
    <div class="r sel"><span class="lead">${fv("supabase.com")}</span><div class="txt"><div class="n"><b>supabase.com</b></div><div class="d">kai@example.com · used by Sol 4 min ago</div></div>${ic("down", "ic chev")}</div>
    <div class="more-in">
      <dl class="kv" style="margin:0">
        <dt>Password</dt><dd><span style="letter-spacing:2px">••••••••••••</span> <span style="color:var(--ink-3)">Show needs Windows Hello</span></dd>
        <dt>Fills on</dt><dd>supabase.com</dd>
        <dt>Let in now</dt><dd><div class="spc"><span>${LOGO.codex.replace('class="lg"', 'width="14" height="14"')}Sol, this task${ic("x", "ic xx")}</span><span style="color:var(--ink-3)">Ends in 1 h 56 min</span></div></dd>
        <dt>Agents</dt><dd style="position:relative"><span class="sel-btn" style="height:28px;font-size:12.5px">Use default${ic("down", "ic sm")}</span></dd>
      </dl>
      <div class="rowacts">${btn("ghost sm", "Edit", "pencil")}${btn("danger sm", "Delete", "trash")}</div>
    </div>
    <div class="r"><span class="lead">${fv("stripe.com")}</span><div class="txt"><div class="n"><b>stripe.com</b><span class="tag">Never for agents</span></div><div class="d">kai@example.com</div></div>${ic("chev", "ic chev")}</div>
    <div class="r"><span class="lead">${fv("github.com")}</span><div class="txt"><div class="n"><b>github.com</b><span class="tag">Asks every time</span></div><div class="d">kai</div></div>${ic("chev", "ic chev")}</div>
  </div>`, `<div class="menu" style="left:384px;top:484px;width:300px">${RULES.map(([n, d, on]) => `<div class="mi${on ? " on" : ""}"><span class="mt" style="flex:1"><span>${n}</span><small>${d}</small></span>${on ? ic("check") : ""}</div>`).join("")}</div>`);

const LOGS = {
  Today: [
    ["2:31 PM", "supabase.com", "Filled for", "codex", "Sol", "You said: this task", "ok"],
    ["2:31 PM", "supabase.com", "Approved with Windows Hello", "codex", "Sol", "Asked first", "ok"],
    ["2:22 PM", "resend.com", "Saved and filled for", "claude", "Claude Code", "You typed it on the card", "ok"],
    ["2:16 PM", "github.com", "Filled for", "claude", "Claude Code", "Allowed in the Agent profile", "ok"],
    ["2:15 PM", "github.com", "Refused for", "claude", "Claude Code", "Asked on g1thub.dev, not its site", "bad"],
  ],
  Yesterday: [
    ["11:40 PM", "amazon.com", "Card ending 4242 paid $42.10 for", "codex", "Sol", "Approved once", "ok"],
    ["3:00 AM", "stripe.com", "Denied for", "codex", "Codex", "Set to Never", "bad"],
  ],
};
FRAMES.activity = () => settings("Recent activity", `
  ${vaultHead("Recent activity", "Every time an agent asked for something in your vault. Kept 30 days. Agents can't read it.", `<span class="sel-btn">All agents${ic("down", "ic sm")}</span>`)}
  ${Object.entries(LOGS).map(([day, rows]) => `<div class="gh">${day}</div><div class="box">${rows.map(([time, host, what, logo, who, why, state]) => `
    <div class="r" style="min-height:48px"><span class="lead">${fv(host)}</span><div class="txt"><div class="n" style="gap:6px"><b>${host}</b><span style="color:var(--ink-2)">${what}</span>${LOGO[logo].replace('class="lg"', 'width="13" height="13"')}<span style="margin-left:-2px">${who}</span></div><div class="d">${why}</div></div>
    <span class="st ${state}"><i></i>${state === "ok" ? "Allowed" : "Refused"}</span><span class="num" style="width:62px;text-align:right;font-size:12px;color:var(--ink-3)">${time}</span></div>`).join("")}</div>`).join("")}`);
