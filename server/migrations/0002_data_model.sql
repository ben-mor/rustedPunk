-- Users, campaigns, memberships and the objects of a campaign (#47 S3).
-- Enum values are stored as lowercase snake_case text, matching the serde
-- names of the Rust types in server/src/model.rs.

CREATE TABLE users (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE CHECK (name <> ''),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

CREATE TABLE campaigns (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL CHECK (name <> ''),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
) STRICT;

-- The role is per campaign: the GM of one campaign may be a player in another.
CREATE TABLE memberships (
    user_id     INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id) ON DELETE CASCADE,
    role        TEXT NOT NULL CHECK (role IN ('gm', 'player')),
    PRIMARY KEY (user_id, campaign_id)
) STRICT;

CREATE INDEX memberships_by_campaign ON memberships (campaign_id);

-- Everything a campaign holds (characters, NSCs, later prep material).
-- `id` is a random UUID, so ids do not reveal how many hidden objects exist.
-- The owner must be a member of the object's campaign (composite foreign
-- key); a membership cannot be removed while its user still owns objects.
-- `hidden_facts` is a JSON array of JSON Pointers into `data` (RFC 6901).
CREATE TABLE objects (
    id           TEXT PRIMARY KEY,
    campaign_id  INTEGER NOT NULL REFERENCES campaigns (id),
    kind         TEXT NOT NULL,
    owner_id     INTEGER NOT NULL,
    visibility   TEXT NOT NULL CHECK (visibility IN ('gm_only', 'owner_and_gm', 'group')),
    name         TEXT NOT NULL,
    data         TEXT NOT NULL CHECK (json_valid(data)),
    gm_notes     TEXT NOT NULL DEFAULT '',
    hidden_facts TEXT NOT NULL DEFAULT '[]'
                 CHECK (json_valid(hidden_facts) AND json_type(hidden_facts) = 'array'),
    created_at   TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at   TEXT NOT NULL DEFAULT (datetime('now')),
    FOREIGN KEY (owner_id, campaign_id) REFERENCES memberships (user_id, campaign_id)
) STRICT;

CREATE INDEX objects_by_campaign ON objects (campaign_id, kind, name);
