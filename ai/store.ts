import { Database } from "bun:sqlite";
import type { ProviderEvent } from "./provider";

type Thread = { id: string; provider: string; native_id: string | null };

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
        provider TEXT NOT NULL, native_id TEXT, closed INTEGER NOT NULL DEFAULT 0,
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
    `);
    const columns = this.db.query<{ name: string }, []>("PRAGMA table_info(threads)").all();
    if (!columns.some((column) => column.name === "renamed")) {
      this.db.exec("ALTER TABLE threads ADD COLUMN renamed INTEGER NOT NULL DEFAULT 0");
    }
    this.disconnect();
  }

  /** `created` is true when this run started the thread, so it still needs a real title. */
  begin(id: string, space: number, runId: string, prompt: string, provider: string): Thread & { created: boolean } {
    return this.db.transaction(() => {
      // A placeholder until the small-jobs model names the thread.
      const line = prompt.trim().split(/\r?\n/, 1)[0] ?? "";
      const title = Array.from(line.replace(/\s+/g, " ")).slice(0, 88).join("");
      const { changes } = this.db.run(
        "INSERT OR IGNORE INTO threads (id,space,title,provider) VALUES (?,?,?,?)", [id, space, title, provider],
      );
      const thread = this.db.query<Thread, [string]>("SELECT id,provider,native_id FROM threads WHERE id=?").get(id)!;
      this.db.run("INSERT INTO runs (id,thread_id,status) VALUES (?,?,'running')", [runId, id]);
      this.db.run("INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,'user',?)", [runId, runId, prompt]);
      return { ...thread, created: changes > 0 };
    })();
  }

  /** A title from the small-jobs model. A name the user gave the thread wins, even if it came first. */
  setGeneratedTitle(id: string, title: string) {
    this.db.run("UPDATE threads SET title=? WHERE id=? AND renamed=0", [title, id]);
  }

  rename(id: string, title: string): boolean {
    return this.db.run("UPDATE threads SET title=?,renamed=1 WHERE id=?", [title, id]).changes > 0;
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
      case "resolved":
        this.db.run("DELETE FROM approvals WHERE run_id=? AND id=?", [runId, event.requestId]);
        break;
      case "terminal":
        this.db.transaction(() => {
          this.db.run("UPDATE runs SET status=?,error=? WHERE id=? AND status='running'", [event.status, event.error ?? null, runId]);
          this.db.run("DELETE FROM approvals WHERE run_id=?", [runId]);
        })();
        break;
    }
  }
}
