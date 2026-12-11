// Pieces every frame shares. Frames register themselves in window.FRAMES.
const q = new URLSearchParams(location.search);
const dark = q.get("theme") === "dark";
if (dark) document.documentElement.dataset.theme = "dark";
const W = Number(q.get("w") || 1366);
const H = W >= 1920 ? 1080 : 768;
document.documentElement.style.setProperty("--W", `${W}px`);
document.documentElement.style.setProperty("--H", `${H}px`);

const SYMBOLS = `
<symbol id="spool" viewBox="0 0 24 24">
  <rect class="tm-b" x="6.7" y="6" width="8.6" height="12"/>
  <rect class="tm-a" x="4.3" y="2.6" width="13.4" height="4.2" rx="1.7"/>
  <rect class="tm-a" x="4.3" y="17.2" width="13.4" height="4.2" rx="1.7"/>
  <path class="tm-l" stroke-width="2" stroke-linecap="butt" d="M6.7 10.6l8.6-2M6.7 14.8l8.6-2"/>
  <path class="tm-l" stroke-width="1.9" stroke-linecap="round" d="M15.3 13c3.6 0 5.9 1.6 5.9 4.1 0 1.8-1.2 3-2.9 3.3"/>
</symbol>
<symbol id="i-plug" viewBox="0 0 16 16"><path d="M6 2.5v3M10 2.5v3M4.5 5.5h7v2.2a3.5 3.5 0 0 1-7 0zM8 11.2v2.3"/></symbol>
<symbol id="i-book" viewBox="0 0 16 16"><path d="M3.5 3.2c1.6-.5 3.2-.3 4.5.8 1.3-1.1 2.9-1.3 4.5-.8v9.3c-1.6-.5-3.2-.3-4.5.8-1.3-1.1-2.9-1.3-4.5-.8zM8 4v9.3"/></symbol>
<symbol id="i-term" viewBox="0 0 16 16"><rect x="2.2" y="3" width="11.6" height="10" rx="2"/><path d="m5 6.4 1.8 1.6L5 9.6M8.4 10h2.6"/></symbol>
<symbol id="i-chev" viewBox="0 0 16 16"><path d="M6.2 3.5 10.7 8l-4.5 4.5"/></symbol>
<symbol id="i-down" viewBox="0 0 16 16"><path d="M4 6.4 8 10.4l4-4"/></symbol>
<symbol id="i-plus" viewBox="0 0 16 16"><path d="M8 3.2v9.6M3.2 8h9.6"/></symbol>
<symbol id="i-dots" viewBox="0 0 16 16"><circle cx="3.8" cy="8" r=".6"/><circle cx="8" cy="8" r=".6"/><circle cx="12.2" cy="8" r=".6"/></symbol>
<symbol id="i-check" viewBox="0 0 16 16"><path d="m3.6 8.4 2.8 2.8 6-6.4"/></symbol>
<symbol id="i-lock" viewBox="0 0 16 16"><rect x="3.8" y="7" width="8.4" height="6.2" rx="1.6"/><path d="M5.7 7V5.5a2.3 2.3 0 0 1 4.6 0V7"/></symbol>
<symbol id="i-x" viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8"/></symbol>
<symbol id="i-search" viewBox="0 0 16 16"><circle cx="7" cy="7" r="4.3"/><path d="m10.2 10.2 3 3"/></symbol>
<symbol id="i-folder" viewBox="0 0 16 16"><path d="M2.5 4.6c0-.7.5-1.2 1.2-1.2h2.6l1.4 1.5h4.6c.7 0 1.2.5 1.2 1.2v5.6c0 .7-.5 1.2-1.2 1.2H3.7c-.7 0-1.2-.5-1.2-1.2z"/></symbol>
<symbol id="i-link" viewBox="0 0 16 16"><path d="M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2-2a2.6 2.6 0 0 0-3.7-3.7l-.7.7M9.2 6.8a2.6 2.6 0 0 0-3.7 0l-2 2a2.6 2.6 0 0 0 3.7 3.7l.7-.7"/></symbol>
<symbol id="i-copy" viewBox="0 0 16 16"><rect x="5.5" y="5.5" width="7.5" height="7.5" rx="1.6"/><path d="M10.5 5.5V4.2c0-.7-.5-1.2-1.2-1.2H4.2C3.5 3 3 3.5 3 4.2v5.1c0 .7.5 1.2 1.2 1.2h1.3"/></symbol>
<symbol id="i-paste" viewBox="0 0 16 16"><rect x="3.5" y="3.5" width="9" height="10" rx="1.6"/><path d="M6 3.5V3c0-.6.4-1 1-1h2c.6 0 1 .4 1 1v.5M6 7.5h4M6 10h2.5"/></symbol>
<symbol id="i-shield" viewBox="0 0 16 16"><path d="M8 2.5 3.6 4.2v3.5c0 2.9 1.8 4.8 4.4 5.8 2.6-1 4.4-2.9 4.4-5.8V4.2z"/></symbol>
<symbol id="i-refresh" viewBox="0 0 16 16"><path d="M12.6 8.4A4.7 4.7 0 1 1 11.2 4.6M12.4 2.6v2.6H9.8"/></symbol>
<symbol id="i-pencil" viewBox="0 0 16 16"><path d="m10.4 3.4 2.2 2.2-6.9 6.9-2.8.6.6-2.8z"/></symbol>
<symbol id="i-trash" viewBox="0 0 16 16"><path d="M3.4 4.6h9.2M6.4 4.6V3.4h3.2v1.2M4.6 4.6l.6 8h5.6l.6-8"/></symbol>
<symbol id="i-sparkle" viewBox="0 0 16 16"><path d="M8 2.5c.4 2.6 1.4 3.8 4 4.3-2.6.5-3.6 1.6-4 4.2-.4-2.6-1.4-3.7-4-4.2 2.6-.5 3.6-1.7 4-4.3zM12.4 10.6c.2 1 .6 1.5 1.6 1.7-1 .2-1.4.6-1.6 1.6-.2-1-.6-1.4-1.6-1.6 1-.2 1.4-.7 1.6-1.7z"/></symbol>
<symbol id="i-gear" viewBox="0 0 16 16"><path d="M3 4.5h6M12 4.5h1M3 11.5h1M7 11.5h6"/><circle cx="10.5" cy="4.5" r="1.5"/><circle cx="5.5" cy="11.5" r="1.5"/></symbol>
<symbol id="i-sun" viewBox="0 0 16 16"><circle cx="8" cy="8" r="2.6"/><path d="M8 2v1.3M8 12.7V14M2 8h1.3M12.7 8H14M3.8 3.8l.9.9M11.3 11.3l.9.9M3.8 12.2l.9-.9M11.3 4.7l.9-.9"/></symbol>
<symbol id="i-layers" viewBox="0 0 16 16"><path d="M8 2.6 13.4 5.4 8 8.2 2.6 5.4zM2.6 8.2 8 11l5.4-2.8M2.6 10.8 8 13.6l5.4-2.8"/></symbol>
<symbol id="i-hist" viewBox="0 0 16 16"><path d="M2.8 8a5.2 5.2 0 1 0 1.5-3.7M2.6 2.8v2.6h2.6M8 5.2V8l1.9 1.3"/></symbol>
<symbol id="i-bookmark" viewBox="0 0 16 16"><path d="M4.4 2.8h7.2v10.6L8 11l-3.6 2.4z"/></symbol>
<symbol id="i-puzzle" viewBox="0 0 16 16"><path d="M6 3.4a1.4 1.4 0 0 1 2.8 0v.8h2.6c.4 0 .8.4.8.8v2.4h-.7a1.4 1.4 0 0 0 0 2.8h.7v2.4c0 .4-.4.8-.8.8H9v-.7a1.4 1.4 0 0 0-2.8 0v.7H3.6a.8.8 0 0 1-.8-.8V9.8h.7a1.4 1.4 0 0 0 0-2.8h-.7V5c0-.4.4-.8.8-.8H6z"/></symbol>
<symbol id="i-dl" viewBox="0 0 16 16"><path d="M8 2.8v7.4M4.9 7.3 8 10.4l3.1-3.1M3.2 13h9.6"/></symbol>
<symbol id="i-pulse" viewBox="0 0 16 16"><path d="M2.4 8.4h2.4l1.6-3.6 2.6 6.6 1.6-3h2.9"/></symbol>
<symbol id="i-agent" viewBox="0 0 16 16"><rect x="3" y="4.6" width="10" height="8" rx="2.2"/><path d="M8 2.4v2.2M6 8.2v.6M10 8.2v.6"/></symbol>
<symbol id="i-hand" viewBox="0 0 16 16"><path d="M5.2 8.6V4.2a1 1 0 0 1 2 0v3M7.2 7V3.2a1 1 0 0 1 2 0V7M9.2 7.2V4a1 1 0 0 1 2 0v5.4c0 2.4-1.5 4.2-3.9 4.2-1.7 0-2.6-.7-3.5-2.1L2.5 9.4a.95.95 0 0 1 1.6-1l1.1 1.4"/></symbol>
<symbol id="i-stop" viewBox="0 0 16 16"><rect x="4.4" y="4.4" width="7.2" height="7.2" rx="1.5"/></symbol>
<symbol id="i-eye" viewBox="0 0 16 16"><path d="M1.8 8s2.3-4.4 6.2-4.4S14.2 8 14.2 8s-2.3 4.4-6.2 4.4S1.8 8 1.8 8z"/><circle cx="8" cy="8" r="1.9"/></symbol>
<symbol id="i-eyeoff" viewBox="0 0 16 16"><path d="M3 3l10 10M6.3 3.9A6 6 0 0 1 8 3.6c3.9 0 6.2 4.4 6.2 4.4a11 11 0 0 1-1.8 2.3M10.1 11.9a6 6 0 0 1-2.1.5C4.1 12.4 1.8 8 1.8 8a11 11 0 0 1 2.3-2.8M6.7 6.7a1.9 1.9 0 0 0 2.6 2.6"/></symbol>
<symbol id="i-key" viewBox="0 0 16 16"><circle cx="5.4" cy="10.6" r="2.8"/><path d="M7.4 8.6 13 3M10.8 5.2l1.8 1.8"/></symbol>
<symbol id="i-up" viewBox="0 0 16 16"><path d="M8 12.8V3.4M4.4 7 8 3.4 11.6 7"/></symbol>
<symbol id="i-ul" viewBox="0 0 16 16"><path d="M8 10.4V3M4.9 5.9 8 2.8l3.1 3.1M3.2 13h9.6"/></symbol>
<symbol id="i-card" viewBox="0 0 16 16"><rect x="2" y="3.6" width="12" height="8.8" rx="1.8"/><path d="M2 6.6h12M4.6 9.8h2.4"/></symbol>
<symbol id="i-clock" viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.6"/><path d="M8 5v3.2l2 1.3"/></symbol>
<symbol id="i-send" viewBox="0 0 16 16"><path d="M13.4 2.6 7 9M13.4 2.6 9.3 13.4 7 9 2.6 6.7z"/></symbol>
<symbol id="i-finger" viewBox="0 0 16 16"><path d="M4 6.2a4.3 4.3 0 0 1 8 .6M3.6 9.2c.5-.8.4-1.6.5-2.2M6.2 13c.8-1.5 1-3.2 1-4.8a1 1 0 0 1 2 0c0 1.9-.3 3.8-1.1 5.4M11.9 8.8c0 1.5-.3 3-.8 4.4"/></symbol>
`;

