import { Database } from "bun:sqlite";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import {
  EXE, closeDevToolsBrowser, devToolsFlag, devToolsHttp, finish, inBackground,
  profileDir, readLog, record, stopTree, waitFor, watchForeground,
} from "./accept";

const profile = profileDir("engine-download-tab-history", "check");
const log = join(profile, "..", "check-ui.log");
rmSync(log, { force: true });
const defaults = join(profile, "Default");
const downloads = join(profile, "downloads");
mkdirSync(defaults, { recursive: true });
mkdirSync(downloads, { recursive: true });
writeFileSync(join(defaults, "Preferences"), JSON.stringify({
  download: { default_directory: downloads, prompt_for_download: false, directory_upgrade: true },
}));

const filename = "download-tab-fixture.ics";
const content = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nEND:VCALENDAR\r\n";
const server = Bun.serve({
  hostname: "127.0.0.1", port: 0,
  fetch(request) {
    if (new URL(request.url).pathname === "/" + filename) {
      return new Response(content, { headers: {
        "content-type": "text/calendar",
        "content-disposition": `attachment; filename="${filename}"`,
      } });
    }
    return new Response("<!doctype html><title>Previous tab</title>", {
      headers: { "content-type": "text/html" },
    });
  },
});
const previous = new URL("/previous", server.url).href;
const attachment = new URL(filename, server.url).href;
const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, devToolsFlag(profile), ...inBackground()], {
  env: { ...process.env, JAAL_UI_LOG: log, JAAL_UI_URL: previous },
  stdout: "ignore", stderr: "ignore",
});
const foreground = watchForeground(browser.pid, "download tab history");
const targets = (): { id: string; url: string; type: string }[] =>
  JSON.parse(devToolsHttp(profile, "/json") || "[]").filter((target: { type: string }) => target.type === "page");

try {
  const original = await waitFor("the previous tab", 30_000, () => targets().find((tab) => tab.url === previous));
  const start = readLog(log).length;
  const opened = JSON.parse(devToolsHttp(profile, `/json/new?${attachment}`, "PUT"));
  if (typeof opened.id !== "string") throw new Error("DevTools did not open the attachment tab");
  const saved = join(downloads, filename);
  await waitFor("the completed download", 15_000, () =>
    existsSync(saved) && readFileSync(saved, "utf8") === content &&
    readLog(log).slice(start).includes(`${filename} Complete`));
  record("attachment appears in Downloads", true, filename);
  await waitFor("the download tab to close and the previous tab to become active", 10_000, () => {
    const tabs = targets();
    return !tabs.some((tab) => tab.id === opened.id) && tabs.some((tab) => tab.id === original.id) &&
      readLog(log).slice(start).split(/\r?\n/).some((line) =>
        line.startsWith("TabState ") && line.includes(previous) && line.includes("active: true"));
  });
  record("focus returns to the previous tab", true, previous);

  // Quit cleanly so Chromium writes History and jaal finishes profile writes.
  await closeDevToolsBrowser(profile);
  await waitFor("browser shutdown", 15_000, () => browser.exitCode !== null);
  const journal = join(defaults, "jaal-library.json");
  const tasks = existsSync(journal) ? JSON.parse(readFileSync(journal, "utf8")).tasks : [];
  const leaked = tasks.some((task: { pages: { url: string }[] }) =>
    task.pages.some((page) => page.url === attachment));
  const history = new Database(join(defaults, "History"), { readonly: true });
  try {
    const urls = history.query("SELECT url FROM urls WHERE url IN (?, ?)").all(previous, attachment) as { url: string }[];
    record("attachment leaves no History or Library entry",
      !leaked && urls.some((entry) => entry.url === previous) && !urls.some((entry) => entry.url === attachment),
      `Library attachment entry: ${leaked}; History fixture URLs: ${JSON.stringify(urls)}`);
  } finally {
    history.close();
  }
} catch (error) {
  record("download tab history", false, String(error));
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  server.stop(true);
  foreground();
}
process.exit(finish());
