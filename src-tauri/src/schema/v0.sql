-- Unversioned RepoLoom v0.1.0 schema. Keep stable for upgrades and fixtures.
CREATE TABLE IF NOT EXISTS roots (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  path         TEXT NOT NULL UNIQUE,
  enabled      INTEGER NOT NULL DEFAULT 1,
  created_at   INTEGER NOT NULL,
  last_scan_at INTEGER
);

CREATE TABLE IF NOT EXISTS repos (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  path          TEXT NOT NULL UNIQUE,
  name          TEXT NOT NULL,
  kind          TEXT NOT NULL DEFAULT 'worktree',
  remote_url    TEXT,
  remote_host   TEXT,
  remote_owner  TEXT,
  remote_name   TEXT,
  branch        TEXT,
  head_sha      TEXT,
  head_subject  TEXT,
  head_author   TEXT,
  last_commit_at INTEGER,
  dirty_files   INTEGER NOT NULL DEFAULT 0,
  ahead         INTEGER NOT NULL DEFAULT 0,
  behind        INTEGER NOT NULL DEFAULT 0,
  branch_count  INTEGER NOT NULL DEFAULT 0,
  tag_count     INTEGER NOT NULL DEFAULT 0,
  size_bytes    INTEGER NOT NULL DEFAULT 0,
  git_bytes     INTEGER NOT NULL DEFAULT 0,
  code_bytes    INTEGER NOT NULL DEFAULT 0,
  untracked_bytes INTEGER NOT NULL DEFAULT 0,
  ignored_bytes INTEGER NOT NULL DEFAULT 0,
  status        TEXT NOT NULL DEFAULT 'active',
  favorite      INTEGER NOT NULL DEFAULT 0,
  notes         TEXT,
  first_seen_at INTEGER NOT NULL,
  last_seen_at  INTEGER NOT NULL,
  root_id       INTEGER REFERENCES roots(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_repos_status ON repos(status);
CREATE INDEX IF NOT EXISTS idx_repos_favorite ON repos(favorite);
CREATE INDEX IF NOT EXISTS idx_repos_root ON repos(root_id);
CREATE INDEX IF NOT EXISTS idx_repos_remote_host ON repos(remote_host);

CREATE TABLE IF NOT EXISTS settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- Paths the user explicitly removed from the index; scans skip them until un-ignored.
CREATE TABLE IF NOT EXISTS ignored_repos (
  path       TEXT PRIMARY KEY,
  reason     TEXT,
  created_at INTEGER NOT NULL
);

-- Backup destinations (local folders or mounted network drives).
CREATE TABLE IF NOT EXISTS backup_sources (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  name       TEXT NOT NULL,
  path       TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS scans (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  started_at  INTEGER NOT NULL,
  finished_at INTEGER NOT NULL,
  duration_ms INTEGER NOT NULL,
  roots       TEXT,
  added       INTEGER NOT NULL DEFAULT 0,
  updated     INTEGER NOT NULL DEFAULT 0,
  missing     INTEGER NOT NULL DEFAULT 0
);
