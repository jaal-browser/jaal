// The agent-guard steps of check-browser-service.ts: what a leased tab may
// write, with several tabs of one site leased at once, what it may save to
// the user's disk and how it gets files from there. The pages live on
// http://localhost, away from the rest of the check on 127.0.0.1, so the
// two share no service worker. crates/jaal-ui/src/agent_guard_check.rs runs
// each command.
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { record, waitFor } from "./accept";

type Answer = { ok?: unknown; error?: string };
type Target = { ref: string; role: string; name: string };
type Approval = {
  id: string; kind: string; path: string; method: string; url: string; worker?: string;
  fields: { name: string; value: string }[];
  upload?: { multiple: boolean; accept: string[] };
  file?: { name: string; size?: number; type: string; host: string };
  outcome?: string; reason?: string;
};

const REPORT = "a report the agent asked for\n";

const WORKER = `
  addEventListener("activate", event => event.waitUntil(clients.claim()));
  addEventListener("message", event => event.waitUntil(
    fetch("/agents/write/" + event.data, {method: "POST", body: new URLSearchParams({note: event.data})})
      .then(response => response.ok, () => false)
      .then(ok => event.source.postMessage({name: event.data, ok}))));
`;

const page = (tab: string) => `<!doctype html><title>Agent page ${tab}</title>
  <button id="later">Save later</button>
  <button id="worker">Save in worker</button>
  <button onclick="this.textContent = 'Marked'">Mark</button>
  <a href="mailto:fixture@example.invalid">Open mail</a>
  <p onclick="this.textContent = 'Text clicked'"><span>Click this text</span></p>
  <form method="post" action="/agents/write/form"><button>Send form</button></form>
  <button id="attach">Attach a file</button>
  <button id="attach-folder">Attach a folder</button>
  <input id="file" type="file" accept=".txt,text/plain" hidden>
  <input id="folder" type="file" webkitdirectory hidden>
  <a href="/agents/file/report.txt?token=secret">Get report</a>
  <a href="/agents/file/second.txt">Get second</a>
  <a href="/agents/file/setup.exe">Get setup</a>
  <a href="/agents/file/tab.txt" target="_blank">Get in a tab</a>
  <a href="/agents/file/slow.txt" download>Get slow</a>
  <a id="away">Go to the other site</a>
  <form method="post" action="/agents/write/tab-form" target="_blank"><button>Send in a tab</button></form>
  <script>
    document.querySelector("#away").href =
      "http://agents.localhost:" + location.port + "/agents/arrive";
    const done = (name, ok) => fetch("/agents/result?" + new URLSearchParams({name, ok}));
    const write = name => fetch("/agents/write/" + name, {method: "POST", body: new URLSearchParams({note: name})})
      .then(response => done(name, response.ok), () => done(name, false));
    navigator.serviceWorker.addEventListener("message", event => done(event.data.name, event.data.ok));
    void navigator.serviceWorker.register("/agents/worker.js");
    const viaWorker = async name => (await navigator.serviceWorker.ready).active.postMessage(name);
    document.querySelector("#later").onclick = () => setTimeout(write, 1500, "late");
    document.querySelector("#worker").onclick = () => viaWorker("shared");
    for (const [button, input] of [["#attach", "#file"], ["#attach-folder", "#folder"]]) {
      const chooser = document.querySelector(input);
      document.querySelector(button).onclick = () => chooser.click();
      chooser.oncancel = () => fetch("/agents/attached?text=cancelled");
      chooser.onchange = async () => fetch("/agents/attached?" + new URLSearchParams({
        text: chooser.files[0].name + ": " + await chooser.files[0].text()}));
    }
    void (async () => {
      for (;;) {
        const next = await (await fetch("/agents/next?tab=${tab}")).text();
        if (next.startsWith("/")) location.href = next;
        else if (next) await viaWorker(next);
      }
    })();
  </script>`;

