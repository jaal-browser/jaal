// 1. Connect an agent: the terminal side, the pairing card, the list in Settings.
const term = ({ style, icon, tab, body, input, cls = "" }) => `
<div class="osw term ${cls}" style="${style}">
  <div class="tt"><span class="tab">${icon ? `<img src="${icon}" alt="">` : ""}${tab}</span><span class="grow"></span>${caption}</div>
  <pre>${body}</pre>${input ? `<div class="inputb">${input}</div>` : ""}
</div>`;
const wtoast = (title, text, yes, no) => `
<div class="wtoast"><div class="wh">${spool()}jaal<span style="margin-left:auto;display:flex;gap:10px">${ic("dots")}${ic("x")}</span></div>
  <div class="wb2">${LOGO.claude}<div><h3>${title}</h3><p>${text}</p></div></div><div class="wacts"><span>${yes}</span><span>${no}</span></div></div>`;
const PS = `<span class="d">PS C:\\dev\\studi&gt;</span>`;
const CODEX_ICON = "logo/codex-dark.svg";

FRAMES.connect = () => {
  const x = W >= 1920 ? 140 : 24;
  const y = W >= 1920 ? 110 : 26;
  const w = W >= 1920 ? 880 : 724;
  const h = W >= 1920 ? 700 : 590;
  const x2 = x + w + 18;
  const w2 = W - x2 - x;
  return `<div class="desk">
  ${term({
    style: `left:${x}px;top:${y}px;width:${w}px;height:${h}px`, icon: "logo/claude.svg", tab: "Claude Code",
    body: `${PS} <span class="w">claude mcp add --scope user jaal -- jaal mcp</span>
Added stdio MCP server <span class="w">jaal</span> with command: <span class="w">jaal mcp</span> to user config

${PS} <span class="w">claude</span>
<span class="o">✻</span> <span class="w">Claude Code</span> <span class="d">· Opus 5.5 · C:\\dev\\studi</span>

<span class="d">&gt;</span> <span class="w">The contact form on studi stopped sending. Find out why and</span>
  <span class="w">fix it in Vercel.</span>

<span class="run k"></span>The form posts to Resend and gets a <span class="w">401</span>, so the sending key
  is bad or missing in production. I'll look at Vercel.

<span class="run"></span><span class="w">jaal - repl</span> <span class="d">(MCP)(title: "Open studi's Vercel settings")</span>
  <span class="d">⎿</span>  <span class="y">Waiting for you: connect Claude Code in jaal</span> <span class="d">(6s)</span>

<span class="o">✻</span> <span class="d">Working… (11s · esc to interrupt)</span>`,
    input: `&gt; <span style="background:#d6d6da;color:#16161a"> </span>`,
  })}
  <div class="osw t3" style="left:${x2}px;top:${y}px;width:${w2}px;height:336px">
    <div class="th"><img src="fav/t3code.png" alt="">T3 Code · Settings › Tools<span class="grow"></span>${caption}</div>
    <div class="tb2">
      <div><h3 style="font:600 15px/20px var(--sys)">Add MCP server</h3><p style="font-size:12.5px;color:var(--ink-3)">Every agent you run in T3 Code gets it.</p></div>
      <div class="fl">Name<div class="inp mono">jaal</div></div>
      ${seg(["URL", "Command"], "Command")}
      <div class="fl">Command<div class="inp mono focus">jaal mcp</div></div>
      <div style="display:flex;gap:8px;align-items:center"><span style="font-size:12px;color:var(--ink-3)">No token, no port. jaal asks you once.</span><span class="grow"></span>${btn("raised", "Cancel")}<span class="btn" style="background:var(--ink);color:var(--page);font-weight:600">Add server</span></div>
    </div>
  </div>
  ${term({
    style: `left:${x2}px;top:${y + 354}px;width:${w2}px;height:${h - 354}px`, icon: CODEX_ICON, tab: "Codex",
    body: `${PS} <span class="w">codex mcp add jaal -- jaal mcp</span>
Added global MCP server 'jaal'.

${PS} <span class="w">jaal status</span>
jaal 0.9 is running.
This terminal isn't connected yet. The first
call asks you in jaal.`,
  })}
  ${wtoast("Claude Code wants to use jaal", "Nothing opens until you say so.", "Choose what it may do", "Not now")}
</div>`;
};

