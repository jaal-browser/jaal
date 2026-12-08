import type { Database } from "bun:sqlite";
import type { CoreEvent } from "./events";

export const coreSchema = `
  CREATE TABLE IF NOT EXISTS turn_items (
    run_id TEXT NOT NULL REFERENCES runs(id), item_id TEXT NOT NULL,
    category TEXT NOT NULL, title TEXT NOT NULL, status TEXT NOT NULL,
    PRIMARY KEY(run_id, item_id)
  );
  CREATE TABLE IF NOT EXISTS runtime_requests (
    run_id TEXT NOT NULL REFERENCES runs(id), request_id TEXT NOT NULL,
    category TEXT NOT NULL, title TEXT NOT NULL, detail TEXT NOT NULL, status TEXT NOT NULL,
    PRIMARY KEY(run_id, request_id)
  );
  CREATE TABLE IF NOT EXISTS run_outcomes (
    run_id TEXT PRIMARY KEY REFERENCES runs(id), error_kind TEXT, resets_at INTEGER, reusable INTEGER NOT NULL
  );
`;

export function settleStoredEvents(db: Database) {
  db.exec(`UPDATE turn_items SET status='failed' WHERE status='running';
    UPDATE runtime_requests SET status='resolved' WHERE status='open';`);
}

export function recordCoreEvent(db: Database, threadId: string, runId: string, event: CoreEvent) {
  switch (event.type) {
    case "provider_thread.updated":
      db.run("UPDATE threads SET native_id=? WHERE id=?", [event.nativeId, threadId]);
      break;
    case "provider_turn.updated":
      db.run("UPDATE runs SET native_turn=? WHERE id=?", [event.turnId, runId]);
      break;
    case "message.updated":
      db.run(`INSERT INTO messages (run_id,item_id,role,text) VALUES (?,?,?,?)
        ON CONFLICT(run_id,item_id) DO UPDATE SET text=excluded.text`, [runId, event.itemId, event.role, event.text]);
      break;
    case "turn_item.updated":
      db.run(`INSERT INTO turn_items VALUES (?,?,?,?,?)
        ON CONFLICT(run_id,item_id) DO UPDATE SET title=excluded.title,status=excluded.status`,
      [runId, event.itemId, event.category, event.title, event.status]);
      break;
    case "runtime_request.updated":
      db.run(`INSERT INTO runtime_requests VALUES (?,?,?,?,?,?)
        ON CONFLICT(run_id,request_id) DO UPDATE SET title=excluded.title,detail=excluded.detail,status=excluded.status`,
      [runId, event.requestId, event.category, event.title, event.detail, event.status]);
      break;
    case "turn.terminal":
      db.transaction(() => {
        const result = db.run("UPDATE runs SET status=?,error=? WHERE id=? AND status='running'",
          [event.status, event.error ?? null, runId]);
        if (!result.changes) return;
        if (!event.reusable) db.run("UPDATE threads SET native_id=NULL WHERE id=?", [threadId]);
        db.run("INSERT INTO run_outcomes VALUES (?,?,?,?)",
          [runId, event.errorKind ?? null, event.resetsAt ?? null, Number(event.reusable)]);
      })();
      break;
  }
}