// Writes before anything else on the page can run.
const ARRIVE = `<!doctype html><title>Arrived</title>
  <script>
    fetch("/agents/write/arrival", {method: "POST", body: new URLSearchParams({note: "arrival"})})
      .then(response => response.ok, () => false)
      .then(ok => fetch("/agents/result?" + new URLSearchParams({name: "arrival", ok})));
  </script><button>On the other site</button>`;

// A background tab's timers run late, so this page waits on the server.
const COMMANDS = `<!doctype html><title>Agent commands</title>
  <script>
    void (async () => {
      for (let after = 0;;) {
        const next = await (await fetch("/commands/next?after=" + after)).json();
        if (next.number) {
          after = next.number;
          document.title = "agent " + after + " " + JSON.stringify(next.command);
        }
      }
    })();
  </script>`;

const html = (body: string) => new Response(body, { headers: { "content-type": "text/html; charset=utf-8" } });

export class AgentGuards {
  private readonly commands: object[] = [];
  private readonly writes = new Map<string, number>();
  private readonly results = new Map<string, boolean>();
  private readonly queued = new Map<string, string>();
  private readonly fetched = new Set<string>();
  private readonly attached: string[] = [];
  private slowReleased = false;

  /// `lines` gives the log lines that start with a prefix, without it.
  /// The browser saves downloads in `folder`. `dialogs` counts the native
  /// dialogs it has open.
  constructor(
    private readonly lines: (prefix: string) => string[],
    private readonly folder: string,
    private readonly dialogs: () => number,
  ) {}

  /// The fixture's answer for a path of this check, or nothing.
  respond(request: Request): Promise<Response> | Response | undefined {
    const url = new URL(request.url);
    const query = (name: string) => url.searchParams.get(name) ?? "";
    if (url.pathname.startsWith("/agents/write/") && request.method === "POST") {
      const name = url.pathname.slice("/agents/write/".length);
      this.writes.set(name, (this.writes.get(name) ?? 0) + 1);
      return new Response(null, { status: 204 });
    }
    if (url.pathname.startsWith("/agents/file/")) {
      const name = url.pathname.slice("/agents/file/".length);
      this.fetched.add(name);
      if (name === "slow.txt") return this.slowFile();
      return new Response(REPORT, { headers: {
        "content-type": name.endsWith(".exe") ? "application/x-msdownload" : "text/plain",
        "content-disposition": `attachment; filename="${name}"`,
      } });
    }
    switch (url.pathname) {
      case "/commands": return html(COMMANDS);
      case "/commands/next": return this.nextCommand(Number(query("after")));
      case "/agents/page": return html(page(query("tab")));
      case "/agents/arrive": return html(ARRIVE);
      case "/agents/plain": return html("<!doctype html><title>Plain</title><p>Somewhere else");
      // The same page with an origin no lease can hold.
      case "/agents/changing":
        return new Response(page("changing"), { headers: {
          "content-type": "text/html; charset=utf-8",
          ...(this.fetched.has("sandbox") && { "content-security-policy": "sandbox allow-scripts" }),
        } });
      case "/agents/worker.js":
        return new Response(WORKER, { headers: { "content-type": "text/javascript" } });
      case "/agents/next": return this.nextWrite(query("tab"));
      case "/agents/result":
        this.results.set(query("name"), query("ok") === "true");
        return new Response(null, { status: 204 });
      case "/agents/attached":
        this.attached.push(query("text"));
        return new Response(null, { status: 204 });
      default: return undefined;
    }
  }

  async run(port: number) {
    const site = `http://localhost:${port}`;
    await this.writesOfOneSite(site);
    await this.downloads(site);
    await this.uploads(site);
    await this.userMovesTheTab(site);
    await this.siteChange(site);
    await this.actionTargets(site);
  }

