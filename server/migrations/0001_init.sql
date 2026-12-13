-- Server-wide key/value facts (e.g. when this database was created).
-- Users, campaigns and objects follow in later migrations (#47 S3).
CREATE TABLE server_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

INSERT INTO server_meta (key, value) VALUES ('created_at', datetime('now'));