const ic = (id, cls = "ic") => `<svg class="${cls}" viewBox="0 0 16 16"><use href="#i-${id}"/></svg>`;
const spool = (cls = "tm") => `<svg class="${cls}" viewBox="0 0 24 24"><use href="#spool"/></svg>`;
const PLATED = /vercel|github|linear|notion|resend/;
const icons = { "mail.google.com": "ico", "calendar.google.com": "ico" };
const fv = (host) => `<img class="fv${PLATED.test(host) ? " plate" : ""}" src="fav/${host}.${icons[host] ?? "png"}" alt="">`;
const LOGO = {
  claude: `<img class="lg" src="logo/claude.svg" alt="">`,
  codex: `<img class="lg" src="logo/codex-${dark ? "dark" : "light"}.svg" alt="">`,
  jaal: spool("lg tm"),
};
const sw = (on, locked) => `<span class="sw2${on ? " on" : ""}"${locked ? ' style="opacity:.45"' : ""}></span>`;
const btn = (kind, label, icon, key) => `<span class="btn ${kind}">${icon ? ic(icon) : ""}${label}${key ? `<span class="key">${key}</span>` : ""}</span>`;
const seg = (items, on) => `<span class="seg">${items.map((i) => `<span${i === on ? ' class="on"' : ""}>${i}</span>`).join("")}</span>`;
const facts = (rows) => `<dl class="facts">${rows.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join("")}</dl>`;
const caption = `
  <span class="wb"><svg viewBox="0 0 10 10"><path d="M0 5h10"/></svg></span>
  <span class="wb"><svg viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" rx="1.5"/></svg></span>
  <span class="wb"><svg viewBox="0 0 10 10"><path d="m.5.5 9 9M9.5.5l-9 9"/></svg></span>`;
