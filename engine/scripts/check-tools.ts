// `bun engine/scripts/check-tools.ts`: Chrome's own tools in jaal, a crashed
// tab, and closing with a download running.
//
// - Zoom: Ctrl+= in the page zooms it to 110% and Ctrl+0 back to 100%, as
//   the UI log's tab states say (ABI 1.10's zoom_percent).
// - DevTools are not checked here: they open in a top-level window of their
//   own, which Windows puts over the developer's windows even when it isn't
//   activated, and closing them activated jaal's window (2026-12-03). They
//   run through the same Chrome command path as zoom.
// - A crash: DevTools' Page.crash kills the page's renderer. The browser
//   stays up, jaal's crash page covers the page, and F5 brings the page back
//   and takes the crash page away.
// - Downloads: closing the window while a download runs asks first. "Keep
//   downloading" (Esc) keeps the window; "Quit now" ends the browser.
//
// Keys reach the page through DevTools with native key codes, so they take
// the browser's key path, as in check-find.ts. Needs a built engine and the
// UI library in out/Release. It never moves the pointer or takes the
// foreground: keys and clicks are posted to windows.

import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  devToolsFlag,
  devToolsHttp,
  children,
  sharedOverlayRequested,
  sharedRegion,
  finish,
  inBackground,
  profileDir,
  ps,
  readLog,
  record,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";

const profile = profileDir("engine-tools", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });
const folder = join(profile, "..", "saved");
rmSync(folder, { recursive: true, force: true });
mkdirSync(folder, { recursive: true });
const crashShot = join(profile, "..", "crash-page.png");
const promptShot = join(profile, "..", "close-prompt.png");

mkdirSync(join(profile, "Default"), { recursive: true });
writeFileSync(
  join(profile, "Default", "Preferences"),
  JSON.stringify({ download: { default_directory: folder, prompt_for_download: false, directory_upgrade: true } }),
);

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    if (new URL(request.url).pathname === "/slow.bin") {
      // 1 MB promised, a few bytes sent, the rest never in time.
      const stream = new ReadableStream({
        async start(controller) {
          controller.enqueue(new Uint8Array(1024));
          await sleep(120_000);
          controller.close();
        },
      });
      return new Response(stream, {
        headers: { "content-disposition": 'attachment; filename="slow.bin"', "content-length": String(1024 * 1024) },
      });
    }
    return new Response("<!doctype html><title>tools</title><p style='font:20px sans-serif'>tools page</p>", {
      headers: { "content-type": "text/html" },
    });
  },
});
const PAGE = `http://127.0.0.1:${server.port}/`;

type Target = { type: string; url: string; webSocketDebuggerUrl: string };
function targets(): Target[] {
  const r = devToolsHttp(profile, `/json`);
  try {
    return JSON.parse(r) as Target[];
  } catch {
    return [];
  }
}
const page = () => targets().find((t) => t.type === "page" && t.url.startsWith(PAGE));

/// Sends DevTools commands to the page, one after the other. With
/// `noAnswer`, the last one is sent and not waited for (Page.crash never
/// answers).
async function devtools(commands: { method: string; params?: object }[], noAnswer = false): Promise<unknown[]> {
  const target = page();
  if (!target) throw new Error("no page");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve) => (socket.onopen = resolve));
  const answers: unknown[] = [];
  for (const [index, command] of commands.entries()) {
    const last = index === commands.length - 1;
    const answer = new Promise((resolve) => {
      socket.onmessage = (message) => {
        const data = JSON.parse(String(message.data));
        if (data.id === index + 1) resolve(data.result);
      };
    });
    socket.send(JSON.stringify({ id: index + 1, ...command }));
    if (noAnswer && last) {
      await sleep(300);
    } else {
      answers.push(await answer);
    }
  }
  socket.close();
  return answers;
}

const CTRL = 2;
/// A key pressed in the page, as a user's would be: the page acts focused
/// even when the laptop's user has another window in front.
const key = (code: number, modifiers = 0) =>
  devtools([
    { method: "Emulation.setFocusEmulationEnabled", params: { enabled: true } },
    ...["rawKeyDown", "keyUp"].map((type) => ({
      method: "Input.dispatchKeyEvent",
      params: { type, windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers },
    })),
  ]);

const zooms = () => [...readLog(log).matchAll(/zoom_percent: (\d+)/g)].map((m) => Number(m[1]));

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: PAGE, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});

