use crate::analytics::{build_profile_analytics, format_int_thousands};
use crate::db::Database;
use crate::error::{CiteTrackError, Result};
use crate::models::{AppSettings, CitingWork, Paper, Profile, ProfileGroup, Snapshot};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The only bundle format version this build understands.
const SUPPORTED_BUNDLE_VERSION: u32 = 1;

/// One `paper_history` row (per-paper citation count at a given snapshot).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PaperHistoryEntry {
    pub snapshot_id: i64,
    pub paper_id: String,
    pub citation_count: i64,
    pub delta: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileExportRecord {
    pub profile: Profile,
    pub snapshots: Vec<Snapshot>,
    pub papers: Vec<Paper>,
    pub citing_works: Vec<CitingWork>,
    /// Verbatim per-paper history rows. Older bundles lack this field; they
    /// import with empty history (backfilled from each snapshot's paper list).
    #[serde(default)]
    pub paper_history: Vec<PaperHistoryEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortableBundle {
    pub bundle_version: u32,
    pub exported_at: String,
    pub settings: AppSettings,
    pub profiles: Vec<ProfileExportRecord>,
    pub groups: Vec<ProfileGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImportSummary {
    pub profiles_merged: usize,
    pub snapshots_merged: usize,
    pub papers_merged: usize,
    pub groups_merged: usize,
}

pub fn export_portable_bundle(db: &Database) -> Result<PortableBundle> {
    let settings = db.get_settings()?;
    let profiles = db.list_profiles()?;
    let groups = db.list_groups()?;
    let mut records = Vec::with_capacity(profiles.len());

    for profile in profiles {
        let snapshots = db.list_snapshots(&profile.id)?;
        let papers = db.list_papers(&profile.id)?;
        let citing_works = db.list_citing_works_for_profile(&profile.id)?;
        let paper_history = db.list_paper_history(&profile.id)?;
        records.push(ProfileExportRecord {
            profile,
            snapshots,
            papers,
            citing_works,
            paper_history,
        });
    }

    Ok(PortableBundle {
        bundle_version: 1,
        exported_at: Utc::now().to_rfc3339(),
        settings,
        profiles: records,
        groups,
    })
}

pub fn export_json_string(db: &Database) -> Result<String> {
    let bundle = export_portable_bundle(db)?;
    serde_json::to_string_pretty(&bundle).map_err(Into::into)
}

/// Non-destructive merge import: preserves existing snapshots and starred states while merging incoming history.
/// The entire import runs in a single transaction — either everything merges or nothing does.
pub fn import_json_string(db: &Database, json_str: &str) -> Result<ImportSummary> {
    let bundle: PortableBundle = serde_json::from_str(json_str)?;
    if bundle.bundle_version != SUPPORTED_BUNDLE_VERSION {
        return Err(CiteTrackError::Parse(format!(
            "unsupported bundle_version {} (this build only imports version {SUPPORTED_BUNDLE_VERSION})",
            bundle.bundle_version
        )));
    }

    db.with_transaction(|tx| {
        let mut summary = ImportSummary {
            profiles_merged: 0,
            snapshots_merged: 0,
            papers_merged: 0,
            groups_merged: 0,
        };

        for rec in &bundle.profiles {
            import_profile_record(tx, rec)?;
            summary.profiles_merged += 1;
            summary.snapshots_merged += if rec.snapshots.is_empty() && !rec.papers.is_empty() {
                1
            } else {
                rec.snapshots.len()
            };
            summary.papers_merged += rec.papers.len();
        }

        for g in &bundle.groups {
            import_group(tx, g)?;
            summary.groups_merged += 1;
        }

        Ok(summary)
    })
}

/// Merges one profile record (profile + snapshots + papers + history + citing
/// works) inside an import transaction.
fn import_profile_record(tx: &Connection, rec: &ProfileExportRecord) -> Result<()> {
    import_profile_row(tx, &rec.profile)?;

    if rec.snapshots.is_empty() && !rec.papers.is_empty() {
        // Legacy bundle with papers but no snapshots: synthesize today's snapshot.
        let synth = Snapshot {
            id: 0,
            profile_id: rec.profile.id.clone(),
            captured_date: Utc::now().format("%Y-%m-%d").to_string(),
            captured_at: Utc::now().to_rfc3339(),
            is_year_snapshot: false,
            total_citations: rec.papers.iter().map(|p| p.citation_count).sum(),
            total_citations_5y: 0,
            h_index: crate::db::compute_h_index_from_counts(
                &rec.papers
                    .iter()
                    .map(|p| p.citation_count)
                    .collect::<Vec<_>>(),
            ),
            h_index_5y: 0,
            i10_index: rec.papers.iter().filter(|p| p.citation_count >= 10).count() as i64,
            i10_index_5y: 0,
            yearly_counts: Default::default(),
        };
        import_snapshot_and_papers(tx, &synth, &rec.papers, &[])?;
    } else {
        for snap in &rec.snapshots {
            import_snapshot_and_papers(tx, snap, &rec.papers, &rec.paper_history)?;
        }
    }

    for cw in &rec.citing_works {
        import_citing_work(tx, cw)?;
    }
    Ok(())
}

/// Upserts a profile row inside an import transaction (mirrors Database::upsert_profile).
fn import_profile_row(tx: &Connection, profile: &Profile) -> Result<()> {
    let existing_count: i64 = tx.query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))?;
    let make_primary = profile.is_primary || existing_count == 0;
    if make_primary {
        tx.execute(
            "UPDATE profiles SET is_primary = 0 WHERE id != ?1",
            params![profile.id],
        )?;
    }
    tx.execute(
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

fn import_group(tx: &Connection, group: &ProfileGroup) -> Result<()> {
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
    Ok(())
}

/// In-transaction equivalent of Database::record_snapshot_and_papers, with one
/// crucial difference: per-paper historical counts are restored *verbatim* from
/// the exported `paper_history` rows instead of being recomputed from the
/// current paper list (which would stamp today's counts into every snapshot).
fn import_snapshot_and_papers(
    tx: &Connection,
    snapshot: &Snapshot,
    incoming_papers: &[Paper],
    paper_history: &[PaperHistoryEntry],
) -> Result<()> {
    let yearly_json = serde_json::to_string(&snapshot.yearly_counts)?;
    tx.execute(
        "INSERT INTO snapshots (
                profile_id, captured_date, captured_at, is_year_snapshot,
                total_citations, total_citations_5y, h_index, h_index_5y,
                i10_index, i10_index_5y, yearly_counts_json
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(profile_id, captured_date, is_year_snapshot) DO UPDATE SET
                captured_at = excluded.captured_at,
                total_citations = excluded.total_citations,
                total_citations_5y = excluded.total_citations_5y,
                h_index = excluded.h_index,
                h_index_5y = excluded.h_index_5y,
                i10_index = excluded.i10_index,
                i10_index_5y = excluded.i10_index_5y,
                yearly_counts_json = excluded.yearly_counts_json",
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

    // Papers: upsert each row (starred state is preserved by the ON CONFLICT rule).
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
    }

    // Historical per-paper rows. When the bundle carries history for this
    // snapshot, restore it verbatim; otherwise (legacy bundles) fall back to
    // the incoming paper list so time-machine views still have data.
    let history_for_snap: Vec<&PaperHistoryEntry> = paper_history
        .iter()
        .filter(|h| h.snapshot_id == snapshot.id)
        .collect();

    if !history_for_snap.is_empty() && snapshot.id != 0 {
        for h in history_for_snap {
            tx.execute(
                "INSERT INTO paper_history (snapshot_id, paper_id, citation_count, delta)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(snapshot_id, paper_id) DO UPDATE SET
                        citation_count = excluded.citation_count,
                        delta = excluded.delta",
                params![snap_id, h.paper_id, h.citation_count, h.delta],
            )?;
        }
    } else {
        for paper in incoming_papers {
            let known_delta = paper_history
                .iter()
                .find(|h| h.paper_id == paper.id)
                .map(|h| h.delta)
                .unwrap_or(0);
            tx.execute(
                "INSERT INTO paper_history (snapshot_id, paper_id, citation_count, delta)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(snapshot_id, paper_id) DO UPDATE SET
                        citation_count = excluded.citation_count,
                        delta = excluded.delta",
                params![snap_id, paper.id, paper.citation_count, known_delta],
            )?;
        }
    }

    tx.execute(
        "UPDATE profiles SET last_synced_at = ?1 WHERE id = ?2",
        params![snapshot.captured_at, snapshot.profile_id],
    )?;
    Ok(())
}

fn import_citing_work(tx: &Connection, work: &CitingWork) -> Result<()> {
    let authors_json = serde_json::to_string(&work.authors)?;
    let intents_json = serde_json::to_string(&work.intents)?;
    let institutions_json = serde_json::to_string(&work.institutions)?;
    tx.execute(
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
    Ok(())
}

pub fn write_rolling_backup<P: AsRef<Path>>(db: &Database, backup_dir: P) -> Result<PathBuf> {
    let dir = backup_dir.as_ref();
    std::fs::create_dir_all(dir)?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let file_path = dir.join(format!("citetrack-backup-{stamp}.json"));
    let json = export_json_string(db)?;
    std::fs::write(&file_path, json)?;

    // Keep most recent 14 backups
    let mut backups: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|d| d.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.starts_with("citetrack-backup-") && s.ends_with(".json"))
                .unwrap_or(false)
        })
        .collect();
    backups.sort();
    if backups.len() > 14 {
        let remove_count = backups.len() - 14;
        for old in backups.into_iter().take(remove_count) {
            let _ = std::fs::remove_file(old);
        }
    }

    Ok(file_path)
}

