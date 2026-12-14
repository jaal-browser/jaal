import { Database } from "bun:sqlite";
import type { HistoryItem } from "./handoff";
import { failureText, type ProviderEvent } from "./provider";

/** How a run continues its thread: the provider session to resume, and the turns that session missed. */
type Continuation = { nativeId: string | null; missed: HistoryItem[] };

type RunRow = {
  id: string; provider: string; native_id: string | null; native_turn: string | null; error: string | null; sent: string | null;
};

/** What left the device for one run: the exact text, and the pages it carried. */
export type Sent = { provider: string; model: string; effort?: string; text: string; pages: { title: string; url: string }[] };
const REWIND_REPLY = "[This reply drew on the user's Rewind history, which stays with the model that searched it.]";

export class Store {
  readonly db: Database;

  constructor(path: string) {
    this.db = new Database(path, { create: true, strict: true });
    this.db.exec(`
      PRAGMA journal_mode = WAL;
      PRAGMA busy_timeout = 3000;
      PRAGMA foreign_keys = ON;
      CREATE TABLE IF NOT EXISTS threads (
        id TEXT PRIMARY KEY, space INTEGER NOT NULL, title TEXT NOT NULL,
        provider TEXT NOT NULL, closed INTEGER NOT NULL DEFAULT 0,
        renamed INTEGER NOT NULL DEFAULT 0
      );
      CREATE TABLE IF NOT EXISTS runs (
        id TEXT PRIMARY KEY, thread_id TEXT NOT NULL REFERENCES threads(id),
        status TEXT NOT NULL, native_turn TEXT, error TEXT
      );
      CREATE TABLE IF NOT EXISTS messages (
        run_id TEXT NOT NULL REFERENCES runs(id), item_id TEXT NOT NULL,
        role TEXT NOT NULL, text TEXT NOT NULL, UNIQUE(run_id, item_id)
      );
      CREATE TABLE IF NOT EXISTS approvals (
        run_id TEXT NOT NULL REFERENCES runs(id), id TEXT NOT NULL,
        title TEXT NOT NULL, detail TEXT NOT NULL, PRIMARY KEY(run_id, id)
      );
      CREATE TABLE IF NOT EXISTS steps (
        run_id TEXT NOT NULL REFERENCES runs(id), item_id TEXT NOT NULL,
        title TEXT NOT NULL, url TEXT, status TEXT NOT NULL, PRIMARY KEY(run_id, item_id)
      );
      -- The UI's thread list finds each thread's latest run on every write.
      CREATE INDEX IF NOT EXISTS runs_thread ON runs(thread_id);
    `);
    // Columns added after the first release; CREATE TABLE IF NOT EXISTS
    // leaves an older database's tables as they were.
    this.column("threads", "model", "TEXT");
    this.column("threads", "updated", "INTEGER NOT NULL DEFAULT 0");
    this.column("threads", "renamed", "INTEGER NOT NULL DEFAULT 0");
    this.column("runs", "sent", "TEXT");
    this.column("runs", "started", "INTEGER NOT NULL DEFAULT 0");
    // A thread can change provider, so each run names its own and the
    // session it ran in. Older threads had one of each.
    // Each column and its backfill land together: a sidecar killed between
    // them would leave old runs with no provider, and the column check would
    // never fill them in.
    this.db.transaction(() => {
      if (this.column("runs", "provider", "TEXT")) {
        this.db.exec("UPDATE runs SET provider=(SELECT provider FROM threads WHERE id=thread_id)");
      }
    })();
    this.db.transaction(() => {
      if (this.column("runs", "native_id", "TEXT") && this.columns("threads").includes("native_id")) {
        this.db.exec("UPDATE runs SET native_id=(SELECT native_id FROM threads WHERE id=thread_id)");
      }
    })();
    this.disconnect();
  }

  private columns(table: string): string[] {
    return this.db.query<{ name: string }, []>(`PRAGMA table_info(${table})`).all().map((column) => column.name);
  }

  /** True when the column was missing and is now added. */
  private column(table: string, name: string, type: string): boolean {
    if (this.columns(table).includes(name)) return false;
    this.db.exec(`ALTER TABLE ${table} ADD COLUMN ${name} ${type}`);
    return true;
  }

  /**
   * `created` is true when this run started the thread, so it still needs a
   * real title. The thread moves to `provider` when it ran on another.
   */
  begin(
    id: string, space: number, runId: string, prompt: string, provider: string, sent?: Sent,
  ): { created: boolean } {
    return this.db.transaction(() => {
      // A placeholder until the small-jobs model names the thread.
      const line = prompt.trim().split(/\r?\n/, 1)[0] ?? "";
      const title = Array.from(line.replace(/\s+/g, " ")).slice(0, 88).join("");
      const { changes } = this.db.run(
        "INSERT OR IGNORE INTO threads (id,space,title,provider) VALUES (?,?,?,?)", [id, space, title, provider],
      );
      this.db.run("UPDATE threads SET provider=?, model=coalesce(?,model), updated=? WHERE id=?",
        [provider, sent?.model ?? null, Date.now(), id]);
      this.db.run("INSERT INTO runs (id,thread_id,status,sent,started,provider) VALUES (?,?,'running',?,?,?)",
        [runId, id, sent ? JSON.stringify(sent) : null, Date.now(), provider]);
      this.db.run("INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,'user',?)", [runId, runId, prompt]);
      return { created: changes > 0 };
    })();
  }

  /** A title from the small-jobs model. A name the user gave the thread wins, even if it came first. */
  setGeneratedTitle(id: string, title: string) {
    this.db.run("UPDATE threads SET title=? WHERE id=? AND renamed=0", [title, id]);
  }

