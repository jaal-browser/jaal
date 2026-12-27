// Drive the ABI through the release UI's loopback fixture hook. The browser
// opens on a fresh profile with no remote debugging switch.
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { freemem } from "node:os";
import { dirname, join } from "node:path";
import {
  EXE, finish, inBackground, owned, profileDir, ps, readLog, record, stopTree,
  topLevel, waitFor, watchForeground,
} from "./accept";
import { AgentGuards } from "./agent-guards";

type Node = { ref: string; role: string; name: string; value?: string };
type Snapshot = { nodes: Node[] };
type Batch = { diffs: { upsert: Node[]; removed: string[] }[]; stopped?: string };

const profile = profileDir("browser-service", "check");
const log = join(dirname(profile), "check-ui.log");
rmSync(log, { force: true });
// What an approved agent download saves, without Chrome asking where.
const downloads = join(dirname(profile), "check-downloads");
rmSync(downloads, { recursive: true, force: true });
mkdirSync(downloads, { recursive: true });
mkdirSync(join(profile, "Default"), { recursive: true });
writeFileSync(join(profile, "Default", "Preferences"), JSON.stringify({
  download: { default_directory: downloads, prompt_for_download: false, directory_upgrade: true },
}));
let nativeClicks = 0;
let agentDown = false;
let takeoverReady = false;
const received = new Map<string, string[]>();
const steps = new Map<string, boolean>();
// The cookies each `/jar?who=` visit sent.
const jars = new Map<string, string>();
const writes = new Set(["/plain", "/mutated", "/fetch", "/worker-write", "/deny",
  "/worker-deny", "/beacon", "/end-held", "/takeover-held", "/auto-form-write", "/auto-fetch-write",
  "/worker-before-write", "/worker-after-write"]);
