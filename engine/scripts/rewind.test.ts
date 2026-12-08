import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";

const schema = await Bun.file(
  new URL("../../crates/jaal-ui/src/rewind.sql", import.meta.url),
).text();

test("Rewind deletes site and time-range rows from the local FTS index", () => {
  using db = new Database(":memory:");
  db.exec(schema);
  db.exec("INSERT INTO visit_text(visit_text, rank) VALUES ('secure-delete', 1)");
  const visit = db.query(
    `INSERT INTO visits (site, url, title, started_at, ended_at, active_ms, scroll_x, scroll_y)
     VALUES (?, ?, 'Fixture', ?, ?, 0, 0, 0) RETURNING id`,
  );
  const first = visit.get("first.test", "https://first.test/", 1, 2) as { id: number };
  const second = visit.get("second.test", "https://second.test/", 2, 3) as { id: number };
  const text = db.query("INSERT INTO visit_text(rowid, body) VALUES (?, 'torque')");
  text.run(first.id);
  text.run(second.id);
  db.query("INSERT INTO visit_captures VALUES (?, ?)").run(first.id, new Uint8Array([1]));
  db.query("INSERT INTO tab_events VALUES (?, 1, 'open')").run(first.id);
  db.exec("INSERT INTO checkpoints (id, at) VALUES (1, 1)");
  db.query("INSERT INTO checkpoint_tabs VALUES (1, ?, 0)").run(first.id);

  const search = db.query("SELECT rowid FROM visit_text WHERE visit_text MATCH 'torque'");
  expect(search.all()).toEqual([{ rowid: first.id }, { rowid: second.id }]);
  db.query("DELETE FROM visits WHERE site = ?").run("first.test");
  expect(search.all()).toEqual([{ rowid: second.id }]);
  expect(db.query("SELECT * FROM checkpoint_tabs").all()).toEqual([]);
  expect(db.query("SELECT * FROM tab_events").all()).toEqual([]);
  expect(db.query("SELECT * FROM visit_captures").all()).toEqual([]);
  db.query("DELETE FROM visits WHERE started_at >= ? AND started_at < ?").run(2, 3);
  expect(search.all()).toEqual([]);
  expect(db.query("SELECT * FROM visits").all()).toEqual([]);
});
