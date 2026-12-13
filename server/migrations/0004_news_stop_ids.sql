-- Travellers' stops are entered by hand (#60): each stop gets its own id so
-- it can be edited and deleted, and a traveller's stops are in date order
-- instead of a position. Rebuilds news_stops; nothing points at it.

CREATE TABLE news_stops_new (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL,
    carrier_id  INTEGER NOT NULL,
    place_id    INTEGER NOT NULL,
    arrive_day  INTEGER NOT NULL,
    depart_day  INTEGER NOT NULL CHECK (depart_day >= arrive_day),
    UNIQUE (campaign_id, id),
    FOREIGN KEY (campaign_id, carrier_id) REFERENCES news_carriers (campaign_id, id)
        ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, place_id) REFERENCES news_places (campaign_id, id)
        ON DELETE CASCADE
) STRICT;

INSERT INTO news_stops_new (campaign_id, carrier_id, place_id, arrive_day, depart_day)
    SELECT campaign_id, carrier_id, place_id, arrive_day, depart_day
    FROM news_stops ORDER BY carrier_id, position;

DROP TABLE news_stops;
ALTER TABLE news_stops_new RENAME TO news_stops;

CREATE INDEX news_stops_by_carrier ON news_stops (carrier_id, arrive_day, depart_day);
