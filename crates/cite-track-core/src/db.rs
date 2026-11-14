use crate::error::{CiteTrackError, Result};
use crate::models::{
    AppSettings, CitingInstitution, CitingWork, GroupSummary, NotableEvent, Paper, PaperTopic,
    Profile, ProfileGroup, Snapshot, TimeMachinePoint, TimeMachineState,
};
use chrono::{Duration, NaiveDate, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const SCHEMA_SQL: &str = include_str!("../migrations/schema.sql");

/// Current logical schema version, persisted via `PRAGMA user_version`.
/// Bump when the schema changes; databases written by a *newer* version
/// (higher `user_version`) are rejected at open time.
///
/// v2: `snapshots.day_open_citations` (today-delta support, local-day rollups).
const SCHEMA_USER_VERSION: i64 = 2;

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    path: Option<PathBuf>,
}

/// Recovers the Connection from a poisoned mutex: a prior panic while holding
/// the lock does not necessarily leave SQLite itself in a bad state, and
/// panicking on every subsequent call would cascade the failure.
fn recover_conn(
    poisoned: std::sync::PoisonError<std::sync::MutexGuard<'_, Connection>>,
) -> std::sync::MutexGuard<'_, Connection> {
    poisoned.into_inner()
}

/// In-place schema migrations. Each step must be idempotent-safe for the
/// version it upgrades *from*; `schema.sql` covers fresh installs, so only
/// version gaps get ALTERs here.
fn migrate(conn: &Connection, from: i64, to: i64) -> Result<()> {
    if from < 2 && to >= 2 {
        // v1 → v2: add snapshots.day_open_citations. Skip when a fresh v2
        // schema.sql already created the column (existing_version == 0 with
        // an empty database never reaches here, but be defensive anyway).
        let has_column: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('snapshots')
                 WHERE name = 'day_open_citations'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if !has_column {
            conn.execute_batch(
                "ALTER TABLE snapshots ADD COLUMN day_open_citations INTEGER;",
            )?;
        }
    }
    Ok(())
}

impl Database {
    pub fn default_data_dir() -> PathBuf {
        if let Ok(override_dir) = std::env::var("CITETRACK_DATA_DIR") {
            if !override_dir.trim().is_empty() {
                return PathBuf::from(override_dir);
            }
        }
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("CiteTrack")
    }