const cursor = (x, y, who) => `<span class="cursor" style="left:${x}px;top:${y}px"><svg viewBox="0 0 20 20"><path d="M3.5 2.5 16 9.6l-5.6 1.3-2.9 5z" fill="var(--accent)" stroke="#fff" stroke-width="1.4" stroke-linejoin="round"/></svg>${who ? `<span>${who}</span>` : ""}</span>`;

// The one ask card. `cls` places it: "in" on a thread, "pop" over a tab, "mini" on a board.
const ask = ({ cls = "in", style = "", icon, title, sub, rows, scope, scopeNote, extra = "", note, acts }) => `
<section class="ask ${cls}" style="${style}">
  <div class="ask-head"><span class="ask-fv">${icon}</span><div><h2>${title}</h2><p>${sub}</p></div></div>
  ${rows ? facts(rows) : ""}${extra}
  ${scope ? `<div class="scope"><span>Allow</span>${seg(scope[0], scope[1])}<em>${scopeNote ?? ""}</em></div>` : cls === "mini" ? "" : `<div style="height:16px"></div>`}
  <div class="ask-foot"><span class="note">${note ?? ""}</span>${acts.join("")}</div>
</section>`;

const row = ({ icon, t, on, thread, tail = "", who = "" }) =>
  `<div class="srow${on ? " on" : ""}${thread ? " thread" : ""}">${icon}<span class="t">${t}</span>${who ? `<span class="who">${who}</span>` : ""}${tail}</div>`;