pub fn generate_latex_cv_macros(db: &Database, profile_id: &str) -> Result<String> {
    let profile = db
        .get_profile(profile_id)?
        .ok_or_else(|| CiteTrackError::ProfileNotFound(profile_id.to_string()))?;
    let snap = db
        .latest_snapshot(profile_id)?
        .ok_or_else(|| CiteTrackError::Parse("No snapshot recorded yet".to_string()))?;
    let today = Utc::now().date_naive();
    let analytics = build_profile_analytics(db, profile_id, today)?;
    let papers = db.list_papers(profile_id)?;

    // display_name is user-controlled free text interpolated into a .tex file:
    // neutralize LaTeX special characters and newlines to keep the file valid.
    let safe_name = escape_latex_text(&profile.display_name);

    Ok(format!(
        "% Auto-generated by CiteTrack on {} for {}\n\
         \\newcommand{{\\CiteTrackUpdated}}{{{}}}\n\
         \\newcommand{{\\TotalCitations}}{{{}}}\n\
         \\newcommand{{\\TotalCitationsRaw}}{{{}}}\n\
         \\newcommand{{\\IndependentCitations}}{{{}}}\n\
         \\newcommand{{\\IndependentRatioPct}}{{{:.1}\\%}}\n\
         \\newcommand{{\\InfluentialCitations}}{{{}}}\n\
         \\newcommand{{\\HIndex}}{{{}}}\n\
         \\newcommand{{\\ITenIndex}}{{{}}}\n\
         \\newcommand{{\\TrackedPublications}}{{{}}}\n",
        snap.captured_date,
        safe_name,
        snap.captured_date,
        format_int_thousands(snap.total_citations),
        snap.total_citations,
        format_int_thousands(analytics.independent_citations),
        analytics.independent_ratio_pct,
        analytics.influential_citations,
        snap.h_index,
        snap.i10_index,
        papers.len(),
    ))
}

