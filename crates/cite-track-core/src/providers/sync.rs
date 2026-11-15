use crate::db::Database;
use crate::error::{CiteTrackError, Result};
use crate::models::{NotableEvent, Paper, ProviderEndpoints, SyncReport};
use crate::providers::{
    openalex::enrich_paper_via_openalex, scholar::fetch_scholar_profile,
    semantic_scholar::enrich_paper_via_s2,
};
use chrono::Local;
use chrono::Utc;
use reqwest::Client;
use std::collections::HashMap;
use std::time::Duration;

const TOTAL_MILESTONES: &[i64] = &[
    10, 25, 50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 25_000,
];

pub fn build_polite_http_client() -> Result<Client> {
    Client::builder()
        .user_agent("Mozilla/5.0 (X11; Linux x86_64) CiteTrack/0.1 (+https://github.com/rabimba/cite-track)")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(Into::into)
}

pub async fn sync_profile_with_date(
    db: &Database,
    client: &Client,
    endpoints: &ProviderEndpoints,
    profile_id: &str,
    override_date: Option<&str>,
) -> Result<SyncReport> {
    let settings = db.get_settings()?;
    let now = Utc::now();
    // Snapshots bucket by the *local* calendar day so "citations gained
    // today" rolls over at the user's midnight, not UTC's.
    let captured_date = override_date
        .map(|d| d.to_string())
        .unwrap_or_else(|| Local::now().date_naive().format("%Y-%m-%d").to_string());
    let captured_at = now.to_rfc3339();

    let prev_snapshot = db.latest_snapshot(profile_id)?;
    let existing_papers: HashMap<String, Paper> = db
        .list_papers(profile_id)?
        .into_iter()
        .map(|p| (p.id.clone(), p))
        .collect();

    let (fetched_profile, snapshot, fetched_papers) =
        match fetch_scholar_profile(client, endpoints, profile_id, &captured_date, &captured_at)
            .await
        {
            Ok(res) => res,
            Err(CiteTrackError::ScholarRateLimited(reason)) => {
                return Ok(SyncReport {
                    synced_profiles: 0,
                    total_new_citations: 0,
                    new_notable_events: Vec::new(),
                    warnings: vec![format!(
                        "Profile {profile_id}: Scholar rate-limited ({reason})"
                    )],
                });
            }
            Err(e) => return Err(e),
        };

    db.upsert_profile(&fetched_profile)?;
    db.record_snapshot_and_papers(&snapshot, &fetched_papers)?;

    // Automatic Annual Year Snapshot on first refresh of each calendar year
    let year_prefix = captured_date.get(0..4).unwrap_or("2026");
    let has_year_snap = db
        .list_snapshots(profile_id)?
        .iter()
        .any(|s| s.is_year_snapshot && s.captured_date.starts_with(year_prefix));
    if !has_year_snap {
        let mut year_snap = snapshot.clone();
        year_snap.is_year_snapshot = true;
        db.record_snapshot_and_papers(&year_snap, &fetched_papers)?;
    }

    let mut events: Vec<NotableEvent> = Vec::new();
    let mut new_citations = 0i64;
    // Warnings accumulated from enrichment (e.g. Semantic Scholar rate
    // limits) so the scheduler backoff and UI can surface them.
    let mut enrich_warnings: Vec<String> = Vec::new();

    if let Some(prev) = &prev_snapshot {
        let diff = snapshot.total_citations - prev.total_citations;
        if diff > 0 {
            new_citations = diff;
        }

        for &milestone in TOTAL_MILESTONES {
            if prev.total_citations < milestone && snapshot.total_citations >= milestone {
                events.push(db.insert_notable_event(
                    profile_id,
                    None,
                    "milestone_total",
                    &format!("Crossed {milestone} Total Citations!"),
                    &format!(
                        "{} reached {} total citations (+{} since {}).",
                        fetched_profile.display_name,
                        snapshot.total_citations,
                        diff,
                        prev.captured_date
                    ),
                    diff,
                )?);
            }
        }

        if snapshot.h_index > prev.h_index {
            let h_diff = snapshot.h_index - prev.h_index;
            events.push(db.insert_notable_event(
                profile_id,
                None,
                "h_index_up",
                &format!("h-index Advanced to {}!", snapshot.h_index),
                &format!(
                    "Your h-index grew from {} to {} (+{}).",
                    prev.h_index, snapshot.h_index, h_diff
                ),
                h_diff,
            )?);
        }

        for p in &fetched_papers {
            if let Some(old_p) = existing_papers.get(&p.id) {
                let p_delta = p.citation_count - old_p.citation_count;
                if p_delta <= 0 {
                    continue;
                }

                if old_p.is_starred {
                    events.push(db.insert_notable_event(
                        profile_id,
                        Some(&p.id),
                        "starred_cited",
                        &format!("Starred Paper Cited (+{p_delta})"),
                        &format!("\"{}\" reached {} citations.", p.title, p.citation_count),
                        p_delta,
                    )?);
                }

                if old_p.citation_count < 10 && p.citation_count >= 10 {
                    events.push(db.insert_notable_event(
                        profile_id,
                        Some(&p.id),
                        "paper_i10",
                        "New i10 Paper!",
                        &format!(
                            "\"{}\" crossed 10 citations (now {}).",
                            p.title, p.citation_count
                        ),
                        p_delta,
                    )?);
                }
                // Independent check: a paper jumping 9 -> 105 crosses both
                // thresholds in one sync and deserves both events.
                if old_p.citation_count < 100 && p.citation_count >= 100 {
                    events.push(db.insert_notable_event(
                        profile_id,
                        Some(&p.id),
                        "paper_i100",
                        "Paper Crossed 100 Citations!",
                        &format!("\"{}\" reached {} citations.", p.title, p.citation_count),
                        p_delta,
                    )?);
                }

                // 2-sigma surge / sleeping beauty revival check
                let hist_deltas = db.paper_historical_deltas(&p.id)?;
                if is_velocity_surge(&hist_deltas, p_delta) {
                    events.push(db.insert_notable_event(
                        profile_id,
                        Some(&p.id),
                        "paper_surge",
                        &format!("Citation Surge (+{p_delta})"),
                        &format!(
                            "Unusual momentum spike on \"{}\" (+{} new citations).",
                            p.title, p_delta
                        ),
                        p_delta,
                    )?);
                }
            }
        }
    }

    // Hybrid Enrichment via OpenAlex & Semantic Scholar (top 15 papers or newly cited papers)
    if settings.enable_enrichment {
        let mut effective_endpoints = endpoints.clone();
        if let Some(email) = settings
            .polite_pool_email
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            effective_endpoints.polite_pool_email = Some(email.to_string());
        }
        let current_papers = db.list_papers(profile_id)?;
        // Polite pacing: unauthenticated Semantic Scholar requests are spaced
        // out (after the first call), and any rate-limit error pauses S2
        // enrichment for the rest of the sync cycle (OpenAlex continues).
        // The pause is also reported as a warning so the scheduler backoff
        // and the UI can surface it.
        let mut s2_paused = false;
        let mut s2_seen = 0usize;
        for paper in current_papers.into_iter().take(15) {
            let needs_enrichment = paper.openalex_work_id.is_none() || paper.recent_delta > 0;
            if !needs_enrichment {
                continue;
            }

            let mut merged_topics = paper.topics.clone();
            let mut oa_id = paper.openalex_work_id.clone();
            let mut doi = paper.doi.clone();
            let mut s2_id = paper.s2_paper_id.clone();
            let mut influential = paper.influential_citations;

            if let Ok(Some(oa)) = enrich_paper_via_openalex(
                client,
                &effective_endpoints,
                &paper,
                &fetched_profile.display_name,
            )
            .await
            {
                oa_id = Some(oa.openalex_work_id);
                if oa.doi.is_some() {
                    doi = oa.doi;
                }
                if !oa.topics.is_empty() {
                    merged_topics = oa.topics;
                }
                for cw in oa.citing_works {
                    let _ = db.upsert_citing_work(&cw)?;
                }
            }

            let s2_result: Result<Option<crate::providers::semantic_scholar::S2Enrichment>> =
                if s2_paused {
                    Ok(None)
                } else {
                    if s2_seen > 0 {
                        tokio::time::sleep(Duration::from_millis(400)).await;
                    }
                    s2_seen += 1;
                    match enrich_paper_via_s2(
                        client,
                        endpoints,
                        &paper,
                        &fetched_profile.display_name,
                    )
                    .await
                    {
                        Ok(r) => Ok(r),
                        // Any S2 failure (rate limit, network) pauses the rest
                        // of this cycle to avoid compounding the problem.
                        Err(e) => {
                            s2_paused = true;
                            enrich_warnings.push(format!(
                                "Semantic Scholar rate-limited or unreachable; paper enrichment paused ({e})"
                            ));
                            tracing::warn!("S2 enrichment paused for this cycle: {e}");
                            Err(e)
                        }
                    }
                };
            if let Ok(Some(s2)) = s2_result {
                s2_id = Some(s2.s2_paper_id);
                influential = s2.influential_citation_count.max(influential);
                if merged_topics.is_empty() && !s2.topics.is_empty() {
                    merged_topics = s2.topics;
                }
                for cw in s2.citing_works {
                    let is_new = db.upsert_citing_work(&cw)?;
                    if is_new && cw.is_influential && prev_snapshot.is_some() {
                        events.push(db.insert_notable_event(
                            profile_id,
                            Some(&paper.id),
                            "influential_cite",
                            "New Influential Citation",
                            &format!(
                                "\"{}\" cited your paper \"{}\" with high influence.",
                                cw.title, paper.title
                            ),
                            1,
                        )?);
                    }
                }
            }

            // Recompute self vs independent citation counts from discovered citing works
            let self_cites_for_paper = db.count_self_citations(&paper.id)?;
            let self_capped = self_cites_for_paper.min(paper.citation_count);
            let independent = (paper.citation_count - self_capped).max(0);

            db.update_paper_enrichment(
                &paper.id,
                doi.as_deref(),
                oa_id.as_deref(),
                s2_id.as_deref(),
                &merged_topics,
                independent,
                self_capped,
                influential,
            )?;
        }
    }

    Ok(SyncReport {
        synced_profiles: 1,
        total_new_citations: new_citations,
        new_notable_events: events,
        warnings: enrich_warnings,
    })
}

