// Mock pages of the sites in the story. They keep their own colors and follow the theme.
const at = (low, inner) => `<main class="page${low ? " low" : ""}"><div class="site">${inner}</div></main>`;

const lecture = () => `
<div class="art">
  <div class="k">CS 3410 · Systems · Lecture 14</div>
  <h1>Paging and TLBs</h1>
  <p>Every load and store names a virtual address. The page table turns it into a physical one, but the table lives in memory too, so a naive machine would pay for two accesses to make one.</p>
  <p>The translation lookaside buffer fixes that. It is a small cache of recent translations, checked in parallel with the first level cache. When the entry is there, translation costs nothing you can measure.</p>
  <svg viewBox="0 0 760 170" style="display:block;margin:22px 0;width:760px" font-family="inherit" font-size="13" fill="var(--s-ink)">
    <g fill="var(--s-sunk)" stroke="var(--s-line)"><rect x="1" y="52" width="150" height="60" rx="8"/><rect x="250" y="52" width="150" height="60" rx="8"/><rect x="560" y="12" width="198" height="54" rx="8"/><rect x="560" y="104" width="198" height="54" rx="8"/></g>
    <g fill="none" stroke="var(--s-ink-3)" stroke-width="1.5"><path d="M152 82h90M400 72c70 0 80-33 152-33M400 92c70 0 80 39 152 39"/><path d="m236 77 7 5-7 5M546 34l7 5-7 5M546 126l7 5-7 5"/></g>
    <text x="76" y="79" text-anchor="middle" font-weight="600">Virtual page</text><text x="76" y="98" text-anchor="middle" fill="var(--s-ink-2)">0x7f3a2</text>
    <text x="325" y="79" text-anchor="middle" font-weight="600">TLB</text><text x="325" y="98" text-anchor="middle" fill="var(--s-ink-2)">64 entries</text>
    <text x="659" y="36" text-anchor="middle" font-weight="600">Hit: frame number</text><text x="659" y="54" text-anchor="middle" fill="var(--s-ink-2)">1 cycle</text>
    <text x="659" y="128" text-anchor="middle" font-weight="600">Miss: walk the table</text><text x="659" y="146" text-anchor="middle" fill="var(--s-ink-2)">up to 4 loads</text>
    <text x="452" y="36" fill="#1a7f5a" font-weight="600">99%</text><text x="452" y="140" fill="#b3541e" font-weight="600">1%</text>
  </svg>
  <h2>What a miss costs</h2>
  <p>On a miss the hardware walks the table, one load per level. With four levels and cold caches that can pass 400 cycles, which is why a program that jumps between pages slows down long before it runs out of cache.</p>
</div>`;

// Vercel's environment variables page: the form Claude Code fills in.
const vercelEnv = ({ value, envs = "All environments", save = "Save", hlValue = false, hlSave = false, focusEnv = false, narrow = false }) => `
<div class="vt">${fv("vercel.com")}<span class="sl">/</span><b>kai</b><span class="sl">/</span><b>studi</b><span class="av"></span></div>
<div class="vn"><span>Overview</span><span>Deployments</span><span>Logs</span><span>Storage</span><span class="on">Settings</span></div>
<div class="vb${narrow ? " narrow" : ""}">
  <nav><span>General</span><span>Domains</span><b>Environment Variables</b><span>Git</span><span>Functions</span><span>Security</span></nav>
  <div>
    <h1>Environment Variables</h1><p class="sub">Values your functions read at build and run time.</p>
    <div class="vcard">
      <div class="in">
        <div style="display:grid;grid-template-columns:230px 1fr;gap:14px">
          <div><div class="sl2">Key</div><div class="sf m">RESEND_API_KEY</div></div>
          <div><div class="sl2">Value</div><div class="sf m${hlValue ? " hl" : ""}">${value}</div></div>
        </div>
        <div><div class="sl2">Environments</div><div class="sf" style="${focusEnv ? "box-shadow:inset 0 0 0 1.5px var(--s-ink)" : ""}">${envs}${ic("down")}</div></div>
      </div>
      <div class="ft"><span>New deployments pick this up.</span><span class="grow"></span><span class="sb${hlSave ? " hl" : ""}">${save}</span></div>
    </div>
    <div class="vcard" style="margin-top:18px">
      <div class="vrow" style="border:0">DATABASE_URL<small>Production, Preview · 41 days ago</small></div>
      <div class="vrow">NEXTAUTH_SECRET<small>Production, Preview · 41 days ago</small></div>
      <div class="vrow">CONTACT_TO<small>Production · 12 days ago</small></div>
    </div>
  </div>
</div>`;
const HIDDEN = `<span style="letter-spacing:2px">••••••••••••••••</span>`;
const TAG = (t) => `<span class="fld">${ic("lock")}${t}</span>`;

const login = ({ host, title, user, pass, button, color = "var(--s-btn)", on = "var(--s-on)", top = 92, under = "", userLabel = "Email", hl = "" }) => `
<div style="padding-top:${top}px"><div class="login">
  <img class="mk" src="fav/${host}.png" alt="" style="${dark && PLATED.test(host) ? "background:#e9e7e3;padding:4px" : ""}"><h1>${title}</h1>
  <div class="bx">
    <div><div class="sl2">${userLabel}</div><div class="sf">${user}</div></div>
    <div><div class="sl2">Password</div><div class="sf${hl}">${pass}</div></div>
    <span class="sb" style="background:${color};color:${on}">${button}</span>
  </div>${under}
</div></div>`;
