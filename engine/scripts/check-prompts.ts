// `bun engine/scripts/check-prompts.ts`: Chrome's own prompts show in jaal
// and don't take the browser down.
//
// Chrome anchors its prompts to its toolbar: the permission prompt to the
// address's site icon, "Save password?" to the key in the address. jaal has
// neither, so each prompt needs an anchor jaal provides. Without one the
// permission prompt read a null BrowserView and stopped the browser, and
// the password prompt was dropped without a word.
//
// 1. A page asks to send notifications, from a click: the prompt's window
//    appears and the browser keeps running. Whether it is still open 1.5 s
//    later is reported, not checked: in the background the window is never
//    active, and Chrome sometimes closes the prompt then.
// 2. A sign-in form is filled and sent: "Save password?" appears.
//
// Pages come from a local server; DevTools types and clicks in them, with
// the page told to act focused. Needs a built engine and the UI library in
// out/Release. It never moves the pointer or takes the foreground.

import { rmSync } from "node:fs";
import { join } from "node:path";
import { EXE, finish, inBackground, owned, profileDir, ps, readLog, record, sleep, stopTree, topLevel, waitFor, watchForeground } from "./accept";

const PORT = 9339;
const SITE = 9340;
const profile = profileDir("engine-prompts", "check");
const log = join(profile, "..", "check-ui.log");
const shot = (name: string) => join(profile, "..", `${name}.png`);
rmSync(log, { force: true });

const PAGES: Record<string, string> = {
  "/notify": `<!doctype html><title>notify</title>
    <button id=ask style="font-size:30px" onclick="Notification.requestPermission()">Ask</button>`,
  "/login": `<!doctype html><title>login</title>
    <form action="/welcome" method="post">
      <input id=user name=username autocomplete=username>
      <input id=pass name=password type=password autocomplete=current-password>
      <button id=go style="font-size:30px">Sign in</button>
    </form>`,
  "/welcome": `<!doctype html><title>welcome</title><p>Signed in.</p>`,
};
const server = Bun.serve({
  port: SITE,
  fetch: (request) => {
    const page = PAGES[new URL(request.url).pathname];
    return page ? new Response(page, { headers: { "content-type": "text/html" } }) : new Response("", { status: 404 });
  },
});

type Target = { type: string; url: string; webSocketDebuggerUrl: string };
function pageAt(path: string): Target | undefined {
  const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${PORT}/json`], { stdout: "pipe" });
  try {
    return (JSON.parse(r.stdout.toString()) as Target[]).find((t) => t.type === "page" && t.url.endsWith(path));
  } catch {
    return undefined;
  }
}

/// Runs DevTools commands in the page at `path`, one after the other.
async function devtools(path: string, ...commands: { method: string; params?: object }[]): Promise<unknown[]> {
  const target = pageAt(path);
  if (!target) throw new Error(`no page at ${path}`);
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  const answers: unknown[] = [];
  for (const [index, command] of commands.entries()) {
    const answer = new Promise((resolve) => {
      socket.onmessage = (message) => {
        const data = JSON.parse(String(message.data));
        if (data.id === index + 1) resolve(data.result ?? data.error);
      };
    });
    socket.send(JSON.stringify({ id: index + 1, ...command }));
    answers.push(await answer);
  }
  socket.close();
  return answers;
}

const focused = { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } };
/// A real click at the middle of the element `id`, so the page gets a user
/// gesture.
async function click(path: string, id: string) {
  const [box] = (await devtools(path, {
    method: "Runtime.evaluate",
    params: {
      expression: `JSON.stringify((r => [r.x + r.width / 2, r.y + r.height / 2])(document.getElementById("${id}").getBoundingClientRect()))`,
      returnByValue: true,
    },
  })) as { result: { value: string } }[];
  const [x, y] = JSON.parse(box.result.value) as [number, number];
  await devtools(
    path,
    focused,
    ...["mousePressed", "mouseReleased"].map((type) => ({
      method: "Input.dispatchMouseEvent",
      params: { type, x, y, button: "left", clickCount: 1 },
    })),
  );
}
async function type(path: string, id: string, text: string) {
  await click(path, id);
  await devtools(path, focused, { method: "Input.insertText", params: { text } });
}

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, `--remote-debugging-port=${PORT}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: `http://127.0.0.1:${SITE}/notify`, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});
const alive = () => browser.exitCode === null;
/// Windows the browser window owns that weren't there before: Chrome's
/// prompts are their own windows.
const ownedBy = (hwnd: string) => owned(hwnd).map((w) => w.hwnd);
/// The prompt's window, shadow included, starts within a few DIPs of the
/// sidebar's left edge and below the address field's bottom (74 DIPs).
const below = (at?: { x: number; y: number }) => at !== undefined && at.x > -20 && at.x < 40 && at.y > 60 && at.y < 130;
/// Where a prompt sits against the window's client area, in DIPs: it should
/// hang below the address field (the sidebar's 32 DIP row under its 42 DIP
/// top row), near the sidebar's left edge.
function placeOf(main: { hwnd: string }, prompt: string, scale: number) {
  const [left, top] = ps("client", main.hwnd).trim().split(/\s+/).map(Number);
  const rect = owned(main.hwnd).find((w) => w.hwnd === prompt)?.rect;
  if (!rect) return undefined;
  return { x: Math.round((rect.left - left) / scale), y: Math.round((rect.top - top) / scale) };
}

