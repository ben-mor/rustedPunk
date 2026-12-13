-- Connections between places carry a distance (#35 follow-up): how far the
-- way is in km and how many days travellers usually take, both optional,
-- next to the news delay in months. Places stay connected only where the GM
-- says so (no implied full mesh).

ALTER TABLE news_links ADD COLUMN km INTEGER CHECK (km >= 0);
ALTER TABLE news_links ADD COLUMN travel_days INTEGER CHECK (travel_days >= 0);
