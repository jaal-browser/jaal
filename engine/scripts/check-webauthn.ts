// `bun engine/scripts/check-webauthn.ts`: WebAuthn's availability questions
// from a sandboxed iframe must not stop the browser.
//
// Chromium 156 DCHECKs that the caller of the WebAuthn request proxy lookup
// has a real origin, but a sandboxed iframe's origin is opaque and it may
// still ask isUserVerifyingPlatformAuthenticatorAvailable(). jaal's builds
// keep DCHECKs on, so a site doing that (target.com in check-daily) stopped
// the whole browser. engine/patches/upstream/webauthn-opaque-caller.patch
// backports upstream's fix (crbug.com/566730126).
//
// engine/test/webauthn-opaque.html is served from 127.0.0.1 (a secure
// context). The page asks first, then its sandboxed iframe asks. The check
// passes when the browser is still running, its log has no FATAL line, and
// both the page and the iframe got answers: the page's shows a normal-origin
// call still works, the iframe's that the opaque caller was answered.
//
// Needs a built engine and the UI library in out/Release. It never moves the
// pointer or takes the foreground.

import { readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { EXE, finish, inBackground, profileDir, readLog, record, sleep, stopTree, waitFor, watchForeground } from "./accept";
import { ENGINE } from "./lib";

const PORT = 9350;
const profile = profileDir("engine-webauthn", "check");
const log = join(profile, "..", "check-ui.log");
const engineLog = join(profile, "..", "check-engine.log");
rmSync(log, { force: true });
rmSync(engineLog, { force: true });

const html = readFileSync(join(ENGINE, "test", "webauthn-opaque.html"), "utf8");
const server = Bun.serve({
  hostname: "127.0.0.1",
  port: 0,
  fetch: () => new Response(html, { headers: { "content-type": "text/html; charset=utf-8" } }),
});
const url = `http://127.0.0.1:${server.port}/webauthn-opaque.html`;

type Target = { type: string; url: string; webSocketDebuggerUrl: string };
function page(): Target | undefined {
  const r = Bun.spawnSync(["curl", "-s", `http://127.0.0.1:${PORT}/json`], { stdout: "pipe" });
  try {
    return (JSON.parse(r.stdout.toString()) as Target[]).find((t) => t.type === "page" && t.url === url);
  } catch {
    return undefined;
  }
}

async function evaluate(expression: string): Promise<unknown> {
  const target = page();
  if (!target) throw new Error("no page");
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = reject;
  });
  const answer = new Promise<{ result: { value: unknown } }>((resolve) => {
    socket.onmessage = (message) => {
      const data = JSON.parse(String(message.data));
      if (data.id === 1) resolve(data.result);
    };
  });
  socket.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
  const { result } = await answer;
  socket.close();
  return result.value;
}

type Answer = { origin: string; secure: boolean; uvpaa: unknown; conditional: unknown; capabilities: unknown };
type Results = { top?: Answer; sandbox?: Answer };

const browser = Bun.spawn([EXE, `--user-data-dir=${profile}`, `--remote-debugging-port=${PORT}`, ...inBackground()], {
  env: { ...process.env, JAAL_UI_URL: url, JAAL_UI_LOG: log },
  stdout: "ignore",
  stderr: Bun.file(engineLog),
});

const foreground = watchForeground(browser.pid, "webauthn");
const fatal = () => readLog(engineLog).split(/\r?\n/).find((line) => line.includes(":FATAL:"));
try {
  await waitFor("the page", 30_000, () => {
    if (browser.exitCode !== null) throw new Error(`browser exited with code ${browser.exitCode}`);
    return page();
  });
  // Polls the page until the iframe has answered, the browser is gone, or
  // 15 seconds pass. A browser that stopped leaves the last answers read.
  let results: Results = {};
  for (const deadline = Date.now() + 15_000; Date.now() < deadline && browser.exitCode === null; await sleep(250)) {
    const text = await evaluate("JSON.stringify(window.results)").catch(() => undefined);
    if (typeof text === "string") results = JSON.parse(text) as Results;
    if (results.sandbox) break;
  }
  // A crash from the iframe's later questions, or one a moment after the
  // answers came back, still has to show up.
  await sleep(2000);

  const alive = browser.exitCode === null;
  const fatalLine = fatal();
  record(
    "webauthn: the browser keeps running after a sandboxed iframe asks WebAuthn",
    alive && fatalLine === undefined,
    alive ? (fatalLine ? `running, but the log has ${fatalLine}` : "running, no FATAL in the engine log") : `exited with code ${browser.exitCode}${fatalLine ? `: ${fatalLine}` : ""}`,
  );

  const top = results?.top;
  record(
    "webauthn: a normal origin still gets an answer",
    top !== undefined && top.secure && top.origin === new URL(url).origin && typeof top.uvpaa === "boolean" &&
      typeof top.conditional === "boolean" && typeof top.capabilities === "number" && top.capabilities > 0,
    JSON.stringify(top ?? "no answer"),
  );

  const sandbox = results?.sandbox;
  record(
    "webauthn: the sandboxed iframe (opaque origin) gets an answer",
    sandbox !== undefined && sandbox.secure && sandbox.origin === "null" && typeof sandbox.uvpaa === "boolean" &&
      typeof sandbox.conditional === "boolean" && typeof sandbox.capabilities === "number",
    JSON.stringify(sandbox ?? "no answer"),
  );
} catch (error) {
  const fatalLine = fatal();
  record("webauthn", false, `${error instanceof Error ? error.message : error}${fatalLine ? `\n${fatalLine}` : ""}`);
} finally {
  if (browser.exitCode === null) stopTree(browser.pid);
  await browser.exited;
  server.stop(true);
}
foreground();
process.exit(finish());
