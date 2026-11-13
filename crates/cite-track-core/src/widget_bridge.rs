use crate::analytics::{build_profile_analytics, format_int_thousands, truncate_str};
use crate::db::Database;
use crate::error::Result;
use crate::models::{MenuBarFormat, WidgetPaperItem, WidgetSnapshot, WidgetYearBar};
use chrono::{NaiveDate, Utc};
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_delta_baseline_annotates_the_actual_window() {
        assert_eq!(
            format_menu_bar_label(MenuBarFormat::TotalAndDelta, 414, 1, 11, Some(5)),
            "414 +1·5d"
        );
    }

    #[test]
    fn full_30d_baseline_stays_clean() {
        assert_eq!(
            format_menu_bar_label(MenuBarFormat::TotalAndDelta, 414, 1, 11, Some(30)),
            "414 +1"
        );
        // Older-than-30 baselines are capped: still a true 30d+ delta.
        assert_eq!(
            format_menu_bar_label(MenuBarFormat::TotalAndDelta, 414, 1, 11, Some(45)),
            "414 +1"
        );
    }

    #[test]
    fn delta_only_format_annotates_short_windows() {
        assert_eq!(
            format_menu_bar_label(MenuBarFormat::DeltaOnly, 414, 1, 11, Some(2)),
            "+1·2d"
        );
    }

    #[test]
    fn zero_delta_never_annotates() {
        assert_eq!(
            format_menu_bar_label(MenuBarFormat::TotalAndDelta, 414, 0, 11, Some(2)),
            "414"
        );
    }

    #[test]
    fn widget_snapshot_menu_bar_text_annotates_young_history() {
        let db = Database::open_in_memory().unwrap();
        let profile = crate::models::Profile {
            id: "WIN1".to_string(),
            display_name: "Window Tester".to_string(),
            affiliation: String::new(),
            avatar_url: None,
            scholar_url: "https://scholar.google.com/citations?user=WIN1".to_string(),
            openalex_author_id: None,
            s2_author_id: None,
            orcid: None,
            is_primary: true,
            created_at: "2026-11-01T00:00:00+00:00".to_string(),
            last_synced_at: None,
        };
        db.upsert_profile(&profile).unwrap();
        let ref_date = NaiveDate::from_ymd_opt(2026, 11, 13).unwrap();
        let mk = |date: &str, total: i64| crate::models::Snapshot {
            id: 0,
            profile_id: "WIN1".to_string(),
            captured_date: date.to_string(),
            captured_at: format!("{date}T12:00:00+00:00"),
            is_year_snapshot: false,
            total_citations: total,
            total_citations_5y: total,
            h_index: 5,
            h_index_5y: 5,
            i10_index: 1,
            i10_index_5y: 1,
            yearly_counts: Default::default(),
        };
        db.record_snapshot_and_papers(&mk("2026-11-08", 400), &[]).unwrap();
        db.record_snapshot_and_papers(&mk("2026-11-13", 414), &[]).unwrap();

        let snap = build_widget_snapshot(&db, ref_date).unwrap();
        // Baseline is 5 days old: the +14 must be labeled, not implied 30d.
        assert_eq!(snap.menu_bar_text, "414 +14·5d");
    }
}

/// Menu bar label. `delta_window_days` is the age of the delta's baseline
/// snapshot: when history does not yet span 30 days, the delta is suffixed
/// with the actual window (`+1·5d`) so the number is honest instead of
/// implying "gained in 30 days" or "gained today". Pass `None` to never
/// annotate (treated as a full 30-day window).
pub fn format_menu_bar_label(
    format: MenuBarFormat,
    total_citations: i64,
    delta: i64,
    h_index: i64,
    delta_window_days: Option<i64>,
) -> String {
    let total_str = format_int_thousands(total_citations);
    // Only annotate while the baseline is younger than the nominal 30-day
    // window; a delta backed by a true 30-day baseline stays unannotated.
    let window_suffix = match delta_window_days {
        Some(days) if days < 30 && days > 0 => format!("·{days}d"),
        _ => String::new(),
    };
    match format {
        MenuBarFormat::TotalAndDelta => {
            if delta > 0 {
                format!("{total_str} +{delta}{window_suffix}")
            } else if delta < 0 {
                format!("{total_str} {delta}{window_suffix}")
            } else {
                total_str
            }
        }
        MenuBarFormat::TotalAndHIndex => format!("{total_str} · h{h_index}"),
        MenuBarFormat::TotalOnly => total_str,
        MenuBarFormat::DeltaOnly => {
            if delta > 0 {
                format!("+{delta}{window_suffix}")
            } else {
                "0".to_string()
            }
        }
        MenuBarFormat::MinimalIconUntilChange => {
            if delta > 0 {
                format!("+{delta}")
            } else {
                String::new()
            }
        }
    }
}

