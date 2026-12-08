PRAGMA foreign_keys = ON;
PRAGMA secure_delete = ON;

CREATE TABLE IF NOT EXISTS visits (
    id INTEGER PRIMARY KEY,
    site TEXT NOT NULL,
    url TEXT NOT NULL,
    title TEXT NOT NULL,
    started_at INTEGER NOT NULL,
    ended_at INTEGER NOT NULL,
    active_ms INTEGER NOT NULL,
    scroll_x INTEGER NOT NULL,
    scroll_y INTEGER NOT NULL,
    space TEXT,
    opener INTEGER REFERENCES visits(id) ON DELETE SET NULL
);
CREATE INDEX IF NOT EXISTS visits_time ON visits(started_at);
CREATE INDEX IF NOT EXISTS visits_site ON visits(site);

CREATE TABLE IF NOT EXISTS pauses (
    start INTEGER PRIMARY KEY,
    end INTEGER
);
CREATE TABLE IF NOT EXISTS rewind_capture_policy (
    ceiling INTEGER PRIMARY KEY,
    width INTEGER NOT NULL,
    measured_since INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS tab_events (
    visit INTEGER NOT NULL REFERENCES visits(id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('open', 'close', 'move', 'activate'))
);
CREATE INDEX IF NOT EXISTS events_visit ON tab_events(visit);

CREATE TABLE IF NOT EXISTS checkpoints (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS checkpoint_tabs (
    checkpoint INTEGER NOT NULL REFERENCES checkpoints(id) ON DELETE CASCADE,
    visit INTEGER NOT NULL REFERENCES visits(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY (checkpoint, position)
);
CREATE INDEX IF NOT EXISTS checkpoint_visit ON checkpoint_tabs(visit);

CREATE VIRTUAL TABLE IF NOT EXISTS visit_text USING fts5(body);
CREATE TABLE IF NOT EXISTS visit_captures (
    visit INTEGER PRIMARY KEY REFERENCES visits(id) ON DELETE CASCADE,
    webp BLOB NOT NULL
);
CREATE TRIGGER IF NOT EXISTS delete_visit_text AFTER DELETE ON visits BEGIN
    DELETE FROM visit_text WHERE rowid = OLD.id;
END;
