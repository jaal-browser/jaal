import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { jsonLines, line, type Frame } from "./jsonl";

test.skipIf(process.platform !== "win32")("sidecar runs separate threads concurrently", async () => {
  const pipe = String.raw`\\.\pipe\jaal-ai-v1-${crypto.randomUUID()}`;
  const profile = mkdtempSync(join(tmpdir(), "jaal-ai-test-"));
  const server = createServer();
  let socket: Socket | undefined;
  let child: ReturnType<typeof Bun.spawn> | undefined;
  try {
    const connection = new Promise<Socket>((resolve) => server.once("connection", resolve));
    await new Promise<void>((resolve, reject) => {
      server.once("error", reject);
      server.listen(pipe, resolve);
    });
    child = Bun.spawn([process.execPath, "run", join(import.meta.dir, "main.ts"), pipe, profile, "fake"], {
      stdout: "ignore", stderr: "inherit", env: { ...process.env, JAAL_AI_FAKE_BROWSER_TABS: "1" },
    });
    const disconnected = child.exited.then((code) => { throw new Error("Sidecar exited: " + code); });
    socket = await Promise.race([connection, disconnected]);
    const requests = new Map<string, (frame: Frame) => void>();
    const { promise: ready, resolve } = Promise.withResolvers<void>();
    const { promise: browserCall, resolve: browserRequested } = Promise.withResolvers<Frame>();
    const { promise: browserEnd, resolve: browserEnded } = Promise.withResolvers<Frame>();
    const outsideEvents = new Map<string, (frame: Frame) => void>();
    socket.on("data", jsonLines((frame) => {
      if (frame.kind === "ready") resolve();
      if (frame.kind === "result") requests.get(frame.id)?.(frame);
      if (frame.kind === "browser-request") browserRequested(frame);
      if (frame.kind === "browser-end") browserEnded(frame);
      if (frame.kind === "browser-request" || frame.kind === "outside-result") {
        outsideEvents.get(frame.kind)?.(frame);
      }
    }));
    await Promise.race([ready, disconnected]);
    const ask = (threadId: string, browserTools = false) => {
      const id = crypto.randomUUID();
      const result = new Promise<Frame>((resolve) => requests.set(id, resolve));
      socket?.write(line({
        version: 1, method: "ask", id, threadId, runId: crypto.randomUUID(),
        space: 1, text: "A fixture request", browserTools,
      }));
      return Promise.race([result, disconnected]);
    };
    const firstThread = crypto.randomUUID();
    const [first, second, duplicate] = await Promise.all([
      ask(firstThread), ask(crypto.randomUUID()), ask(firstThread),
    ]);
    expect(first.error).toBeUndefined();
    expect(second.error).toBeUndefined();
    expect(duplicate.error).toBe("Wait for the current reply in this thread to finish");

    // Stop sent right behind the prompt, before its tools are ready.
    const stopped = crypto.randomUUID();
    const asked = ask(stopped);
    const stop = crypto.randomUUID();
    const stopResult = new Promise<Frame>((resolve) => requests.set(stop, resolve));
    socket.write(line({ version: 1, method: "interrupt", id: stop, threadId: stopped }));
    expect((await Promise.race([stopResult, disconnected])).error).toBeUndefined();
    expect((await asked).error).toBeUndefined();
    expect((await ask(stopped)).error).toBeUndefined();

    const browserThread = crypto.randomUUID();
    expect((await ask(browserThread, true)).error).toBeUndefined();
    const frame = await Promise.race([browserCall, disconnected]);
    expect(frame.threadId).toBe(browserThread);
    expect(frame.call).toEqual({ method: "tabs", title: "Listing fixture tabs" });
    socket.write(line({ ...frame, kind: "browser-result", value: [] }));
    expect((await Promise.race([browserEnd, disconnected])).runId).toBe(frame.runId);

    const outside = { threadId: crypto.randomUUID(), runId: crypto.randomUUID() };
    const request = (method: string, args: object = {}) => {
      const id = crypto.randomUUID();
      const result = new Promise<Frame>((resolve) => requests.set(id, resolve));
      socket?.write(line({ version: 1, method, id, ...outside, ...args }));
      return Promise.race([result, disconnected]);
    };
    const nextOutside = (kind: string) =>
      Promise.race([new Promise<Frame>((resolve) => outsideEvents.set(kind, resolve)), disconnected]);
    expect((await request("outside-call", { name: "tabs" })).error).toBeDefined();
    expect((await request("outside-begin", { space: 1, text: "Fixture client" })).error).toBeUndefined();
    const browserRequest = nextOutside("browser-request");
    const outsideResult = nextOutside("outside-result");
    const callId = crypto.randomUUID();
    expect((await request("outside-call", {
      name: "open", arguments: { title: "Open fixture", url: "file:///private" }, callId,
    })).error).toBe("Expected an HTTP(S) URL without credentials");
    expect((await request("outside-call", {
      name: "tabs", arguments: { title: "List fixture tabs" }, callId,
    })).error).toBeUndefined();
    const call = await browserRequest;
    expect(call).toMatchObject({ ...outside, id: callId, call: { method: "tabs", title: "List fixture tabs" } });
    socket.write(line({ ...call, kind: "browser-result", value: [] }));
    expect(await outsideResult).toMatchObject({ ...outside, id: callId, value: [] });
    expect((await request("outside-stop")).error).toBeUndefined();
    expect((await request("outside-call", { name: "tabs" })).error).toBeDefined();
  } finally {
    socket?.destroy();
    server.close();
    if (child) {
      child.kill();
      await child.exited;
    }
    rmSync(profile, { recursive: true, force: true });
  }
});
