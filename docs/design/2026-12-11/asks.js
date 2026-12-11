const q = new URLSearchParams(location.search);
const state = q.get("state") || "b-submit";
const theme = q.get("theme") || "light";
document.documentElement.dataset.theme = theme;

const paths = {
  plus: '<path d="M8 3.2v9.6M3.2 8h9.6"/>', down: '<path d="M4 6.4 8 10.4l4-4"/>', x: '<path d="m4 4 8 8M12 4l-8 8"/>',
  check: '<path d="m3.6 8.4 2.8 2.8 6-6.4"/>', up: '<path d="M8 12.8V3.4M4.4 7 8 3.4 11.6 7"/>',
  hand: '<path d="M5 8.2V4.4a1 1 0 0 1 2 0v3M7 7.2V3.2a1 1 0 0 1 2 0v4M9 7.4V4a1 1 0 0 1 2 0v4.4M11 8V5.8a1 1 0 0 1 2 0v3.6c0 2.6-1.6 4.4-4.2 4.4-2 0-3-.9-3.9-2.5L3.2 8.5a1 1 0 0 1 1.7-1z"/>',
  lock: '<rect x="3.4" y="7" width="9.2" height="6.4" rx="1.6"/><path d="M5.4 7V5.2a2.6 2.6 0 0 1 5.2 0V7"/>',
  eye: '<path d="M1.8 8s2.3-4.4 6.2-4.4S14.2 8 14.2 8s-2.3 4.4-6.2 4.4S1.8 8 1.8 8z"/><circle cx="8" cy="8" r="1.9"/>',
  face: '<path d="M2.6 5.4V3.8a1.2 1.2 0 0 1 1.2-1.2h1.6M10.6 2.6h1.6a1.2 1.2 0 0 1 1.2 1.2v1.6M13.4 10.6v1.6a1.2 1.2 0 0 1-1.2 1.2h-1.6M5.4 13.4H3.8a1.2 1.2 0 0 1-1.2-1.2v-1.6M5.9 6.2v.8M10.1 6.2v.8M5.8 9.6c1.2 1.2 3.2 1.2 4.4 0"/>',
  open: '<path d="M6.4 3.6H4.2a1.2 1.2 0 0 0-1.2 1.2v7a1.2 1.2 0 0 0 1.2 1.2h7a1.2 1.2 0 0 0 1.2-1.2V9.6M9.4 3h3.6v3.6M12.8 3.2 7.6 8.4"/>',
  lib: '<rect x="2.4" y="3" width="3" height="10" rx=".9"/><rect x="6.4" y="3" width="3" height="10" rx=".9"/><path d="m9.2 4.7 2.2-.6c.4-.1.8.1.9.5l2 7.3c.1.4-.1.8-.5.9l-2.2.6c-.4.1-.8-.1-.9-.5l-2-7.3c-.1-.4.1-.8.5-.9z"/>',
};
const ic = (n) => `<svg class="ic" viewBox="0 0 16 16">${paths[n]}</svg>`;
const fav = (d) => `<img class="fv" src="../2026-12-08/composer/fav/${d}.png" alt="">`;
const codex = `<img class="logo" src="../2026-12-08/composer/logo/codex-${theme}.svg" alt="">`;
const olin = `<span class="olin"><svg viewBox="0 0 16 16"><path d="M1.6 3.4c2.3-.6 4.2-.3 5.8.9v8.9c-1.6-1.1-3.5-1.4-5.8-.9zM14.4 3.4c-2.3-.6-4.2-.3-5.8.9v8.9c1.6-1.1 3.5-1.4 5.8-.9z"/></svg></span>`;
const kbd = "<kbd>Ctrl Enter</kbd>";

const shot = (w, h, scale, x, y, done = true) => `<div class="shot" style="width:${w};height:${h}px"><div class="site" style="transform:translate(${x}px,${y}px) scale(${scale})">
  <header>${olin.replace('class="olin"', 'class="olin" style="width:24px;height:24px;margin-right:-14px"')}<b>Olin Library</b><span>Hours</span><span>Study rooms</span><span style="margin-left:auto">maya23</span></header>
  <h2>Reserve a study room</h2>
  <div class="sum"><div class="f yes"><small>Date</small>Thu, Dec 10</div><div class="f yes"><small>Start</small>4:00 PM</div><div class="f yes"><small>Duration</small>2 hours</div><div class="f"><small>Name</small>Maya</div></div>
  <div class="room yes"><i></i><b>Room 204</b><span>6 seats, whiteboard</span></div>
  <div class="room"><i></i><b>Room 210</b><span>4 seats</span></div>
  <div class="go ${done ? "held" : ""}">Reserve room</div><div style="height:26px"></div></div></div>`;