let step = "";
let ordinaryWorkerRead = false;
let workerRegistrationAt: number | undefined;
let workerReadMs: number | undefined;
let window = "";
// Chrome runs its file dialog in a process of its own, owned by our window.
const openDialogs = () => owned(window).filter((dialog) => dialog.className === "#32770").length;
const agents = new AgentGuards((prefix) => lines(prefix), downloads, openDialogs);
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    const agentAnswer = agents.respond(request);
    if (agentAnswer) return agentAnswer;
    const path = new URL(request.url).pathname;
    if (writes.has(path) && request.method === "POST") {
      const bodies = received.get(path) ?? [];
      bodies.push(await request.text());
      received.set(path, bodies);
      return new Response(null, { status: 204 });
    }
    if (path === "/jar") {
      const who = new URL(request.url).searchParams.get("who") ?? "";
      jars.set(who, request.headers.get("cookie") ?? "");
      return new Response(`<!doctype html><title>Jar ${who}</title>`, {
        headers: { "content-type": "text/html", "set-cookie": `jar-${who}=1; Path=/; Max-Age=3600` },
      });
    }
    if (path === "/approval-next") {
      if (step === "register-worker") workerRegistrationAt ??= performance.now();
      return new Response(step);
    }
    if (path === "/worker-registration-read") {
      if (workerRegistrationAt !== undefined) {
        workerReadMs ??= performance.now() - workerRegistrationAt;
      }
      return new Response(null, { status: 204 });
    }
    if (path === "/worker-ordinary-read" && request.method === "GET") {
      ordinaryWorkerRead = true;
      return new Response(null, { status: 204 });
    }
    if (path === "/worker-before-lease") return new Response(`<!doctype html>
      <title>Worker before lease</title>
      <script type="module">
        navigator.serviceWorker.addEventListener("message", ({data}) => {
          if (data.path === "worker-before-write" && data.ok) location.replace("/first");
        });
        await navigator.serviceWorker.register("/worker.js", {scope: "/worker-before-lease"});
        const registration = await navigator.serviceWorker.ready;
        registration.active.postMessage("worker-before-write");
      </script>
    `, { headers: { "content-type": "text/html" } });
    if (path === "/worker-ordinary-tab") return new Response(`<!doctype html>
      <title>Ordinary worker tab</title>
      <script type="module">
        const registration = await navigator.serviceWorker.ready;
        registration.active.postMessage("worker-ordinary-read");
      </script>
    `, { headers: { "content-type": "text/html" } });
    if (path === "/auto-form" || path === "/auto-fetch") {
      const page = path === "/auto-form" ?
        `<form method="post" action="/auto-form-write"><input name="note" value="auto"></form>
         <script>addEventListener("load", () => document.querySelector("form").submit())</script>` :
        `<script>addEventListener("load", () => fetch("/auto-fetch-write", {
          method: "POST", body: new URLSearchParams({note: "auto"})
        }).then(() => true, () => false).then(ok => fetch("/approval-result?step=auto-fetch&ok=" + ok)))</script>`;
      return new Response(page, { headers: { "content-type": "text/html" } });
    }
    if (path === "/approval-result") {
      const query = new URL(request.url).searchParams;
      steps.set(query.get("step") ?? "", query.get("ok") === "true");
      return new Response(null, { status: 204 });
    }
    if (path === "/worker.js") return new Response(`
      self.addEventListener("activate", event => event.waitUntil(self.clients.claim()));
      self.addEventListener("message", event => {
        const path = event.data;
        if (!["worker-write", "worker-deny", "worker-before-write", "worker-after-write",
          "worker-ordinary-read"].includes(path)) return;
        const options = path === "worker-ordinary-read" ? {} : {
          method: "POST", body: new URLSearchParams({note: "from worker"})
        };
        event.waitUntil(fetch("/" + path, options)
          .then(response => response.ok, () => false)
          .then(ok => event.source.postMessage({path, ok})));
      });
    `, { headers: { "content-type": "text/javascript" } });
    if (path === "/approval") return new Response(`<!doctype html>
      <title>Browser approval fixture</title>
      <form method="post" action="/plain"><input name="note" value="before"><button>Send</button></form>
      <script>
        const form = document.querySelector("form");
        const done = (step, ok) => fetch("/approval-result?" + new URLSearchParams({step, ok}));
        navigator.serviceWorker.addEventListener("message", event => done(event.data.path, event.data.ok));
        let previous = "";
        setInterval(async () => {
          const next = await (await fetch("/approval-next")).text();
          if (!next || next === previous) return;
          previous = next;
          if (next === "register-worker") {
            void navigator.serviceWorker.register("/worker.js");
            void fetch("/worker-registration-read");
          } else if (next === "open-ordinary-tab") {
            document.title = "Browser approval open ordinary tab";
          } else if (next === "end-lease") {
            document.title = "Browser approval end lease";
          } else if (next === "plain" || next === "mutated") {
            form.action = "/" + next;
            form.onsubmit = () => { form.elements.note.value = next === "plain" ? "before" : "changed"; };
            form.requestSubmit();
          } else if (next.startsWith("worker-")) {
            const worker = navigator.serviceWorker.controller ?? (await navigator.serviceWorker.ready).active;
            worker.postMessage(next);
          } else if (next === "beacon") {
            navigator.sendBeacon("http://localhost:" + location.port + "/beacon", "beacon");
          } else {
            fetch("/" + next, {method: "POST", body: new URLSearchParams({note: "from page"})})
              .then(() => done(next, true), () => done(next, false));
          }
        }, 100);
      </script>
    `, { headers: { "content-type": "text/html" } });
    if (path === "/takeover-ready") {
      return new Response(null, { status: takeoverReady ? 200 : 204 });
    }
    if (path === "/agent-down") {
      agentDown = true;
      await Bun.sleep(4_000);
      return new Response(null, { status: 204 });
    }
    if (path === "/native-click") {
      nativeClicks++;
      return new Response(null, { status: 204 });
    }
    if (path !== "/first" && path !== "/next") return new Response(null, { status: 404 });
    return new Response(`<!doctype html>
      <title>${path === "/first" ? "Browser service fixture" : "New fixture document"}</title>
      <h1>Stable fixture heading</h1>
      <button onclick="this.textContent = 'Marked ready'">Mark ready</button>
      <p><label>Note <input value="old note"></label></p>
      ${path === "/next" ? `
        <p><label>Verification code <input autocomplete="one-time-code" value="old-code"></label></p>
        <button id="takeover" style="position:fixed;left:35%;top:35%;width:55%;height:55%">
          Takeover target
        </button>
        <script>
          const ready = setInterval(async () => {
            if ((await fetch('/takeover-ready')).status === 200) {
              clearInterval(ready);
              document.title = 'Start takeover batch';
            }
          }, 100);
          let first = true;
          document.querySelector('#takeover').addEventListener('pointerdown', event => {
            if (!event.isTrusted) return;
            if (first) {
              first = false;
              // Keep the first CDP action in flight until native input has been posted.
              const request = new XMLHttpRequest();
              request.open('GET', '/agent-down', false);
              request.send();
              return;
            }
            fetch('/native-click', {method: 'POST'});
            // The person edits once they hold the tab. The engine reads the
            // fields when this click pauses the lease, and Blink runs the
            // click first, so an edit made here would be the baseline.
            setTimeout(() => {
              document.querySelector('input').value = 'person note';
              document.querySelector('input[autocomplete]').value = 'new-code';
            }, 500);
          });
        </script>` : ""}`, { headers: { "Content-Type": "text/html; charset=utf-8" } });
  },
});

