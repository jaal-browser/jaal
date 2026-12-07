// Drive the ABI through the release UI's loopback fixture hook. The browser
// opens on a fresh profile with no remote debugging switch.
import { existsSync, rmSync } from "node:fs";
import { freemem } from "node:os";
import { dirname, join } from "node:path";
import {
  EXE, finish, inBackground, profileDir, ps, readLog, record, stopTree,
  topLevel, waitFor, watchForeground,
} from "./accept";

type Node = { ref: string; role: string; name: string; value?: string };
type Snapshot = { nodes: Node[] };
type Batch = { diffs: { upsert: Node[]; removed: string[] }[]; stopped?: string };

const profile = profileDir("browser-service", "check");
const log = join(dirname(profile), "check-ui.log");
rmSync(log, { force: true });
let nativeClicks = 0;
const fixture = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    const path = new URL(request.url).pathname;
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
      ${path === "/next" ? `<script>
        document.addEventListener('pointerdown', event => {
          if (event.isTrusted) fetch('/native-click', {method: 'POST'});
        });
      </script>` : ""}`, { headers: { "Content-Type": "text/html; charset=utf-8" } });
  },
});

function line(prefix: string): string | undefined {
  const lines = readLog(log).split(/\r?\n/).slice(0, -1);
  const error = lines.find((line) => line.startsWith("browser-service: error "));
  if (error) throw new Error(error);
  return lines.find((line) => line.startsWith(`browser-service: ${prefix}`))
    ?.slice(`browser-service: ${prefix}`.length);
}

async function json<T>(prefix: string): Promise<T> {
  const answer = await waitFor(prefix, 30_000, () => line(`${prefix} `));
  return JSON.parse(answer) as T;
}

try {
  await waitFor("3 GiB of free RAM", 60_000, () => freemem() >= 3 * 1024 ** 3);
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: {
      ...process.env,
      JAAL_UI_BROWSER_SERVICE_CHECK: String(fixture.port),
      JAAL_UI_URL: `http://127.0.0.1:${fixture.port}/first`,
      JAAL_UI_LOG: log,
    },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, "browser service");
  try {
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
      "Network.getCookies", "WebAuthn.enable", "Input.dispatchMouseEvent"]) {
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

    const epoch = await waitFor("lease ready for takeover", 10_000, () => line("armed "));
    const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
    const [left, top, right, bottom] = ps("client", main.hwnd).split(/\s+/).map(Number);
    ps("postclick", main.hwnd, Math.floor((right - left) * 0.65), Math.floor((bottom - top) * 0.65));
    const ended = await waitFor("the lease ending after the click", 10_000, () => line("ended "));
    await waitFor("trusted pointer input on the fixture", 10_000, () => nativeClicks > 0);
    record("browser service: posted click pauses the matching lease",
      line("paused ") === epoch && ended === epoch && line("paused snapshot ") === "Err(Denied)",
      `fixture received trusted pointer input and lease ${epoch} paused and ended`);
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
