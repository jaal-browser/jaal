// Settings › AI › Tools and Skills with seeded servers and skills: a local
// MCP server that lists six tools, one that answers 401, and a command that
// can't start; three skills, one on github.com and one turned off; and a
// fixture home whose Claude Code and Codex configs each name a server, and
// Claude Code a skill. Turns a server off and off in a space, narrows the
// found servers to one agent, copies one in, adds one in the dialog, turns a
// skill off and copies the found skill in, reading each result back from the
// files. Saves light and dark captures of the AI overview, both pages, an
// open row on each, the filled Add server dialog and the Add skill menu.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, children, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground, profileDir, ps,
  readLog, record, sharedOverlayRequested, sharedRegion, sleep, stopTree, topLevel, waitFor, watchForeground,
} from "./accept";
import { REPO } from "./lib";

const profile = profileDir("engine-ai-tools", "check");
const artifacts = join(profile, "..");
const log = join(artifacts, "check-ui.log");
const screenshots = join(artifacts, "ai-tools-screens");
const sidecar = process.env.JAAL_AI_EXECUTABLE ?? join(artifacts, "jaal-ai.exe");
const appSettings = join(profile, "jaal-ai", "settings.json");
const skills = join(profile, "jaal-ai", "skills");
const home = join(artifacts, "home");
const shared = sharedOverlayRequested();
for (const dir of [screenshots, skills, join(home, ".claude", "skills", "clear-output"), join(home, ".codex")]) {
  mkdirSync(dir, { recursive: true });
}
rmSync(log, { force: true });

// A streamable-HTTP MCP server with six tools, and one that wants a sign-in.
const mcp = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  async fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === "/locked") return new Response("Sign in first", { status: 401 });
    if (path === "/page") return new Response("<!doctype html><title>AI tools check</title>", { headers: { "content-type": "text/html" } });
    if (request.method !== "POST") return new Response(null, { status: 405 });
    const frame = await request.json() as { id?: number; method: string };
    if (frame.id === undefined) return new Response(null, { status: 202 });
    const result = frame.method === "initialize"
      ? { protocolVersion: "2025-03-26", serverInfo: { name: "tooling", version: "1" }, capabilities: { tools: {} } }
      : frame.method === "tools/list"
        ? { tools: ["create_issue", "search_code", "get_pull_request", "list_commits", "get_file", "list_issues"].map((name) => ({ name, inputSchema: { type: "object" } })) }
        : {};
    return Response.json({ jsonrpc: "2.0", id: frame.id, result });
  },
});
const base = `http://127.0.0.1:${mcp.port}`;
const startPage = `${base}/page`;

const skill = (dir: string, name: string, header: string) => {
  mkdirSync(join(dir, name), { recursive: true });
  writeFileSync(join(dir, name, "SKILL.md"), `---\nname: ${name}\n${header}\n---\nSteps.\n`);
};
writeFileSync(appSettings, JSON.stringify({
  mcpServers: {
    tooling: { type: "http", url: `${base}/mcp`, headers: { Authorization: "Bearer check" } },
    locked: { type: "http", url: `${base}/locked` },
    gone: { command: "jaal-check-no-such-server" },
  },
  disabledSkills: ["summarize-pdf"],
}));
skill(skills, "research", "description: Read several sources and write it up with citations");
skill(skills, "summarize-pdf", "description: Summarize a PDF tab with page numbers for each claim");
skill(skills, "file-github-issue", "description: Files a bug with steps, labels and a screenshot\nsites: [github.com]");
skill(join(home, ".claude", "skills"), "clear-output", "description: Make answers easy to take in");
writeFileSync(join(home, ".claude.json"), JSON.stringify({ mcpServers: { stripe: { type: "http", url: "https://mcp.stripe.com" } } }));
writeFileSync(join(home, ".codex", "config.toml"), '[mcp_servers.context7]\ncommand = "npx"\nargs = ["-y", "@upstash/context7-mcp"]\n');

type Target = { url: string; type: string; webSocketDebuggerUrl: string };
const tabs = (): Target[] => {
  try {
    return (JSON.parse(devToolsHttp(profile, "/json")) as Target[]).filter((target) => target.type === "page");
  } catch {
    return [];
  }
};