  private async writesOfOneSite(site: string) {
    for (const tab of ["a", "b"]) {
      await this.command({ do: "open", tab, url: `${site}/agents/page?tab=${tab}` });
    }
    const pages = await Promise.all(["a", "b"].map((tab) => this.untilReadable(tab)));
    record("agent guards: two tabs of one site are leased and read at once",
      pages.every((text) => text.includes("Save later")), `${pages.map((text) => text.length)} bytes of tree`);

    await this.command({ do: "click", tab: "a", name: "Save later" });
    const other = await this.command({ do: "click", tab: "b", name: "Mark" });
    const late = await this.approval("a", "late");
    const whileHeld = await this.command({ do: "read", tab: "b" });
    record("agent guards: a tab's late write is held while the agent works in another tab",
      !this.writes.has("late") && JSON.stringify(other.ok).includes("Marked") && !!whileHeld.ok,
      JSON.stringify(late));
    await this.command({ do: "resolve", tab: "a", id: late.id, approve: false });
    await waitFor("the denied late write", 15_000, () => this.results.has("late"));
    record("agent guards: a denied late write never leaves",
      this.results.get("late") === false && !this.writes.has("late"), String(this.results.get("late")));

    await this.command({ do: "click", tab: "a", name: "Send form" });
    const form = await this.approval("a", "form");
    const picture = await this.command({ do: "screenshot", tab: "a" });
    const read = await this.command({ do: "read", tab: "a" });
    record("agent guards: a held form's page refuses a picture and a read and keeps its lease",
      picture.error === "Denied" && read.error === "Denied", JSON.stringify({ picture, read: read.error }));
    await this.command({ do: "resolve", tab: "a", id: form.id, approve: false });

    await this.command({ do: "click", tab: "b", name: "Save in worker" });
    const asked = await this.approval("b", "shared");
    const heldOnce = this.approvals("a", "shared").length === 0 && !this.writes.has("shared");
    await this.command({ do: "end", tab: "b" });
    const again = await this.approval("a", "shared");
    record("agent guards: a shared worker's write is asked once, and again through the tab still leased",
      heldOnce && !this.writes.has("shared") && !!asked.worker && asked.worker === again.worker,
      JSON.stringify({ asked, again }));
    await this.command({ do: "resolve", tab: "a", id: again.id, approve: true });
    await waitFor("the approved worker write", 15_000, () => this.results.has("shared"));
    record("agent guards: the approved worker write arrives once",
      this.results.get("shared") === true && this.writes.get("shared") === 1, String(this.writes.get("shared")));

    this.queued.set("b", "guarded");
    const guarded = await this.approval("a", "guarded");
    record("agent guards: the worker stays guarded until the last leased tab lets go",
      !this.writes.has("guarded"), JSON.stringify(guarded));
    await this.command({ do: "resolve", tab: "a", id: guarded.id, approve: false });
    await waitFor("the denied worker write", 15_000, () => this.results.has("guarded"));
    await this.command({ do: "end", tab: "a" });
    this.queued.set("b", "free");
    await waitFor("a worker write after the last lease", 15_000, () => this.results.has("free"));
    record("agent guards: the worker writes freely once no tab is leased",
      this.results.get("free") === true && this.writes.get("free") === 1, String(this.writes.get("free")));
  }