const cursor = (l, t) => `<div class="cur" style="left:${l}px;top:${t}px"><svg viewBox="0 0 18 18"><path d="M3 2.5 14.5 8 9.3 9.7 7.2 15z"/></svg><span>Sol</span></div>`;
const withCursor = (s, l, t) => s.replace(/<\/div>$/, cursor(l, t) + "</div>");

const facts = (rows) => `<dl class="facts">${rows.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join("")}</dl>`;
const scope = (names, on = 0) => `<span class="scope">${names.map((n, i) => `<span class="${i === on ? "on" : ""}">${n}</span>`).join("")}</span>`;
const accounts = `<div style="margin-top:12px">
  <div class="acct on"><span class="av" style="--c:254">M</span><div><b>maya23@olin.edu</b><small>Used here this morning</small></div>${ic("check")}</div>
  <div class="acct"><span class="av" style="--c:155">S</span><div><b>studygroup@olin.edu</b><small>Saved in August</small></div></div></div>`;

const asks = {
  submit: {
    title: `Press <span class="sbtn">Reserve room</span> on library.olin.edu?`,
    why: "Nothing has been sent yet.",
    body: facts([["Room", "204 <span>6 seats, whiteboard</span>"], ["When", "Thu, Dec 10, 4:00 to 6:00 PM"], ["As", "maya23"]]),
    picture: true, yes: `Approve ${kbd}`, take: true, say: "Or tell Sol what to change",
    now: "Waiting for your OK", more: "",
  },
  signin: {
    title: `${olin} Sign in to library.olin.edu?`, why: "jaal types the password. Sol only hears that you’re signed in.", body: accounts,
    scope: scope(["Once", "This thread", "Always here"]), yes: `${ic("face")} Sign in`, now: "Needs your login",
  },
  login: {
    title: `${olin} Sol needs a login for library.olin.edu`, why: "You have none saved. What you type stays in jaal, and Sol never sees it.",
    body: `<div class="flds"><div class="fld">maya23@olin.edu</div><div class="fld">••••••••••<span class="caret" style="margin:0 0 0 2px"></span>${ic("eye")}</div></div>`,
    scope: scope(["Save it", "Use once"]), yes: "Sign in", now: "Needs a login you haven’t saved",
  },
  code: {
    title: `${olin} Olin texted you a code`, why: "Type it in the tab. Sol is paused and can’t see it.",
    body: "", yes: `${ic("open")} Go to the tab`, no: "Skip", now: "Needs a code only you have",
  },
  pay: {
    title: `Pay $42.10 to ${fav("amazon.com")} Amazon?`, why: "jaal asks every time money moves.",
    body: facts([["For", "USB-C hub, 7 ports"], ["With", "Visa ending 4242"], ["To", "Home, arrives Monday"]]),
    yes: `${ic("face")} Pay $42.10`, take: true, say: "Or tell Sol what to change", now: "Waiting for your OK",
  },
  tool: {
    title: `${fav("github.com")} Let Sol create a GitHub issue?`, why: "Anyone can read it in jaal-browser/jaal.",
    body: facts([["Title", "Favicons go blank after sleep"], ["Text", "After the laptop sleeps, every tab loses its icon…"]]),
    scope: scope(["Once", "This thread"]), yes: `Create ${kbd}`, say: "Or tell Sol what to change", now: "Waiting for your OK",
  },
};

const [dir, kind] = state === "drive" ? ["drive", "submit"] : state.split("-");
const ask = asks[kind] || asks.submit;
const prompts = { pay: "Order another USB-C hub like the one I have.", tool: "File the favicon bug we talked about." };
const prompt = prompts[kind] || "Book a study room for Thursday at 4, two hours, with a whiteboard.";
const title = { pay: "Order a USB-C hub", tool: "File the favicon bug" }[kind] || "Book a study room";
const tab = { pay: [fav("amazon.com"), "Checkout · Amazon"], tool: [fav("github.com"), "Issues · jaal"] }[kind] || [olin, kind === "submit" ? "Reserve a room" : "Sign in · Olin"];