/// Age (in days) of the oldest daily snapshot across `profile_ids`, clamped
/// to at least 1 and capped at 30 (>= 30 means a true 30-day baseline exists).
/// `None` when no snapshots exist yet (treated as full window, no annotation).
pub fn delta_baseline_age_days(
    db: &Database,
    profile_ids: &[String],
    reference_date: NaiveDate,
) -> Option<i64> {
    let mut min_date: Option<NaiveDate> = None;
    for pid in profile_ids {
        for s in db.list_snapshots(pid).unwrap_or_default() {
            if s.is_year_snapshot {
                continue;
            }
            if let Ok(d) = NaiveDate::parse_from_str(&s.captured_date, "%Y-%m-%d") {
                min_date = Some(min_date.map_or(d, |m: NaiveDate| m.min(d)));
            }
        }
    }
    min_date.map(|d| (reference_date - d).num_days().clamp(1, 30))
}

pub fn build_widget_snapshot(db: &Database, reference_date: NaiveDate) -> Result<WidgetSnapshot> {
    let settings = db.get_settings()?;
    let profiles = db.list_profiles()?;
    let groups = db.list_group_summaries(reference_date)?;

    // Check if active_target_id selects a Lab Group ("group:<id>")
    if let Some(target) = &settings.active_target_id {
        if let Some(gid) = target.strip_prefix("group:") {
            if let Some(gs) = groups.iter().find(|g| g.group.id == gid) {
                // Compute honest group aggregates: delta_7d is the sum of each
                // member's real 7-day delta, and current-year citations is the
                // sum of members' latest yearly counts (not a 30d delta).
                let mut delta_7d = 0i64;
                let mut current_year_citations = 0i64;
                let mut latest_year_label = reference_date.format("%Y").to_string();
                for pid in &gs.group.member_profile_ids {
                    delta_7d += db.compute_profile_delta_days(pid, 7, reference_date)?;
                    if let Some(snap) = db.latest_snapshot(pid)? {
                        if let Some((label, count)) =
                            snap.yearly_counts.iter().max_by_key(|(y, _)| y.as_str())
                        {
                            latest_year_label = label.clone();
                            current_year_citations += count;
                        }
                    }
                }
                let formatted_total = format_int_thousands(gs.total_citations);
                let formatted_delta = if gs.delta_30d >= 0 {
                    format!("+{}", format_int_thousands(gs.delta_30d))
                } else {
                    format_int_thousands(gs.delta_30d)
                };
                let menu_bar_text = format_menu_bar_label(
                    settings.menu_bar_format,
                    gs.total_citations,
                    gs.delta_30d,
                    gs.combined_h_index,
                    delta_baseline_age_days(db, &gs.group.member_profile_ids, reference_date),
                );
                return Ok(WidgetSnapshot {
                    schema_version: 1,
                    generated_at: Utc::now().to_rfc3339(),
                    target_id: target.clone(),
                    display_name: gs.group.name.clone(),
                    subtitle: format!(
                        "{} scholars · {} papers",
                        gs.member_count, gs.unique_papers_count
                    ),
                    scholar_url: String::new(),
                    menu_bar_text,
                    total_citations: gs.total_citations,
                    total_citations_5y: gs.total_citations,
                    formatted_total,
                    delta_7d,
                    delta_30d: gs.delta_30d,
                    formatted_delta,
                    h_index: gs.combined_h_index,
                    h_index_5y: gs.combined_h_index,
                    i10_index: 0,
                    i10_index_5y: 0,
                    independent_ratio_pct: 100.0,
                    current_year_label: latest_year_label,
                    current_year_citations,
                    yearly_counts: Vec::new(),
                    sparkline_points: vec![0.4, 0.5, 0.6, 0.75, 0.85, 1.0],
                    sparkline_labels: Vec::new(),
                    h_index_road_line: format!("Combined group h-index {}", gs.combined_h_index),
                    rising_topic: None,
                    notable_headline: format!(
                        "{:+} group citations in the last 30 days",
                        gs.delta_30d
                    ),
                    highlighted_papers: Vec::new(),
                    widget_preset: settings.widget_preset,
                });
            }
        }
    }

    let selected_profile = settings
        .active_target_id
        .as_ref()
        .and_then(|id| profiles.iter().find(|p| &p.id == id))
        .or_else(|| profiles.iter().find(|p| p.is_primary))
        .or_else(|| profiles.first());

    let Some(profile) = selected_profile else {
        return Ok(WidgetSnapshot {
            schema_version: 1,
            generated_at: Utc::now().to_rfc3339(),
            target_id: "unconfigured".to_string(),
            display_name: "CiteTrack".to_string(),
            subtitle: "Add a Google Scholar profile to start".to_string(),
            scholar_url: String::new(),
            menu_bar_text: "CiteTrack".to_string(),
            total_citations: 0,
            total_citations_5y: 0,
            formatted_total: "0".to_string(),
            delta_7d: 0,
            delta_30d: 0,
            formatted_delta: "+0".to_string(),
            h_index: 0,
            h_index_5y: 0,
            i10_index: 0,
            i10_index_5y: 0,
            independent_ratio_pct: 100.0,
            current_year_label: reference_date.format("%Y").to_string(),
            current_year_citations: 0,
            yearly_counts: Vec::new(),
            sparkline_points: vec![0.0, 0.0, 0.0, 0.0],
            sparkline_labels: Vec::new(),
            h_index_road_line: "Paste your Google Scholar URL in Studio".to_string(),
            rising_topic: None,
            notable_headline: "Waiting for first profile sync".to_string(),
            highlighted_papers: Vec::new(),
            widget_preset: settings.widget_preset,
        });
    };

    let snap = db.latest_snapshot(&profile.id)?;
    let analytics = build_profile_analytics(db, &profile.id, reference_date)?;
    let papers = db.list_papers(&profile.id)?;
    let events = db.list_notable_events(&profile.id, 3)?;

    let total = snap.as_ref().map(|s| s.total_citations).unwrap_or(0);
    let total_5y = snap.as_ref().map(|s| s.total_citations_5y).unwrap_or(0);
    let h_idx = snap.as_ref().map(|s| s.h_index).unwrap_or(0);
    let h_idx_5y = snap.as_ref().map(|s| s.h_index_5y).unwrap_or(0);
    let i10_idx = snap.as_ref().map(|s| s.i10_index).unwrap_or(0);
    let i10_idx_5y = snap.as_ref().map(|s| s.i10_index_5y).unwrap_or(0);

    let yearly_counts: Vec<WidgetYearBar> = if let Some(s) = &snap {
        let tail: Vec<_> = s.yearly_counts.iter().rev().take(6).collect();
        tail.into_iter()
            .rev()
            .map(|(y, &c)| WidgetYearBar {
                year: y.clone(),
                count: c,
            })
            .collect()
    } else {
        Vec::new()
    };
    let (current_year_label, current_year_citations) = yearly_counts
        .last()
        .map(|b| (b.year.clone(), b.count))
        .unwrap_or_else(|| (reference_date.format("%Y").to_string(), 0));

    let formatted_total = format_int_thousands(total);
    let formatted_delta = if analytics.delta_30d >= 0 {
        format!("+{}", format_int_thousands(analytics.delta_30d))
    } else {
        format_int_thousands(analytics.delta_30d)
    };
    // Build normalized 8-12 point sparkline from historical snapshots or yearly histogram
    let history = db.list_snapshots(&profile.id)?;
    let daily_hist: Vec<_> = history
        .into_iter()
        .filter(|s| !s.is_year_snapshot)
        .collect();
    let (raw_series, labels): (Vec<i64>, Vec<String>) = if daily_hist.len() >= 3 {
        let tail: Vec<_> = daily_hist.into_iter().rev().take(12).collect();
        let ordered: Vec<_> = tail.into_iter().rev().collect();
        (
            ordered.iter().map(|s| s.total_citations).collect(),
            ordered.iter().map(|s| s.captured_date.clone()).collect(),
        )
    } else if let Some(s) = &snap {
        let tail: Vec<_> = s.yearly_counts.iter().rev().take(8).collect();
        let ordered: Vec<_> = tail.into_iter().rev().collect();
        (
            ordered.iter().map(|(_, v)| **v).collect(),
            ordered.iter().map(|(k, _)| (*k).clone()).collect(),
        )
    } else {
        (vec![0, 0, 0, 0], Vec::new())
    };

    let sparkline_points = normalize_sparkline(&raw_series);

    let rising_topic = analytics.topic_momentum.first().map(|t| {
        if t.delta_30d > 0 {
            format!("{} (+{})", t.topic, t.delta_30d)
        } else {
            t.topic.clone()
        }
    });

    let notable_headline = if let Some(ev) = events.first() {
        ev.title.clone()
    } else if let Some(cited_p) = papers.iter().find(|p| p.recent_delta > 0) {
        format!(
            "↑ +{} on \"{}\"",
            cited_p.recent_delta,
            truncate_str(&cited_p.title, 34)
        )
    } else {
        analytics.h_index_plan.summary_line.clone()
    };

    // Prioritize starred papers first, then recently cited, then top cited
    let mut highlighted: Vec<&crate::models::Paper> =
        papers.iter().filter(|p| p.is_starred).collect();
    for p in papers
        .iter()
        .filter(|p| !p.is_starred && p.recent_delta > 0)
    {
        if highlighted.len() < 4 {
            highlighted.push(p);
        }
    }
    for p in papers
        .iter()
        .filter(|p| !p.is_starred && p.recent_delta == 0)
    {
        if highlighted.len() < 4 {
            highlighted.push(p);
        }
    }

    let highlighted_papers = highlighted
        .into_iter()
        .take(4)
        .map(|p| WidgetPaperItem {
            id: p.id.clone(),
            title: truncate_str(&p.title, 48),
            citations: p.citation_count,
            delta: p.recent_delta,
            is_starred: p.is_starred,
        })
        .collect();

    let menu_bar_text = format_menu_bar_label(
        settings.menu_bar_format,
        total,
        analytics.delta_30d,
        h_idx,
        delta_baseline_age_days(db, std::slice::from_ref(&profile.id), reference_date),
    );

    Ok(WidgetSnapshot {
        schema_version: 1,
        generated_at: Utc::now().to_rfc3339(),
        target_id: profile.id.clone(),
        display_name: profile.display_name.clone(),
        subtitle: if profile.affiliation.is_empty() {
            "Google Scholar".to_string()
        } else {
            truncate_str(&profile.affiliation, 42)
        },
        scholar_url: profile.scholar_url.clone(),
        menu_bar_text,
        total_citations: total,
        total_citations_5y: total_5y,
        formatted_total,
        delta_7d: analytics.delta_7d,
        delta_30d: analytics.delta_30d,
        formatted_delta,
        h_index: h_idx,
        h_index_5y: h_idx_5y,
        i10_index: i10_idx,
        i10_index_5y: i10_idx_5y,
        independent_ratio_pct: analytics.independent_ratio_pct,
        current_year_label,
        current_year_citations,
        yearly_counts,
        sparkline_points,
        sparkline_labels: labels,
        h_index_road_line: analytics.h_index_plan.summary_line,
        rising_topic,
        notable_headline,
        highlighted_papers,
        widget_preset: settings.widget_preset,
    })
}

pub fn default_widget_snapshot_path() -> PathBuf {
    Database::default_data_dir().join("widget_snapshot.json")
}

pub fn write_widget_snapshot_atomic<P: AsRef<Path>>(
    snapshot: &WidgetSnapshot,
    dest: P,
) -> Result<()> {
    let dest_path = dest.as_ref();
    if let Some(parent) = dest_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_path = dest_path.with_extension("json.tmp");
    let payload = serde_json::to_vec_pretty(snapshot)?;
    std::fs::write(&tmp_path, payload)?;
    std::fs::rename(&tmp_path, dest_path)?;
    Ok(())
}

pub fn normalize_sparkline(values: &[i64]) -> Vec<f64> {
    if values.is_empty() {
        return vec![0.2, 0.2, 0.2, 0.2];
    }
    let min_v = *values.iter().min().unwrap_or(&0);
    let max_v = *values.iter().max().unwrap_or(&0);
    if max_v == min_v {
        return vec![0.5; values.len().max(2)];
    }
    let span = (max_v - min_v) as f64;
    values
        .iter()
        .map(|&v| (((v - min_v) as f64 / span) * 1000.0).round() / 1000.0)
        .collect()
}