  private async downloads(site: string) {
    await this.command({ do: "open", tab: "files", url: `${site}/agents/page?tab=files` });
    await this.untilReadable("files");

    const background = await this.command({ do: "screenshot", tab: "files" });
    record("agent screenshots: a background tab returns a viewport PNG before the download",
      background.ok === true, JSON.stringify(background));
    const report = await this.startDownload("files", "Get report", "report.txt");
    const picture = await this.command({ do: "screenshot", tab: "files" });
    record("agent downloads: a background tab refuses a picture while the report waits",
      picture.error === "Denied", JSON.stringify(picture));
    await Bun.sleep(1_000);
    record("agent downloads: one waits for the user with nothing on disk",
      report.kind === "download" && report.file?.name === "report.txt" && report.file.host === "localhost" &&
      report.file.size === REPORT.length && report.file.type === "text/plain" &&
      !JSON.stringify(report).includes("secret") && this.saved().length === 0,
      JSON.stringify({ report, saved: this.saved() }));
    await this.command({ do: "resolve", tab: "files", id: report.id, approve: true });
    const path = join(this.folder, "report.txt");
    await waitFor("the approved download on disk", 15_000, () => existsSync(path));
    record("agent downloads: an approved one is saved whole",
      readFileSync(path, "utf8") === REPORT, this.saved().join(", "));

    const second = await this.startDownload("files", "Get second", "second.txt");
    await this.command({ do: "resolve", tab: "files", id: second.id, approve: false });
    await this.command({ do: "click", tab: "files", name: "Get setup" });
    const setup = await this.approval("files", "setup.exe", "file");
    await Bun.sleep(1_000);
    record("agent downloads: a denied one leaves nothing behind",
      this.fetched.has("second.txt") && this.saved().join() === "report.txt", this.saved().join(", "));
    const answer = await this.command({ do: "resolve", tab: "files", id: setup.id, approve: true });
    record("agent downloads: a program is refused and can't be approved",
      setup.outcome === "refused" && setup.reason === "program" && answer.error === "Gone" &&
      !this.saved().includes("setup.exe"), JSON.stringify(setup));

    const tab = await this.startDownload("files", "Get in a tab", "tab.txt");
    record("agent downloads: one in a tab the page opened asks through the page's lease",
      !this.saved().includes("tab.txt"), JSON.stringify(tab));
    await this.command({ do: "resolve", tab: "files", id: tab.id, approve: true });
    await waitFor("the download from the opened tab", 15_000, () => this.saved().includes("tab.txt"));

    await this.command({ do: "open", tab: "direct", url: `${site}/agents/file/direct.txt` });
    const direct = await this.approval("direct", "direct.txt", "file");
    await this.command({ do: "resolve", tab: "direct", id: direct.id, approve: true });
    await waitFor("the download an agent opened as a page", 15_000, () => this.saved().includes("direct.txt"));
    await waitFor("its lease to end", 15_000, () => this.lines("agent ended direct").length > 0);
    record("agent downloads: one opened as a page asks first, then its lease ends", true, JSON.stringify(direct));

    await this.command({ do: "end", tab: "files" });
    this.queued.set("files", "/agents/file/later.txt");
    await waitFor("the page's own download after the lease", 15_000, () => this.fetched.has("later.txt"));
    await Bun.sleep(1_500);
    record("agent downloads: one the page starts after the lease is dropped, since nobody can be asked",
      !this.saved().some((name) => name.startsWith("later")), this.saved().join(", "));
  }