  rename(id: string, title: string): boolean {
    return this.db.run("UPDATE threads SET title=?,renamed=1 WHERE id=?", [title, id]).changes > 0;
  }

  /**
   * What `provider` already knows of a thread. Its latest session resumes,
   * and the turns after that session's last started one are missing from
   * it. A run that never started its turn may not be in the session.
   */
  continuation(id: string, provider: string): Continuation {
    const runs = this.db.query<RunRow, [string]>(
      "SELECT id,provider,native_id,native_turn,error,sent FROM runs WHERE thread_id=? ORDER BY rowid").all(id);
    const nativeId = runs.findLast((run) => run.provider === provider && run.native_id)?.native_id ?? null;
    const known = nativeId === null ? -1
      : runs.findLastIndex((run) => run.native_id === nativeId && run.native_turn !== null);
    const missed = runs.slice(known + 1);
    // A failed run on the same provider leaves nothing to hand over: its
    // session saw the question, or the user asks it again.
    const switched = missed.some((run) => run.provider !== provider);
    return { nativeId, missed: switched ? missed.flatMap((run) => this.history(run)) : [] };
  }

  private history(run: RunRow): HistoryItem[] {
    const messages = this.db.query<{ item_id: string; role: string; text: string }, [string]>(
      "SELECT item_id,role,text FROM messages WHERE run_id=? ORDER BY rowid").all(run.id);
    const steps = this.db.query<{ title: string; url: string | null }, [string]>(
      "SELECT title,url FROM steps WHERE run_id=? ORDER BY rowid").all(run.id);
    const pages = run.sent ? (JSON.parse(run.sent) as Sent).pages : [];
    // Rewind's excerpts are the user's browsing history. They went to the
    // provider that searched for them and to no other, and a reply that drew
    // on them quotes them, so that run's replies stay behind too.
    const searched = messages.some((message) => message.role === "rewind");
    const items = messages.flatMap(({ item_id, role, text }): HistoryItem[] => {
      if (role === "user") return [{ role, text, ...(item_id === run.id && pages.length ? { pages } : {}) }];
      if (role === "assistant") return [{ role, text: searched ? REWIND_REPLY : text }];
      return role === "browser" ? [{ role, text }] : [];
    });
    return [
      ...items.slice(0, 1),
      ...steps.map((step): HistoryItem => ({ role: "step", text: step.url ? `${step.title} (${step.url})` : step.title })),
      ...items.slice(1),
      ...(run.error ? [{ role: "error", text: run.error } as const] : []),
    ];
  }

  provider(id: string): string | undefined {
    return this.db.query<{ provider: string }, [string]>("SELECT provider FROM threads WHERE id=?").get(id)?.provider;
  }

  shelve(id: string, closed: boolean) {
    this.db.run("UPDATE threads SET closed=? WHERE id=?", [Number(closed), id]);
  }

  steer(runId: string, text: string) {
    this.db.run("INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,'user',?)", [runId, crypto.randomUUID(), text]);
  }

  browserReceipt(threadId: string, runId: string, text: string, item = "browser-receipt") {
    this.db.run(`INSERT INTO messages (run_id,item_id,role,text)
      SELECT id,?,'browser',? FROM runs WHERE id=? AND thread_id=?
      ON CONFLICT(run_id,item_id) DO UPDATE SET text=excluded.text`, [item, text, runId, threadId]);
  }

  rewindSent(runId: string, text: string) {
    this.db.run("INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,'rewind',?)", [runId, crypto.randomUUID(), text]);
  }

  disconnect() {
    this.db.transaction(() => {
      this.db.exec(`
        UPDATE runs SET status='failed', error='jaal AI closed during this reply.' WHERE status='running';
        UPDATE steps SET status='failed' WHERE status='running';
        DELETE FROM approvals;
      `);
    })();
  }

  record(threadId: string, runId: string, event: ProviderEvent) {
    switch (event.kind) {
      case "session":
        this.db.run("UPDATE runs SET native_id=? WHERE id=?", [event.nativeId, runId]);
        break;
      case "turn":
        this.db.run("UPDATE runs SET native_turn=? WHERE id=?", [event.turnId, runId]);
        break;
      case "delta":
        this.db.run(`INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,'assistant',?)
          ON CONFLICT(run_id,item_id) DO UPDATE SET text=text||excluded.text`, [runId, event.itemId, event.text]);
        break;
      case "approval":
        this.db.run("INSERT OR REPLACE INTO approvals VALUES (?,?,?,?)", [runId, event.requestId, event.title, event.detail]);
        break;
      case "tool":
        this.db.run(`INSERT INTO steps (run_id,item_id,title,url,status) VALUES (?,?,?,?,?)
          ON CONFLICT(run_id,item_id) DO UPDATE SET title=excluded.title,url=excluded.url,status=excluded.status`,
          [runId, event.itemId, event.title, event.url ?? null, event.status]);
        break;
      case "resolved":
        this.db.run("DELETE FROM approvals WHERE run_id=? AND id=?", [runId, event.requestId]);
        break;
      case "terminal":
        this.db.transaction(() => {
          this.db.run("UPDATE runs SET status=?,error=? WHERE id=? AND status='running'", [event.status, failureText(event) ?? null, runId]);
          this.db.run("UPDATE steps SET status='failed' WHERE run_id=? AND status='running'", [runId]);
          this.db.run("UPDATE threads SET updated=? WHERE id=?", [Date.now(), threadId]);
          this.db.run("DELETE FROM approvals WHERE run_id=?", [runId]);
        })();
        break;
    }
  }
}
