import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type Frame, jsonLines, line } from "./jsonl";
import type { Sent } from "./store";

type Row = { provider: string; native_id: string | null; status: string; sent: string };

test("one thread moves from Codex to Claude and back through the sidecar", async () => {
  const profile = mkdtempSync(join(tmpdir(), "jaal-"));
  const name = `jaal-ai-v1-${crypto.randomUUID().slice(0, 8)}`;
  const pipe = process.platform === "win32" ? `\\\\.\\pipe\\${name}` : join(profile, name);
  const server = createServer();
  const connection = new Promise<Socket>((resolve) => server.once("connection", resolve));
  await new Promise<void>((resolve) => server.listen(pipe, resolve));
  const child = Bun.spawn([process.execPath, "run", join(import.meta.dir, "main.ts"), pipe, profile, "fake"], {
    stdout: "ignore", stderr: "inherit", env: { ...process.env, JAAL_AI_FAKE_FRAME_MS: "0" },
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
    const ask = async (text: string, provider?: string): Promise<Row & { text: string }> => {
      const [id, runId] = [crypto.randomUUID(), crypto.randomUUID()];
      const reply = new Promise<Frame>((resolve) => replies.set(id, resolve));
      socket!.write(line({ version: 1, method: "ask", id, threadId, runId, space: 1, text, provider }));
      expect((await Promise.race([reply, exited])).error).toBeUndefined();
      const read = () => db!.query<Row, [string]>("SELECT provider,native_id,status,sent FROM runs WHERE id=?").get(runId)!;
      for (let tries = 0; tries < 200 && read().status === "running"; ++tries) await Bun.sleep(25);
      const row = read();
      return { ...row, text: (JSON.parse(row.sent) as Sent).text };
    };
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
  } finally {
    db?.close();
    socket?.destroy();
    server.close();
    child.kill();
    await child.exited;
    rmSync(profile, { recursive: true, force: true });
  }
}, 20_000);
