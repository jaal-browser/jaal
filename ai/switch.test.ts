import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Frame, jsonLines, line } from "./jsonl";
import type { Sent } from "./store";

type Row = { provider: string; native_id: string | null; status: string; sent: string };

type Ask = (text: string, provider?: string, title?: object) => Promise<Row & { text: string }>;

/** Runs the real sidecar on a new profile, with one thread to ask in. */
async function withThread(mode: string, env: Record<string, string>, use: (ask: Ask) => Promise<void>) {
  const profile = mkdtempSync(join(tmpdir(), "jaal-"));
  const name = `jaal-ai-v1-${crypto.randomUUID().slice(0, 8)}`;
  const pipe = process.platform === "win32" ? `\\\\.\\pipe\\${name}` : join(profile, name);
  const server = createServer();
  const connection = new Promise<Socket>((resolve) => server.once("connection", resolve));
  await new Promise<void>((resolve) => server.listen(pipe, resolve));
  const child = Bun.spawn([process.execPath, "run", join(import.meta.dir, "main.ts"), pipe, profile, mode], {
    stdout: "ignore", stderr: "inherit", env: { ...process.env, ...env },
  });
  const exited = child.exited.then((code) => { throw new Error("Sidecar exited: " + code); });
  exited.catch(() => {});
  let socket: Socket | undefined;
  let db: Database | undefined;
  try {
    socket = await Promise.race([connection, exited]);
    const replies = new Map<string, (frame: Frame) => void>();
    const ready = Promise.withResolvers<void>();
    socket.on("data", jsonLines((frame) => {
      if (frame.kind === "ready") ready.resolve();
      if (frame.kind === "result") replies.get(frame.id)?.(frame);
    }));
    await Promise.race([ready.promise, exited]);
    db = new Database(join(profile, "jaal-ai", "jaal-ai.sqlite"), { readonly: true });
    const threadId = crypto.randomUUID();
    const ask: Ask = async (text, provider, title) => {
      const [id, runId] = [crypto.randomUUID(), crypto.randomUUID()];
      const reply = new Promise<Frame>((resolve) => replies.set(id, resolve));
      socket!.write(line({ version: 1, method: "ask", id, threadId, runId, space: 1, text, provider, title }));
      expect((await Promise.race([reply, exited])).error).toBeUndefined();
      const read = () => db!.query<Row, [string]>("SELECT provider,native_id,status,sent FROM runs WHERE id=?").get(runId)!;
      for (let tries = 0; tries < 200 && read().status === "running"; ++tries) await Bun.sleep(25);
      const row = read();
      return { ...row, text: (JSON.parse(row.sent) as Sent).text };
    };
    await use(ask);
  } finally {
    db?.close();
    socket?.destroy();
    server.close();
    child.kill();
    await child.exited;
    rmSync(profile, { recursive: true, force: true });
  }
}

test("one thread moves from Codex to Claude and back through the sidecar", () =>
  withThread("fake", { JAAL_AI_FAKE_FRAME_MS: "0" }, async (ask) => {
    const first = await ask("How do index funds work?", "codex");
    expect(first).toMatchObject({ provider: "codex", native_id: "fixture-thread", status: "completed", text: "How do index funds work?" });

    const switched = await ask("And bonds?", "claude");
    expect(switched).toMatchObject({ provider: "claude", status: "completed" });
    expect(switched.native_id).not.toBe("fixture-thread");
    expect(switched.text).toContain("How do index funds work?");
    expect(switched.text).toEndWith("And bonds?");

    expect((await ask("Go on")).text).toBe("Go on");

    const back = await ask("Compare them", "codex");
    expect(back.native_id).toBe("fixture-thread");
    expect(back.text).toContain("And bonds?");
    expect(back.text).not.toContain("How do index funds work?");
  }), 20_000);

test("a local model gets the whole thread with every run, and names it itself", async () => {
  const chats: Frame[] = [];
  const titles: Frame[] = [];
  const server = Bun.serve({ hostname: "127.0.0.1", port: 0, async fetch(request) {
    const { pathname } = new URL(request.url);
    if (pathname === "/api/ps") return Response.json({ models: [] });
    if (pathname === "/api/show") return Response.json({ capabilities: ["completion"], model_info: {} });
    if (pathname === "/api/tags") return Response.json({ models: [{ model: "qwen4:8b" }] });
    const chat = await request.json() as Frame;
    const list = chat.messages[0].content.startsWith("You name browser threads") ? titles : chats;
    list.push(chat);
    return new Response(`${JSON.stringify({ message: { content: `Reply ${list.length}` }, done: true })}\n`);
  } });
  try {
    await withThread("", { OLLAMA_HOST: server.url.origin }, async (ask) => {
      expect(await ask("How do index funds work?", "ollama", { provider: "no-such-provider", model: "x" })).toMatchObject({ provider: "ollama", native_id: null, status: "completed" });
      const next = await ask("And bonds?");
      expect(next).toMatchObject({ provider: "ollama", status: "completed" });
      // "Sent to" shows all of it, though the model got it as chat messages.
      expect(next.text).toContain("How do index funds work?");
      expect(next.text).toEndWith("And bonds?");
    });
    expect(titles).toHaveLength(1);
    expect(chats[1]!.messages.slice(1)).toEqual([
      { role: "user", content: "How do index funds work?" }, { role: "assistant", content: "Reply 1" }, { role: "user", content: "And bonds?" },
    ]);
  } finally {
    await server.stop(true);
  }
}, 20_000);