const pairCard = () => `
<div class="scrim"></div>
<section class="pair">
  <div class="ask-head"><span class="ask-fv">${LOGO.claude}</span><div><h2>Let Claude Code use jaal?</h2>
    <p>Asked just now by <b>claude.exe</b>, signed by Anthropic, through T3 Code.</p></div></div>
  <div class="sec"><div class="fl" style="display:grid;grid-template-columns:96px 1fr;align-items:center">Name<div class="inp">Claude Code</div></div></div>
  <div class="sec"><div class="lab">Where it works</div>
    <div class="box">
      <div class="opt on"><span class="radio"></span><div><b>Agent profile</b><small>Its own cookies, logins and tabs, shared by your agents</small></div><span class="tag">Suggested</span></div>
      <div class="opt"><span class="radio"></span><div><b>A new profile for Claude Code</b><small>Nothing shared with Codex or your other agents</small></div></div>
      <div class="opt"><span class="radio"></span><div><b>Personal</b><small>Your own signed-in sites. Read only, until jaal closes</small></div></div>
    </div></div>
  <div class="sec"><div class="lab">What it may do</div>
    <div class="box">
      <div class="opt" style="grid-template-columns:1fr auto"><div><b>Open pages and act on them</b><small>Asks before the first visit to each site</small></div><span class="sel-btn" style="height:28px;font-size:12.5px">Ask for new sites${ic("down", "ic sm")}</span></div>
      <div class="opt" style="grid-template-columns:1fr auto"><div><b>Search your History, Rewind and memory</b><small>Off. It can't tell what you've been reading</small></div>${sw(false)}</div>
    </div></div>
  <div class="ask-foot" style="margin-top:16px"><span class="note">${ic("shield")}Sending, buying, posting and deleting always come back to you.</span>${btn("ghost", "Not now")}${btn("primary", "Connect", "", "Enter")}</div>
</section>`;

FRAMES.pair = () => win({
  url: pageUrl("canvas.school.edu", "/cs3410"), list: personal(true), badge: true,
  strip: stripRow("Wants to connect", true),
  page: at(false, lecture()), over: pairCard().replace('class="scrim"', 'class="scrim" style="left:236px;top:8px;right:8px;bottom:8px;border-radius:10px"').replace('class="pair"', `class="pair" style="left:calc(50% + 114px)"`),
});

const code = (logo, name, cmd) => `
<div class="r"><span class="logo" style="box-shadow:var(--raised-shadow)">${logo}</span><div class="txt"><div class="n"><b>${name}</b></div><div class="d"><code>${cmd}</code></div></div>${btn("raised sm", "Copy", "copy")}</div>`;

FRAMES.connected = () => settings("Connected agents", `
  <div class="ch"><div><div class="crumbs">AI ${ic("chev")}</div><h2>Connected agents</h2><p>Apps on this computer that can use jaal, each inside what you gave it.</p></div><div class="acts">${sw(true)}</div></div>
  <div class="gh">Your agents<span class="note">Lapse after 30 unused days</span></div>
  <div class="box">
    <div class="r sel"><span class="logo">${LOGO.claude}</span><div class="txt"><div class="n"><b>Claude Code</b><span class="tag">Agent profile</span></div><div class="d">4 threads since Dec 9 · asks for new sites</div></div><span class="st" style="color:var(--ink-2)">${SPIN} Fix the contact form</span>${ic("down", "ic chev")}</div>
    <div class="more-in">
      <dl class="kv" style="margin:0">
        <dt>Works in</dt><dd><span class="sel-btn" style="height:26px;font-size:12.5px">Agent profile${ic("down", "ic sm")}</span></dd>
        <dt>Sites</dt><dd><div class="spc"><span>${fv("vercel.com")}vercel.com${ic("x", "ic xx")}</span><span>${fv("github.com")}github.com${ic("x", "ic xx")}</span><span style="color:var(--ink-3)">Asks for the rest</span></div></dd>
        <dt>History, Rewind</dt><dd style="display:flex;align-items:center;gap:10px">${sw(false).replace("sw2", "sw2 sm")}<span style="color:var(--ink-3)">Can't search what you've read</span></dd>
        <dt>Program</dt><dd><code class="c">claude.exe</code> <span style="color:var(--ink-3)">signed by Anthropic. jaal warns you if that changes</span></dd>
      </dl>
      <div class="rowacts">${btn("ghost sm", "Show its threads", "hist")}${btn("danger sm", "Revoke", "x")}</div>
    </div>
    <div class="r"><span class="logo">${LOGO.codex}</span><div class="txt"><div class="n"><b>Codex</b><span class="tag">Own profile</span></div><div class="d">Last used 12 min ago · any site</div></div><span class="st ok"><i></i>Connected</span>${ic("chev", "ic chev")}</div>
    <div class="r dim"><span class="logo">${ic("term")}</span><div class="txt"><div class="n"><b>Build script</b></div><div class="d">Lapsed Dec 2 · it asks again next time</div></div>${btn("ghost sm", "Forget")}</div>
  </div>
  <div class="gh">Connect another</div>
  <div class="box">
    ${code(LOGO.claude, "Claude Code", "claude mcp add --scope user jaal -- jaal mcp")}
    ${code(LOGO.codex, "Codex", "codex mcp add jaal -- jaal mcp")}
    ${code(`<img src="fav/t3code.png" style="width:17px;border-radius:4px" alt="">`, "T3 Code", "Settings › Tools › Add MCP server, command: jaal mcp")}
  </div>`);
