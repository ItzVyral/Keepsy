-- Peer counts reported by the download client, to explain slow downloads.
ALTER TABLE downloads ADD COLUMN seeds INTEGER NOT NULL DEFAULT 0;
ALTER TABLE downloads ADD COLUMN swarm_seeds INTEGER NOT NULL DEFAULT 0;
