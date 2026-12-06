// Runs the archive installer's chrome.exe --user-data-dir=... -- "%1"
// handler with a fresh profile for each target. An isolated HTTP page and a
// file with spaces and URL punctuation must load in the first window.

import { rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { EXE, finish, inBackground, profileDir, readLog, record, stopTree, waitFor, watchForeground } from "./accept";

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
    await waitFor(`${name} to load`, 40_000, () =>
      readLog(log).split(/\r?\n/).some((line) => line.includes(`url: "${url}", title: "${title}", loading: false`)),
    );
    record(`shell launch opens the ${name}`, true, url);
  } catch (error) {
    const state = readLog(log).split(/\r?\n/).findLast((line) => line.startsWith("TabState("));
    record(`shell launch opens the ${name}`, false, `${error}${state ? `\n${state}` : ""}`);
  } finally {
    stopTree(browser.pid);
  }
  foreground();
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
} finally {
  server.stop(true);
}
process.exit(finish());