const foreground = watchForeground(browser.pid, "tools");
try {
  const state = await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/));
  const scale = Number(state[1]);
  const px = (v: number) => Math.round(v * scale);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  const shared = sharedOverlayRequested();
  await waitFor("the page", 20_000, () => page());
  await sleep(1500);

  // Zoom.
  await key(0xbb, CTRL);
  const zoomedIn = await waitFor("110%", 5_000, () => zooms().includes(110)).catch(() => false);
  await key(0x30, CTRL);
  const reset = await waitFor("100% again", 5_000, () => zooms().at(-1) === 100).catch(() => false);
  record(
    "tools: Ctrl+= zooms the page in and Ctrl+0 resets it",
    zoomedIn === true && reset === true,
    `zoom levels seen: ${[...new Set(zooms())].join(", ")}`,
  );

  // A crash.
  await devtools([{ method: "Page.crash" }], true);
  const shown = await waitFor("the crash page", 10_000, () => readLog(log).includes("ui: crash page shown")).catch(
    () => false,
  );
  await sleep(600);
  const alive = browser.exitCode === null && topLevel(browser.pid).some((w) => w.hwnd === main.hwnd);
  // The crash page: an opaque Zed window about the page's size.
  const zed = shared ? [sharedRegion(main.hwnd, log, "crash")].filter((c) => c !== undefined)
    : children(main.hwnd).filter((c) => c.visible && c.className === "Zed::Window");
  const widest = Math.max(...zed.map((c) => c.rect.right - c.rect.left));
  ps("print", main.hwnd, crashShot);
  record(
    "tools: a crashed page leaves the browser up and shows the crash page",
    shown === true && alive,
    `${shown ? "crash page shown" : "no crash page in the log"}; browser ${alive ? "up" : "gone"}; widest app view ${widest}px; screenshot: ${crashShot}`,
  );

  // F5 reloads the crashed tab: the crash page has the keyboard, since the
  // page's dead renderer takes no keys. The crash page is the widest of the
  // app's views.
  const crashPage = zed.find((c) => c.rect.right - c.rect.left === widest);
  if (crashPage) ps("postkey", crashPage.hwnd, "f5");
  const gone = await waitFor("the crash page to go", 10_000, () => readLog(log).includes("ui: crash page gone")).catch(
    () => false,
  );
  const back = await waitFor("the page back", 10_000, () => page()).catch(() => undefined);
  record(
    "tools: reloading a crashed tab brings it back and takes the crash page away",
    gone === true && back !== undefined,
    `${gone ? "crash page gone" : "crash page still up"}; page ${back ? "back" : "missing"}`,
  );

  // Closing with a download running.
  await devtools([{ method: "Page.navigate", params: { url: `${PAGE}slow.bin` } }]);
  await waitFor("the download", 10_000, () => readLog(log).includes("slow.bin InProgress"));
  ps("close", main.hwnd);
  const asked = await waitFor("the close prompt", 10_000, () =>
    readLog(log).match(/ui: close prompt for (\d+) downloads/),
  ).catch(() => null);
  await sleep(500);
  const promptWindow = () => shared ? sharedRegion(main.hwnd, log, "close-prompt") : children(main.hwnd).find(
    (c) => c.visible && c.className === "Zed::Window" && Math.abs(c.rect.right - c.rect.left - px(380 + 64)) < 4,
  );
  const prompt = promptWindow();
  if (prompt) ps("print", main.hwnd, promptShot);
  record(
    "tools: closing with a download running asks first",
    asked !== null && asked[1] === "1" && prompt !== undefined,
    `${asked ? `asked about ${asked[1]} download(s)` : "no prompt in the log"}; ${prompt ? "prompt window up" : "no prompt window"}; screenshot: ${promptShot}`,
  );
  if (!prompt) throw new Error("no close prompt to answer");

  ps("postkey", prompt.hwnd, "esc");
  const kept = await waitFor("Keep downloading", 5_000, () => readLog(log).includes("ui: close prompt KeepDownloading")).catch(
    () => false,
  );
  await sleep(1000);
  const stillOpen = browser.exitCode === null && topLevel(browser.pid).some((w) => w.hwnd === main.hwnd);
  record(
    "tools: Keep downloading keeps the window",
    kept === true && stillOpen,
    `${kept ? "kept" : "no answer in the log"}; window ${stillOpen ? "open" : "closed"}`,
  );

  // Again, and "Quit now": the right-hand button at the card's bottom edge
  // (a 132 DIP card, 18 DIP padding, 32 DIP buttons, inside the 32 DIP
  // shadow margin).
  ps("close", main.hwnd);
  const second = await waitFor("the close prompt again", 10_000, promptWindow);
  await sleep(500);
  if (shared) {
    const body = sharedRegion(main.hwnd, log, "close-prompt")!;
    ps("postclick", body.hwnd, body.x + px(380 - 18 - 30), body.y + px(132 - 18 - 16));
  } else {
    ps("postclick", second.hwnd, px(32 + 380 - 18 - 30), px(32 + 132 - 18 - 16));
  }
  // jaal's quit, not the process's exit: --remote-debugging-port, which
  // this check needs, makes Chrome hold the process alive with no windows
  // (its REMOTE_DEBUGGING keep-alive) once jaal has let go.
  const quit = await waitFor("the quit", 15_000, () => /WindowClosed[\s\S]*WillQuit/.test(readLog(log))).catch(() => false);
  record(
    "tools: Quit now cancels the download and quits",
    quit === true && readLog(log).includes("ui: close prompt CloseNow"),
    quit ? "window closed, quit committed" : "no WindowClosed then WillQuit in the log",
  );
} catch (error) {
  record("tools", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
  server.stop(true);
}
foreground();
process.exit(finish());
