use crate::analytics::{build_profile_analytics, format_int_thousands};
use crate::db::Database;
use crate::error::{CiteTrackError, Result};
use crate::models::{AppSettings, CitingWork, Paper, Profile, ProfileGroup, Snapshot};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileExportRecord {
    pub profile: Profile,
    pub snapshots: Vec<Snapshot>,
    pub papers: Vec<Paper>,
    pub citing_works: Vec<CitingWork>,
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
        records.push(ProfileExportRecord {
            profile,
            snapshots,
            papers,
            citing_works,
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
pub fn import_json_string(db: &Database, json_str: &str) -> Result<ImportSummary> {
    let bundle: PortableBundle = serde_json::from_str(json_str)?;
    let mut summary = ImportSummary {
        profiles_merged: 0,
        snapshots_merged: 0,
        papers_merged: 0,
        groups_merged: 0,
    };

    for rec in &bundle.profiles {
        db.upsert_profile(&rec.profile)?;
        summary.profiles_merged += 1;

        if rec.snapshots.is_empty() && !rec.papers.is_empty() {
            let synth = Snapshot {
                id: 0,
                profile_id: rec.profile.id.clone(),
                captured_date: Utc::now().format("%Y-%m-%d").to_string(),
                captured_at: Utc::now().to_rfc3339(),
                is_year_snapshot: false,
                total_citations: rec.papers.iter().map(|p| p.citation_count).sum(),
                total_citations_5y: 0,
                h_index: crate::db::compute_h_index_from_counts(
                    &rec.papers.iter().map(|p| p.citation_count).collect::<Vec<_>>(),
                ),
                h_index_5y: 0,
                i10_index: rec.papers.iter().filter(|p| p.citation_count >= 10).count() as i64,
                i10_index_5y: 0,
                yearly_counts: Default::default(),
            };
            db.record_snapshot_and_papers(&synth, &rec.papers)?;
            summary.snapshots_merged += 1;
        } else {
            for snap in &rec.snapshots {
                db.record_snapshot_and_papers(snap, &rec.papers)?;
                summary.snapshots_merged += 1;
            }
        }

        summary.papers_merged += rec.papers.len();
        for cw in &rec.citing_works {
            let _ = db.upsert_citing_work(cw)?;
        }
    }

    for g in &bundle.groups {
        db.upsert_group(g)?;
        summary.groups_merged += 1;
    }

    Ok(summary)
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
        profile.display_name,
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