function lines(prefix: string): string[] {
  const all = readLog(log).split(/\r?\n/).slice(0, -1);
  const error = all.find((line) => line.startsWith("browser-service: error "));
  if (error) throw new Error(error);
  return all.filter((line) => line.startsWith(`browser-service: ${prefix}`))
    .map((line) => line.slice(`browser-service: ${prefix}`.length));
}

function line(prefix: string): string | undefined {
  return lines(prefix)[0];
}

async function json<T>(prefix: string): Promise<T> {
  const answer = await waitFor(prefix, 30_000, () => line(`${prefix} `));
  return JSON.parse(answer) as T;
}

try {
  await waitFor("3 GiB of free RAM", 60_000, () => freemem() >= 3 * 1024 ** 3);
  const trace = process.env.JAAL_BROWSER_FETCH_TRACE === "1" ? [
    "--jaal-test-browser-fetch-log",
    "--enable-logging",
    `--log-file=${join(dirname(profile), "browser-fetch.log")}`,
  ] : [];
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground(), ...trace], {
    env: {
      ...process.env,
      JAAL_UI_BROWSER_SERVICE_CHECK: String(fixture.port),
      JAAL_UI_URL: `http://127.0.0.1:${fixture.port}/worker-before-lease`,
      JAAL_UI_LOG: log,
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, "browser service");
  try {
    await waitFor("a worker write before any lease", 15_000, () => received.has("/worker-before-write"));
    record("browser approval: unleased worker can write before any lease",
      received.get("/worker-before-write")?.length === 1, "the fixture server received one POST");
    const png = await waitFor("viewport PNG", 30_000, () => line("png "));
    record("browser service: captures a viewport PNG", png === "true", png);
    const snapshot = await json<Snapshot>("snapshot");
    const button = snapshot.nodes.find((node) => node.role === "button" && node.name === "Mark ready");
    const input = snapshot.nodes.find((node) => node.role === "textbox" && node.name === "Note");
    record("browser service: accessibility refs", /^e\d+$/.test(button?.ref ?? "") &&
      /^e\d+$/.test(input?.ref ?? "") && input?.value === "old note", JSON.stringify({ button, input }));

    const actions = await json<Batch>("actions");
    const [click, fill, press] = actions.diffs;
    record("browser service: click returns a diff", actions.stopped === undefined &&
      actions.diffs.length === 3 && !!click?.upsert.some((node) =>
        node.ref === button?.ref && node.name === "Marked ready") &&
      !click.upsert.some((node) => node.name === "Stable fixture heading"), JSON.stringify(click ?? actions));
    record("browser service: fill replaces existing text", !!fill?.upsert.some((node) =>
      node.ref === input?.ref && node.value === "fixture note"), JSON.stringify(fill ?? actions));
    record("browser service: press goes to the ref", !!press?.upsert.some((node) =>
      node.ref === input?.ref && node.value === "fixture notex"), JSON.stringify(press ?? actions));

    for (const method of ["DOMSnapshot.captureSnapshot", "Runtime.evaluate", "Network.getRequestPostData",
      "Network.getCookies", "WebAuthn.enable", "Input.dispatchMouseEvent", "Page.captureScreenshot"]) {
      const refusal = line(`raw ${method} `);
      record(`browser service: raw ${method} refused`, refusal === "Err(Denied)", refusal ?? "missing reply");
    }
    record("browser service: no debugging port", !existsSync(join(profile, "DevToolsActivePort")),
      "no debug port switch or DevToolsActivePort file");

    const next = await json<Snapshot>("next snapshot");
    const newButton = next.nodes.find((node) => node.role === "button" && node.name === "Mark ready");
    const stale = await json<Batch>("stale batch");
    const after = await json<Snapshot>("before takeover");
    record("browser service: a document change invalidates refs and stops the batch",
      !!button && !!newButton && button.ref !== newButton.ref && stale.stopped === "stale_ref" &&
      stale.diffs.length === 0 && after.nodes.some((node) => node.ref === newButton.ref && node.name === "Mark ready"),
      JSON.stringify({ old: button?.ref, next: newButton?.ref, stale }));

    await waitFor("the sub-profile visits", 30_000, () => line("sub-profile done "));
    record("sub-profile: its tabs share cookies and can be leased",
      jars.get("first") === "" && jars.get("again") === "jar-first=1" &&
      line("sub-profile leased ") === "true", JSON.stringify(Object.fromEntries(jars)));
    record("sub-profile: the user's windows and the next sub-profile see none of its cookies",
      jars.get("user") === "" && jars.get("after") === "", JSON.stringify(Object.fromEntries(jars)));
    record("sub-profile: closing one refuses a regular window",
      line("sub-profile close of a regular window ") === "Err(Denied)",
      line("sub-profile close of a regular window ") ?? "missing reply");

    const firstForm = await json("initial auto-form");
    const firstFetch = await json("initial auto-fetch");
    await waitFor("the first page fetch failed", 15_000, () => steps.has("auto-fetch"));
    record("browser approval: the first page form and fetch stayed held",
      !received.has("/auto-form-write") && !received.has("/auto-fetch-write") &&
      steps.get("auto-fetch") === false, JSON.stringify({ firstForm, firstFetch }));

    const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
    window = main.hwnd;
    const [left, top, right, bottom] = ps("client", main.hwnd).split(/\s+/).map(Number);
    takeoverReady = true;
    const epoch = await waitFor("lease ready for takeover", 10_000, () => line("armed "));
    await waitFor("the agent input to reach the highlighted button", 10_000, () =>
      agentDown && line("live target "));
    ps("postclick", main.hwnd, Math.floor((right - left) * 0.65), Math.floor((bottom - top) * 0.65));
    const ended = await waitFor("the lease ending after the click", 10_000, () => line("ended "));
    await waitFor("trusted pointer input on the fixture", 10_000, () => nativeClicks > 0);
    const interrupted = await json<Batch>("interrupted batch");
    const changes = await json<{ fields: { label: string; before?: string; after?: string; sensitive: boolean }[] }>("changes");
    const resumed = line("resumed ");
    const resumedSnapshot = await json<Snapshot>("resumed snapshot");
    record("browser service: a native click through the highlight pauses before the next action",
      line("paused ") === epoch && line("paused snapshot ") === "Err(Denied)" &&
      line("paused screenshot ") === "Err(Denied)" && interrupted.stopped === "taken_over" &&
      interrupted.diffs.length <= 1 && resumedSnapshot.nodes.some((node) => node.name === "Mark ready"),
      JSON.stringify(interrupted));
    record("browser service: give back reports the edit and redacts the code",
      changes.fields.some((field) => field.label === "Note" && field.before === "old note" &&
        field.after === "person note" && !field.sensitive) &&
      changes.fields.some((field) => field.label === "Verification code" && field.sensitive &&
        field.before === undefined && field.after === undefined), JSON.stringify(changes));
    record("browser service: give back can read under a fresh epoch",
      !!resumed && resumed !== epoch && ended === resumed && line("stale lease ") === "Err(Gone)" &&
      resumedSnapshot.nodes.some((node) => node.name === "Note" && node.value === "person note") &&
      !JSON.stringify(resumedSnapshot).includes("new-code"),
      `paused epoch ${epoch}, resumed epoch ${resumed}`);
    await waitFor("guarded fixture lease", 10_000, () => line("approval armed "));
    step = "register-worker";
    const workerRead = await waitFor("a page GET during worker registration", 10_000, () => workerReadMs);
    record("browser approval: a page GET continues during worker registration",
      workerRead <= 1000, `${workerRead.toFixed(1)} ms from the registration instruction to the server GET`);
    step = "open-ordinary-tab";
    await waitFor("an ordinary tab's worker GET while the guard is active", 15_000, () => ordinaryWorkerRead);
    record("browser approval: an ordinary tab's worker can read during the lease",
      ordinaryWorkerRead, "the fixture server received the worker's GET");
    for (const path of ["plain", "mutated", "fetch", "worker-write", "deny", "worker-deny", "beacon", "end-held"]) {
      step = path;
      const denied = path.endsWith("deny") || path === "end-held";
      if (denied) {
        await waitFor(`the ${path} failure`, 15_000, () => steps.has(path));
      } else {
        await waitFor(`the ${path} request`, 15_000, () => received.has("/" + path));
      }
      const approval = path === "beacon" ? undefined : await json<{
        method: string; origin: string; path: string;
        submitter_rect: { x: number; y: number; width: number; height: number };
        fields: { name: string; label: string; value: string; sensitive: boolean }[];
      }>(
        `approval /${path}`,
      );
      const bodies = received.get("/" + path) ?? [];
      record(`browser approval: ${path}`, denied ? steps.get(path) === false && bodies.length === 0 :
        bodies.length === 1 && (path !== "beacon" || line("approval /beacon ") === undefined),
        JSON.stringify({ bodies, approval, outcome: steps.get(path) }));
      if (path === "plain" || path === "mutated") {
        const expected = path === "plain" ? "before" : "changed";
        record(`browser approval: ${path} displays the submitted field`,
          approval?.method === "POST" && approval.origin === `http://127.0.0.1:${fixture.port}` &&
          approval.path === "/" + path && typeof approval.submitter_rect.width === "number" &&
          approval.fields.some((field) => field.name === "note" && field.label === "note" &&
            field.value === expected && !field.sensitive) &&
          new URLSearchParams(bodies[0]).get("note") === expected, JSON.stringify(approval));
      }
    }
    record("browser approval: request IDs cannot be reused",
      line("approval replay ") === "Err(Gone)", line("approval replay ") ?? "missing reply");
    await waitFor("guarded lease restarted after denial", 10_000, () => line("approval rearmed "));
    step = "takeover-held";
    await json("approval /takeover-held");
    record("browser approval: the request stays held before takeover",
      !received.has("/takeover-held"), "the fixture server has received no POST");
    ps("postclick", main.hwnd, Math.floor((right - left) * 0.65), Math.floor((bottom - top) * 0.65));
    await waitFor("approval during takeover", 15_000, () => received.has("/takeover-held"));
    record("browser approval: a held request can be approved during takeover",
      !!line("approval takeover ") && received.get("/takeover-held")?.length === 1,
      JSON.stringify(received.get("/takeover-held")));
    step = "end-lease";
    await waitFor("the guarded lease to end", 10_000, () => line("approval ended "));
    step = "worker-after-write";
    await waitFor("a worker write after lease end", 15_000, () => steps.has("worker-after-write"));
    record("browser approval: unleased worker can write after lease end",
      steps.get("worker-after-write") === true && received.get("/worker-after-write")?.length === 1,
      JSON.stringify(received.get("/worker-after-write")));
    await agents.run(fixture.port ?? 0);
  } catch (error) {
    record("browser service: fixture completed", false, String(error));
  } finally {
    stopTree(browser.pid);
    foreground();
  }
} finally {
  fixture.stop(true);
}
process.exit(finish());
