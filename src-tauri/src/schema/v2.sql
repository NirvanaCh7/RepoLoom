-- Local bookmarks have no account dependency. Never put credentials in this database.
CREATE TABLE github_pins (
  name       TEXT PRIMARY KEY COLLATE NOCASE,
  note       TEXT NOT NULL,
  tags       TEXT NOT NULL,
  saved_at   INTEGER NOT NULL
);

-- Account 0 is reserved for local report imports. Each entry is a complete snapshot.
CREATE TABLE github_cache (
  account    INTEGER NOT NULL,
  kind       TEXT NOT NULL,
  data       TEXT NOT NULL,
  PRIMARY KEY (account, kind)
);

-- A clone's original refs are kept apart from its later working tree and local branches.
CREATE TABLE github_clones (
  path       TEXT PRIMARY KEY,
  source     TEXT NOT NULL COLLATE NOCASE,
  source_id  INTEGER NOT NULL,
  branch     TEXT NOT NULL,
  license    TEXT,
  refs       TEXT NOT NULL,
  saved_at   INTEGER NOT NULL
);

-- Keep failed initial uploads recoverable, including after a restart.
CREATE TABLE github_copies (
  account    INTEGER NOT NULL,
  target_id  INTEGER PRIMARY KEY,
  data       TEXT NOT NULL
);
CREATE INDEX idx_github_copies_account ON github_copies(account);

CREATE TABLE github_archives (
  path       TEXT PRIMARY KEY,
  data       TEXT NOT NULL
);