/** Ctrl+<key> through the page, as a user presses it. */
async function shortcut(page: Target, code: number) {
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  try {
    await new Promise<void>((resolve, reject) => {
      socket.onopen = () => resolve();
      socket.onerror = () => reject(new Error("Could not connect to the fixture tab"));
    });
    const commands = ["rawKeyDown", "keyUp"].map((type) => ({
      method: "Input.dispatchKeyEvent",
      params: { type, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers: 2 },
    }));
    for (const [index, command] of commands.entries()) {
      await new Promise<void>((resolve, reject) => {
        socket.onmessage = ({ data }) => {
          const reply = JSON.parse(String(data));
          if (reply.id !== index + 1) return;
          if (reply.error) reject(new Error(reply.error.message));
          else resolve();
        };
        socket.send(JSON.stringify({ id: index + 1, ...command }));
      });
    }
  } finally {
    socket.close();
  }
}

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: {
    ...process.env, JAAL_AI_PROVIDER: "fake", JAAL_AI_EXECUTABLE: sidecar, JAAL_AI_HOME: home,
    CODEX_HOME: join(home, ".codex"), JAAL_UI_URL: startPage, JAAL_UI_THEME: "light", JAAL_UI_LOG: log,
  },
  stdout: "ignore", stderr: "ignore",
});
let stopForeground: (() => void) | undefined;

const current = () => readLog(log);
const marker = (prefix: string, after = 0, timeout = 8_000) =>
  waitFor(prefix, timeout, () => current().slice(after).split(/\r?\n/).findLast((line) => line.startsWith(prefix)));
const traced = (target: string, after = 0, timeout = 8_000) => marker(`ui: settings target ${target} `, after, timeout);
const ai = () => JSON.parse(readFileSync(appSettings, "utf8"));