    pub fn default_db_path() -> PathBuf {
        Self::default_data_dir().join("citetrack.db")
    }

    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_buf = path.as_ref().to_path_buf();
        if let Some(parent) = path_buf.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(&path_buf)?;
        // Reject databases written by a newer, unsupported schema version.
        let existing_version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap_or(0);
        if existing_version > SCHEMA_USER_VERSION {
            return Err(CiteTrackError::Database(rusqlite::Error::ToSqlConversionFailure(
                Box::from(format!(
                    "database schema version {existing_version} is newer than supported version {SCHEMA_USER_VERSION}; upgrade CiteTrack first"
                )),
            )));
        }
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        conn.execute_batch(SCHEMA_SQL)?;
        if existing_version < SCHEMA_USER_VERSION {
            migrate(&conn, existing_version, SCHEMA_USER_VERSION)?;
            conn.pragma_update(None, "user_version", SCHEMA_USER_VERSION)?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: Some(path_buf),
        })
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(SCHEMA_SQL)?;
        conn.pragma_update(None, "user_version", SCHEMA_USER_VERSION)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            path: None,
        })
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn db_size_bytes(&self) -> u64 {
        let Some(p) = self.path.as_ref() else {
            return 0;
        };
        let mut total = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        // SQLite in WAL mode keeps recent pages in -wal (and metadata in -shm);
        // both are part of the database's on-disk footprint.
        for suffix in ["-wal", "-shm"] {
            let mut sidecar = p.as_os_str().to_owned();
            sidecar.push(suffix);
            total += std::fs::metadata(PathBuf::from(sidecar))
                .map(|m| m.len())
                .unwrap_or(0);
        }
        total
    }

    pub fn get_settings(&self) -> Result<AppSettings> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = 'core_settings'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json) => match serde_json::from_str::<AppSettings>(&json) {
                Ok(settings) => Ok(settings),
                Err(e) => {
                    tracing::warn!(
                        "Corrupt core_settings JSON in database; falling back to defaults: {e}"
                    );
                    Ok(AppSettings::default())
                }
            },
            None => Ok(AppSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let json = serde_json::to_string(settings)?;
        conn.execute(
            "INSERT INTO app_settings (key, value_json) VALUES ('core_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![json],
        )?;
        Ok(())
    }

    pub fn upsert_profile(&self, profile: &Profile) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let existing_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))?;
        let make_primary = profile.is_primary || existing_count == 0;
        if make_primary {
            conn.execute(
                "UPDATE profiles SET is_primary = 0 WHERE id != ?1",
                params![profile.id],
            )?;
        }
        conn.execute(
            "INSERT INTO profiles (
                id, display_name, affiliation, avatar_url, scholar_url,
                openalex_author_id, s2_author_id, orcid, is_primary, created_at, last_synced_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                display_name = CASE WHEN excluded.display_name != '' THEN excluded.display_name ELSE profiles.display_name END,
                affiliation = CASE WHEN excluded.affiliation != '' THEN excluded.affiliation ELSE profiles.affiliation END,
                avatar_url = COALESCE(excluded.avatar_url, profiles.avatar_url),
                scholar_url = excluded.scholar_url,
                openalex_author_id = COALESCE(excluded.openalex_author_id, profiles.openalex_author_id),
                s2_author_id = COALESCE(excluded.s2_author_id, profiles.s2_author_id),
                orcid = COALESCE(excluded.orcid, profiles.orcid),
                is_primary = CASE WHEN ?9 = 1 THEN 1 ELSE profiles.is_primary END,
                last_synced_at = COALESCE(excluded.last_synced_at, profiles.last_synced_at)",
            params![
                profile.id,
                profile.display_name,
                profile.affiliation,
                profile.avatar_url,
                profile.scholar_url,
                profile.openalex_author_id,
                profile.s2_author_id,
                profile.orcid,
                if make_primary { 1 } else { 0 },
                profile.created_at,
                profile.last_synced_at,
            ],
        )?;
        Ok(())
    }

    pub fn delete_profile(&self, profile_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        conn.execute("DELETE FROM profiles WHERE id = ?1", params![profile_id])?;
        let primary_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM profiles WHERE is_primary = 1",
            [],
            |r| r.get(0),
        )?;
        if primary_count == 0 {
            conn.execute(
                "UPDATE profiles SET is_primary = 1 WHERE id = (SELECT id FROM profiles ORDER BY created_at ASC LIMIT 1)",
                [],
            )?;
        }
        Ok(())
    }

    pub fn list_profiles(&self) -> Result<Vec<Profile>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let mut stmt = conn.prepare(
            "SELECT id, display_name, affiliation, avatar_url, scholar_url,
                    openalex_author_id, s2_author_id, orcid, is_primary, created_at, last_synced_at
             FROM profiles
             ORDER BY is_primary DESC, display_name ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Profile {
                id: row.get(0)?,
                display_name: row.get(1)?,
                affiliation: row.get(2)?,
                avatar_url: row.get(3)?,
                scholar_url: row.get(4)?,
                openalex_author_id: row.get(5)?,
                s2_author_id: row.get(6)?,
                orcid: row.get(7)?,
                is_primary: row.get::<_, i64>(8)? != 0,
                created_at: row.get(9)?,
                last_synced_at: row.get(10)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn get_profile(&self, profile_id: &str) -> Result<Option<Profile>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        conn.query_row(
            "SELECT id, display_name, affiliation, avatar_url, scholar_url,
                    openalex_author_id, s2_author_id, orcid, is_primary, created_at, last_synced_at
             FROM profiles WHERE id = ?1",
            params![profile_id],
            |row| {
                Ok(Profile {
                    id: row.get(0)?,
                    display_name: row.get(1)?,
                    affiliation: row.get(2)?,
                    avatar_url: row.get(3)?,
                    scholar_url: row.get(4)?,
                    openalex_author_id: row.get(5)?,
                    s2_author_id: row.get(6)?,
                    orcid: row.get(7)?,
                    is_primary: row.get::<_, i64>(8)? != 0,
                    created_at: row.get(9)?,
                    last_synced_at: row.get(10)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_group(&self, group: &ProfileGroup) -> Result<()> {
        let mut conn = self.conn.lock().unwrap_or_else(recover_conn);
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO profile_groups (id, name, deduplicate_shared_papers, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                deduplicate_shared_papers = excluded.deduplicate_shared_papers",
            params![
                group.id,
                group.name,
                if group.deduplicate_shared_papers {
                    1
                } else {
                    0
                },
                group.created_at
            ],
        )?;
        tx.execute(
            "DELETE FROM profile_group_members WHERE group_id = ?1",
            params![group.id],
        )?;
        for pid in &group.member_profile_ids {
            let exists: Option<i64> = tx
                .query_row("SELECT 1 FROM profiles WHERE id = ?1", params![pid], |r| {
                    r.get(0)
                })
                .optional()?;
            if exists.is_some() {
                tx.execute(
                    "INSERT OR IGNORE INTO profile_group_members (group_id, profile_id) VALUES (?1, ?2)",
                    params![group.id, pid],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_group(&self, group_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        conn.execute(
            "DELETE FROM profile_groups WHERE id = ?1",
            params![group_id],
        )?;
        Ok(())
    }

    pub fn list_groups(&self) -> Result<Vec<ProfileGroup>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let mut stmt = conn.prepare(
            "SELECT id, name, deduplicate_shared_papers, created_at
             FROM profile_groups ORDER BY name ASC",
        )?;
        let groups_base: Vec<(String, String, bool, String)> = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        let mut out = Vec::with_capacity(groups_base.len());
        for (id, name, dedup, created_at) in groups_base {
            let mut mstmt = conn.prepare(
                "SELECT profile_id FROM profile_group_members WHERE group_id = ?1 ORDER BY profile_id ASC",
            )?;
            let members: Vec<String> = mstmt
                .query_map(params![id], |r| r.get(0))?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            out.push(ProfileGroup {
                id,
                name,
                deduplicate_shared_papers: dedup,
                member_profile_ids: members,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn list_group_summaries(&self, reference_date: NaiveDate) -> Result<Vec<GroupSummary>> {
        let groups = self.list_groups()?;
        let mut summaries = Vec::with_capacity(groups.len());
        for group in groups {
            let mut all_papers: Vec<Paper> = Vec::new();
            let mut delta_sum = 0i64;
            // Conservative label: the oldest member baseline wins, so a group
            // is never labeled `30d` while any member's history is younger.
            let mut oldest_baseline: Option<NaiveDate> = None;
            for pid in &group.member_profile_ids {
                all_papers.extend(self.list_papers(pid)?);
                delta_sum += self.compute_profile_delta_days(pid, 30, reference_date)?;
                let (_, baseline) = self
                    .compute_profile_delta_days_with_baseline(pid, 30, reference_date)?;
                if let Some(b) = baseline {
                    oldest_baseline =
                        Some(oldest_baseline.map_or(b, |cur: NaiveDate| cur.min(b)));
                }
            }

            let effective_counts: Vec<i64> = if group.deduplicate_shared_papers {
                // Two papers whose normalized titles both normalize away to ""
                // (e.g. symbol-only titles) must not be treated as duplicates of
                // each other, so empty keys are kept individually.
                let mut by_norm: HashMap<String, i64> = HashMap::new();
                let mut unkeyed: Vec<i64> = Vec::new();
                for p in &all_papers {
                    if p.normalized_title.is_empty() {
                        unkeyed.push(p.citation_count);
                        continue;
                    }
                    let entry = by_norm.entry(p.normalized_title.clone()).or_insert(0);
                    if p.citation_count > *entry {
                        *entry = p.citation_count;
                    }
                }
                by_norm.into_values().chain(unkeyed).collect()
            } else {
                all_papers.iter().map(|p| p.citation_count).collect()
            };

            let total_citations: i64 = effective_counts.iter().sum();
            let combined_h_index = compute_h_index_from_counts(&effective_counts);
            let unique_papers_count = effective_counts.len();
            let member_count = group.member_profile_ids.len();

            summaries.push(GroupSummary {
                group,
                total_citations,
                delta_30d: delta_sum,
                delta_label: crate::widget_bridge::delta_label_from_baseline(oldest_baseline),
                combined_h_index,
                unique_papers_count,
                member_count,
            });
        }
        Ok(summaries)
    }

    pub fn record_snapshot_and_papers(
        &self,
        snapshot: &Snapshot,
        incoming_papers: &[Paper],
    ) -> Result<i64> {
        let mut conn = self.conn.lock().unwrap_or_else(recover_conn);
        let tx = conn.transaction()?;

        // Day-open baseline: the first snapshot recorded for a given local
        // calendar day fixes `day_open_citations` at the previous snapshot's
        // total (or, on a first-ever sync, at the synced total — no earlier
        // baseline is knowable). Same-day re-syncs preserve it via COALESCE,
        // so the day's gain accumulates honestly without double counting.
        let day_open_citations: Option<i64> = if snapshot.is_year_snapshot {
            None
        } else {
            tx.query_row(
                "SELECT total_citations FROM snapshots
                 WHERE profile_id = ?1 AND is_year_snapshot = 0 AND captured_date < ?2
                 ORDER BY captured_date DESC, id DESC LIMIT 1",
                params![snapshot.profile_id, snapshot.captured_date],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .or(Some(snapshot.total_citations))
        };

        // Previous snapshot's per-paper counts (excluding the same captured_date + year flag)
        let prev_snapshot_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM snapshots
                 WHERE profile_id = ?1 AND NOT (captured_date = ?2 AND is_year_snapshot = ?3)
                 ORDER BY captured_date DESC, id DESC LIMIT 1",
                params![
                    snapshot.profile_id,
                    snapshot.captured_date,
                    if snapshot.is_year_snapshot { 1 } else { 0 }
                ],
                |r| r.get(0),
            )
            .optional()?;

        let mut prev_paper_counts: HashMap<String, i64> = HashMap::new();
        if let Some(prev_id) = prev_snapshot_id {
            let mut pstmt = tx.prepare(
                "SELECT paper_id, citation_count FROM paper_history WHERE snapshot_id = ?1",
            )?;
            let rows = pstmt.query_map(params![prev_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (pid, cnt) = row?;
                prev_paper_counts.insert(pid, cnt);
            }
        }

        let yearly_json = serde_json::to_string(&snapshot.yearly_counts)?;
        tx.execute(
            "INSERT INTO snapshots (
                profile_id, captured_date, captured_at, is_year_snapshot,
                total_citations, total_citations_5y, h_index, h_index_5y,
                i10_index, i10_index_5y, yearly_counts_json, day_open_citations
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(profile_id, captured_date, is_year_snapshot) DO UPDATE SET
                captured_at = excluded.captured_at,
                total_citations = excluded.total_citations,
                total_citations_5y = excluded.total_citations_5y,
                h_index = excluded.h_index,
                h_index_5y = excluded.h_index_5y,
                i10_index = excluded.i10_index,
                i10_index_5y = excluded.i10_index_5y,
                yearly_counts_json = excluded.yearly_counts_json,
                day_open_citations = COALESCE(snapshots.day_open_citations, excluded.day_open_citations)",
            params![
                snapshot.profile_id,
                snapshot.captured_date,
                snapshot.captured_at,
                if snapshot.is_year_snapshot { 1 } else { 0 },
                snapshot.total_citations,
                snapshot.total_citations_5y,
                snapshot.h_index,
                snapshot.h_index_5y,
                snapshot.i10_index,
                snapshot.i10_index_5y,
                yearly_json,
                day_open_citations,
            ],
        )?;

        let snap_id: i64 = tx.query_row(
            "SELECT id FROM snapshots WHERE profile_id = ?1 AND captured_date = ?2 AND is_year_snapshot = ?3",
            params![
                snapshot.profile_id,
                snapshot.captured_date,
                if snapshot.is_year_snapshot { 1 } else { 0 }
            ],
            |r| r.get(0),
        )?;

        for paper in incoming_papers {
            let topics_json = serde_json::to_string(&paper.topics)?;
            tx.execute(
                "INSERT INTO papers (
                    id, profile_id, title, normalized_title, authors_text, venue, pub_year,
                    citation_count, is_starred, doi, openalex_work_id, s2_paper_id,
                    topics_json, independent_citations, self_citations, influential_citations
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                 ON CONFLICT(id) DO UPDATE SET
                    title = excluded.title,
                    normalized_title = excluded.normalized_title,
                    authors_text = CASE WHEN excluded.authors_text != '' THEN excluded.authors_text ELSE papers.authors_text END,
                    venue = CASE WHEN excluded.venue != '' THEN excluded.venue ELSE papers.venue END,
                    pub_year = COALESCE(excluded.pub_year, papers.pub_year),
                    citation_count = excluded.citation_count,
                    is_starred = CASE WHEN papers.is_starred = 1 OR excluded.is_starred = 1 THEN 1 ELSE 0 END,
                    doi = COALESCE(excluded.doi, papers.doi),
                    openalex_work_id = COALESCE(excluded.openalex_work_id, papers.openalex_work_id),
                    s2_paper_id = COALESCE(excluded.s2_paper_id, papers.s2_paper_id),
                    topics_json = CASE WHEN excluded.topics_json != '[]' THEN excluded.topics_json ELSE papers.topics_json END,
                    independent_citations = CASE WHEN excluded.independent_citations > 0 THEN excluded.independent_citations ELSE papers.independent_citations END,
                    self_citations = CASE WHEN excluded.self_citations > 0 THEN excluded.self_citations ELSE papers.self_citations END,
                    influential_citations = CASE WHEN excluded.influential_citations > 0 THEN excluded.influential_citations ELSE papers.influential_citations END",
                params![
                    paper.id,
                    paper.profile_id,
                    paper.title,
                    paper.normalized_title,
                    paper.authors_text,
                    paper.venue,
                    paper.pub_year,
                    paper.citation_count,
                    if paper.is_starred { 1 } else { 0 },
                    paper.doi,
                    paper.openalex_work_id,
                    paper.s2_paper_id,
                    topics_json,
                    paper.independent_citations,
                    paper.self_citations,
                    paper.influential_citations,
                ],
            )?;

            let delta = prev_paper_counts
                .get(&paper.id)
                .map(|prev| paper.citation_count - *prev)
                .unwrap_or(0);

            tx.execute(
                "INSERT INTO paper_history (snapshot_id, paper_id, citation_count, delta)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(snapshot_id, paper_id) DO UPDATE SET
                    citation_count = excluded.citation_count,
                    delta = excluded.delta",
                params![snap_id, paper.id, paper.citation_count, delta],
            )?;
        }

        tx.execute(
            "UPDATE profiles SET last_synced_at = ?1 WHERE id = ?2",
            params![snapshot.captured_at, snapshot.profile_id],
        )?;

        tx.commit()?;
        Ok(snap_id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_paper_enrichment(
        &self,
        paper_id: &str,
        doi: Option<&str>,
        openalex_id: Option<&str>,
        s2_id: Option<&str>,
        topics: &[PaperTopic],
        independent_citations: i64,
        self_citations: i64,
        influential_citations: i64,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let topics_json = serde_json::to_string(topics)?;
        conn.execute(
            "UPDATE papers SET
                doi = COALESCE(?2, doi),
                openalex_work_id = COALESCE(?3, openalex_work_id),
                s2_paper_id = COALESCE(?4, s2_paper_id),
                topics_json = CASE WHEN ?5 != '[]' THEN ?5 ELSE topics_json END,
                independent_citations = ?6,
                self_citations = ?7,
                influential_citations = ?8
             WHERE id = ?1",
            params![
                paper_id,
                doi,
                openalex_id,
                s2_id,
                topics_json,
                independent_citations,
                self_citations,
                influential_citations
            ],
        )?;
        Ok(())
    }

    pub fn set_paper_starred(&self, paper_id: &str, starred: bool) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        conn.execute(
            "UPDATE papers SET is_starred = ?2 WHERE id = ?1",
            params![paper_id, if starred { 1 } else { 0 }],
        )?;
        Ok(())
    }

    pub fn list_papers(&self, profile_id: &str) -> Result<Vec<Paper>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let latest_snap_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM snapshots WHERE profile_id = ?1 AND is_year_snapshot = 0
                 ORDER BY captured_date DESC, id DESC LIMIT 1",
                params![profile_id],
                |r| r.get(0),
            )
            .optional()?;

        let mut stmt = conn.prepare(
            "SELECT p.id, p.profile_id, p.title, p.normalized_title, p.authors_text,
                    p.venue, p.pub_year, p.citation_count, p.is_starred,
                    p.doi, p.openalex_work_id, p.s2_paper_id, p.topics_json,
                    p.independent_citations, p.self_citations, p.influential_citations,
                    COALESCE(ph.delta, 0)
             FROM papers p
             LEFT JOIN paper_history ph ON ph.paper_id = p.id AND ph.snapshot_id = ?2
             WHERE p.profile_id = ?1
             ORDER BY p.citation_count DESC, p.title ASC",
        )?;

        let rows = stmt.query_map(params![profile_id, latest_snap_id], |r| {
            let topics_raw: String = r.get(12)?;
            let topics: Vec<PaperTopic> = serde_json::from_str(&topics_raw).unwrap_or_default();
            Ok(Paper {
                id: r.get(0)?,
                profile_id: r.get(1)?,
                title: r.get(2)?,
                normalized_title: r.get(3)?,
                authors_text: r.get(4)?,
                venue: r.get(5)?,
                pub_year: r.get(6)?,
                citation_count: r.get(7)?,
                is_starred: r.get::<_, i64>(8)? != 0,
                doi: r.get(9)?,
                openalex_work_id: r.get(10)?,
                s2_paper_id: r.get(11)?,
                topics,
                independent_citations: r.get(13)?,
                self_citations: r.get(14)?,
                influential_citations: r.get(15)?,
                recent_delta: r.get(16)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn latest_snapshot(&self, profile_id: &str) -> Result<Option<Snapshot>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        conn.query_row(
            "SELECT id, profile_id, captured_date, captured_at, is_year_snapshot,
                    total_citations, total_citations_5y, h_index, h_index_5y,
                    i10_index, i10_index_5y, yearly_counts_json
             FROM snapshots
             WHERE profile_id = ?1 AND is_year_snapshot = 0
             ORDER BY captured_date DESC, id DESC LIMIT 1",
            params![profile_id],
            map_snapshot_row,
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn list_snapshots(&self, profile_id: &str) -> Result<Vec<Snapshot>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let mut stmt = conn.prepare(
            "SELECT id, profile_id, captured_date, captured_at, is_year_snapshot,
                    total_citations, total_citations_5y, h_index, h_index_5y,
                    i10_index, i10_index_5y, yearly_counts_json
             FROM snapshots
             WHERE profile_id = ?1
             ORDER BY captured_date ASC, is_year_snapshot DESC, id ASC",
        )?;
        let rows = stmt.query_map(params![profile_id], map_snapshot_row)?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn list_time_machine_points(&self, profile_id: &str) -> Result<Vec<TimeMachinePoint>> {
        let snaps = self.list_snapshots(profile_id)?;
        Ok(snaps
            .into_iter()
            .map(|s| TimeMachinePoint {
                snapshot_id: s.id,
                captured_date: s.captured_date,
                is_year_snapshot: s.is_year_snapshot,
                total_citations: s.total_citations,
                h_index: s.h_index,
                i10_index: s.i10_index,
                delta_label_30d: None,
                delta_label_90d: None,
            })
            .collect())
    }

    /// Time-machine points with honest per-point delta labels: each point's
    /// baseline depends on the history that existed *at that date*, so the
    /// labels are computed with the point's own captured date as reference.
    pub fn list_time_machine_points_with_labels(
        &self,
        profile_id: &str,
        reference_date: NaiveDate,
    ) -> Result<Vec<TimeMachinePoint>> {
        let snaps = self.list_snapshots(profile_id)?;
        let mut out = Vec::with_capacity(snaps.len());
        for s in snaps {
            let (label_30d, label_90d) = if s.is_year_snapshot {
                (None, None)
            } else {
                let point_date =
                    NaiveDate::parse_from_str(&s.captured_date, "%Y-%m-%d").unwrap_or(reference_date);
                let (_, base30) = self
                    .compute_profile_delta_days_with_baseline(profile_id, 30, point_date)?;
                let (_, base90) = self
                    .compute_profile_delta_days_with_baseline(profile_id, 90, point_date)?;
                (
                    Some(crate::widget_bridge::delta_label_from_baseline(base30)),
                    Some(crate::widget_bridge::delta_label_from_baseline(base90)),
                )
            };
            out.push(TimeMachinePoint {
                snapshot_id: s.id,
                captured_date: s.captured_date,
                is_year_snapshot: s.is_year_snapshot,
                total_citations: s.total_citations,
                h_index: s.h_index,
                i10_index: s.i10_index,
                delta_label_30d: label_30d,
                delta_label_90d: label_90d,
            });
        }
        Ok(out)
    }

    pub fn get_time_machine_state(&self, snapshot_id: i64) -> Result<Option<TimeMachineState>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let snap: Option<Snapshot> = conn
            .query_row(
                "SELECT id, profile_id, captured_date, captured_at, is_year_snapshot,
                        total_citations, total_citations_5y, h_index, h_index_5y,
                        i10_index, i10_index_5y, yearly_counts_json
                 FROM snapshots WHERE id = ?1",
                params![snapshot_id],
                map_snapshot_row,
            )
            .optional()?;

        let Some(snapshot) = snap else {
            return Ok(None);
        };

        let mut stmt = conn.prepare(
            "SELECT ph.paper_id, p.title, ph.citation_count, ph.delta
             FROM paper_history ph
             JOIN papers p ON p.id = ph.paper_id
             WHERE ph.snapshot_id = ?1
             ORDER BY ph.citation_count DESC, p.title ASC",
        )?;
        let papers_at_date = stmt
            .query_map(params![snapshot_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;

        Ok(Some(TimeMachineState {
            snapshot,
            papers_at_date,
        }))
    }

    pub fn compute_profile_delta_days(
        &self,
        profile_id: &str,
        days: i64,
        reference_date: NaiveDate,
    ) -> Result<i64> {
        let Some(latest) = self.latest_snapshot(profile_id)? else {
            return Ok(0);
        };
        let cutoff = (reference_date - Duration::days(days))
            .format("%Y-%m-%d")
            .to_string();

        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let baseline: Option<i64> = conn
            .query_row(
                "SELECT total_citations FROM snapshots
                 WHERE profile_id = ?1 AND is_year_snapshot = 0 AND captured_date <= ?2
                 ORDER BY captured_date DESC, id DESC LIMIT 1",
                params![profile_id, cutoff],
                |r| r.get(0),
            )
            .optional()?;

        let baseline_count = match baseline {
            Some(c) => c,
            None => conn
                .query_row(
                    "SELECT total_citations FROM snapshots
                     WHERE profile_id = ?1 AND is_year_snapshot = 0
                     ORDER BY captured_date ASC, id ASC LIMIT 1",
                    params![profile_id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(latest.total_citations),
        };

        Ok(latest.total_citations - baseline_count)
    }

    /// Citations gained **today** (the given local calendar date), per profile.
    ///
    /// - No snapshot exists for `today` → `0` (the count already rolled over
    ///   at local midnight: yesterday's gain must not linger).
    /// - Today's snapshot stores `day_open_citations` (the pre-day baseline,
    ///   fixed at the first sync of the day) → `total - day_open`, so
    ///   same-day re-syncs surface intraday gains without double counting.
    /// - Legacy rows predating `day_open_citations` fall back to the most
    ///   recent prior-day snapshot's total.
    pub fn compute_delta_today(&self, profile_id: &str, today: NaiveDate) -> Result<i64> {
        let today_str = today.format("%Y-%m-%d").to_string();
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let row: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT total_citations, day_open_citations FROM snapshots
                 WHERE profile_id = ?1 AND is_year_snapshot = 0 AND captured_date = ?2
                 ORDER BY id DESC LIMIT 1",
                params![profile_id, today_str],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((total, day_open)) = row else {
            return Ok(0);
        };
        let baseline = match day_open {
            Some(open) => open,
            None => {
                // Legacy row without day_open: fall back to prior-day total.
                conn.query_row(
                    "SELECT total_citations FROM snapshots
                     WHERE profile_id = ?1 AND is_year_snapshot = 0 AND captured_date < ?2
                     ORDER BY captured_date DESC, id DESC LIMIT 1",
                    params![profile_id, today_str],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .unwrap_or(total)
            }
        };
        Ok(total - baseline)
    }

    /// Delta over `days` ending at `reference_date`, plus the exact baseline
    /// snapshot date used. `None` baseline means a true full-window delta
    /// (surfaces may label it `30d`); `Some(date)` means history does not yet
    /// span the window and surfaces must label it `since date` instead.
    pub fn compute_profile_delta_days_with_baseline(
        &self,
        profile_id: &str,
        days: i64,
        reference_date: NaiveDate,
    ) -> Result<(i64, Option<NaiveDate>)> {
        let latest = self.latest_snapshot(profile_id)?;
        let Some(latest) = latest else {
            return Ok((0, None));
        };
        let cutoff = (reference_date - Duration::days(days))
            .format("%Y-%m-%d")
            .to_string();
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let baseline: Option<(i64, String)> = conn
            .query_row(
                "SELECT total_citations, captured_date FROM snapshots
                 WHERE profile_id = ?1 AND is_year_snapshot = 0 AND captured_date <= ?2
                 ORDER BY captured_date DESC, id DESC LIMIT 1",
                params![profile_id, cutoff],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (baseline_count, baseline_date) = match baseline {
            Some(row) => row,
            None => {
                let fallback: Option<(i64, String)> = conn
                    .query_row(
                        "SELECT total_citations, captured_date FROM snapshots
                         WHERE profile_id = ?1 AND is_year_snapshot = 0
                         ORDER BY captured_date ASC, id ASC LIMIT 1",
                        params![profile_id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()?;
                match fallback {
                    Some(row) => row,
                    None => return Ok((0, None)),
                }
            }
        };
        let baseline_date = NaiveDate::parse_from_str(&baseline_date, "%Y-%m-%d").ok();
        let full_window = baseline_date
            .map(|d| (reference_date - d).num_days() >= days)
            .unwrap_or(false);
        let delta = latest.total_citations - baseline_count;
        Ok((
            delta,
            if full_window {
                None
            } else {
                baseline_date
            },
        ))
    }

    pub fn compute_paper_deltas_since(
        &self,
        profile_id: &str,
        days: i64,
        reference_date: NaiveDate,
    ) -> Result<HashMap<String, i64>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let latest_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM snapshots WHERE profile_id = ?1 AND is_year_snapshot = 0
                 ORDER BY captured_date DESC, id DESC LIMIT 1",
                params![profile_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(latest_snap_id) = latest_id else {
            return Ok(HashMap::new());
        };

        let cutoff = (reference_date - Duration::days(days))
            .format("%Y-%m-%d")
            .to_string();

        let base_id: Option<i64> = conn
            .query_row(
                "SELECT id FROM snapshots
                 WHERE profile_id = ?1 AND is_year_snapshot = 0 AND captured_date <= ?2
                 ORDER BY captured_date DESC, id DESC LIMIT 1",
                params![profile_id, cutoff],
                |r| r.get(0),
            )
            .optional()?
            .or_else(|| {
                conn.query_row(
                    "SELECT id FROM snapshots WHERE profile_id = ?1 AND is_year_snapshot = 0
                     ORDER BY captured_date ASC, id ASC LIMIT 1",
                    params![profile_id],
                    |r| r.get(0),
                )
                .optional()
                .ok()
                .flatten()
            });

        let Some(baseline_snap_id) = base_id else {
            return Ok(HashMap::new());
        };

        let mut stmt = conn.prepare(
            "SELECT cur.paper_id, cur.citation_count - COALESCE(base.citation_count, 0)
             FROM paper_history cur
             LEFT JOIN paper_history base ON base.snapshot_id = ?2 AND base.paper_id = cur.paper_id
             WHERE cur.snapshot_id = ?1",
        )?;
        let rows = stmt.query_map(params![latest_snap_id, baseline_snap_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        let mut out = HashMap::new();
        for row in rows {
            let (pid, delta) = row?;
            out.insert(pid, delta);
        }
        Ok(out)
    }

    pub fn paper_historical_deltas(&self, paper_id: &str) -> Result<Vec<i64>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let mut stmt = conn.prepare(
            "SELECT ph.delta FROM paper_history ph
             JOIN snapshots s ON s.id = ph.snapshot_id
             WHERE ph.paper_id = ?1 AND s.is_year_snapshot = 0
             ORDER BY s.captured_date ASC, s.id ASC",
        )?;
        let rows = stmt.query_map(params![paper_id], |r| r.get(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn upsert_citing_work(&self, work: &CitingWork) -> Result<bool> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let already_exists: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM citing_works WHERE id = ?1",
                params![work.id],
                |r| r.get(0),
            )
            .optional()?;
        let authors_json = serde_json::to_string(&work.authors)?;
        let intents_json = serde_json::to_string(&work.intents)?;
        let institutions_json = serde_json::to_string(&work.institutions)?;

        conn.execute(
            "INSERT INTO citing_works (
                id, cited_paper_id, title, authors_json, venue, pub_year,
                doi_or_url, intents_json, is_influential, is_self_citation,
                institutions_json, discovered_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                intents_json = CASE WHEN excluded.intents_json != '[]' THEN excluded.intents_json ELSE citing_works.intents_json END,
                is_influential = CASE WHEN excluded.is_influential = 1 THEN 1 ELSE citing_works.is_influential END,
                institutions_json = CASE WHEN excluded.institutions_json != '[]' THEN excluded.institutions_json ELSE citing_works.institutions_json END",
            params![
                work.id,
                work.cited_paper_id,
                work.title,
                authors_json,
                work.venue,
                work.pub_year,
                work.doi_or_url,
                intents_json,
                if work.is_influential { 1 } else { 0 },
                if work.is_self_citation { 1 } else { 0 },
                institutions_json,
                work.discovered_at,
            ],
        )?;
        Ok(already_exists.is_none())
    }

    pub fn list_citing_works_for_profile(&self, profile_id: &str) -> Result<Vec<CitingWork>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let mut stmt = conn.prepare(
            "SELECT cw.id, cw.cited_paper_id, p.title, cw.title, cw.authors_json,
                    cw.venue, cw.pub_year, cw.doi_or_url, cw.intents_json,
                    cw.is_influential, cw.is_self_citation, cw.institutions_json, cw.discovered_at
             FROM citing_works cw
             JOIN papers p ON p.id = cw.cited_paper_id
             WHERE p.profile_id = ?1
             ORDER BY cw.discovered_at DESC, cw.pub_year DESC, cw.title ASC",
        )?;
        let rows = stmt.query_map(params![profile_id], |r| {
            let authors_raw: String = r.get(4)?;
            let intents_raw: String = r.get(8)?;
            let inst_raw: String = r.get(11)?;
            Ok(CitingWork {
                id: r.get(0)?,
                cited_paper_id: r.get(1)?,
                cited_paper_title: r.get(2)?,
                title: r.get(3)?,
                authors: serde_json::from_str(&authors_raw).unwrap_or_default(),
                venue: r.get(5)?,
                pub_year: r.get(6)?,
                doi_or_url: r.get(7)?,
                intents: serde_json::from_str(&intents_raw).unwrap_or_default(),
                is_influential: r.get::<_, i64>(9)? != 0,
                is_self_citation: r.get::<_, i64>(10)? != 0,
                institutions: serde_json::from_str::<Vec<CitingInstitution>>(&inst_raw)
                    .unwrap_or_default(),
                discovered_at: r.get(12)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// All paper_history rows for a profile (used by portable-bundle export so
    /// historical per-paper counts survive round-trips).
    pub fn list_paper_history(
        &self,
        profile_id: &str,
    ) -> Result<Vec<crate::portability::PaperHistoryEntry>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let mut stmt = conn.prepare(
            "SELECT ph.snapshot_id, ph.paper_id, ph.citation_count, ph.delta
              FROM paper_history ph
              JOIN snapshots s ON s.id = ph.snapshot_id
              WHERE s.profile_id = ?1
              ORDER BY s.captured_date ASC, s.id ASC, ph.paper_id ASC",
        )?;
        let rows = stmt.query_map(params![profile_id], |r| {
            Ok(crate::portability::PaperHistoryEntry {
                snapshot_id: r.get(0)?,
                paper_id: r.get(1)?,
                citation_count: r.get(2)?,
                delta: r.get(3)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// COUNT query by cited_paper_id — O(1) index lookup instead of loading the
    /// profile's entire citing-work list to count one paper's self citations.
    pub fn count_self_citations(&self, paper_id: &str) -> Result<i64> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM citing_works WHERE cited_paper_id = ?1 AND is_self_citation = 1",
            params![paper_id],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    /// Runs `f` inside a single SQLite transaction on the underlying connection.
    /// Used by portability import so a mid-bundle failure rolls everything back.
    pub fn with_transaction<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut conn = self.conn.lock().unwrap_or_else(recover_conn);
        let tx = conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn insert_notable_event(
        &self,
        profile_id: &str,
        paper_id: Option<&str>,
        event_kind: &str,
        title: &str,
        detail: &str,
        delta_value: i64,
    ) -> Result<NotableEvent> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let created_at = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO notable_events (profile_id, paper_id, event_kind, title, detail, delta_value, is_read, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)",
            params![profile_id, paper_id, event_kind, title, detail, delta_value, created_at],
        )?;
        let id = conn.last_insert_rowid();
        Ok(NotableEvent {
            id,
            profile_id: profile_id.to_string(),
            paper_id: paper_id.map(|s| s.to_string()),
            event_kind: event_kind.to_string(),
            title: title.to_string(),
            detail: detail.to_string(),
            delta_value,
            is_read: false,
            created_at,
        })
    }

    pub fn list_notable_events(&self, profile_id: &str, limit: usize) -> Result<Vec<NotableEvent>> {
        let conn = self.conn.lock().unwrap_or_else(recover_conn);
        let mut stmt = conn.prepare(
            "SELECT id, profile_id, paper_id, event_kind, title, detail, delta_value, is_read, created_at
             FROM notable_events
             WHERE profile_id = ?1
             ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![profile_id, limit as i64], |r| {
            Ok(NotableEvent {
                id: r.get(0)?,
                profile_id: r.get(1)?,
                paper_id: r.get(2)?,
                event_kind: r.get(3)?,
                title: r.get(4)?,
                detail: r.get(5)?,
                delta_value: r.get(6)?,
                is_read: r.get::<_, i64>(7)? != 0,
                created_at: r.get(8)?,
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }
}

fn map_snapshot_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Snapshot> {
    let yearly_raw: String = r.get(11)?;
    let yearly_counts: BTreeMap<String, i64> =
        serde_json::from_str(&yearly_raw).unwrap_or_default();
    Ok(Snapshot {
        id: r.get(0)?,
        profile_id: r.get(1)?,
        captured_date: r.get(2)?,
        captured_at: r.get(3)?,
        is_year_snapshot: r.get::<_, i64>(4)? != 0,
        total_citations: r.get(5)?,
        total_citations_5y: r.get(6)?,
        h_index: r.get(7)?,
        h_index_5y: r.get(8)?,
        i10_index: r.get(9)?,
        i10_index_5y: r.get(10)?,
        yearly_counts,
    })
}

pub fn compute_h_index_from_counts(counts: &[i64]) -> i64 {
    let mut sorted: Vec<i64> = counts.iter().copied().filter(|c| *c > 0).collect();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let mut h = 0i64;
    for (idx, c) in sorted.into_iter().enumerate() {
        let rank = (idx + 1) as i64;
        if c >= rank {
            h = rank;
        } else {
            break;
        }
    }
    h
}

pub fn normalize_paper_title(title: &str) -> String {
    title
        .chars()
        .map(|c| {
            // Unicode-aware: keep letters/digits from any script (CJK, accents,
            // Cyrillic, ...) instead of only ASCII, so non-ASCII titles don't
            // normalize to "".
            if c.is_alphanumeric() {
                c.to_lowercase().next().unwrap_or(c)
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
