-- Random encounters (#37): weighted tables the GM edits, seeded from
-- data/encounters.toml. An entry's chance is its weight over the sum of the
-- table's weights. GM-only session prep, like the news tracker.

CREATE TABLE encounter_tables (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id),
    name        TEXT NOT NULL CHECK (name <> ''),
    description TEXT NOT NULL DEFAULT '',
    UNIQUE (campaign_id, name),
    UNIQUE (campaign_id, id)
) STRICT;

CREATE TABLE encounter_entries (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL,
    table_id    INTEGER NOT NULL,
    text        TEXT NOT NULL CHECK (text <> ''),
    weight      INTEGER NOT NULL DEFAULT 1 CHECK (weight >= 1),
    position    INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (campaign_id, table_id)
        REFERENCES encounter_tables (campaign_id, id) ON DELETE CASCADE
) STRICT;

CREATE INDEX encounter_entries_by_table ON encounter_entries (table_id, position);