pub async fn sync_all_profiles(
    db: &Database,
    client: &Client,
    endpoints: &ProviderEndpoints,
    override_date: Option<&str>,
) -> Result<SyncReport> {
    let profiles = db.list_profiles()?;
    let mut aggregate = SyncReport {
        synced_profiles: 0,
        total_new_citations: 0,
        new_notable_events: Vec::new(),
        warnings: Vec::new(),
    };

    for (idx, p) in profiles.iter().enumerate() {
        if idx > 0 && endpoints.scholar_base_url.contains("scholar.google.com") {
            // Polite spacing between multiple Scholar profiles
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
        // One profile failing (network error, parse error, ...) must not abort
        // the remaining profiles: record a warning and keep going.
        match sync_profile_with_date(db, client, endpoints, &p.id, override_date).await {
            Ok(rep) => {
                aggregate.synced_profiles += rep.synced_profiles;
                aggregate.total_new_citations += rep.total_new_citations;
                aggregate.new_notable_events.extend(rep.new_notable_events);
                aggregate.warnings.extend(rep.warnings);
            }
            Err(e) => {
                aggregate
                    .warnings
                    .push(format!("Profile {}: sync failed: {e}", p.id));
            }
        }
    }
    Ok(aggregate)
}

pub fn is_velocity_surge(historical_deltas: &[i64], latest_delta: i64) -> bool {
    if latest_delta < 3 {
        return false;
    }
    // Exclude the latest point itself when computing baseline mean/stddev
    let prior = if historical_deltas.len() > 1 {
        &historical_deltas[..historical_deltas.len() - 1]
    } else {
        return latest_delta >= 5;
    };
    if prior.is_empty() {
        return latest_delta >= 5;
    }
    let n = prior.len() as f64;
    let mean = prior.iter().sum::<i64>() as f64 / n;
    let variance = prior
        .iter()
        .map(|&d| {
            let diff = d as f64 - mean;
            diff * diff
        })
        .sum::<f64>()
        / n;
    let stddev = variance.sqrt();
    if stddev < 0.5 {
        latest_delta as f64 >= (mean + 3.0)
    } else {
        latest_delta as f64 >= (mean + 2.0 * stddev)
    }
}
