-- RLPaste v1. Keep list metadata separate from large clipboard payloads.
CREATE TABLE IF NOT EXISTS preferences (
    name TEXT PRIMARY KEY, value TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    fingerprint BLOB UNIQUE NOT NULL CHECK (length(fingerprint) = 32),
    kind INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 5),
    title TEXT NOT NULL,
    detail TEXT NOT NULL,
    source TEXT NOT NULL,
    copied INTEGER NOT NULL,
    starred INTEGER NOT NULL DEFAULT 0 CHECK(starred IN (0, 1)),
    copies INTEGER NOT NULL DEFAULT 1 CHECK(copies > 0),
    bytes INTEGER NOT NULL CHECK(bytes >= 0),
    has_thumb INTEGER NOT NULL CHECK(has_thumb IN (0, 1)),
    can_plain INTEGER NOT NULL CHECK(can_plain IN (0, 1)),
    nfiles INTEGER NOT NULL CHECK(nfiles BETWEEN 0 AND 512),
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived BETWEEN 0 AND nfiles),
    removed INTEGER
) STRICT;

CREATE INDEX IF NOT EXISTS timeline ON entries(copied DESC, id DESC) WHERE removed IS NULL;
CREATE INDEX IF NOT EXISTS favorites ON entries(starred, copied DESC, id DESC) WHERE removed IS NULL;
CREATE INDEX IF NOT EXISTS kinds ON entries(kind, copied DESC, id DESC) WHERE removed IS NULL;

CREATE TABLE IF NOT EXISTS bodies (
    entry INTEGER PRIMARY KEY REFERENCES entries ON DELETE CASCADE,
    thumb BLOB NOT NULL,
    text TEXT NOT NULL,
    html BLOB NOT NULL,
    rtf BLOB NOT NULL,
    png BLOB NOT NULL,
    dib BLOB NOT NULL,
    dib_v5 INTEGER NOT NULL CHECK(dib_v5 IN (0, 1))
) STRICT;

CREATE TABLE IF NOT EXISTS searchable (
    entry INTEGER PRIMARY KEY REFERENCES entries ON DELETE CASCADE,
    content TEXT NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS attachments (
    id INTEGER PRIMARY KEY,
    entry INTEGER NOT NULL REFERENCES entries ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position BETWEEN 0 AND 511),
    path TEXT NOT NULL,
    size INTEGER NOT NULL CHECK(size >= 0),
    modified INTEGER NOT NULL,
    contents BLOB,
    UNIQUE(entry, position),
    CHECK(contents IS NULL OR (length(contents) = size AND size <= 536870912))
) STRICT;
