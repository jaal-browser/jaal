import { Database } from "bun:sqlite";
import type { SentFile } from "./attachments";
import type { ProviderEvent } from "./provider";

type Thread = { id: string; provider: string; native_id: string | null };

/** What left the device for one run: the exact text, and the pages and files it carried. */
export type Sent = { model: string; text: string; pages: { title: string; url: string }[]; files?: SentFile[] };

/**
 * A thread's name, from its first prompt: whole words, with an ellipsis when
 * the prompt runs on. Shell::ask names the sidebar row the same way before
 * the sidecar answers (composer/attachments.rs has the Rust copy's tests).
 */
export function threadTitle(prompt: string, limit = 60): string {
  const letters = Array.from(prompt.replace(/\s+/g, " ").trim());
  if (letters.length <= limit) return letters.join("");
  const cut = letters.slice(0, limit).join("");
  const space = cut.lastIndexOf(" ");
  return (space > limit / 2 ? cut.slice(0, space) : cut).replace(/[\s.,;:!?-]+$/, "") + "…";
}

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
        provider TEXT NOT NULL, native_id TEXT, closed INTEGER NOT NULL DEFAULT 0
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
    `);
    // Columns added after the first release; CREATE TABLE IF NOT EXISTS
    // leaves an older database's tables as they were.
    this.column("threads", "model", "TEXT");
    this.column("threads", "updated", "INTEGER NOT NULL DEFAULT 0");
    this.column("runs", "sent", "TEXT");
    this.column("runs", "started", "INTEGER NOT NULL DEFAULT 0");
    this.disconnect();
  }

  private column(table: string, name: string, type: string) {
    const columns = this.db.query<{ name: string }, []>(`PRAGMA table_info(${table})`).all();
    if (!columns.some((column) => column.name === name)) this.db.exec(`ALTER TABLE ${table} ADD COLUMN ${name} ${type}`);
  }

  begin(id: string, space: number, runId: string, prompt: string, provider: string, sent?: Sent): Thread {
    return this.db.transaction(() => {
      const title = threadTitle(prompt);
      this.db.run("INSERT OR IGNORE INTO threads (id,space,title,provider) VALUES (?,?,?,?)", [id, space, title, provider]);
      this.db.run("UPDATE threads SET model=coalesce(?,model), updated=? WHERE id=?", [sent?.model ?? null, Date.now(), id]);
      const thread = this.db.query<Thread, [string]>("SELECT id,provider,native_id FROM threads WHERE id=?").get(id)!;
      this.db.run("INSERT INTO runs (id,thread_id,status,sent,started) VALUES (?,?,'running',?,?)",
        [runId, id, sent ? JSON.stringify(sent) : null, Date.now()]);
      this.db.run("INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,'user',?)", [runId, runId, prompt]);
      return thread;
    })();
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
        this.db.run("UPDATE threads SET native_id=? WHERE id=?", [event.nativeId, threadId]);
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
          this.db.run("UPDATE runs SET status=?,error=? WHERE id=? AND status='running'", [event.status, event.error ?? null, runId]);
          this.db.run("UPDATE steps SET status='failed' WHERE run_id=? AND status='running'", [runId]);
          this.db.run("UPDATE threads SET updated=? WHERE id=?", [Date.now(), threadId]);
          this.db.run("DELETE FROM approvals WHERE run_id=?", [runId]);
        })();
        break;
    }
  }
}
