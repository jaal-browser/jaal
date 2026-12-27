// 3. When jaal asks: a new site, a held save, and the other kinds.
const outStep = {
  open: step(fv("vercel.com"), `Opened <b>studi · Vercel</b>`, "Claude Code's tab"),
  logs: step("eye", "Read the last 50 function logs", "12 errors"),
  code: step(fv("github.com"), `Read <b>studi/api/contact.ts</b>`, "48 lines"),
};
const outYou = "The contact form on studi stopped sending. Find out why and fix it in Vercel.";

FRAMES.site = () => win({
  space: "Agents", url: threadUrl("fix-the-contact-form"), list: agentList({ line: "Needs you · open resend.com", need: true, on: "thread", tab: "Logs · studi" }),
  page: threadPage({
    you: outYou, ran: RAN_OUT, sum: "Working for 52s · 2 tabs",
    steps: [outStep.open, outStep.logs, outStep.code, liveStep("Waiting for you to allow a new site")],
    body: ask({
      icon: fv("resend.com"), title: "Let Claude Code open resend.com?", sub: "It says: the key in production is rejected, so I need to make a new one.",
      rows: [["Signed in", "No. The Agent profile has never been here"], ["Came from", `${fv("vercel.com")}A link on vercel.com`]],
      scope: [["Once", "This task", "Always for this site"], "This task"], scopeNote: "Until this thread ends, 2 hours at most",
      note: `${ic("shield")}This lets it read and click. Sending still asks.`, acts: [btn("ghost", "Deny"), btn("primary", "Allow", "", "Enter")],
    }),
    foot: outFoot,
  }),
});

FRAMES.approve = () => {
  const right = 8 + (W - 244 - 860) / 2 + 1;
  return win({
    space: "Agents", url: envUrl, list: agentList({ line: "Needs you · approve Save", need: true, state: "busy" }),
    page: at(true, vercelEnv({ value: TAG("RESEND_API_KEY"), envs: "Production only", hlSave: true })),
    over: `${bar({ step: "Needs you: approve <b>Save</b>", n: "Step 7", acts: [TAKE, STOP] })}<div class="edge"></div>${cursor(W - right - 22, 462, "Claude Code")}
    ${ask({
      cls: "pop", style: `right:${right + 92}px;top:${W >= 1920 ? 268 : 268}px;width:420px`,
      icon: fv("vercel.com"), title: `Press <span class="btnname">Save</span> on vercel.com?`, sub: "Adds a key to <b>studi's production</b> environment.",
      rows: [["Account", "kai <small>Agent profile</small>"], ["Key", "<code>RESEND_API_KEY</code>"], ["Value", `${TAG("secret")}<small>Claude Code can't see it</small>`], ["Sends", '<code style="font-size:12px;color:var(--ink-3)">POST /v10/projects/studi/env</code>']],
      scope: [["Once", "This task"], "Once"], scopeNote: "Asks again if anything changes",
      acts: [btn("ghost", "Deny"), btn("raised", "Take over", "hand"), btn("primary", "Approve", "", "Enter")],
    }).replace('<div class="ask-head">', '<i class="tipx" style="right:-6px;top:170px"></i><div class="ask-head">')}`,
  });
};

const mini = (label, card) => `<div class="bcol"><em>${label}</em>${ask({ cls: "mini", ...card })}</div>`;
const ok = (label) => [btn("ghost", "Deny"), btn("primary", label)];
FRAMES.kinds = () => `<div class="win"><div class="board c3"${W >= 1920 ? ' style="padding:0 290px"' : ""}>
  ${mini("Send", { icon: fv("mail.google.com"), title: "Send this email?", sub: "From <b>kai@example.com</b>, with no attachments.", rows: [["To", "maya@example.com <small>+2 more</small>"], ["Subject", "Study group on Thursday"], ["Body", "86 words <small>Read it</small>"]], note: "Once, or this task", acts: ok("Send") })}
  ${mini("Buy", { icon: fv("amazon.com"), title: "Pay $42.10 on amazon.com?", sub: "Arrives Monday. <b>1 item</b>, sold by Amazon.", rows: [["Item", "USB-C hub, 7 ports"], ["Card", `${ic("card")}Visa ending 4242`], ["Ship to", "Home"]], note: "Once only, with Windows Hello", acts: ok("Pay $42.10") })}
  ${mini("Post", { icon: fv("github.com"), title: "Create a public issue?", sub: "Anyone can read it in <b>jaal-browser/jaal</b>.", rows: [["Title", "Favicons blank after sleep"], ["Labels", "bug, windows"], ["Body", "10 lines <small>Read it</small>"]], note: "Once, or this task", acts: ok("Post") })}
  ${mini("Delete", { icon: fv("notion.so"), title: "Delete “Old roadmap”?", sub: "Goes to Notion's trash for <b>30 days</b>.", rows: [["Page", "Old roadmap"], ["Inside it", "14 pages"], ["Last edit", "Nov 3, by you"]], note: "Once only", acts: ok("Delete") })}
  ${mini("Download", { icon: ic("dl"), title: "Keep studi-logs.csv?", sub: "Held from <b>vercel.com</b>, not in your folder yet.", rows: [["Size", "2.1 MB <small>CSV</small>"], ["Goes to", "Claude Code's folder"], ["Checked", "Matches its type"]], note: "Programs and scripts are refused", acts: ok("Keep") })}
  ${mini("Upload", { icon: ic("ul"), title: "Give vercel.com a file?", sub: "Only this file. No file picker opens.", rows: [["File", "og-image.png <small>184 KB</small>"], ["From", "<code>studi\\public</code>"], ["To", "Project avatar"]], note: "Once, or this task", acts: ok("Upload") })}
</div></div>`;
