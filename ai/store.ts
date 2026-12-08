import { Database } from "bun:sqlite";
import type { CoreEvent } from "./events";

type Thread = { id: string; title: string; provider: string; native_id: string | null };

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
      CREATE TABLE IF NOT EXISTS turn_items (
        run_id TEXT NOT NULL REFERENCES runs(id), item_id TEXT NOT NULL,
        category TEXT NOT NULL, title TEXT NOT NULL, status TEXT NOT NULL,
        PRIMARY KEY(run_id, item_id)
      );
    `);
    this.disconnect();
  }

  begin(id: string, space: number, runId: string, prompt: string, provider: string): Thread {
    return this.db.transaction(() => {
      const title = Array.from(prompt.replace(/\s+/g, " ")).slice(0, 88).join("");
      this.db.run("INSERT OR IGNORE INTO threads (id,space,title,provider) VALUES (?,?,?,?)", [id, space, title, provider]);
      const thread = this.db.query<Thread, [string]>("SELECT * FROM threads WHERE id=?").get(id)!;
      this.db.run("INSERT INTO runs (id,thread_id,status) VALUES (?,?,'running')", [runId, id]);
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

  browserReceipt(threadId: string, runId: string, text: string) {
    this.db.run(`INSERT INTO messages (run_id,item_id,role,text)
      SELECT id,'browser-receipt','browser',? FROM runs WHERE id=? AND thread_id=?
      ON CONFLICT(run_id,item_id) DO UPDATE SET text=excluded.text`, [text, runId, threadId]);
  }

  disconnect() {
    this.db.transaction(() => {
      this.db.exec(`
        UPDATE runs SET status='failed', error='jaal AI closed during this reply.' WHERE status='running';
        UPDATE turn_items SET status='failed' WHERE status='running';
        DELETE FROM approvals;
      `);
    })();
  }

  record(threadId: string, runId: string, event: CoreEvent) {
    switch (event.type) {
      case "provider_thread.updated":
        this.db.run("UPDATE threads SET native_id=? WHERE id=?", [event.nativeId, threadId]);
        break;
      case "provider_turn.updated":
        this.db.run("UPDATE runs SET native_turn=? WHERE id=?", [event.turnId, runId]);
        break;
      case "message.updated":
        this.db.run(`INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,?,?)
          ON CONFLICT(run_id,item_id) DO UPDATE SET text=excluded.text`, [runId, event.itemId, event.role, event.text]);
        break;
      case "turn_item.updated":
        this.db.run(`INSERT INTO turn_items VALUES (?,?,?,?,?)
          ON CONFLICT(run_id,item_id) DO UPDATE SET title=excluded.title,status=excluded.status`,
        [runId, event.itemId, event.category, event.title, event.status]);
        break;
      case "runtime_request.updated":
        if (event.status === "open") {
          this.db.run("INSERT OR REPLACE INTO approvals VALUES (?,?,?,?)", [runId, event.requestId, event.title, event.detail]);
        } else {
          this.db.run("DELETE FROM approvals WHERE run_id=? AND id=?", [runId, event.requestId]);
        }
        break;
      case "turn.terminal":
        this.db.transaction(() => {
          this.db.run("UPDATE runs SET status=?,error=? WHERE id=? AND status='running'", [event.status, event.error ?? null, runId]);
          if (!event.reusable) this.db.run("UPDATE threads SET native_id=NULL WHERE id=?", [threadId]);
          this.db.run("DELETE FROM approvals WHERE run_id=?", [runId]);
        })();
        break;
    }
  }
}