const foreground = watchForeground(browser.pid, "prompts");
try {
  const main = await waitFor("the browser window", 30_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  await waitFor("the page", 20_000, () => pageAt("/notify"));
  await sleep(1500);

  let before = ownedBy(main.hwnd);
  await click("/notify", "ask");
  const prompt = await waitFor("the permission prompt", 5_000, () => ownedBy(main.hwnd).find((w) => !before.includes(w))).catch(
    () => undefined,
  );
  await sleep(300);
  const promptAt = prompt ? placeOf(main, prompt, scale) : undefined;
  if (prompt) ps("print", prompt, shot("permission-prompt"));
  await sleep(1500);
  const stays = prompt !== undefined && ownedBy(main.hwnd).includes(prompt);
  record(
    "prompts: a page asking for notifications shows Chrome's prompt below the address, and the browser keeps running",
    alive() && below(promptAt),
    `browser ${alive() ? "running" : `exited with ${browser.exitCode}`}; prompt at ${JSON.stringify(promptAt)} DIPs, ${stays ? "still open" : "gone"} 1.5 s later; ${shot("permission-prompt")}`,
  );
  if (!alive()) throw new Error("the browser stopped");

  Bun.spawnSync(["curl", "-s", "-X", "PUT", `http://127.0.0.1:${PORT}/json/new?http://127.0.0.1:${SITE}/login`]);
  await waitFor("the sign-in page", 10_000, () => pageAt("/login"));
  await sleep(1500);
  await type("/login", "user", "someone@example.com");
  await type("/login", "pass", "correct horse battery staple");
  before = ownedBy(main.hwnd);
  await click("/login", "go");
  await waitFor("the next page", 10_000, () => pageAt("/welcome"));
  const save = await waitFor("Save password?", 8_000, () => ownedBy(main.hwnd).find((w) => !before.includes(w))).catch(
    () => undefined,
  );
  await sleep(800);
  const saveAt = save ? placeOf(main, save, scale) : undefined;
  if (save) ps("print", save, shot("save-password"));
  record(
    "prompts: signing in on a page offers to save the password, below the address",
    alive() && below(saveAt),
    `browser ${alive() ? "running" : `exited with ${browser.exitCode}`}; prompt at ${JSON.stringify(saveAt)} DIPs; ${shot("save-password")}`,
  );

} catch (error) {
  record("prompts", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
  server.stop(true);
}
foreground();
process.exit(finish());
