PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS profiles (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    affiliation TEXT NOT NULL DEFAULT '',
    avatar_url TEXT,
    scholar_url TEXT NOT NULL,
    openalex_author_id TEXT,
    s2_author_id TEXT,
    orcid TEXT,
    is_primary INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    last_synced_at TEXT
);

CREATE TABLE IF NOT EXISTS profile_groups (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    deduplicate_shared_papers INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS profile_group_members (
    group_id TEXT NOT NULL REFERENCES profile_groups(id) ON DELETE CASCADE,
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, profile_id)
);

CREATE TABLE IF NOT EXISTS snapshots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    captured_date TEXT NOT NULL,
    captured_at TEXT NOT NULL,
    is_year_snapshot INTEGER NOT NULL DEFAULT 0,
    total_citations INTEGER NOT NULL,
    total_citations_5y INTEGER NOT NULL DEFAULT 0,
    h_index INTEGER NOT NULL,
    h_index_5y INTEGER NOT NULL DEFAULT 0,
    i10_index INTEGER NOT NULL,
    i10_index_5y INTEGER NOT NULL DEFAULT 0,
    yearly_counts_json TEXT NOT NULL DEFAULT '{}',
    -- Citations total at the first sync of captured_date (local calendar day).
    -- Fixed for the whole day so same-day re-syncs surface intraday gains;
    -- NULL on legacy rows (pre v2) and year snapshots.
    day_open_citations INTEGER,
    UNIQUE(profile_id, captured_date, is_year_snapshot)
);

CREATE INDEX IF NOT EXISTS idx_snapshots_profile_date ON snapshots(profile_id, captured_date);

CREATE TABLE IF NOT EXISTS papers (
    id TEXT PRIMARY KEY,
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    normalized_title TEXT NOT NULL,
    authors_text TEXT NOT NULL DEFAULT '',
    venue TEXT NOT NULL DEFAULT '',
    pub_year INTEGER,
    citation_count INTEGER NOT NULL DEFAULT 0,
    is_starred INTEGER NOT NULL DEFAULT 0,
    doi TEXT,
    openalex_work_id TEXT,
    s2_paper_id TEXT,
    topics_json TEXT NOT NULL DEFAULT '[]',
    independent_citations INTEGER NOT NULL DEFAULT 0,
    self_citations INTEGER NOT NULL DEFAULT 0,
    influential_citations INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_papers_profile ON papers(profile_id);

CREATE TABLE IF NOT EXISTS paper_history (
    snapshot_id INTEGER NOT NULL REFERENCES snapshots(id) ON DELETE CASCADE,
    paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    citation_count INTEGER NOT NULL,
    delta INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (snapshot_id, paper_id)
);

CREATE TABLE IF NOT EXISTS citing_works (
    id TEXT PRIMARY KEY,
    cited_paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    authors_json TEXT NOT NULL DEFAULT '[]',
    venue TEXT NOT NULL DEFAULT '',
    pub_year INTEGER,
    doi_or_url TEXT,
    intents_json TEXT NOT NULL DEFAULT '[]',
    is_influential INTEGER NOT NULL DEFAULT 0,
    is_self_citation INTEGER NOT NULL DEFAULT 0,
    institutions_json TEXT NOT NULL DEFAULT '[]',
    discovered_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_citing_works_paper ON citing_works(cited_paper_id);

CREATE TABLE IF NOT EXISTS notable_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
    paper_id TEXT,
    event_kind TEXT NOT NULL,
    title TEXT NOT NULL,
    detail TEXT NOT NULL,
    delta_value INTEGER NOT NULL DEFAULT 0,
    is_read INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL
);
