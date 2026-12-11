// The agent-guard steps of check-browser-service.ts: what a leased tab may
// write, with several tabs of one site leased at once. The pages live on
// http://localhost, away from the rest of the check on 127.0.0.1, so the
// two share no service worker. crates/jaal-ui/src/agent_guard_check.rs runs
// each command.
import { record, waitFor } from "./accept";

type Answer = { ok?: unknown; error?: string };
type Approval = {
  id: string; path: string; method: string; url: string; worker?: string;
  fields: { name: string; value: string }[];
};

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
  <script>
    const done = (name, ok) => fetch("/agents/result?" + new URLSearchParams({name, ok}));
    const write = name => fetch("/agents/write/" + name, {method: "POST", body: new URLSearchParams({note: name})})
      .then(response => done(name, response.ok), () => done(name, false));
    navigator.serviceWorker.addEventListener("message", event => done(event.data.name, event.data.ok));
    void navigator.serviceWorker.register("/agents/worker.js");
    const viaWorker = async name => (await navigator.serviceWorker.ready).active.postMessage(name);
    document.querySelector("#later").onclick = () => setTimeout(write, 1500, "late");
    document.querySelector("#worker").onclick = () => viaWorker("shared");
    void (async () => {
      for (;;) {
        const next = await (await fetch("/agents/next?tab=${tab}")).text();
        if (next) await viaWorker(next);
      }
    })();
  </script>`;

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

  /// `lines` gives the log lines that start with a prefix, without it.
  constructor(private readonly lines: (prefix: string) => string[]) {}

  /// The fixture's answer for a path of this check, or nothing.
  respond(request: Request): Promise<Response> | Response | undefined {
    const url = new URL(request.url);
    const query = (name: string) => url.searchParams.get(name) ?? "";
    if (url.pathname.startsWith("/agents/write/") && request.method === "POST") {
      const name = url.pathname.slice("/agents/write/".length);
      this.writes.set(name, (this.writes.get(name) ?? 0) + 1);
      return new Response(null, { status: 204 });
    }
    switch (url.pathname) {
      case "/commands": return html(COMMANDS);
      case "/commands/next": return this.nextCommand(Number(query("after")));
      case "/agents/page": return html(page(query("tab")));
      case "/agents/worker.js":
        return new Response(WORKER, { headers: { "content-type": "text/javascript" } });
      case "/agents/next": return this.nextWrite(query("tab"));
      case "/agents/result":
        this.results.set(query("name"), query("ok") === "true");
        return new Response(null, { status: 204 });
      default: return undefined;
    }
  }

  async run(port: number) {
    const site = `http://localhost:${port}`;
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

  /// Runs one command and gives the engine's answer.
  private async command(command: { do: string; tab: string } & Record<string, unknown>): Promise<Answer> {
    const number = this.commands.push(command);
    const answer = await waitFor(`agent command ${JSON.stringify(command)}`, 30_000, () =>
      this.lines(`agent ${number} `)[0]);
    return JSON.parse(answer) as Answer;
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

  private approvals(tab: string, name: string): Approval[] {
    return this.lines(`agent approval ${tab} `)
      .map((text) => JSON.parse(text) as Approval)
      .filter((approval) => approval.path === `/agents/write/${name}`);
  }

  private approval(tab: string, name: string): Promise<Approval> {
    return waitFor(`the approval for ${name} in tab ${tab}`, 20_000, () => this.approvals(tab, name)[0]);
  }

  /// Both long polls give up after a few seconds, before the server's idle limit.
  private async nextCommand(after: number): Promise<Response> {
    const ready = await until(() => this.commands.length > after);
    return Response.json(ready ? { number: after + 1, command: this.commands[after] } : {});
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