const line = (mark, text, r = "", cls = "") => `<div class="tl ${cls}"><span class="nd">${mark}</span><span>${text}</span><span class="r">${r}</span></div>`;
const approved = `<span class="ok">${ic("check")}You approved</span>`;
const trails = {
  submit: [line(olin, "Signed in as <b>maya23</b>", approved), line(olin, "Read Thursday’s free rooms", "9 rooms"), line(olin, "Filled in <b>Room 204</b>, 4:00 to 6:00 PM", "4 fields")],
  pay: [line(fav("amazon.com"), "Found your last order", "Aug 12"), line(fav("amazon.com"), "Added <b>USB-C hub, 7 ports</b>", "$42.10")],
  tool: [line(fav("github.com"), "Searched open issues for <b>favicon</b>", "No match")],
};
const trail = trails[kind] || [line(olin, "Opened <b>Study rooms</b>"), line(olin, "Pressed <b>Reserve</b>", "Asks for a sign-in")];
const now = dir === "drive"
  ? line('<span class="spin"></span>', 'Picking <b>Room 204</b>', "Step 4", "now")
  : line('<span class="pulse"></span>', ask.now, "", "now");

const h3 = `<h3>${ask.title}</h3><p class="why">${ask.why}</p>`;
const buttons = `${ask.take || kind === "signin" || kind === "login" ? `<span class="bt">${ic("hand")}Take over</span>` : ""}<span class="bt">${ask.no || "Deny"}</span><span class="bt p">${ask.yes}</span>`;

const cardA = () => `<div class="cardA ask"><div class="in ${ask.picture ? "" : "one"}"><div>${h3}${ask.body}</div>${ask.picture ? withCursor(shot("100%", 148, 0.4, -26, -34), 168, 104) : ""}</div>
  <div class="bar">${ask.scope || `<span class="lock" style="margin-left:8px">${ic("lock")}Asks again if anything changes</span>`}<span class="grow"></span>${buttons}</div></div>`;

const chip = `<span class="tb">${codex}<b>GPT-6.2 Sol</b><span class="lvl">High</span><svg class="ic sm" viewBox="0 0 16 16">${paths.down}</svg></span>`;
const plain = (words) => `<div class="box"><div class="text"><span class="ph">${words}</span></div><div class="foot-row"><span class="tb sq">${ic("plus")}</span><span class="grow"></span>${chip}<span class="send stop"><i></i></span></div></div>`;
const boxB = () => `<div class="box asks"><div class="ask ${ask.picture ? "two" : ""}"><div>${h3}${ask.body}</div>${ask.picture ? withCursor(shot("100%", 140, 0.38, -26, -34), 158, 97) : ""}</div>
  ${ask.say ? `<div class="say">${ask.say}</div>` : '<div style="height:12px"></div>'}
  <div class="bar">${ask.scope || (ask.say ? `<span class="tb sq">${ic("plus")}</span>` : `<span class="lock" style="margin-left:8px">${ic("lock")}The code never reaches the thread</span>`)}<span class="grow"></span>${buttons}</div></div>`;

const live = `<div class="live">${withCursor(shot("100%", 300, 0.906, 0, -18, false), 168, 168)}
  <div class="cap">${olin}<span style="margin-left:6px">library.olin.edu</span><span class="grow"></span><span class="bt">${ic("open")}Open</span><span class="bt f">${ic("hand")}Take over</span></div></div>`;

const claude = '<img class="logo" src="../2026-12-08/composer/logo/claude.svg" alt="">';
const t3 = fav("t3code");
const outside = dir === "out";
const mark = kind === "work" ? '<span class="spin"></span>' : '<span class="need"><i></i></span>';
const groups = `
    <div class="grp"><div class="gh">${claude}<div><b>Book a study room</b><small>Claude Code</small></div>${mark}<svg class="ic" viewBox="0 0 16 16">${paths.down}</svg></div>
      <div class="row on"><span class="fvw">${olin}</span><span class="t">${kind === "signin" ? "Sign in · Olin" : "Reserve a room"}</span></div>
      <div class="row"><span class="fvw">${fav("google.com")}</span><span class="t">olin library whiteboard r…</span></div></div>
    <div class="grp shut"><div class="gh">${t3}<div><b>Check the landing page</b><small>T3 Code · 4 tabs</small></div><svg class="ic" viewBox="0 0 16 16">${paths.down}</svg></div></div>`;
