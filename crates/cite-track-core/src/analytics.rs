use crate::db::{compute_h_index_from_counts, Database};
use crate::error::Result;
use crate::models::{
    CitationAnalytics, CountryImpact, HIndexCandidatePaper, HIndexMilestonePlan, InstitutionImpact,
    IntentBreakdown, Paper, TopicMomentum,
};
use chrono::NaiveDate;
use std::collections::HashMap;

pub fn compute_h_index_milestone_plan(
    papers: &[Paper],
    explicit_h_index: Option<i64>,
) -> HIndexMilestonePlan {
    let mut sorted: Vec<&Paper> = papers.iter().collect();
    sorted.sort_by(|a, b| {
        b.citation_count
            .cmp(&a.citation_count)
            .then_with(|| a.title.cmp(&b.title))
    });

    let counts: Vec<i64> = sorted.iter().map(|p| p.citation_count).collect();
    let current_h = explicit_h_index.unwrap_or_else(|| compute_h_index_from_counts(&counts));
    let target = current_h + 1;

    let visible_already = sorted.iter().filter(|p| p.citation_count >= target).count();
    let target_usize = target.max(1) as usize;
    let is_partial_bibliography = !sorted.is_empty() && sorted.len() < (current_h.max(0) as usize);

    if is_partial_bibliography {
        // When only a top/partial slice of a large Scholar profile is cached locally
        // (e.g., h=19 reported by Scholar header while 5 flagship/boundary papers are loaded),
        // highlight the closest visible Hirsch-boundary candidates below `target`.
        let mut closest = Vec::new();
        for (idx, p) in sorted
            .iter()
            .enumerate()
            .filter(|(_, p)| p.citation_count < target)
            .take(3)
        {
            closest.push(HIndexCandidatePaper {
                paper_id: p.id.clone(),
                title: p.title.clone(),
                current_citations: p.citation_count,
                needed_for_target: (target - p.citation_count).max(1),
                rank: idx + 1,
            });
        }
        let min_cites_needed = closest.first().map(|c| c.needed_for_target).unwrap_or(1);
        let summary_line = if let Some(first) = closest.first() {
            let short_title = truncate_str(&first.title, 28);
            format!(
                "+{} cite{} on \"{}\" to reach h{}",
                first.needed_for_target,
                if first.needed_for_target == 1 {
                    ""
                } else {
                    "s"
                },
                short_title,
                target
            )
        } else {
            format!("+1 cite on boundary paper to reach h{}", target)
        };
        return HIndexMilestonePlan {
            current_h_index: current_h,
            target_h_index: target,
            papers_already_meeting_target: target_usize.saturating_sub(1),
            additional_papers_needed: 1,
            minimum_total_citations_needed: min_cites_needed,
            summary_line,
            closest_papers: closest,
        };
    }

    let already = visible_already;
    let additional_needed = target_usize.saturating_sub(already);

    let mut min_cites_needed = 0i64;
    let mut closest = Vec::new();

    for idx in already..(already + additional_needed) {
        if let Some(p) = sorted.get(idx) {
            let deficit = (target - p.citation_count).max(1);
            min_cites_needed += deficit;
            closest.push(HIndexCandidatePaper {
                paper_id: p.id.clone(),
                title: p.title.clone(),
                current_citations: p.citation_count,
                needed_for_target: deficit,
                rank: idx + 1,
            });
        } else {
            // Fewer published papers than target h+1
            min_cites_needed += target;
        }
    }

    // Also include up to 2 runner-up papers right behind the cutoff so researchers see alternatives
    for idx in (already + additional_needed)..sorted.len().min(already + additional_needed + 2) {
        if let Some(p) = sorted.get(idx) {
            let deficit = (target - p.citation_count).max(1);
            closest.push(HIndexCandidatePaper {
                paper_id: p.id.clone(),
                title: p.title.clone(),
                current_citations: p.citation_count,
                needed_for_target: deficit,
                rank: idx + 1,
            });
        }
    }

    let summary_line = if sorted.len() < target_usize {
        format!(
            "Need {} new paper(s) + {} citations to reach h{}",
            target_usize - sorted.len(),
            min_cites_needed,
            target
        )
    } else if let Some(first) = closest.first() {
        let short_title = truncate_str(&first.title, 28);
        if additional_needed == 1 {
            format!(
                "+{} cite{} on \"{}\" to reach h{}",
                first.needed_for_target,
                if first.needed_for_target == 1 {
                    ""
                } else {
                    "s"
                },
                short_title,
                target
            )
        } else {
            format!(
                "+{} cites across {} papers to reach h{} (next: \"{}\")",
                min_cites_needed, additional_needed, target, short_title
            )
        }
    } else {
        format!("Ready to advance to h{}", target)
    };

    HIndexMilestonePlan {
        current_h_index: current_h,
        target_h_index: target,
        papers_already_meeting_target: already,
        additional_papers_needed: additional_needed,
        minimum_total_citations_needed: min_cites_needed,
        summary_line,
        closest_papers: closest,
    }
}

