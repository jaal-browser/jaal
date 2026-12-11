// `bun engine/scripts/check-downloads.ts`: downloads show in jaal.
//
// Chrome's download UI requires BrowserView. Test jaal's Library peek with
// a completed download and a pending one, both saved in the test profile.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground: clicks are posted to the sidebar.

import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE,
  devToolsFlag,
  devToolsHttp,
  finish,
  inBackground,
  libraryPeek,
  profileDir,
  ps,
  readLog,
  record,
  sharedOverlayRequested,
  sleep,
  stopTree,
  topLevel,
  waitFor,
  watchForeground,
} from "./accept";

const profile = profileDir("engine-downloads", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });
// Fresh each run, so a file found there is this run's.
const folder = join(profile, "..", "saved");
rmSync(folder, { recursive: true, force: true });
mkdirSync(folder, { recursive: true });
const shot = join(profile, "..", "downloads.png");

// Downloads go to the check's own folder, without asking.
mkdirSync(join(profile, "Default"), { recursive: true });
writeFileSync(
  join(profile, "Default", "Preferences"),
  JSON.stringify({ download: { default_directory: folder, prompt_for_download: false, directory_upgrade: true } }),
);

const SMALL = "jaal small file\n".repeat(64);
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === "/small.txt") {
      return new Response(SMALL, { headers: { "content-disposition": 'attachment; filename="small.txt"' } });
    }
    if (path === "/slow.bin") {
      // 1 MB promised, a few bytes sent, the rest never in time.
      const stream = new ReadableStream({
        async start(controller) {
          controller.enqueue(new Uint8Array(1024));
          await sleep(60_000);
          controller.close();
        },
      });
      return new Response(stream, {
        headers: { "content-disposition": 'attachment; filename="slow.bin"', "content-length": String(1024 * 1024) },
      });
    }
    return new Response("<!doctype html><title>files</title><p>files</p>", { headers: { "content-type": "text/html" } });
  },
});

/// Starts a download the way a link would: the page goes to the file.
function download(path: string) {
  const r = devToolsHttp(profile, `/json`);
  const page = (JSON.parse(r) as { type: string; url: string; webSocketDebuggerUrl: string }[]).find(
    (t) => t.type === "page" && t.url.startsWith(`http://127.0.0.1:${server.port}`),
  );
  if (!page) throw new Error("no page");
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  return new Promise<void>((resolve) => {
    socket.onopen = () => {
      socket.send(
        JSON.stringify({
          id: 1,
          method: "Runtime.evaluate",
          params: { expression: `location.href = "/${path}"`, userGesture: true },
        }),
      );
    };
    socket.onmessage = () => {
      socket.close();
      resolve();
    };
  });
}

const lastDownloads = () => [...readLog(log).matchAll(/ui: downloads: (.*)/g)].pop()?.[1] ?? "";

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: `http://127.0.0.1:${server.port}/`, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: "ignore",
});
const foreground = watchForeground(browser.pid, "downloads");

try {
  const scale = Number((await waitFor("the window's size", 30_000, () => readLog(log).match(/scale: ([\d.]+)/)))[1]);
  const main = await waitFor("the browser window", 10_000, () => topLevel(browser.pid).find((w) => w.owner === "0"));
  await waitFor("the page", 20_000, () => /TabState.*127\.0\.0\.1/.test(readLog(log)));
  await sleep(1500);

  await download("small.txt");
  const listed = await waitFor("the small file", 10_000, () => /small\.txt Complete/.test(lastDownloads())).catch(() => false);
  const saved = join(folder, "small.txt");
  const onDisk = existsSync(saved) && readFileSync(saved, "utf8") === SMALL;
  record(
    "downloads: a download opens the Library peek at Downloads and finishes on disk",
    readLog(log).includes("ui: download started") &&
      readLog(log).includes("ui: library peek opened (Downloads)") &&
      listed === true &&
      onDisk,
    `list: ${lastDownloads() || "nothing"}; file ${onDisk ? "saved whole" : "missing or different"}`,
  );

  // From a new tab: a second download from the same page would wait for
  // Chrome's "download multiple files" prompt.
  devToolsHttp(profile, `/json/new?http://127.0.0.1:${server.port}/slow.bin`, "PUT");
  const running = await waitFor("the slow file", 10_000, () => /slow\.bin InProgress/.test(lastDownloads())).catch(() => false);
  await sleep(800);
  const peek = await waitFor("the peek", 5_000, () => libraryPeek(main.hwnd, log, scale, sharedOverlayRequested()));
  ps("print", main.hwnd, shot);
  // The newest download is the first row, selected, so its Cancel shows at
  // the row's right end: 70 DIPs down the panel, under the search field,
  // and about 43 in from the panel's 600 DIP right edge.
  const px = (v: number) => Math.round(v * scale);
  ps("postclick", peek.hwnd, peek.left + px(557), peek.top + px(70));
  const cancelled = await waitFor("the cancel", 8_000, () => /slow\.bin Cancelled/.test(lastDownloads())).catch(() => false);
  record(
    "downloads: the cancel button on a running download's row cancels it",
    running === true && cancelled === true,
    `list: ${lastDownloads()}; ${shot}`,
  );
} catch (error) {
  record("downloads", false, String(error instanceof Error ? error.message : error));
} finally {
  stopTree(browser.pid);
  server.stop(true);
}
foreground();
process.exit(finish());
