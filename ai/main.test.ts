import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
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
    expect(call).toMatchObject({ ...outside, id: callId, call: { method: "tabs", title: "Listed tabs" } });
    socket.write(line({ ...call, kind: "browser-result", value: [] }));
    expect(await outsideResult).toMatchObject({ ...outside, id: callId, value: [] });

    const filling = nextOutside("browser-request");
    const actions = [{ type: "fill", ref: "e5", text: { secret: "KEY" } }];
    expect((await request("outside-call", {
      name: "act", arguments: { title: "Fill a key", tab: "t1", actions }, callId: crypto.randomUUID(),
    })).error).toBeUndefined();
    expect((await filling).call.actions).toEqual(actions);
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

test.skipIf(process.platform !== "win32")("a new thread runs at the chosen effort and gets an agent-made title", async () => {
  const pipe = String.raw`\\.\pipe\jaal-ai-v1-${crypto.randomUUID()}`;
  const profile = mkdtempSync(join(tmpdir(), "jaal-ai-title-"));
  const root = join(profile, "jaal-ai");
  const server = createServer();
  let socket: Socket | undefined;
  let child: ReturnType<typeof Bun.spawn> | undefined;
  let db: Database | undefined;
  try {
    const connection = new Promise<Socket>((resolve) => server.once("connection", resolve));
    await new Promise<void>((resolve, reject) => {
      server.once("error", reject);
      server.listen(pipe, resolve);
    });
    child = Bun.spawn([process.execPath, "run", join(import.meta.dir, "main.ts"), pipe, profile, "fake"], {
      stdout: "ignore", stderr: "inherit", env: { ...process.env, JAAL_AI_FAKE_FRAME_MS: "0" },
    });
    const disconnected = child.exited.then((code) => { throw new Error("Sidecar exited: " + code); });
    socket = await Promise.race([connection, disconnected]);
    const requests = new Map<string, (frame: Frame) => void>();
    const { promise: ready, resolve } = Promise.withResolvers<void>();
    socket.on("data", jsonLines((frame) => {
      if (frame.kind === "ready") resolve();
      if (frame.kind === "result") requests.get(frame.id)?.(frame);
    }));
    await Promise.race([ready, disconnected]);
    const request = (method: string, args: object) => {
      const id = crypto.randomUUID();
      const result = new Promise<Frame>((resolve) => requests.set(id, resolve));
      socket?.write(line({ version: 1, method, id, ...args }));
      return Promise.race([result, disconnected]);
    };
    const ask = (threadId: string, args: object) => request("ask", {
      threadId, runId: crypto.randomUUID(), space: 1, text: "How have index funds grown\nover ten years?", ...args,
    });
    const title = { provider: "codex", model: "gpt-6-luna" };
    expect((await ask(crypto.randomUUID(), { effort: "High" })).error).toBe("Invalid effort");
    expect((await ask(crypto.randomUUID(), { title: { provider: "codex" } })).error).toBe("Invalid title model");

    const threadId = crypto.randomUUID();
    expect((await ask(threadId, { effort: "high", model: "gpt-6.2-sol", title })).error).toBeUndefined();
    db = new Database(join(root, "jaal-ai.sqlite"), { readonly: true });
    const row = () => db!.query<{ title: string; renamed: number }, [string]>(
      "SELECT title,renamed FROM threads WHERE id=?").get(threadId);
    expect(row()?.title).toBe("How have index funds grown");
    for (let tries = 0; tries < 100 && row()?.title !== "Fixture thread title"; ++tries) await Bun.sleep(50);
    expect(row()).toEqual({ title: "Fixture thread title", renamed: 0 });

    const starts = readFileSync(join(root, "fake-starts.jsonl"), "utf8").trim().split("\n").map((entry) => JSON.parse(entry));
    expect(starts).toContainEqual({
      model: "gpt-6.2-sol", effort: "high", smallJob: false, prompt: "How have index funds grown\nover ten years?",
    });
    expect(starts.filter((start) => start.smallJob)).toEqual([
      expect.objectContaining({ model: "gpt-6-luna", effort: null, smallJob: true }),
    ]);

    expect((await request("rename", { threadId, title: "  My   funds " })).error).toBeUndefined();
    expect(row()).toEqual({ title: "My funds", renamed: 1 });
    expect((await request("rename", { threadId, title: "" })).error).toBe("Invalid title");
  } finally {
    db?.close();
    socket?.destroy();
    server.close();
    if (child) {
      child.kill();
      await child.exited;
    }
    rmSync(profile, { recursive: true, force: true });
  }
});