const tabIcon = (host, state) => (state ? `<span class="fvw ${state}">${fv(host)}<i></i>${state === "sealed" ? ic("lock") : ""}</span>` : fv(host));
const SPIN = '<span class="spin"></span>';
const NEED = '<span class="need"><i></i></span>';
const DONE = ic("check", "ic").replace('class="ic"', 'class="ic" style="width:14px;color:var(--ink-3)"');

// The window: which space, what its sidebar lists, what fills the page area.
const win = ({ space = "Personal", url, list, strip = "", badge = "", page, over = "" }) => {
  const agents = space === "Agents";
  return `
<div class="win${agents ? " agents" : ""}">
  <aside class="side">
    <div class="top">
      <span class="ib"><svg class="ic" viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="2.2"/><path d="M6.2 3v10"/></svg></span>
      <span class="ib"><svg class="ic" viewBox="0 0 16 16"><path d="M9.8 3.5 5.3 8l4.5 4.5"/></svg></span>
      <span class="ib off">${ic("chev")}</span><span class="ib">${ic("refresh")}</span><span class="grow"></span>${caption}
    </div>
    <div class="url">${url}</div>
    <div class="space">${agents ? ic("agent", "ic sq") : '<span class="sw"></span>'}<span>${space}</span>${agents ? "<small>Agent profile</small>" : ic("dots", "ic more")}</div>
    <div class="srow newtab">${ic("plus")}<span class="t">New tab</span></div>
    <div class="divider"><span>Today</span><hr></div>
    <div class="slist">${list}</div>
    <span class="grow"></span>
    ${strip}
    <div class="foot">
      <span class="ib"><svg class="ic" viewBox="0 0 16 16"><rect x="2.4" y="3" width="3" height="10" rx=".9"/><rect x="6.4" y="3" width="3" height="10" rx=".9"/><path d="m9.2 4.7 2.2-.6c.4-.1.8.1.9.5l2 7.3c.1.4-.1.8-.5.9l-2.2.6c-.4.1-.8-.1-.9-.5l-2-7.3c-.1-.4.1-.8.5-.9z"/></svg></span>
      <span class="grow"></span>
      <div class="spaces"><span class="sp${agents ? "" : " on"}" style="--c:42"><i></i></span><span class="sp" style="--c:250"><i></i></span><span class="sp" style="--c:155"><i></i></span><span class="sp${agents ? " on" : ""}">${ic("agent")}${badge ? '<b class="run"></b>' : ""}</span></div>
      <span class="grow"></span><span class="ib">${ic("plus")}</span>
    </div>
  </aside>
  ${page}${over}
</div>`;
};

