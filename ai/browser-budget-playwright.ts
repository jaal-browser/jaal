import { mkdir } from "node:fs/promises";
import { freemem } from "node:os";
import { join } from "node:path";
import { fixtureHtml, fixturePage, fixtures } from "./browser-budget-fixtures";
import { tokens } from "./browser-format";

const root = join(import.meta.dir, "..");
if (freemem() < 3 * 1024 ** 3) throw new Error("Browser checks need 3 GiB of available memory");
const profile = join(root, "target", "profiles", "playwright-budget-" + process.pid);
await mkdir(profile, { recursive: true });
const fixtureServer = Bun.serve({
  hostname: "127.0.0.1",
  port: 38419,
  fetch(request) {
    const path = new URL(request.url).pathname.slice(1);
    if (path === "favicon.ico") return new Response(null, { status: 204 });
    return new Response(fixtureHtml(path), { headers: { "content-type": "text/html; charset=utf-8" } });
  },
});

const chrome = process.env.JAAL_BUDGET_CHROME;
const mcp = Bun.spawn([
  process.execPath, "x", "--package", "@playwright/mcp@0.0.86", "playwright-mcp",
  "--headless", "--user-data-dir", profile, "--browser", "chrome",
  "--output-dir", profile,
  ...(chrome ? ["--executable-path", chrome] : []),
], { stdin: "pipe", stdout: "pipe", stderr: "inherit" });

const responses = (async function* () {
  let buffer = "";
  for await (const chunk of mcp.stdout.pipeThrough(new TextDecoderStream())) {
    buffer += chunk;
    let newline: number;
    while ((newline = buffer.indexOf("\n")) >= 0) {
      const line = buffer.slice(0, newline);
      buffer = buffer.slice(newline + 1);
      if (line.trim()) yield JSON.parse(line);
    }
  }
})();
let id = 0;
async function rpc(method: string, params = {}) {
  mcp.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: ++id, method, params }) + "\n");
  mcp.stdin.flush();
  let reply;
  do {
    reply = (await responses.next()).value;
  } while (reply && reply.id === undefined && typeof reply.method === "string");
  if (reply?.id !== id || reply.error) throw new Error("MCP request failed: " + JSON.stringify(reply));
  return reply.result;
}

function ref(page: string, role: string, name: string) {
  const prefix = "- " + role + " " + JSON.stringify(name);
  const line = page.split("\n").find(line => line.trimStart().startsWith(prefix) && /\[ref=/.test(line));
  const ref = line?.match(/\[ref=([^\]]+)\]/)?.[1];
  if (!ref) throw new Error("Playwright did not return a ref for " + name + "\n" + page);
  return ref;
}

try {
  await rpc("initialize", {
    protocolVersion: "2025-03-26", capabilities: {}, clientInfo: { name: "jaal-browser-budget", version: "1" },
  });
  mcp.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
  mcp.stdin.flush();
  const tools = (await rpc("tools/list")).tools;
  const names = new Set(tools.map((tool: { name: string }) => tool.name));
  const totals: Record<string, number> = {};
  for (const fixture of fixtures) {
    const counts: number[] = [];
    async function call(name: string, args: object, shows?: string) {
      if (!names.has(name)) throw new Error("Unavailable Playwright tool " + name);
      const result = await rpc("tools/call", { name, arguments: args });
      let text = result.content.map((block: { text?: string }) => block.text ?? "").join("\n");
      const attached = text.match(/\[Snapshot\]\(([^\n)]*?)(page-[\dTZ-]+\.yml)\)/);
      if (attached) {
        const [, , filename] = attached;
        const snapshot = await Bun.file(join(profile, filename)).text();
        // Refs are in the linked artifact. Count the text the agent must read
        // to use them, with a fixed link in place of the generated filename.
        text = text.replace(attached[0], "[Snapshot](snapshot.yml)") + "\n" + snapshot;
      }
      if (result.isError || shows && !text.includes(shows)) throw new Error(name + " failed: " + text);
      counts.push(tokens(text));
      return text;
    }

    let path = fixture.start;
    let page = await call("browser_navigate", { url: new URL(path, fixtureServer.url).href }, fixturePage(path).heading);
    for (const step of fixture.steps) {
      if (step.method === "find") {
        await call("browser_evaluate", { function: "() => document.querySelector('p').textContent" }, step.shows);
        continue;
      }
      // Playwright has no vault call. Use dummy credentials for the same fixture sign-in.
      const fill = step.method === "sign_in" ? { Username: "Fixture user", Password: "Fixture password" } : step.fill;
      if (fill) {
        const fields = Object.entries(fill).map(([name, value]) =>
          ({ name, type: "textbox", target: ref(page, "textbox", name), value }));
        const filled = await call("browser_fill_form", { fields });
        if (filled.includes("[ref=")) page = filled;
      }
      const click = step.method === "sign_in" ? "Sign in" : step.click;
      if (click) {
        const control = fixturePage(path).controls?.find(control => control.name === click);
        if (!control) throw new Error("Missing fixture control " + click);
        page = await call("browser_click", { element: click, target: ref(page, control.role, click) },
          step.next ? fixturePage(step.next).heading : step.shows);
      }
      if (step.next) path = step.next;
    }
    totals[fixture.id] = counts.reduce((sum, count) => sum + count, 0);
    console.log("Playwright MCP", fixture.id, counts.join(" + "), "=", totals[fixture.id]);
  }
  await rpc("tools/call", { name: "browser_close", arguments: {} });
  await Bun.write(join(root, "target", "playwright-browser-budget.json"), JSON.stringify(totals));
} finally {
  fixtureServer.stop(true);
  mcp.stdin.end();
  const timer = setTimeout(() => mcp.kill(), 3000);
  await mcp.exited;
  clearTimeout(timer);
}
