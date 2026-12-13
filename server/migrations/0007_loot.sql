-- Loot (#38): items with weights, grouped in categories, and place types
-- that weight the categories (a library has more books than a park). GM-only
-- session prep, seeded from data/loot.toml.

CREATE TABLE loot_categories (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id),
    name        TEXT NOT NULL CHECK (name <> ''),
    UNIQUE (campaign_id, name),
    UNIQUE (campaign_id, id)
) STRICT;

CREATE TABLE loot_items (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL,
    category_id INTEGER NOT NULL,
    text        TEXT NOT NULL CHECK (text <> ''),
    weight      INTEGER NOT NULL DEFAULT 1 CHECK (weight >= 1),
    position    INTEGER NOT NULL DEFAULT 0,
    FOREIGN KEY (campaign_id, category_id)
        REFERENCES loot_categories (campaign_id, id) ON DELETE CASCADE
) STRICT;

CREATE INDEX loot_items_by_category ON loot_items (category_id, position);

CREATE TABLE loot_place_types (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id),
    name        TEXT NOT NULL CHECK (name <> ''),
    description TEXT NOT NULL DEFAULT '',
    UNIQUE (campaign_id, name),
    UNIQUE (campaign_id, id)
) STRICT;

-- A category a place type does not list is never rolled there.
CREATE TABLE loot_place_type_weights (
    campaign_id   INTEGER NOT NULL,
    place_type_id INTEGER NOT NULL,
    category_id   INTEGER NOT NULL,
    weight        INTEGER NOT NULL CHECK (weight >= 1),
    PRIMARY KEY (place_type_id, category_id),
    FOREIGN KEY (campaign_id, place_type_id)
        REFERENCES loot_place_types (campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, category_id)
        REFERENCES loot_categories (campaign_id, id) ON DELETE CASCADE
) STRICT;