pub fn build_profile_analytics(
    db: &Database,
    profile_id: &str,
    reference_date: NaiveDate,
) -> Result<CitationAnalytics> {
    let papers = db.list_papers(profile_id)?;
    let latest_snap = db.latest_snapshot(profile_id)?;
    let citing_works = db.list_citing_works_for_profile(profile_id)?;

    let delta_7d = db.compute_profile_delta_days(profile_id, 7, reference_date)?;
    let delta_30d = db.compute_profile_delta_days(profile_id, 30, reference_date)?;
    let delta_90d = db.compute_profile_delta_days(profile_id, 90, reference_date)?;
    let (_, delta_30d_baseline) =
        db.compute_profile_delta_days_with_baseline(profile_id, 30, reference_date)?;
    let delta_label = crate::widget_bridge::delta_label_from_baseline(delta_30d_baseline);
    let (_, delta_90d_baseline) =
        db.compute_profile_delta_days_with_baseline(profile_id, 90, reference_date)?;
    let delta_label_90d = crate::widget_bridge::delta_label_from_baseline(delta_90d_baseline);

    let paper_deltas_30d = db.compute_paper_deltas_since(profile_id, 30, reference_date)?;
    let paper_deltas_90d = db.compute_paper_deltas_since(profile_id, 90, reference_date)?;

    let total_citations = latest_snap
        .as_ref()
        .map(|s| s.total_citations)
        .unwrap_or_else(|| papers.iter().map(|p| p.citation_count).sum());

    let explicit_h = latest_snap.as_ref().map(|s| s.h_index);
    let h_index_plan = compute_h_index_milestone_plan(&papers, explicit_h);

    let sum_self: i64 = papers.iter().map(|p| p.self_citations).sum();
    let self_citations = sum_self.min(total_citations);
    let independent_citations = (total_citations - self_citations).max(0);
    let independent_ratio_pct = if total_citations > 0 {
        ((independent_citations as f64 / total_citations as f64) * 1000.0).round() / 10.0
    } else {
        100.0
    };

    let paper_influential_sum: i64 = papers.iter().map(|p| p.influential_citations).sum();
    let cw_influential_count = citing_works.iter().filter(|c| c.is_influential).count() as i64;
    let influential_citations = paper_influential_sum.max(cw_influential_count);

    // Topic Momentum aggregation
    struct TopicAgg {
        total: i64,
        d30: i64,
        d90: i64,
        paper_count: usize,
        best_paper: (String, i64),
    }
    let mut topic_map: HashMap<String, TopicAgg> = HashMap::new();
    let mut all_topic_citations = 0i64;

    for p in &papers {
        let d30 = paper_deltas_30d.get(&p.id).copied().unwrap_or(0);
        let d90 = paper_deltas_90d.get(&p.id).copied().unwrap_or(0);
        for t in &p.topics {
            all_topic_citations += p.citation_count.max(1);
            let entry = topic_map.entry(t.name.clone()).or_insert_with(|| TopicAgg {
                total: 0,
                d30: 0,
                d90: 0,
                paper_count: 0,
                best_paper: (p.title.clone(), p.citation_count),
            });
            entry.total += p.citation_count;
            entry.d30 += d30;
            entry.d90 += d90;
            entry.paper_count += 1;
            if p.citation_count > entry.best_paper.1 {
                entry.best_paper = (p.title.clone(), p.citation_count);
            }
        }
    }

    let denom = all_topic_citations.max(1) as f64;
    let mut topic_momentum: Vec<TopicMomentum> = topic_map
        .into_iter()
        .map(|(topic, agg)| {
            let share_pct = ((agg.total.max(0) as f64 / denom) * 1000.0).round() / 10.0;
            let momentum_score =
                (agg.d30 as f64 * 5.0) + (agg.d90 as f64 * 1.5) + (agg.total as f64 * 0.15);
            TopicMomentum {
                topic,
                total_citations: agg.total,
                delta_30d: agg.d30,
                delta_90d: agg.d90,
                paper_count: agg.paper_count,
                share_pct,
                momentum_score,
                top_paper_title: agg.best_paper.0,
            }
        })
        .collect();

    topic_momentum.sort_by(|a, b| {
        b.momentum_score
            .partial_cmp(&a.momentum_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.total_citations.cmp(&a.total_citations))
    });

    // Citation Intents & Institutions
    let mut intents = IntentBreakdown::default();
    let mut inst_counts: HashMap<String, (Option<String>, usize)> = HashMap::new();
    let mut country_counts: HashMap<String, usize> = HashMap::new();
    let mut venue_counts: HashMap<String, usize> = HashMap::new();

    for cw in &citing_works {
        if cw.is_influential {
            intents.influential_count += 1;
        }
        if cw.intents.is_empty() {
            intents.uncategorized += 1;
        } else {
            for intent in &cw.intents {
                match intent.as_str() {
                    "methodology" => intents.methodology += 1,
                    "extends" => intents.extends += 1,
                    "background" => intents.background += 1,
                    _ => intents.uncategorized += 1,
                }
            }
        }
        if !cw.venue.trim().is_empty() {
            *venue_counts.entry(cw.venue.trim().to_string()).or_insert(0) += 1;
        }
        if !cw.is_self_citation {
            for inst in &cw.institutions {
                let entry = inst_counts
                    .entry(inst.name.clone())
                    .or_insert_with(|| (inst.country.clone(), 0));
                entry.1 += 1;
                if let Some(cc) = &inst.country {
                    *country_counts.entry(cc.clone()).or_insert(0) += 1;
                }
            }
        }
    }

    let mut top_institutions: Vec<InstitutionImpact> = inst_counts
        .into_iter()
        .map(
            |(institution, (country, citing_works_count))| InstitutionImpact {
                institution,
                country,
                citing_works_count,
            },
        )
        .collect();
    top_institutions.sort_by(|a, b| {
        b.citing_works_count
            .cmp(&a.citing_works_count)
            .then_with(|| a.institution.cmp(&b.institution))
    });
    top_institutions.truncate(10);

    let mut top_countries: Vec<CountryImpact> = country_counts
        .into_iter()
        .map(|(country, citing_works_count)| CountryImpact {
            country,
            citing_works_count,
        })
        .collect();
    top_countries.sort_by(|a, b| {
        b.citing_works_count
            .cmp(&a.citing_works_count)
            .then_with(|| a.country.cmp(&b.country))
    });
    top_countries.truncate(10);

    let mut top_venues: Vec<(String, usize)> = venue_counts.into_iter().collect();
    top_venues.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top_venues.truncate(8);

    Ok(CitationAnalytics {
        profile_id: profile_id.to_string(),
        total_citations,
        independent_citations,
        self_citations,
        independent_ratio_pct,
        influential_citations,
        delta_7d,
        delta_30d,
        delta_90d,
        delta_label,
        delta_label_90d,
        yearly_counts: latest_snap.map(|s| s.yearly_counts).unwrap_or_default(),
        h_index_plan,
        topic_momentum,
        intent_breakdown: intents,
        top_institutions,
        top_countries,
        top_venues,
    })
}

pub fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let prefix: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

pub fn format_int_thousands(val: i64) -> String {
    let neg = val < 0;
    let digits = val.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