try {
  if (!process.env.JAAL_AI_EXECUTABLE) {
    const build = Bun.spawn([process.execPath, "run", "build:ai", sidecar], { cwd: REPO, stdout: "inherit", stderr: "inherit" });
    if (await build.exited !== 0) throw new Error("Could not build jaal-ai.exe");
  }
  stopForeground = watchForeground(browser.pid, "AI tools");
  const page = await waitFor("the fixture tab", 30_000, () => tabs().find((target) => target.url === startPage));
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((window) => window.owner === "0"));
  await waitFor("the sidebar", 10_000, () => shared ? sharedRegion(main.hwnd, log, "sidebar")
    : children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window"));
  // The mockups' window, so the captures sit beside them.
  const scale = Number((await waitFor("browser scale", 8_000, () => current().match(/scale: ([\d.]+)/)))[1]);
  ps("place", main.hwnd, 40, 40, Math.round(1366 * scale), Math.round(768 * scale), "any");
  const baseline = children(main.hwnd).map((window) => window.hwnd);
  const view = () => shared ? sharedRegion(main.hwnd, log, "settings")
    : children(main.hwnd).find((window) => window.visible && window.className === "Zed::Window" && !baseline.includes(window.hwnd));
  const bounds = async () => {
    const settings = await waitFor("the settings view", 8_000, view);
    const [left, top, right, bottom] = ps("client", settings.hwnd).trim().split(/\s+/).map(Number);
    return { settings, width: right - left, height: bottom - top };
  };
  const click = async (target: string, after = 0) => {
    const { settings, width, height } = await bounds();
    const { x, y } = await waitFor(target, 8_000, () => {
      const line = current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(`ui: settings target ${target} `));
      if (!line) return;
      const [x0, y0, x1, y1] = line.split(" ").slice(-4).map(Number);
      const x = Math.floor((x0 + x1) / 2);
      const y = Math.floor((y0 + y1) / 2);
      if (x0 < x1 && y0 < y1 && x >= 0 && x < width && y >= 0 && y < height) return { x, y };
    });
    ps("postclick", settings.hwnd, x, y);
  };
  /** Scrolls a notch at a time until the target is drawn inside the view. */
  const reveal = async (target: string, direction: "up" | "down" = "down") => {
    const { settings, width, height } = await bounds();
    const latest = (after: number) => current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(`ui: settings target ${target} `));
    let line = latest(0);
    for (let turn = 0; turn < 20; turn++) {
      const [, y0, , y1] = (line ?? "").split(" ").slice(-4).map(Number);
      if (line && y0 >= 0 && y1 <= height) return;
      const after = current().length;
      ps("postwheel", settings.hwnd, Math.floor(width * 0.6), Math.floor(height / 2), 1, direction);
      line = await waitFor(`${target} to repaint`, 4_000, () => latest(after));
    }
    throw new Error(`${target} never scrolled into view`);
  };
  /** Each server row's left and right edges, as last drawn. */
  const rowEdges = (after = 0) => ["tooling", "locked", "gone"].map((name) => {
    const line = current().slice(after).split(/\r?\n/).findLast((entry) => entry.startsWith(`ui: settings target ai-server-state-${name}-`));
    const [x0, , x1] = (line ?? "").split(" ").slice(-4).map(Number);
    return `${name} ${x0}-${x1}`;
  }).join(", ");
  // Characters go to the field the last frame drew as focused, so each wait
  // is for the frame after the click.
  const type = async (target: string, text: string, after: number) => {
    const clicked = current().length;
    await click(target, after);
    await traced(target, clicked);
    await sleep(200);
    ps("postchars", (await bounds()).settings.hwnd, text);
  };
  const capture = async (name: string) => {
    await sleep(300);
    ps("print", main.hwnd, join(screenshots, `${name}.png`));
  };
  const openPage = async (name: "Tools" | "Skills", theme: string) => {
    const before = current().length;
    await click("section-Ai");
    await traced(`layout-Ai-${theme}`, before);
    await click(`ai-page-${name}`, before);
    await traced(`ai-page-body-${name}`, before);
    await marker("ui: AI tools checked", before, 60_000);
  };
  const setTheme = async (theme: "light" | "dark") => {
    const before = current().length;
    await click("section-Appearance");
    await click(`option-Theme-${theme}`, before);
    await traced(`layout-Appearance-${theme}`, before);
  };
  const shoot = async (theme: string) => {
    let before = current().length;
    await click("section-Ai");
    await traced(`layout-Ai-${theme}`, before);
    await marker("ui: AI tools checked");
    await capture(`${theme}-overview`);
    await openPage("Tools", theme);
    const checked = current().lastIndexOf("ui: AI tools checked");
    await traced("ai-server-state-tooling-Ready", checked);
    await capture(`${theme}-tools`);
    before = current().length;
    await click("ai-server-state-tooling-Ready", checked);
    await marker("ui: settings target ai-space-tooling-", before);
    await capture(`${theme}-tools-open`);
    before = current().length;
    await click("ai-add-server");
    await traced("ai-server-dialog", before);
    await type("ai-form-name", "linear", before);
    await click("ai-form-add-value", before);
    await type("ai-form-key-0", "Authorization", before);
    await type("ai-form-value-0", "Bearer 0123456789ab", before);
    await type("ai-form-address", "https://mcp.linear.app/mcp", before);
    await capture(`${theme}-tools-add`);
    await click("ai-form-cancel", before);
    await sleep(300);
    await openPage("Skills", theme);
    await traced("ai-skill-on-research-true");
    await capture(`${theme}-skills`);
    before = current().length;
    await click("ai-add-skill");
    await traced("ai-skill-from-folder", before);
    await capture(`${theme}-skills-add`);
    await click("ai-add-skill", before);
    await sleep(300);
    await reveal("ai-skill-file-github-issue");
    before = current().length;
    await click("ai-skill-file-github-issue");
    await traced("ai-skill-add-site-file-github-issue", before);
    await capture(`${theme}-skills-open`);
  };

  const opened = current().length;
  await shortcut(page, 0xbc);
  await marker("ui: settings opened", opened);
  await openPage("Tools", "light");
  const checked = current().lastIndexOf("ui: AI tools checked");
  await traced("ai-server-state-tooling-Ready", checked);
  await traced("ai-server-sign-in-locked", checked);
  await traced("ai-server-state-gone-Unreachable", checked);
  await traced("ai-found-add-claude:user:stripe", checked);
  record("ai tools: the check reads each server: ready, needs a sign-in, can't start", true, "from the seeded servers");

  const wide = rowEdges(checked);
  const toggled = current().length;
  await click("ai-server-on-gone-true", checked);
  await traced("ai-server-state-gone-Off", toggled);
  record("ai tools: turning a server off is saved", ai().mcpServersOff?.includes("gone") === true, JSON.stringify(ai().mcpServersOff));
  const after = rowEdges(toggled);
  record("ai tools: rows keep the page's width when a server turns off", after === wide, `${wide}; then ${after}`);

  let before = current().length;
  await click("ai-server-state-tooling-Ready", toggled);
  const space = await marker("ui: settings target ai-space-tooling-", before);
  const spaceTarget = space.split(" ")[3]!.replace(/-true$/, "");
  await click(`${spaceTarget}-true`, before);
  await traced(`${spaceTarget}-false`, before);
  const spacesOff = ai().mcpSpacesOff?.tooling ?? [];
  record("ai tools: turning a server off in a space is saved", spacesOff.length === 1 && /:\d+$/.test(spacesOff[0]), JSON.stringify(spacesOff));
  await click(`${spaceTarget}-false`, before);

  await reveal("ai-found-filter");
  before = current().length;
  await click("ai-found-filter");
  await click("ai-found-only-codex", before);
  await traced("ai-found-filter", before);
  await sleep(300);
  before = current().length;
  await click("ai-found-filter");
  await traced("ai-found-only-everyone", before);
  const narrowed = current().slice(before);
  record("ai tools: the agent filter lists only that agent's servers",
    /ai-found-add-codex\S*context7/.test(narrowed) && !narrowed.includes("ai-found-add-claude:user:stripe"), "Codex");
  await click("ai-found-only-everyone", before);
  await traced("ai-found-add-claude:user:stripe", before);

  before = current().length;
  await reveal("ai-found-add-claude:user:stripe");
  await click("ai-found-add-claude:user:stripe");
  await marker("ui: AI server stripe imported", before, 20_000);
  record("ai tools: Add copies a server from Claude Code's config", ai().mcpServers?.stripe?.url === "https://mcp.stripe.com",
    JSON.stringify(ai().mcpServers?.stripe));

  await reveal("ai-add-server", "up");
  before = current().length;
  await click("ai-add-server");
  await type("ai-form-name", "notes", before);
  await type("ai-form-address", `${base}/mcp`, before);
  ps("postkey", (await bounds()).settings.hwnd, "enter");
  await marker("ui: AI server notes saved", before, 10_000);
  record("ai tools: the Add dialog saves a server", ai().mcpServers?.notes?.url === `${base}/mcp`, JSON.stringify(ai().mcpServers?.notes));

  await openPage("Skills", "light");
  await traced("ai-skill-on-summarize-pdf-false");
  await marker("ui: settings target ai-skills-budget-");
  before = current().length;
  await click("ai-skill-on-research-true");
  await traced("ai-skill-on-research-false", before);
  record("ai tools: turning a skill off is saved", ai().disabledSkills?.includes("research") === true, JSON.stringify(ai().disabledSkills));
  await click("ai-skill-on-research-false", before);

  before = current().length;
  await reveal("ai-found-skill-clear-output");
  await click("ai-found-skill-clear-output");
  await marker("ui: AI tool job for clear-output finished", before, 20_000);
  record("ai tools: Copy in adds a skill from Claude Code", existsSync(join(skills, "clear-output", "SKILL.md")), "");

  await shoot("light");
  await setTheme("dark");
  await shoot("dark");
  console.log(`AI tools screenshots: ${screenshots}`);

  const { settings: last } = await bounds();
  before = current().length;
  ps("postkey", last.hwnd, "esc");
  await marker("ui: settings closed", before);
  ps("close", main.hwnd);
  await waitFor("the window to close", 15_000, () => !topLevel(browser.pid).some((window) => window.hwnd === main.hwnd));
  await closeDevToolsBrowser(profile);
} catch (error) {
  record("ai tools", false, String(error instanceof Error ? error.message : error));
  const window = topLevel(browser.pid).find((entry) => entry.owner === "0");
  if (window) ps("print", window.hwnd, join(screenshots, "failed.png"));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  stopForeground?.();
  mcp.stop(true);
}
process.exit(finish());
