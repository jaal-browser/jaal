import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import type { Query, SDKMessage, SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { attach } from "./attachments";
import { claudeDriver, type QueryFunction } from "./claude";
import { createCodex } from "./codex";
import { jsonLines, line, type Frame } from "./jsonl";
import { threadTitle } from "./store";

// The smallest valid PNG: one transparent pixel.
const PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==", "base64");

function folder() {
  const dir = mkdtempSync(join(tmpdir(), "jaal-attach-"));
  const file = (name: string, data: string | Buffer) => {
    writeFileSync(join(dir, name), data);
    return join(dir, name);
  };
  return { dir, file, remove: () => rmSync(dir, { recursive: true, force: true }) };
}

test("a text file joins the prompt, an image goes as its own item, and both are listed as sent", () => {
  const { file, remove } = folder();
  try {
    const notes = file("notes.md", "# Plan\nShip the composer.");
    const shot = file("shot.PNG", PNG);
    const attached = attach([notes, shot], "codex", "Codex");
    expect(attached.inline).toContain('<file name="notes.md">\n# Plan\nShip the composer.\n</file>');
    expect(attached.items).toEqual([{ path: shot, name: "shot.PNG", kind: "image", media: "image/png" }]);
    expect(attached.sent).toEqual([
      { name: "notes.md", kind: "text", path: notes, size: 25 },
      { name: "shot.PNG", kind: "image", path: shot, size: PNG.length },
    ]);
    expect(attach(undefined, "codex", "Codex")).toEqual({ inline: "", items: [], sent: [] });
  } finally {
    remove();
  }
});

test("a file a provider can't take is refused by name, never left out", () => {
  const { dir, file, remove } = folder();
  try {
    const pdf = file("paper.pdf", "%PDF-1.7");
    expect(() => attach([pdf], "codex", "Codex"))
      .toThrow("Codex can't read PDFs. Pick another model, or remove paper.pdf.");
    expect(attach([pdf], "claude", "Claude Code").items).toEqual([{ path: pdf, name: "paper.pdf", kind: "pdf" }]);
    expect(() => attach([file("app.exe", Buffer.from([77, 90, 0, 3, 255, 254]))], "claude", "Claude Code"))
      .toThrow("jaal can't attach app.exe. It takes images, PDFs and text files.");
    expect(() => attach([file("big.txt", "x".repeat(256 * 1024 + 1))], "claude", "Claude Code"))
      .toThrow("big.txt is over the 256 KB limit for text files.");
    expect(() => attach([file("big.png", Buffer.alloc(5 * 1024 * 1024 + 1))], "claude", "Claude Code"))
      .toThrow("big.png is over the 5 MB limit for images.");
    expect(() => attach([join(dir, "gone.txt")], "claude", "Claude Code")).toThrow("jaal couldn't read gone.txt.");
    expect(() => attach([dir], "claude", "Claude Code")).toThrow("jaal couldn't read");
    const one = file("one.txt", "1");
    expect(() => attach(Array(9).fill(one), "claude", "Claude Code")).toThrow("Attach up to 8 files at a time.");
    expect(() => attach([7], "claude", "Claude Code")).toThrow("Invalid attachments");
  } finally {
    remove();
  }
});

test("Codex gets an attached image as a localImage item beside the prompt", async () => {
  const server = `
    import { createInterface } from "node:readline";
    const send = (frame) => console.log(JSON.stringify(frame));
    for await (const row of createInterface({ input: process.stdin })) {
      const { id, method, params } = JSON.parse(row);
      const result = (result) => send({ id, result });
      if (method === "initialize") result({});
      else if (method === "account/read") result({ account: { type: "chatgpt" } });
      else if (method === "config/read") result({ config: {} });
      else if (method === "thread/start") result({ thread: { id: "thread-1" } });
      else if (method === "turn/start") {
        const turn = { id: "turn-1", status: "completed" };
        result({ turn });
        send({ method: "turn/started", params: { threadId: params.threadId, turn } });
        send({ method: "item/agentMessage/delta", params: { threadId: params.threadId, turnId: turn.id,
          itemId: "reply", delta: JSON.stringify(params.input) } });
        send({ method: "turn/completed", params: { threadId: params.threadId, turn } });
      } else if (method !== "initialized") throw new Error("Unexpected request " + method);
    }
  `;
  const codex = createCodex((_args, cwd, env) => Bun.spawn([process.execPath, "-e", server], {
    cwd, env, stdin: "pipe", stdout: "pipe", stderr: "ignore",
  }));
  try {
    const input = await new Promise<string>((resolve, reject) => {
      let text = "";
      const turn = codex.driver.start({
        cwd: ".", prompt: "What is in this picture?", nativeId: null,
        files: [{ path: "C:\\shots\\shot.png", name: "shot.png", kind: "image", media: "image/png" }],
        emit(event) {
          if (event.kind === "delta") text += event.text;
          if (event.kind === "terminal") {
            turn.close();
            if (event.status === "completed") resolve(text);
            else reject(new Error(event.error ?? event.status));
          }
        },
      });
    });
    expect(JSON.parse(input)).toEqual([
      { type: "text", text: "What is in this picture?" },
      { type: "localImage", path: "C:\\shots\\shot.png" },
    ]);
  } finally {
    codex.close();
  }
});

test("Claude Code gets an attached image and PDF as base64 blocks ahead of the text", async () => {
  const { file, remove } = folder();
  process.env.JAAL_CLAUDE_EXECUTABLE = "C:\\Claude\\claude.exe";
  const seen: SDKUserMessage["message"]["content"][] = [];
  const query: QueryFunction = ({ prompt }) => {
    async function* messages(): AsyncGenerator<SDKMessage> {
      for await (const message of prompt as AsyncIterable<SDKUserMessage>) seen.push(message.message.content);
    }
    return Object.assign(messages(), { interrupt: async () => undefined, close() {} }) as unknown as Query;
  };
  try {
    const turn = claudeDriver(async () => query).start({
      cwd: ".", prompt: "Compare these", nativeId: null, emit() {},
      files: [
        { path: file("shot.png", PNG), name: "shot.png", kind: "image", media: "image/png" },
        { path: file("paper.pdf", "%PDF-1.7"), name: "paper.pdf", kind: "pdf" },
      ],
    });
    await new Promise((resolve) => setTimeout(resolve, 5));
    turn.close();
  } finally {
    delete process.env.JAAL_CLAUDE_EXECUTABLE;
    remove();
  }
  expect(seen[0]).toEqual([
    { type: "image", source: { type: "base64", media_type: "image/png", data: PNG.toString("base64") } },
    {
      type: "document", title: "paper.pdf",
      source: { type: "base64", media_type: "application/pdf", data: Buffer.from("%PDF-1.7").toString("base64") },
    },
    { type: "text", text: "Compare these" },
  ]);
});

test("a thread is named in whole words, with an ellipsis when the prompt runs on", () => {
  expect(threadTitle("  Why do tabs\npile up?  ")).toBe("Why do tabs pile up?");
  expect(threadTitle("In two short paragraphs, explain why browser tabs pile up and suggest one habit for a calmer sidebar."))
    .toBe("In two short paragraphs, explain why browser tabs pile up…");
  expect(threadTitle("x".repeat(70))).toBe("x".repeat(60) + "…");
  expect(threadTitle("Compare these two, then: " + "y".repeat(60), 30)).toBe("Compare these two, then…");
});

test.skipIf(process.platform !== "win32")("an Ask's files reach the provider, and one it can't read fails the run in words", async () => {
  const pipe = String.raw`\\.\pipe\jaal-ai-v1-${crypto.randomUUID()}`;
  const profile = mkdtempSync(join(tmpdir(), "jaal-ai-attach-"));
  const { file, remove } = folder();
  const log = join(profile, "inputs.jsonl");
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
      stdout: "ignore", stderr: "inherit", env: { ...process.env, JAAL_AI_FAKE_INPUT_LOG: log },
    });
    const disconnected = child.exited.then((code) => { throw new Error("Sidecar exited: " + code); });
    socket = await Promise.race([connection, disconnected]);
    const results = new Map<string, (frame: Frame) => void>();
    const { promise: ready, resolve } = Promise.withResolvers<void>();
    socket.on("data", jsonLines((frame) => {
      if (frame.kind === "ready") resolve();
      if (frame.kind === "result") results.get(frame.id)?.(frame);
    }));
    await Promise.race([ready, disconnected]);
    const ask = (files: string[]) => {
      const id = crypto.randomUUID();
      const runId = crypto.randomUUID();
      const result = new Promise<Frame>((resolve) => results.set(id, resolve));
      socket?.write(line({
        version: 1, method: "ask", id, threadId: crypto.randomUUID(), runId, space: 1, text: "Read these", files,
      }));
      return Promise.race([result, disconnected]).then((frame) => ({ frame, runId }));
    };
    const notes = file("notes.txt", "The launch is on Friday.");
    const shot = file("shot.png", PNG);
    const good = await ask([notes, shot]);
    expect(good.frame.error).toBeUndefined();
    const refused = await ask([file("paper.pdf", "%PDF-1.7")]);
    expect(refused.frame.error).toBeUndefined();

    const [input] = readFileSync(log, "utf8").trim().split("\n").map((row) => JSON.parse(row));
    expect(input.provider).toBe("codex");
    expect(input.prompt).toContain("Read these");
    expect(input.prompt).toContain('<file name="notes.txt">\nThe launch is on Friday.\n</file>');
    expect(input.files).toEqual([{ path: shot, name: "shot.png", kind: "image", media: "image/png" }]);

    const db = new Database(join(profile, "jaal-ai", "jaal-ai.sqlite"), { readonly: true });
    try {
      const run = (id: string) => db.query<{ status: string; error: string | null; sent: string }, [string]>(
        "SELECT status,error,sent FROM runs WHERE id=?").get(id)!;
      expect(JSON.parse(run(good.runId).sent).files.map((sent: { name: string; kind: string }) => [sent.name, sent.kind]))
        .toEqual([["notes.txt", "text"], ["shot.png", "image"]]);
      expect(run(refused.runId)).toMatchObject({
        status: "failed", error: "Codex can't read PDFs. Pick another model, or remove paper.pdf.",
      });
      // The refused run never reached the provider.
      expect(readFileSync(log, "utf8").trim().split("\n")).toHaveLength(1);
    } finally {
      db.close();
    }
  } finally {
    socket?.destroy();
    server.close();
    if (child) {
      child.kill();
      await child.exited;
    }
    rmSync(profile, { recursive: true, force: true });
    remove();
  }
});