  private async uploads(site: string) {
    await this.command({ do: "open", tab: "form", url: `${site}/agents/page?tab=form` });
    await this.untilReadable("form");
    // The stand-in for what the user picks on the card.
    const chosen = join(this.folder, "..", "check-cv.txt");
    writeFileSync(chosen, "the user's file");

    const first = await this.askForFile("Attach a file", 0);
    const picture = await this.command({ do: "screenshot", tab: "form" });
    record("agent uploads: a pending file request refuses a picture",
      picture.error === "Denied", JSON.stringify(picture));
    await Bun.sleep(1_000);
    const open = this.dialogs();
    record("agent uploads: the file request reaches the user and no file dialog opens",
      first.kind === "upload" && first.upload?.multiple === false &&
      [...first.upload.accept].sort().join() === ".txt,text/plain" && open === 0 && this.attached.length === 0,
      JSON.stringify({ first, open }));
    const id = first.id;
    const approved = await this.command({ do: "resolve", tab: "form", id, approve: true });
    const relative = await this.command({ do: "supply", tab: "form", id, files: ["check-cv.txt"] });
    const two = await this.command({ do: "supply", tab: "form", id, files: [chosen, chosen] });
    const missing = await this.command({ do: "supply", tab: "form", id, files: [chosen + ".gone"] });
    record("agent uploads: a bare yes, a relative path, a second file and a missing one all leave it held",
      [approved, relative, two].every((answer) => answer.error === "Invalid") && missing.ok === "MissingFile" &&
      this.attached.length === 0, JSON.stringify({ approved, relative, two, missing }));
    const supplied = await this.command({ do: "supply", tab: "form", id, files: [chosen] });
    await waitFor("the page to read the supplied file", 15_000, () => this.attached.length === 1);
    record("agent uploads: the page gets the file the user chose",
      supplied.ok === "Supplied" && this.attached[0] === "check-cv.txt: the user's file", this.attached[0] ?? "");

    // A hidden tab would refuse both pictures even without the upload guard.
    await this.command({ do: "activate", tab: "form" });
    const visible = await this.command({ do: "screenshot", tab: "form" });
    const second = await this.askForFile("Attach a file", 1);
    const held = await this.command({ do: "screenshot", tab: "form" });
    record("agent uploads: a visible tab allows a picture until the chooser opens",
      visible.ok === true && held.error === "Denied", JSON.stringify({ visible, held }));
    await this.command({ do: "resolve", tab: "form", id: second.id, approve: false });
    await waitFor("the cancelled file request", 15_000, () => this.attached.length === 2);
    record("agent uploads: a cancelled one gives the page nothing",
      this.attached[1] === "cancelled", this.attached[1] ?? "");
    const folder = await this.askForFile("Attach a folder", 2);
    await Bun.sleep(1_000);
    record("agent uploads: a whole folder is refused without a dialog",
      folder.outcome === "refused" && folder.reason === "unavailable" && this.dialogs() === 0,
      JSON.stringify(folder));
    await this.command({ do: "end", tab: "form" });
  }

  private async userMovesTheTab(site: string) {
    const elsewhere = site.replace("//localhost", "//agents.localhost");
    await this.command({ do: "open", tab: "typed", url: `${site}/agents/page?tab=typed` });
    await this.untilReadable("typed");
    await this.command({ do: "load", tab: "typed", url: `${site}/agents/plain` });
    await waitFor("the takeover", 15_000, () => this.lines("agent paused typed").length > 0);
    const same = await this.command({ do: "read", tab: "typed" });
    await this.command({ do: "load", tab: "typed", url: `${elsewhere}/agents/plain` });
    await waitFor("the lease to end", 15_000, () => this.lines("agent ended typed").length > 0);
    const other = await this.command({ do: "read", tab: "typed" });
    record("agent takeover: an address the user opens pauses the lease, and another site ends it",
      same.error === "Denied" && other.error === "Gone", JSON.stringify({ same: same.error, other: other.error }));

    await this.command({ do: "open", tab: "changing", url: `${site}/agents/changing` });
    await this.untilReadable("changing");
    await this.command({ do: "pause", tab: "changing" });
    this.fetched.add("sandbox");
    await this.command({ do: "reload", tab: "changing" });
    await Bun.sleep(1_500);
    const refused = await this.command({ do: "resume", tab: "changing" });
    this.fetched.delete("sandbox");
    await this.command({ do: "reload", tab: "changing" });
    const resumed = await this.retry({ do: "resume", tab: "changing" });
    const back = await this.untilReadable("changing");
    record("agent takeover: a page the agent couldn't read isn't handed back until it can",
      refused.error === "Denied" && resumed.ok === "resumed" && back.includes("Save later"),
      JSON.stringify({ refused, resumed }));
    await this.command({ do: "end", tab: "changing" });

    await this.command({ do: "open", tab: "slow", url: `${site}/agents/page?tab=slow` });
    await this.untilReadable("slow");
    await this.command({ do: "click", tab: "slow", name: "Get slow" });
    await waitFor("the slow download to start", 15_000, () => this.fetched.has("slow.txt"));
    await this.command({ do: "pause", tab: "slow" });
    await this.command({ do: "load", tab: "slow", url: `${elsewhere}/agents/plain` });
    await waitFor("the slow tab's lease to end", 15_000, () => this.lines("agent ended slow").length > 0);
    this.slowReleased = true;
    await Bun.sleep(2_500);
    record("agent downloads: one that answers after the user took the tab elsewhere isn't saved",
      !this.saved().some((name) => name.startsWith("slow")), this.saved().join(", "));
  }