const overPage = () => {
  const a = asks[kind];
  return `<div class="over"><div class="box asks"><div class="ask"><p class="from">${claude}<b>Claude Code</b>Book a study room</p><h3>${a.title.replace(olin, "")}</h3><p class="why">${a.why.replace("Sol", "Claude")}</p>${kind === "submit" ? "" : a.body}</div><div style="height:12px"></div>
  <div class="bar">${a.scope ? a.scope.replace("This thread", "This task") : `<span class="lock" style="margin-left:8px">${ic("lock")}Asks again if anything changes</span>`}<span class="grow"></span><span class="bt">Deny</span><span class="bt p">${a.yes}</span></div></div></div>`;
};
const outsidePage = () => {
  const site = shot("100%", 0, 1, 0, 0, kind === "submit").replace(/^<div class="shot"[^>]*>/, '<div class="full">');
  const at = { submit: [640, 326], work: [250, 216], signin: [606, 248] }[kind];
  const login = `<div class="full"><div class="site"><header>${olin.replace('class="olin"', 'class="olin" style="width:24px;height:24px;margin-right:-14px"')}<b>Olin Library</b><span>Hours</span><span>Study rooms</span></header>
    <div class="login"><h2>Sign in</h2><div class="f">Olin email</div><div class="f">Password</div><div class="go">Sign in</div></div></div></div>`;
  return `${withCursor(kind === "signin" ? login : site, ...at).replace("<span>Sol</span>", "<span>Claude</span>")}
  ${kind === "work" ? "" : overPage()}
  <div class="strip">${claude}<span><b>Claude Code</b> ${kind === "work" ? "is picking Room 204" : "is waiting for you"}</span><span class="grow"></span><span class="bt">${ic("hand")}Take over</span><span class="bt">Stop</span></div>`;
};

document.getElementById("win").innerHTML = `
<aside class="side">
  <div class="top"><span class="ib"><svg class="ic" viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="2.2"/><path d="M6.2 3v10"/></svg></span><span class="ib"><svg class="ic" viewBox="0 0 16 16"><path d="M9.8 3.5 5.3 8l4.5 4.5"/></svg></span><span class="ib off"><svg class="ic" viewBox="0 0 16 16"><path d="M6.2 3.5 10.7 8l-4.5 4.5"/></svg></span><span class="ib"><svg class="ic" viewBox="0 0 16 16"><path d="M12.6 8.4A4.7 4.7 0 1 1 11.2 4.6M12.4 2.6v2.6H9.8"/></svg></span><span class="grow"></span>
  <span class="wb"><svg viewBox="0 0 10 10"><path d="M0 5h10"/></svg></span><span class="wb"><svg viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" rx="1.5"/></svg></span><span class="wb"><svg viewBox="0 0 10 10"><path d="m.5.5 9 9M9.5.5l-9 9"/></svg></span></div>
  <div class="url"><span class="t">${outside ? "<b>library.olin.edu</b>/rooms" : `<b>jaal</b>/thread/${title.toLowerCase().replace(/\W+/g, "-")}`}</span></div>
  <div class="space"><span class="sw"></span><span>Personal</span></div>
  <div class="row newtab">${ic("plus")}<span class="t">New tab</span></div>
  <div class="divider"><span>Today</span><hr></div>
  <div class="list">
    ${outside ? groups : `<div class="row on thread">${codex}<span class="t">${title}</span>${dir === "drive" ? '<span class="spin"></span>' : '<span class="need"><i></i></span>'}</div>
    <div class="kids"><div class="row here"><span class="fvw">${tab[0]}<i></i></span><span class="t">${tab[1]}</span><span class="who">Sol</span></div></div>`}
    <div class="row">${fav("rust-lang.org")}<span class="t">Understanding Ownership</span></div>
    <div class="row">${fav("github.com")}<span class="t">Fix flaky login test · PR #214</span></div>
    <div class="row">${fav("vercel.com")}<span class="t">Redeploy studi</span></div>
    <div class="row">${fav("youtube.com")}<span class="t">Lo-fi beats to study to</span></div>
  </div>
  <span class="grow"></span>
  <div class="foot"><span class="ib">${ic("lib")}</span><span class="grow"></span><div class="spaces"><span class="sp on" style="--c:254"><i></i></span><span class="sp" style="--c:42"><i></i></span><span class="sp" style="--c:155"><i></i></span></div><span class="grow"></span><span class="ib">${ic("plus")}</span></div>
</aside>
<main class="page">${outside ? outsidePage() : `
  <span class="close">${ic("x")}</span>
  <div class="doc"><div class="col">
    <div class="you"><p>${prompt}</p></div>
    <div class="ran">${codex}GPT-6.2 Sol · High · 9:41 PM</div>
    <div class="trail">${(dir === "drive" ? trail.slice(0, 2) : trail).join("")}${now}</div>
    ${dir === "a" ? cardA() : dir === "drive" ? live : ""}
  </div></div>
  <div class="reply-wrap"><div class="dock">${dir === "b" ? boxB() : plain(dir === "a" ? "Or tell Sol what to change" : "Steer Sol, or ask a follow-up")}</div></div>`}
</main>`;
