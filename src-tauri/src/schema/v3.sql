-- Account zero is reserved for explicit anonymous subscriptions.
CREATE TABLE github_watches (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account INTEGER NOT NULL,
    subject TEXT NOT NULL COLLATE NOCASE,
    due_at INTEGER,
    data TEXT NOT NULL,
    UNIQUE(account, subject)
);
CREATE INDEX idx_watches_due ON github_watches(account, due_at);

-- The same PR can be returned by a watched repo, a single-item watch and
-- several user searches. Keep one read flag per account and resource.
CREATE TABLE github_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account INTEGER NOT NULL,
    resource TEXT NOT NULL COLLATE NOCASE,
    changed_at INTEGER NOT NULL,
    unread INTEGER NOT NULL DEFAULT 0,
    change_note TEXT NOT NULL DEFAULT '',
    data TEXT NOT NULL,
    UNIQUE(account, resource)
);
CREATE INDEX idx_github_items_recent ON github_items(account, unread, changed_at DESC);

CREATE TABLE github_watch_items (
    watch_id INTEGER NOT NULL REFERENCES github_watches(id) ON DELETE CASCADE,
    channel TEXT NOT NULL,
    item_id INTEGER NOT NULL REFERENCES github_items(id) ON DELETE CASCADE,
    PRIMARY KEY(watch_id, channel, item_id)
);
CREATE INDEX idx_watch_items_item ON github_watch_items(item_id);
