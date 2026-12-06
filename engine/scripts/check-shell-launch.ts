// Runs the archive installer's chrome.exe --user-data-dir=... -- "%1"
// handler with fresh profiles. The first window opens a link or escaped file
// path on a cold start, and a running window receives a second launch.

import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { EXE, finish, inBackground, profileDir, readLog, record, stopTree, waitFor, watchForeground } from "./accept";

function pageLoaded(log: string, url: string, title: string) {
  return readLog(log).split(/\r?\n/).some((line) => line.includes(`url: "${url}", title: "${title}", loading: false`));
}

async function check(name: string, profile: string, argument: string, url: string, title: string) {
  const log = join(profile, "..", `${name}.log`);
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground(), "--", argument], {
    env: { ...process.env, JAAL_UI_LOG: log, JAAL_UI_URL: "" },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, `shell launch ${name}`);
  try {
    await waitFor(`${name} to load`, 40_000, () => pageLoaded(log, url, title));
    record(`shell launch opens the ${name}`, true, url);
  } catch (error) {
    const state = readLog(log).split(/\r?\n/).findLast((line) => line.startsWith("TabState("));
    record(`shell launch opens the ${name}`, false, `${error}${state ? `\n${state}` : ""}`);
  } finally {
    stopTree(browser.pid);
  }
  foreground();
}

async function checkWarmLink(link: string, title: string) {
  const profile = profileDir("engine-shell-launch", "warm");
  const log = join(profile, "..", "warm.log");
  rmSync(log, { force: true });
  const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground()], {
    env: { ...process.env, JAAL_UI_LOG: log, JAAL_UI_URL: "about:blank" },
    stdout: "ignore",
    stderr: "ignore",
  });
  const foreground = watchForeground(browser.pid, "shell launch running browser");
  try {
    await waitFor("the first tab", 40_000, () => pageLoaded(log, "about:blank", "about:blank"));
    const launch = Bun.spawn([EXE, `--user-data-dir=${profile}`, ...inBackground(), "--", link], {
      stdout: "ignore",
      stderr: "ignore",
    });
    const launchForeground = watchForeground(launch.pid, "shell launch forwarding process");
    try {
      await waitFor("the forwarded link in the first process", 40_000, () => pageLoaded(log, link, title));
      await waitFor("the forwarding process to exit", 10_000, () => launch.exitCode !== null);
      record("a second launch opens its link in the running browser", launch.exitCode === 0 && browser.exitCode === null, link);
    } finally {
      if (launch.exitCode === null) stopTree(launch.pid);
      launchForeground();
    }
  } catch (error) {
    record("a second launch opens its link in the running browser", false, String(error));
  } finally {
    stopTree(browser.pid);
    foreground();
  }
}

const linkProfile = profileDir("engine-shell-launch", "link");
const fileProfile = profileDir("engine-shell-launch", "file");
const file = join(fileProfile, "..", "page #100%.html");
const fileTitle = "Opened shell file";
writeFileSync(file, `<!doctype html><title>${fileTitle}</title>`);
const linkTitle = "Opened shell link";
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () =>
    new Response(`<!doctype html><title>${linkTitle}</title><p>${linkTitle}</p>`, {
      headers: { "content-type": "text/html" },
    }),
});
try {
  const link = `http://127.0.0.1:${server.port}/shell-link`;
  await check("link", linkProfile, link, link, linkTitle);
  await check("file", fileProfile, file, pathToFileURL(file).href, fileTitle);
  await checkWarmLink(link, linkTitle);
} finally {
  server.stop(true);
}
process.exit(finish());