  private async siteChange(site: string) {
    await this.command({ do: "open", tab: "moves", url: `${site}/agents/page?tab=moves` });
    await this.untilReadable("moves");

    await this.command({ do: "click", tab: "moves", name: "Attach a file" });
    const upload = await waitFor("the upload request before the reload", 20_000, () =>
      this.lines("agent approval moves ").map((text) => JSON.parse(text) as Approval)
        .find((approval) => approval.kind === "upload"));
    await this.command({ do: "reload", tab: "moves" });
    const gone = await waitFor("the withdrawn upload", 15_000, () =>
      this.lines("agent approval moves ").map((text) => JSON.parse(text) as Approval)
        .find((approval) => approval.id === upload.id && approval.outcome));
    const late = await this.command({
      do: "supply", tab: "moves", id: upload.id, files: [join(this.folder, "..", "check-cv.txt")],
    });
    const read = await this.untilReadable("moves");
    record("agent uploads: a reload withdraws the page's request and the agent can go on",
      gone.outcome === "page_gone" && late.error === "Gone" && read.includes("Save later"),
      JSON.stringify({ gone, late }));

    await this.command({ do: "click", tab: "moves", name: "Send in a tab" });
    const form = await this.approval("moves", "tab-form");
    const held = !this.writes.has("tab-form");
    await this.command({ do: "resolve", tab: "moves", id: form.id, approve: true });
    await waitFor("the approved form in a new tab", 15_000, () => this.writes.has("tab-form"));
    record("agent guards: a form that opens a new tab asks first and sends once",
      held && this.writes.get("tab-form") === 1, JSON.stringify(form));

    await this.command({ do: "click", tab: "moves", name: "Go to the other site" });
    const arrival = await this.approval("moves", "arrival");
    const early = this.writes.has("arrival");
    await this.command({ do: "resolve", tab: "moves", id: arrival.id, approve: false });
    await waitFor("the denied arrival write", 15_000, () => this.results.has("arrival"));
    record("agent guards: a write the next site sends while it loads is held",
      !early && !this.writes.has("arrival") && this.results.get("arrival") === false &&
      new URL(arrival.url).hostname === "agents.localhost", JSON.stringify(arrival));
    await this.command({ do: "end", tab: "moves" });
  }

  private async actionTargets(site: string) {
    const tab = "targets";
    await this.command({ do: "open", tab, url: `${site}/agents/page?tab=${tab}` });
    const { nodes } = JSON.parse(await this.untilReadable(tab)) as { nodes: Target[] };
    const mail = nodes.find((node) => node.role === "link" && node.name === "Open mail");
    if (!mail) throw new Error("Missing mail ref in the action fixture");
    const blocked = await this.command({ do: "click_ref", tab, ref: mail.ref });
    const mailResult = blocked.ok as { navigation_blocked?: string } | undefined;
    const afterMail = JSON.parse(await this.untilReadable(tab)) as { nodes: Target[] };
    record("browser service: cancelled mailto keeps the page refs",
      mailResult?.navigation_blocked === "mailto" && afterMail.nodes.some((node) => node.ref === mail.ref),
      JSON.stringify({ blocked, mail: mail.ref }));

    const text = afterMail.nodes.find((node) => node.role === "StaticText" && node.name === "Click this text");
    if (!text) throw new Error("Missing StaticText ref in the action fixture");
    const clicked = await this.command({ do: "click_ref", tab, ref: text.ref });
    const textResult = clicked.ok as { stopped?: string } | undefined;
    const after = JSON.parse(await this.untilReadable(tab)) as { nodes: Target[] };
    record("browser service: a StaticText ref accepts a hit on its DOM parent",
      !!textResult && !textResult.stopped && after.nodes.some((node) => node.name === "Text clicked"),
      JSON.stringify(clicked));
    await this.command({ do: "end", tab });
  }

