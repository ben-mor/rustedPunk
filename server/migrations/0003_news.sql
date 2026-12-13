-- News tracker (#35): places, events per place and month, links between
-- places with a delay, travelling carriers (trains) with their stops, and
-- train lines to build carrier schedules from. GM-only session prep.
--
-- Months are integers: year * 12 + (month - 1). Days are integers: days since
-- 1970-01-01. Rust types `news::Month` and `news::Day` convert them.
-- Everything that points at places carries the campaign id, and composite
-- foreign keys make sure it only points at places of the same campaign.

-- A city, a sub-area of one (parent_id), or a group that has news of its own.
CREATE TABLE news_places (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id),
    parent_id   INTEGER,
    name        TEXT NOT NULL CHECK (name <> ''),
    attributes  TEXT NOT NULL DEFAULT '',
    position    INTEGER NOT NULL DEFAULT 0,
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, parent_id) REFERENCES news_places (campaign_id, id)
) STRICT;

CREATE INDEX news_places_by_campaign ON news_places (campaign_id, position);

CREATE TABLE news_events (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL,
    place_id    INTEGER NOT NULL,
    month       INTEGER NOT NULL,
    text        TEXT NOT NULL CHECK (text <> ''),
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    FOREIGN KEY (campaign_id, place_id) REFERENCES news_places (campaign_id, id)
        ON DELETE CASCADE
) STRICT;

CREATE INDEX news_events_by_campaign ON news_events (campaign_id, month);

-- News that is known at one end is known at the other `delay_months` later.
-- Links work both ways; stored once with place_a < place_b.
CREATE TABLE news_links (
    campaign_id  INTEGER NOT NULL,
    place_a      INTEGER NOT NULL,
    place_b      INTEGER NOT NULL,
    delay_months INTEGER NOT NULL DEFAULT 0 CHECK (delay_months >= 0),
    PRIMARY KEY (place_a, place_b),
    CHECK (place_a < place_b),
    FOREIGN KEY (campaign_id, place_a) REFERENCES news_places (campaign_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, place_b) REFERENCES news_places (campaign_id, id)
        ON DELETE CASCADE
) STRICT;

-- A travelling trader (e.g. a train): picks up what a place knows when it
-- leaves and brings it to every later stop.
CREATE TABLE news_carriers (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id),
    name        TEXT NOT NULL CHECK (name <> ''),
    UNIQUE (campaign_id, name),
    UNIQUE (campaign_id, id)
) STRICT;

CREATE TABLE news_stops (
    campaign_id INTEGER NOT NULL,
    carrier_id  INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    place_id    INTEGER NOT NULL,
    arrive_day  INTEGER NOT NULL,
    depart_day  INTEGER NOT NULL CHECK (depart_day >= arrive_day),
    PRIMARY KEY (carrier_id, position),
    FOREIGN KEY (campaign_id, carrier_id) REFERENCES news_carriers (campaign_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, place_id) REFERENCES news_places (campaign_id, id)
        ON DELETE CASCADE
) STRICT;

-- A railway: stations in order with their distance from the first one and
-- how long trains stay. Carrier schedules are computed from it.
CREATE TABLE news_lines (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns (id),
    name        TEXT NOT NULL CHECK (name <> ''),
    km_per_day  INTEGER NOT NULL CHECK (km_per_day > 0),
    UNIQUE (campaign_id, name),
    UNIQUE (campaign_id, id)
) STRICT;

CREATE TABLE news_stations (
    campaign_id INTEGER NOT NULL,
    line_id     INTEGER NOT NULL,
    position    INTEGER NOT NULL,
    place_id    INTEGER NOT NULL,
    km          INTEGER NOT NULL CHECK (km >= 0),
    stay_days   INTEGER NOT NULL CHECK (stay_days >= 0),
    PRIMARY KEY (line_id, position),
    FOREIGN KEY (campaign_id, line_id) REFERENCES news_lines (campaign_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, place_id) REFERENCES news_places (campaign_id, id)
        ON DELETE CASCADE
) STRICT;