const threadUrl = (slug) => `<span class="t"><b>jaal</b>/thread/${slug}</span>`;
const pageUrl = (host, path) => `<span class="t"><b>${host}</b>${path}</span>`;
const stripRow = (line, hot, title = "Claude Code") =>
  `<div class="strip${hot ? " hot" : ""}">${LOGO.claude}<div><b>${title}</b><small>${line}</small></div>${hot ? NEED : SPIN}</div>`;

// What you have open in Personal while agents work elsewhere.
const personal = (on) => `
  ${row({ icon: fv("canvas.instructure.com"), t: "Lecture 14: Paging", on })}
  ${row({ icon: fv("github.com"), t: "Fix flaky login test" })}
  ${row({ icon: fv("rust-lang.org"), t: "Understanding Ownership" })}
  ${row({ icon: fv("notion.so"), t: "Spring plan" })}
  ${row({ icon: fv("youtube.com"), t: "Lo-fi beats to study to" })}`;

// The Agents space: Claude Code's session with its tabs, then Codex's.
const agentList = ({ line, need, tail, on = "vercel", state = "busy", host = "vercel.com", tab = "Env variables · studi", extra = "" }) => `
  ${row({ icon: LOGO.claude, t: "Fix the contact form", thread: true, on: on === "thread", tail: tail ?? (need ? NEED : SPIN) })}
  <div class="say${need ? " need2" : ""}">${line}</div>
  <div class="kids">
    ${row({ icon: tabIcon(host, state), t: tab, on: on === "vercel" })}
    ${row({ icon: fv("github.com"), t: "studi/api/contact.ts" })}
    ${extra}
  </div>
  ${row({ icon: LOGO.codex, t: "Check mobile pricing", thread: true, tail: DONE })}
  <div class="say">Codex · done 12 min ago</div>`;

const bar = ({ chip = LOGO.claude, chipCls = "", title = "Fix the contact form", step, n = "", acts }) => `
<div class="bar"><span class="chip ${chipCls}">${chip}</span><b>${title}</b><span class="vs"></span><span class="stept">${step}</span><span class="stepn">${n}</span><span class="grow"></span>${acts.join("")}</div>`;
const TAKE = btn("fillb", "Take over", "hand");
const STOP = btn("ghost", "Stop", "stop");

// A thread page. Outside agents get a log with Stop, since only they can send it messages.
const threadPage = ({ you, ran, sum, steps, body = "", foot }) => `
<main class="page tp">
  <span class="close">${ic("x")}</span>
  <div class="doc"><div class="col">
    <div class="you"><p>${you}</p></div><div class="ran">${ran}</div>
    <div class="work2"><div class="wsum">${ic("down")}${sum}</div><div class="steps">${steps.join("")}</div></div>
    ${body}
  </div></div>
  <div class="reply-wrap2">${foot}</div>
</main>`;
const step = (icon, text, r = "") => `<div class="stp">${icon.startsWith("<") ? icon : ic(icon, "ic k")}${text}<span class="rr">${r}</span></div>`;
const liveStep = (text) => `<div class="stp live"><span class="dotn"></span>${text}</div>`;
const outFoot = `<div class="outfoot">${LOGO.claude}<span><b>Claude Code</b> runs this from T3 Code, in <span class="mono">studi</span></span><span class="grow"></span>${btn("ghost", "Open T3 Code")}${btn("raised", "Stop", "stop")}</div>`;
const RAN_OUT = `${LOGO.claude}Claude Code · through jaal mcp · 2:14 PM`;

window.FRAMES = {};