  /// Clicks a button that opens a file chooser and waits for the upload
  /// event after the `before` ones already seen.
  private async askForFile(name: string, before: number): Promise<Approval> {
    await this.command({ do: "click", tab: "form", name });
    return waitFor(`the upload request from ${name}`, 20_000, () =>
      this.lines("agent approval form ").map((text) => JSON.parse(text) as Approval)
        .filter((approval) => approval.kind === "upload")[before]);
  }

  private async startDownload(tab: string, link: string, file: string): Promise<Approval> {
    await this.command({ do: "click", tab, name: link });
    return this.approval(tab, file, "file");
  }

  /// Files in the download folder, unfinished ones too.
  private saved(): string[] {
    return readdirSync(this.folder).sort();
  }

  /// Runs one command and gives the engine's answer.
  private async command(command: { do: string; tab: string } & Record<string, unknown>): Promise<Answer> {
    const number = this.commands.push(command);
    const answer = await waitFor(`agent command ${JSON.stringify(command)}`, 30_000, () =>
      this.lines(`agent ${number} `)[0]);
    return JSON.parse(answer) as Answer;
  }

  /// Runs a command until the engine accepts it, such as once a page loads.
  private async retry(command: { do: string; tab: string }): Promise<Answer> {
    const deadline = Date.now() + 15_000;
    for (;;) {
      const answer = await this.command(command);
      if (answer.ok || Date.now() > deadline) return answer;
      await Bun.sleep(250);
    }
  }

  /// A lease refuses reads until its first page has loaded under its guard.
  private async untilReadable(tab: string): Promise<string> {
    const deadline = Date.now() + 30_000;
    for (;;) {
      const answer = await this.command({ do: "read", tab });
      const text = JSON.stringify(answer.ok ?? null);
      if (text.includes("Save later")) return text;
      if (Date.now() > deadline) throw new Error(`tab ${tab} never became readable: ${JSON.stringify(answer)}`);
      await Bun.sleep(250);
    }
  }

  private approvals(tab: string, name: string, kind = "write"): Approval[] {
    return this.lines(`agent approval ${tab} `)
      .map((text) => JSON.parse(text) as Approval)
      .filter((approval) => approval.path === `/agents/${kind}/${name}`);
  }

  private approval(tab: string, name: string, kind = "write"): Promise<Approval> {
    return waitFor(`the approval for ${name} in tab ${tab}`, 20_000, () => this.approvals(tab, name, kind)[0]);
  }

  /// Both long polls give up after a few seconds, before the server's idle limit.
  private async nextCommand(after: number): Promise<Response> {
    // The page hands each command over in its title, and Chrome reports only
    // the latest title, so a second command set at once would hide the first.
    const ready = await until(() => this.commands.length > after &&
      (after === 0 || this.lines(`agent ${after} `).length > 0));
    return Response.json(ready ? { number: after + 1, command: this.commands[after] } : {});
  }

  private async slowFile(): Promise<Response> {
    const deadline = Date.now() + 8_000;
    while (!this.slowReleased && Date.now() < deadline) await Bun.sleep(50);
    return new Response(REPORT, { headers: { "content-disposition": 'attachment; filename="slow.txt"' } });
  }

  private async nextWrite(tab: string): Promise<Response> {
    await until(() => this.queued.has(tab));
    const next = this.queued.get(tab) ?? "";
    this.queued.delete(tab);
    return new Response(next);
  }
}

async function until(ready: () => boolean): Promise<boolean> {
  const deadline = Date.now() + 5_000;
  while (!ready() && Date.now() < deadline) await Bun.sleep(50);
  return ready();
}
