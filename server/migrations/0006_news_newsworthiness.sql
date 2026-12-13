-- Newsworthiness (#35 follow-up): how far news of an event travel. It drops
-- by one per hop (a connection between two places, or a traveller's leg from
-- one stop to the next); at 0 the news stop travelling. The GM sets it per
-- event; new and imported events get 5.

ALTER TABLE news_events
    ADD COLUMN newsworthiness INTEGER NOT NULL DEFAULT 5 CHECK (newsworthiness >= 0);

-- Imported winter cells (snowed in, nothing happens) interest nobody
-- elsewhere: 0, as the import now sets it.
UPDATE news_events SET newsworthiness = 0 WHERE lower(trim(text)) = 'winter';