/// Escapes LaTeX-special characters in plain text destined for a .tex file.
/// Newlines are flattened to spaces (a raw \n inside \newcommand braces breaks
/// many LaTeX engines and \n macros are rarely intended).
fn escape_latex_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '\\' => out.push_str("\\textbackslash{}"),
            '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '%' | '&' | '$' | '#' | '_' => {
                out.push('\\');
                out.push(c);
            }
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '\n' | '\r' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

pub fn generate_markdown_tenure_report(db: &Database, profile_id: &str) -> Result<String> {
    let profile = db
        .get_profile(profile_id)?
        .ok_or_else(|| CiteTrackError::ProfileNotFound(profile_id.to_string()))?;
    let snap = db
        .latest_snapshot(profile_id)?
        .ok_or_else(|| CiteTrackError::Parse("No snapshot recorded yet".to_string()))?;
    let today = Utc::now().date_naive();
    let analytics = build_profile_analytics(db, profile_id, today)?;
    let papers = db.list_papers(profile_id)?;

    let mut md = format!(
        "# Citation & Scholarly Impact Dossier — {}\n\n\
         - **Affiliation**: {}\n\
         - **Snapshot Date**: {}\n\
         - **Total Citations**: **{}** (30-day velocity: `{:+}`)\n\
         - **Net Independent Citations (Excl. Co-Author Self-Citations)**: **{}** (`{:.1}%`)\n\
         - **h-index**: **{}** · **i10-index**: **{}**\n\
         - **Influential Citations (Semantic Scholar)**: **{}**\n\n\
         ## Top Research Themes by Momentum\n\n\
         | Research Topic | Total Citations | 30d Growth | Portfolio Share |\n\
         | :--- | ---: | ---: | ---: |\n",
        profile.display_name,
        if profile.affiliation.is_empty() {
            "N/A"
        } else {
            &profile.affiliation
        },
        snap.captured_date,
        format_int_thousands(snap.total_citations),
        analytics.delta_30d,
        format_int_thousands(analytics.independent_citations),
        analytics.independent_ratio_pct,
        snap.h_index,
        snap.i10_index,
        analytics.influential_citations,
    );

    for t in analytics.topic_momentum.iter().take(6) {
        md.push_str(&format!(
            "| {} | {} | {:+} | {:.1}% |\n",
            t.topic,
            format_int_thousands(t.total_citations),
            t.delta_30d,
            t.share_pct
        ));
    }

    md.push_str("\n## Most Cited Publications\n\n");
    for (idx, p) in papers.iter().take(10).enumerate() {
        md.push_str(&format!(
            "{}. **{}** ({}) — **{}** citations\n",
            idx + 1,
            p.title,
            p.pub_year
                .map(|y| y.to_string())
                .unwrap_or_else(|| "n.d.".to_string()),
            format_int_thousands(p.citation_count)
        ));
    }

    if !analytics.top_institutions.is_empty() {
        md.push_str("\n## Notable Citing Institutions\n\n");
        for inst in analytics.top_institutions.iter().take(8) {
            let cc = inst
                .country
                .as_deref()
                .map(|c| format!(" ({c})"))
                .unwrap_or_default();
            md.push_str(&format!(
                "- {}{}: {} citing work(s)\n",
                inst.institution, cc, inst.citing_works_count
            ));
        }
    }

    Ok(md)
}
