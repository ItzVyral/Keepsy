-- Keepsy initial schema

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

-- Non-secret integration configuration. Secrets live in Windows Credential Manager.
CREATE TABLE IF NOT EXISTS integrations (
    id           TEXT PRIMARY KEY NOT NULL,
    enabled      INTEGER NOT NULL DEFAULT 0,
    url          TEXT NOT NULL DEFAULT '',
    username     TEXT NOT NULL DEFAULT '',
    extra        TEXT NOT NULL DEFAULT '{}',
    last_status  TEXT NOT NULL DEFAULT 'unknown',
    last_message TEXT NOT NULL DEFAULT '',
    last_checked INTEGER
);

-- Every title the user has interacted with (library, favorites, viewed, downloaded).
CREATE TABLE IF NOT EXISTS media (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    tmdb_id        INTEGER NOT NULL,
    media_type     TEXT NOT NULL CHECK (media_type IN ('movie', 'tv')),
    is_anime       INTEGER NOT NULL DEFAULT 0,
    title          TEXT NOT NULL,
    original_title TEXT NOT NULL DEFAULT '',
    year           INTEGER,
    overview       TEXT NOT NULL DEFAULT '',
    poster_path    TEXT,
    backdrop_path  TEXT,
    genres         TEXT NOT NULL DEFAULT '[]',
    vote           REAL,
    runtime        INTEGER,
    favorite       INTEGER NOT NULL DEFAULT 0,
    view_count     INTEGER NOT NULL DEFAULT 0,
    last_viewed    INTEGER,
    added_at       INTEGER NOT NULL,
    UNIQUE (tmdb_id, media_type)
);
CREATE INDEX IF NOT EXISTS idx_media_fav ON media(favorite);
CREATE INDEX IF NOT EXISTS idx_media_viewed ON media(last_viewed);

CREATE TABLE IF NOT EXISTS library_roots (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    path     TEXT NOT NULL UNIQUE,
    kind     TEXT NOT NULL CHECK (kind IN ('movie', 'tv', 'anime', 'mixed')),
    label    TEXT NOT NULL DEFAULT '',
    added_at INTEGER NOT NULL,
    last_scan INTEGER
);

CREATE TABLE IF NOT EXISTS media_files (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    media_id         INTEGER REFERENCES media(id) ON DELETE SET NULL,
    root_id          INTEGER REFERENCES library_roots(id) ON DELETE CASCADE,
    path             TEXT NOT NULL UNIQUE,
    size             INTEGER NOT NULL DEFAULT 0,
    season           INTEGER,
    episode          INTEGER,
    episode_end      INTEGER,
    is_special       INTEGER NOT NULL DEFAULT 0,
    parsed_title     TEXT NOT NULL DEFAULT '',
    parsed_year      INTEGER,
    resolution       TEXT,
    source           TEXT,
    codec            TEXT,
    release_langs    TEXT NOT NULL DEFAULT '[]',
    audio_langs      TEXT NOT NULL DEFAULT '[]',
    sub_langs        TEXT NOT NULL DEFAULT '[]',
    external_subs    TEXT NOT NULL DEFAULT '[]',
    probed           INTEGER NOT NULL DEFAULT 0,
    duration         REAL,
    width            INTEGER,
    height           INTEGER,
    video_codec      TEXT,
    match_confidence REAL NOT NULL DEFAULT 0,
    manual_match     INTEGER NOT NULL DEFAULT 0,
    missing          INTEGER NOT NULL DEFAULT 0,
    modified_at      INTEGER,
    added_at         INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_files_media ON media_files(media_id);
CREATE INDEX IF NOT EXISTS idx_files_added ON media_files(added_at);

CREATE TABLE IF NOT EXISTS downloads (
    id            TEXT PRIMARY KEY NOT NULL,
    media_id      INTEGER REFERENCES media(id) ON DELETE SET NULL,
    tmdb_id       INTEGER,
    media_type    TEXT,
    title         TEXT NOT NULL,
    poster_path   TEXT,
    release_title TEXT NOT NULL,
    indexer       TEXT NOT NULL DEFAULT '',
    protocol      TEXT NOT NULL DEFAULT 'torrent',
    size          INTEGER NOT NULL DEFAULT 0,
    download_url  TEXT,
    info_hash     TEXT,
    client        TEXT NOT NULL DEFAULT 'qbittorrent',
    tag           TEXT NOT NULL,
    status        TEXT NOT NULL,
    progress      REAL NOT NULL DEFAULT 0,
    downloaded    INTEGER NOT NULL DEFAULT 0,
    speed         INTEGER NOT NULL DEFAULT 0,
    eta           INTEGER,
    priority      INTEGER NOT NULL DEFAULT 0,
    dl_limit      INTEGER NOT NULL DEFAULT 0,
    save_path     TEXT,
    content_path  TEXT,
    error         TEXT,
    retries       INTEGER NOT NULL DEFAULT 0,
    season        INTEGER,
    episode       INTEGER,
    attributes    TEXT NOT NULL DEFAULT '{}',
    post_processed INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    started_at    INTEGER,
    completed_at  INTEGER,
    updated_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_dl_status ON downloads(status);
CREATE INDEX IF NOT EXISTS idx_dl_completed ON downloads(completed_at);

CREATE TABLE IF NOT EXISTS activity (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    ts       INTEGER NOT NULL,
    kind     TEXT NOT NULL,
    message  TEXT NOT NULL,
    media_id INTEGER
);
CREATE INDEX IF NOT EXISTS idx_activity_ts ON activity(ts);

CREATE TABLE IF NOT EXISTS metadata_cache (
    key        TEXT PRIMARY KEY NOT NULL,
    value      TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
