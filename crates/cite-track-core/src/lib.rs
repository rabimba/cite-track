pub mod analytics;
pub mod db;
pub mod error;
pub mod models;
pub mod portability;
pub mod providers;
pub mod share_card;
pub mod widget_bridge;

use crate::analytics::build_profile_analytics;
use crate::db::Database;
use crate::error::{CiteTrackError, Result};
use crate::models::{
    AppSettings, DashboardState, Profile, ProfileGroup, ProviderEndpoints, ShareCardTheme,
    SyncReport, TimeMachineState, WidgetSnapshot,
};
use crate::portability::{
    export_json_string, generate_latex_cv_macros, generate_markdown_tenure_report,
    import_json_string, write_rolling_backup, ImportSummary,
};
use crate::providers::{
    scholar::extract_multiple_scholar_ids,
    sync::{build_polite_http_client, sync_all_profiles, sync_profile_with_date},
};
use crate::share_card::{generate_share_card_svg, render_share_card_png};
use crate::widget_bridge::{
    build_widget_snapshot, default_widget_snapshot_path, delta_label_from_baseline,
    format_menu_bar_label, write_widget_snapshot_atomic,
};
use chrono::{Local, NaiveDate, Utc};
use reqwest::Client;
use std::path::Path;

#[derive(Clone)]
pub struct CiteTrackService {
    db: Database,
    client: Client,
    endpoints: ProviderEndpoints,
    /// Serializes network syncs so manual, tray, scheduler, and API-triggered
    /// syncs never interleave (duplicate Scholar hits / DB write races).
    sync_lock: std::sync::Arc<tokio::sync::Mutex<()>>,
    /// Shared in-process cooldown after a rate-limit or network failure, so a
    /// laptop that wakes offline does not hammer Scholar every scheduler tick.
    rate_limit_backoff_until: std::sync::Arc<std::sync::Mutex<Option<std::time::Instant>>>,
}

impl CiteTrackService {
    pub fn open_default() -> Result<Self> {
        let db = Database::open(Database::default_db_path())?;
        let endpoints = endpoints_from_env();
        Self::new(db, endpoints)
    }

    pub fn open_at<P: AsRef<Path>>(db_path: P, endpoints: ProviderEndpoints) -> Result<Self> {
        let db = Database::open(db_path)?;
        Self::new(db, endpoints)
    }

    pub fn in_memory(endpoints: ProviderEndpoints) -> Result<Self> {
        let db = Database::open_in_memory()?;
        Self::new(db, endpoints)
    }

    pub fn new(db: Database, endpoints: ProviderEndpoints) -> Result<Self> {
        let client = build_polite_http_client()?;
        Ok(Self {
            db,
            client,
            endpoints,
            sync_lock: std::sync::Arc::new(tokio::sync::Mutex::new(())),
            rate_limit_backoff_until: std::sync::Arc::new(std::sync::Mutex::new(None)),
        })
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn endpoints(&self) -> &ProviderEndpoints {
        &self.endpoints
    }

    pub fn set_endpoints(&mut self, endpoints: ProviderEndpoints) {
        self.endpoints = endpoints;
    }

    /// Adds one or multiple Google Scholar links/IDs (pasted one per line).
    pub fn add_profiles_input(&self, multiline_input: &str) -> Result<Vec<Profile>> {
        let ids = extract_multiple_scholar_ids(multiline_input)?;
        let now = Utc::now().to_rfc3339();
        let base = self.endpoints.scholar_base_url.trim_end_matches('/');
        let mut added = Vec::with_capacity(ids.len());

        for id in ids {
            if let Some(existing) = self.db.get_profile(&id)? {
                added.push(existing);
                continue;
            }
            let stub = Profile {
                id: id.clone(),
                display_name: format!("Scholar ({id})"),
                affiliation: String::new(),
                avatar_url: None,
                scholar_url: format!("{base}/citations?user={id}&hl=en"),
                openalex_author_id: None,
                s2_author_id: None,
                orcid: None,
                is_primary: false,
                created_at: now.clone(),
                last_synced_at: None,
            };
            self.db.upsert_profile(&stub)?;
            if let Some(saved) = self.db.get_profile(&id)? {
                added.push(saved);
            }
        }
        let _ = self.refresh_widget_snapshot_disk();
        Ok(added)
    }

    pub fn create_or_update_group(
        &self,
        id: Option<&str>,
        name: &str,
        member_profile_ids: Vec<String>,
        deduplicate_shared_papers: bool,
    ) -> Result<ProfileGroup> {
        let group_id = id.map(|s| s.to_string()).unwrap_or_else(|| {
            let slug: String = name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            format!("grp-{}", slug.trim_matches('-'))
        });
        let group = ProfileGroup {
            id: group_id,
            name: name.trim().to_string(),
            deduplicate_shared_papers,
            member_profile_ids,
            created_at: Utc::now().to_rfc3339(),
        };
        self.db.upsert_group(&group)?;
        let _ = self.refresh_widget_snapshot_disk();
        Ok(group)
    }

    pub async fn sync_all(&self, override_date: Option<&str>) -> Result<SyncReport> {
        // Manual/UI/API syncs queue behind any in-flight sync instead of
        // racing it: duplicate Scholar hits and interleaved DB writes are
        // exactly what the shared lock exists to prevent.
        let _guard = self.sync_lock.lock().await;
        self.sync_all_inner(override_date).await
    }

    pub async fn sync_profile(
        &self,
        profile_id: &str,
        override_date: Option<&str>,
    ) -> Result<SyncReport> {
        let _guard = self.sync_lock.lock().await;
        let report = sync_profile_with_date(
            &self.db,
            &self.client,
            &self.endpoints,
            profile_id,
            override_date,
        )
        .await?;
        self.post_sync_side_effects()?;
        Ok(report)
    }

    async fn sync_all_inner(&self, override_date: Option<&str>) -> Result<SyncReport> {
        let report =
            sync_all_profiles(&self.db, &self.client, &self.endpoints, override_date).await?;
        self.post_sync_side_effects()?;
        Ok(report)
    }

    /// Auto-sync entry point for background schedulers.
    ///
    /// Syncs only when at least one tracked profile is due per the persisted
    /// `refresh_interval_hours` setting (clamped to >= 1h). Returns `Ok(None)`
    /// — a no-op — when nothing is due, another sync is already in flight
    /// (lock held elsewhere), or a previous rate-limit/network failure put the
    /// service into its polite backoff cooldown. Propagates the `SyncReport`
    /// when a sync actually ran.
    pub async fn sync_if_due(&self) -> Result<Option<SyncReport>> {
        if backoff_active(&self.rate_limit_backoff_until, SYNC_BACKOFF_COOLDOWN) {
            return Ok(None);
        }

        // Skip instead of queueing: if a manual/UI sync is running, the
        // scheduler tick does not need to run a second one behind it.
        let Ok(_guard) = self.sync_lock.try_lock() else {
            return Ok(None);
        };

        // Re-check due-ness under the lock: a manual sync completing between
        // our first read and the lock acquisition refreshes last_synced_at.
        let settings = self.db.get_settings()?;
        let profiles = self.db.list_profiles()?;
        if profiles.is_empty() {
            return Ok(None);
        }
        let now = Utc::now();
        let any_due = profiles.iter().any(|p| {
            is_target_due(p.last_synced_at.as_deref(), settings.refresh_interval_hours, now)
        });
        if !any_due {
            return Ok(None);
        }

        match self.sync_all_inner(None).await {
            Ok(rep) => {
                if report_hit_rate_limit(&rep.warnings) {
                    arm_backoff(&self.rate_limit_backoff_until);
                }
                Ok(Some(rep))
            }
            Err(e) => {
                arm_backoff(&self.rate_limit_backoff_until);
                Err(e)
            }
        }
    }

    fn post_sync_side_effects(&self) -> Result<()> {
        let _ = self.refresh_widget_snapshot_disk();
        let settings = self.db.get_settings()?;

        if let Some(backup_dir) = &settings.auto_backup_dir {
            if !backup_dir.trim().is_empty() {
                let _ = write_rolling_backup(&self.db, backup_dir);
            }
        }

        if let Some(tex_path) = &settings.latex_metrics_path {
            if !tex_path.trim().is_empty() {
                if let Some(primary) = self.db.list_profiles()?.into_iter().find(|p| p.is_primary) {
                    if let Ok(macros) = generate_latex_cv_macros(&self.db, &primary.id) {
                        if let Some(parent) = Path::new(tex_path).parent() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let _ = std::fs::write(tex_path, macros);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn set_paper_starred(&self, paper_id: &str, starred: bool) -> Result<()> {
        self.db.set_paper_starred(paper_id, starred)?;
        let _ = self.refresh_widget_snapshot_disk();
        Ok(())
    }

    pub fn update_settings(&self, settings: &AppSettings) -> Result<()> {
        self.db.save_settings(settings)?;
        let _ = self.refresh_widget_snapshot_disk();
        Ok(())
    }

    pub fn get_widget_snapshot(&self, reference_date: Option<NaiveDate>) -> Result<WidgetSnapshot> {
        // Local calendar day: "today" must roll over at the user's midnight,
        // not UTC's (which flips mid-afternoon in the Americas).
        let ref_date = reference_date.unwrap_or_else(|| Local::now().date_naive());
        build_widget_snapshot(&self.db, ref_date)
    }

    pub fn refresh_widget_snapshot_disk(&self) -> Result<WidgetSnapshot> {
        let snap = self.get_widget_snapshot(None)?;
        if self.db.db_path().is_some() {
            let dest = default_widget_snapshot_path();
            write_widget_snapshot_atomic(&snap, dest)?;
        }
        Ok(snap)
    }

    pub fn get_dashboard_state(
        &self,
        profile_id_override: Option<&str>,
        reference_date: Option<NaiveDate>,
    ) -> Result<DashboardState> {
        // Local calendar day: "today" must roll over at the user's midnight,
        // not UTC's (which flips mid-afternoon in the Americas).
        let ref_date = reference_date.unwrap_or_else(|| Local::now().date_naive());
        let settings = self.db.get_settings()?;
        let profiles = self.db.list_profiles()?;
        let groups = self.db.list_group_summaries(ref_date)?;

        let active_profile = profile_id_override
            .and_then(|id| profiles.iter().find(|p| p.id == id).cloned())
            .or_else(|| {
                settings
                    .active_target_id
                    .as_ref()
                    .and_then(|id| profiles.iter().find(|p| &p.id == id).cloned())
            })
            .or_else(|| profiles.iter().find(|p| p.is_primary).cloned())
            .or_else(|| profiles.first().cloned());

        let Some(active) = active_profile else {
            return Ok(DashboardState {
                active_profile: None,
                profiles,
                groups,
                latest_snapshot: None,
                delta_7d: 0,
                delta_30d: 0,
                delta_today: 0,
                delta_label: "30d".to_string(),
                starred_papers: Vec::new(),
                recently_cited_papers: Vec::new(),
                all_papers: Vec::new(),
                recent_citing_works: Vec::new(),
                notable_events: Vec::new(),
                time_machine_points: Vec::new(),
                analytics: None,
                settings,
                db_size_bytes: self.db.db_size_bytes(),
                menu_bar_label: "CiteTrack".to_string(),
            });
        };

        let latest_snapshot = self.db.latest_snapshot(&active.id)?;
        let delta_7d = self
            .db
            .compute_profile_delta_days(&active.id, 7, ref_date)?;
        let (delta_30d, delta_30d_baseline) = self
            .db
            .compute_profile_delta_days_with_baseline(&active.id, 30, ref_date)?;
        let delta_label = delta_label_from_baseline(delta_30d_baseline);
        let all_papers = self.db.list_papers(&active.id)?;
        let starred_papers: Vec<_> = all_papers
            .iter()
            .filter(|p| p.is_starred)
            .cloned()
            .collect();
        let mut recently_cited_papers: Vec<_> = all_papers
            .iter()
            .filter(|p| p.recent_delta > 0)
            .cloned()
            .collect();
        recently_cited_papers.sort_by_key(|a| std::cmp::Reverse(a.recent_delta));

        let recent_citing_works = self.db.list_citing_works_for_profile(&active.id)?;
        let notable_events = self.db.list_notable_events(&active.id, 25)?;
        let time_machine_points = self.db.list_time_machine_points(&active.id)?;
        let analytics = build_profile_analytics(&self.db, &active.id, ref_date)?;

        let total = latest_snapshot
            .as_ref()
            .map(|s| s.total_citations)
            .unwrap_or(0);
        let h_idx = latest_snapshot.as_ref().map(|s| s.h_index).unwrap_or(0);
        let delta_today = self.db.compute_delta_today(&active.id, ref_date)?;
        let menu_bar_label =
            format_menu_bar_label(settings.menu_bar_format, total, delta_today, h_idx);

        Ok(DashboardState {
            active_profile: Some(active),
            profiles,
            groups,
            latest_snapshot,
            delta_7d,
            delta_30d,
            delta_today,
            delta_label,
            starred_papers,
            recently_cited_papers,
            all_papers,
            recent_citing_works,
            notable_events,
            time_machine_points,
            analytics: Some(analytics),
            settings,
            db_size_bytes: self.db.db_size_bytes(),
            menu_bar_label,
        })
    }

    pub fn scrub_time_machine(&self, snapshot_id: i64) -> Result<Option<TimeMachineState>> {
        self.db.get_time_machine_state(snapshot_id)
    }

    pub fn render_share_card_svg(&self, profile_id: &str, theme: ShareCardTheme) -> Result<String> {
        let profile = self
            .db
            .get_profile(profile_id)?
            .ok_or_else(|| CiteTrackError::ProfileNotFound(profile_id.to_string()))?;
        let snap = self
            .db
            .latest_snapshot(profile_id)?
            .ok_or_else(|| CiteTrackError::Parse("No snapshot recorded yet".to_string()))?;
        let analytics =
            build_profile_analytics(&self.db, profile_id, Local::now().date_naive())?;
        let (_, baseline) = self.db.compute_profile_delta_days_with_baseline(
            profile_id,
            30,
            Local::now().date_naive(),
        )?;
        let delta_label = delta_label_from_baseline(baseline);
        Ok(generate_share_card_svg(
            theme, &profile, &snap, &analytics, &delta_label,
        ))
    }

    pub fn render_share_card_png_bytes(
        &self,
        profile_id: &str,
        theme: ShareCardTheme,
    ) -> Result<Vec<u8>> {
        let profile = self
            .db
            .get_profile(profile_id)?
            .ok_or_else(|| CiteTrackError::ProfileNotFound(profile_id.to_string()))?;
        let snap = self
            .db
            .latest_snapshot(profile_id)?
            .ok_or_else(|| CiteTrackError::Parse("No snapshot recorded yet".to_string()))?;
        let analytics =
            build_profile_analytics(&self.db, profile_id, Local::now().date_naive())?;
        let today = Local::now().date_naive();
        let (_, baseline) = self
            .db
            .compute_profile_delta_days_with_baseline(profile_id, 30, today)?;
        let delta_label = delta_label_from_baseline(baseline);
        render_share_card_png(theme, &profile, &snap, &analytics, &delta_label)
    }

    pub fn export_json(&self) -> Result<String> {
        export_json_string(&self.db)
    }

    pub fn import_json(&self, json: &str) -> Result<ImportSummary> {
        let summary = import_json_string(&self.db, json)?;
        let _ = self.refresh_widget_snapshot_disk();
        Ok(summary)
    }

    pub fn export_latex_macros(&self, profile_id: &str) -> Result<String> {
        generate_latex_cv_macros(&self.db, profile_id)
    }

    pub fn export_tenure_markdown(&self, profile_id: &str) -> Result<String> {
        generate_markdown_tenure_report(&self.db, profile_id)
    }
}

/// Polite cooldown applied after a failed or rate-limited auto-sync attempt.
/// Manual "Sync Now" always runs immediately; only the scheduler honors this.
const SYNC_BACKOFF_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(60 * 60);

/// Pure due check: a profile is due when it has never been synced, its stored
/// timestamp is unparseable, or the configured refresh interval has elapsed.
/// `interval_hours` is clamped to at least 1 so a bad settings value cannot
/// turn the scheduler into a request flood.
pub fn is_target_due(last_synced_at: Option<&str>, interval_hours: u32, now: chrono::DateTime<chrono::Utc>) -> bool {
    let interval = chrono::Duration::hours(interval_hours.clamp(1, 24 * 30) as i64);
    let Some(ts) = last_synced_at else {
        return true;
    };
    match chrono::DateTime::parse_from_rfc3339(ts) {
        Ok(t) => now.signed_duration_since(t.with_timezone(&chrono::Utc)) >= interval,
        Err(_) => true,
    }
}

/// Whether a sync report's warnings indicate a provider rate limit / CAPTCHA
/// (which must arm the scheduler backoff rather than trigger retries).
pub fn report_hit_rate_limit(warnings: &[String]) -> bool {
    warnings
        .iter()
        .any(|w| w.to_ascii_lowercase().contains("rate-limited") || w.to_ascii_lowercase().contains("rate limit"))
}

fn backoff_active(cell: &std::sync::Mutex<Option<std::time::Instant>>, cooldown: std::time::Duration) -> bool {
    let mut guard = match cell.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    match *guard {
        Some(t) if t.elapsed() < cooldown => true,
        Some(_) => {
            // Cooldown expired; clear it so we don't accumulate stale instants.
            *guard = None;
            false
        }
        None => false,
    }
}

fn arm_backoff(cell: &std::sync::Mutex<Option<std::time::Instant>>) {
    let mut guard = match cell.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    *guard = Some(std::time::Instant::now());
}

pub fn endpoints_from_env() -> ProviderEndpoints {
    let mut ep = ProviderEndpoints::default();
    if let Ok(s) = std::env::var("CITETRACK_SCHOLAR_BASE_URL") {
        if !s.trim().is_empty() {
            ep.scholar_base_url = s;
        }
    }
    if let Ok(s) = std::env::var("CITETRACK_OPENALEX_BASE_URL") {
        if !s.trim().is_empty() {
            ep.openalex_base_url = s;
        }
    }
    if let Ok(s) = std::env::var("CITETRACK_S2_BASE_URL") {
        if !s.trim().is_empty() {
            ep.s2_base_url = s;
        }
    }
    ep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::normalize_paper_title;
    use crate::models::{CitingWork, Paper, Snapshot};
    use crate::providers::scholar::parse_scholar_profile_html;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn stub_profile(id: &str) -> Profile {
        Profile {
            id: id.to_string(),
            display_name: format!("Scholar {id}"),
            affiliation: String::new(),
            avatar_url: None,
            scholar_url: format!("https://scholar.google.com/citations?user={id}&hl=en"),
            openalex_author_id: None,
            s2_author_id: None,
            orcid: None,
            is_primary: false,
            created_at: "2026-01-01T00:00:00+00:00".to_string(),
            last_synced_at: None,
        }
    }

    fn stub_paper(id: &str, profile_id: &str, title: &str, citations: i64) -> Paper {
        Paper {
            id: id.to_string(),
            profile_id: profile_id.to_string(),
            title: title.to_string(),
            normalized_title: normalize_paper_title(title),
            authors_text: "A Author, B Author".to_string(),
            venue: "Journal of Testing".to_string(),
            pub_year: Some(2024),
            citation_count: citations,
            recent_delta: 0,
            is_starred: false,
            doi: None,
            openalex_work_id: None,
            s2_paper_id: None,
            topics: Vec::new(),
            independent_citations: 0,
            self_citations: 0,
            influential_citations: 0,
        }
    }

    fn stub_snapshot(profile_id: &str, date: &str, total: i64, yearly: &[(&str, i64)]) -> Snapshot {
        Snapshot {
            id: 0,
            profile_id: profile_id.to_string(),
            captured_date: date.to_string(),
            captured_at: format!("{date}T12:00:00+00:00"),
            is_year_snapshot: false,
            total_citations: total,
            total_citations_5y: total,
            h_index: 1,
            h_index_5y: 1,
            i10_index: 0,
            i10_index_5y: 0,
            yearly_counts: yearly.iter().map(|(y, c)| (y.to_string(), *c)).collect(),
        }
    }

    fn stub_citing_work(id: &str, cited_paper_id: &str, is_self: bool) -> CitingWork {
        CitingWork {
            id: id.to_string(),
            cited_paper_id: cited_paper_id.to_string(),
            cited_paper_title: None,
            title: format!("Citing work {id}"),
            authors: vec!["C Citer".to_string()],
            venue: "Some Venue".to_string(),
            pub_year: Some(2025),
            doi_or_url: None,
            intents: Vec::new(),
            is_influential: false,
            is_self_citation: is_self,
            institutions: Vec::new(),
            discovered_at: "2026-11-01T00:00:00+00:00".to_string(),
        }
    }

    const MINI_SCHOLAR_HTML: &str = r#"
    <html><body>
      <div id="gsc_prf_in">Dr. Mini Scholar</div>
      <table id="gsc_a_b">
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?citation_for_view=MINI:P1">A Study Of Benchmark Measurement Systems</a>
            <div class="gs_gray">M Scholar</div>
            <div class="gs_gray">JEST</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">CITES</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2024</span></td>
        </tr>
      </table>
    </body></html>
    "#;

    fn mini_scholar_html(cites: &str) -> String {
        MINI_SCHOLAR_HTML.replace("CITES", cites)
    }

    // --- Today-delta semantics (`414 ↑1`) ----------------------------------

    async fn today_sync_service() -> (CiteTrackService, MockServer) {
        let mock = MockServer::start().await;
        // NOTE: no /citations mock here — each test mounts its own scoped
        // total so a later sync can observe a changed count.
        Mock::given(method("GET"))
            .and(path("/works"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "results": [] })))
            .mount(&mock)
            .await;
        Mock::given(method("GET"))
            .and(path("/paper/search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "data": [] })))
            .mount(&mock)
            .await;
        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: None,
        };
        (CiteTrackService::in_memory(endpoints).unwrap(), mock)
    }

    /// Mounts a scoped Scholar mock returning `total` citations; active until
    /// the guard is dropped, so later scoped mocks can observe new totals.
    async fn scholar_total(
        mock: &MockServer,
        total: i64,
    ) -> wiremock::MockGuard {
        Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(
                ResponseTemplate::new(200).set_body_string(mini_scholar_html(&total.to_string())),
            )
            .mount_as_scoped(mock)
            .await
    }
    #[tokio::test]
    async fn delta_today_counts_intraday_gains_across_same_day_syncs() {
        let (svc, _mock) = today_sync_service().await;
        svc.add_profiles_input("TODAY1").unwrap();
        {
            let _day1 = scholar_total(&_mock, 414).await;
            svc.sync_all(Some("2026-11-14")).await.unwrap();
        }
        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();

        // First sync of the day fixes the day-open baseline; no claim yet.
        assert_eq!(svc.db().compute_delta_today("TODAY1", today).unwrap(), 0);

        // Same-day re-sync with a higher total must surface the intraday gain.
        {
            let _later = scholar_total(&_mock, 416).await;
            svc.sync_all(Some("2026-11-14")).await.unwrap();
        }
        assert_eq!(svc.db().compute_delta_today("TODAY1", today).unwrap(), 2);
    }

    #[tokio::test]
    async fn delta_today_resets_at_local_midnight_without_a_sync() {
        let (svc, _mock) = today_sync_service().await;
        svc.add_profiles_input("TODAY2").unwrap();
        let _m = scholar_total(&_mock, 414).await;
        svc.sync_all(Some("2026-11-13")).await.unwrap();
        // No snapshot captured today (Nov 14): yesterday's gain must not linger.
        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        assert_eq!(svc.db().compute_delta_today("TODAY2", today).unwrap(), 0);
    }

    #[tokio::test]
    async fn delta_today_uses_last_prior_snapshot_after_multi_day_gap() {
        let (svc, _mock) = today_sync_service().await;
        svc.add_profiles_input("TODAY3").unwrap();
        // Last sync was Nov 8 (413 in real usage); today's wake-up sync sees 414.
        {
            let _day_gap = scholar_total(&_mock, 413).await;
            svc.sync_all(Some("2026-11-08")).await.unwrap();
        }
        {
            let _today = scholar_total(&_mock, 414).await;
            svc.sync_all(Some("2026-11-14")).await.unwrap();
        }
        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        // The newly discovered gain counts as today's (user's chosen semantics).
        assert_eq!(svc.db().compute_delta_today("TODAY3", today).unwrap(), 1);
    }

    #[tokio::test]
    async fn menu_bar_label_shows_arrow_today_gain_and_plain_total_otherwise() {
        let (svc, _mock) = today_sync_service().await;
        svc.add_profiles_input("TODAY4").unwrap();
        {
            let _day1 = scholar_total(&_mock, 413).await;
            svc.sync_all(Some("2026-11-08")).await.unwrap();
        }
        {
            let _today = scholar_total(&_mock, 414).await;
            svc.sync_all(Some("2026-11-14")).await.unwrap();
        }

        let today = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let snap = build_widget_snapshot(svc.db(), today).unwrap();
        assert_eq!(snap.menu_bar_text, "414 ↑1");

        // Tomorrow with no sync yet: plain total, no stale delta.
        let tomorrow = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
        let snap_tomorrow = build_widget_snapshot(svc.db(), tomorrow).unwrap();
        assert_eq!(snap_tomorrow.menu_bar_text, "414");
    }

    #[tokio::test]
    async fn delta_label_is_since_baseline_until_full_30d_window() {
        let (svc, _mock) = today_sync_service().await;
        svc.add_profiles_input("TODAY5").unwrap();
        {
            let _m1 = scholar_total(&_mock, 413).await;
            svc.sync_all(Some("2026-10-15")).await.unwrap();
        }
        {
            let _m2 = scholar_total(&_mock, 414).await;
            svc.sync_all(Some("2026-11-06")).await.unwrap();
        }

        // Baseline Oct 15 viewed from Nov 6 is a 22-day window: not "30d".
        let ref_short = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let (delta, baseline) = svc
            .db()
            .compute_profile_delta_days_with_baseline("TODAY5", 30, ref_short)
            .unwrap();
        assert_eq!(delta, 1);
        assert_eq!(baseline, Some(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap()));

        // From Nov 14 the same baseline is exactly 30 days old: full window.
        let ref_full = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let (delta_full, baseline_full) = svc
            .db()
            .compute_profile_delta_days_with_baseline("TODAY5", 30, ref_full)
            .unwrap();
        assert_eq!(delta_full, 1);
        assert_eq!(baseline_full, None, "true 30-day baseline must not be labeled 'since'");
    }

    #[tokio::test]
    async fn widget_snapshot_carries_delta_today_and_honest_delta_label() {
        let (svc, _mock) = today_sync_service().await;
        svc.add_profiles_input("TODAY6").unwrap();
        {
            let _m1 = scholar_total(&_mock, 413).await;
            svc.sync_all(Some("2026-10-15")).await.unwrap();
        }
        {
            let _m2 = scholar_total(&_mock, 414).await;
            svc.sync_all(Some("2026-11-06")).await.unwrap();
        }

        let ref_date = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let snap = build_widget_snapshot(svc.db(), ref_date).unwrap();
        // The Nov 6 sync itself is today's snapshot: 414 vs the day-open
        // baseline of 413 (Oct 15's total) = +1 today.
        assert_eq!(snap.delta_today, 1);
        assert_eq!(snap.delta_label, "since 2026-10-15");

        let state = svc
            .get_dashboard_state(Some("TODAY6"), Some(ref_date))
            .unwrap();
        assert_eq!(state.delta_today, 1);
        assert_eq!(state.delta_label, "since 2026-10-15");
    }

    // --- Gap fixes: honest delta labels on groups, time machine, topics ---

    #[test]
    fn group_summary_carries_honest_delta_label() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_profile(&stub_profile("G1")).unwrap();
        db.upsert_profile(&stub_profile("G2")).unwrap();
        // G1 has a 30-day-old baseline; G2 only 5 days of history.
        db.record_snapshot_and_papers(
            &stub_snapshot("G1", "2026-10-15", 100, &[]),
            &[],
        )
        .unwrap();
        db.record_snapshot_and_papers(
            &stub_snapshot("G1", "2026-11-14", 105, &[]),
            &[],
        )
        .unwrap();
        db.record_snapshot_and_papers(
            &stub_snapshot("G2", "2026-11-09", 50, &[]),
            &[],
        )
        .unwrap();
        db.record_snapshot_and_papers(
            &stub_snapshot("G2", "2026-11-14", 52, &[]),
            &[],
        )
        .unwrap();
        db.upsert_group(&ProfileGroup {
            id: "grp1".to_string(),
            name: "Gap Lab".to_string(),
            deduplicate_shared_papers: false,
            member_profile_ids: vec!["G1".to_string(), "G2".to_string()],
            created_at: "2026-11-01T00:00:00+00:00".to_string(),
        })
        .unwrap();

        let ref_date = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let summaries = db.list_group_summaries(ref_date).unwrap();
        assert_eq!(summaries.len(), 1);
        // G1's delta is a true 30d, but the conservative group rule takes the
        // OLDEST member baseline: G2's 5-day history must label the group.
        assert_eq!(summaries[0].delta_label, "since 2026-11-09");

        // With only the full-window member, the label is a clean 30d.
        db.upsert_group(&ProfileGroup {
            id: "grp2".to_string(),
            name: "Full Lab".to_string(),
            deduplicate_shared_papers: false,
            member_profile_ids: vec!["G1".to_string()],
            created_at: "2026-11-01T00:00:00+00:00".to_string(),
        })
        .unwrap();
        let summaries = db.list_group_summaries(ref_date).unwrap();
        let full = summaries.iter().find(|s| s.group.id == "grp2").unwrap();
        assert_eq!(full.delta_label, "30d");
    }

    #[test]
    fn time_machine_points_carry_delta_labels() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_profile(&stub_profile("TM1")).unwrap();
        db.record_snapshot_and_papers(
            &stub_snapshot("TM1", "2026-10-15", 100, &[]),
            &[],
        )
        .unwrap();
        db.record_snapshot_and_papers(
            &stub_snapshot("TM1", "2026-11-06", 104, &[]),
            &[],
        )
        .unwrap();

        let ref_date = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let pts = db
            .list_time_machine_points_with_labels("TM1", ref_date)
            .unwrap();
        let day2 = pts
            .iter()
            .find(|p| p.captured_date == "2026-11-06")
            .expect("day-2 point");
        // At Nov 6 the only baseline is Oct 15: a 22-day window, not 30d.
        assert_eq!(day2.delta_label_30d.as_deref(), Some("since 2026-10-15"));
        // From a later reference date the point's label must be STABLE: the
        // delta describes the window that existed at that captured date, not
        // the viewer's today (scrubbing history must not rewrite the past).
        let ref_full = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let pts = db
            .list_time_machine_points_with_labels("TM1", ref_full)
            .unwrap();
        let day2 = pts
            .iter()
            .find(|p| p.captured_date == "2026-11-06")
            .expect("day-2 point");
        assert_eq!(day2.delta_label_30d.as_deref(), Some("since 2026-10-15"));
    }

    #[test]
    fn analytics_carries_honest_delta_label() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_profile(&stub_profile("AN1")).unwrap();
        db.record_snapshot_and_papers(
            &stub_snapshot("AN1", "2026-11-09", 100, &[]),
            &[],
        )
        .unwrap();
        db.record_snapshot_and_papers(
            &stub_snapshot("AN1", "2026-11-14", 103, &[]),
            &[],
        )
        .unwrap();
        let ref_date = NaiveDate::from_ymd_opt(2026, 11, 14).unwrap();
        let analytics = build_profile_analytics(&db, "AN1", ref_date).unwrap();
        assert_eq!(analytics.delta_label, "since 2026-11-09");
    }

    #[test]
    fn legacy_v1_database_is_migrated_to_support_delta_today() {        // Simulate a pre-migration database: schema v1 without day_open_citations.
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("legacy.db");
        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE profiles (
                    id TEXT PRIMARY KEY, display_name TEXT NOT NULL, affiliation TEXT NOT NULL DEFAULT '',
                    avatar_url TEXT, scholar_url TEXT NOT NULL, openalex_author_id TEXT, s2_author_id TEXT,
                    orcid TEXT, is_primary INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL, last_synced_at TEXT);
                 CREATE TABLE snapshots (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    profile_id TEXT NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
                    captured_date TEXT NOT NULL, captured_at TEXT NOT NULL,
                    is_year_snapshot INTEGER NOT NULL DEFAULT 0,
                    total_citations INTEGER NOT NULL, total_citations_5y INTEGER NOT NULL DEFAULT 0,
                    h_index INTEGER NOT NULL, h_index_5y INTEGER NOT NULL DEFAULT 0,
                    i10_index INTEGER NOT NULL, i10_index_5y INTEGER NOT NULL DEFAULT 0,
                    yearly_counts_json TEXT NOT NULL DEFAULT '{}',
                    UNIQUE(profile_id, captured_date, is_year_snapshot));
                 CREATE TABLE app_settings (key TEXT PRIMARY KEY, value_json TEXT NOT NULL);
                 PRAGMA user_version = 1;",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO profiles (id, display_name, scholar_url, is_primary, created_at)
                 VALUES ('LEG1', 'Legacy User', 'https://scholar.google.com/citations?user=LEG1', 1, '2026-01-01')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO snapshots (profile_id, captured_date, captured_at, is_year_snapshot, total_citations, h_index, i10_index)
                 VALUES ('LEG1', '2026-11-08', '2026-11-08T12:00:00+00:00', 0, 413, 11, 16)",
                [],
            )
            .unwrap();
        }
        // Opening must migrate the schema in place without data loss...
        let db = Database::open(&db_path).unwrap();
        // ...and the legacy row must still read (fallback: no day_open).
        assert_eq!(
            db.compute_delta_today("LEG1", NaiveDate::from_ymd_opt(2026, 11, 8).unwrap())
                .unwrap(),
            0
        );
        let latest = db.latest_snapshot("LEG1").unwrap().unwrap();
        assert_eq!(latest.total_citations, 413);
    }

    #[test]
    fn unicode_titles_survive_normalization_and_group_dedup() {
        let t1 = "量子コンピューティングによる暗号解析";
        let t2 = "深層学習を用いた自然言語処理の研究";
        let n1 = normalize_paper_title(t1);
        let n2 = normalize_paper_title(t2);
        assert!(!n1.is_empty(), "CJK titles must not normalize to empty");
        assert!(n1.contains('量'));
        assert_ne!(n1, n2);
        assert_eq!(
            normalize_paper_title("Machine Learning"),
            "machine learning"
        );

        let db = Database::open_in_memory().unwrap();
        db.upsert_profile(&stub_profile("u1")).unwrap();
        db.upsert_profile(&stub_profile("u2")).unwrap();
        let p1 = stub_paper("u1:p1", "u1", t1, 10);
        let p2 = stub_paper("u2:p1", "u2", t2, 5);
        db.record_snapshot_and_papers(&stub_snapshot("u1", "2026-11-01", 10, &[]), &[p1])
            .unwrap();
        db.record_snapshot_and_papers(&stub_snapshot("u2", "2026-11-01", 5, &[]), &[p2])
            .unwrap();
        db.upsert_group(&ProfileGroup {
            id: "g1".to_string(),
            name: "CJK Lab".to_string(),
            deduplicate_shared_papers: true,
            member_profile_ids: vec!["u1".to_string(), "u2".to_string()],
            created_at: "2026-01-01T00:00:00+00:00".to_string(),
        })
        .unwrap();

        let summaries = db
            .list_group_summaries(NaiveDate::from_ymd_opt(2026, 11, 1).unwrap())
            .unwrap();
        assert_eq!(summaries.len(), 1);
        assert_eq!(
            summaries[0].unique_papers_count, 2,
            "distinct CJK titles must not collapse in group dedup"
        );
        assert_eq!(summaries[0].total_citations, 15);
    }

    #[test]
    fn scholar_parse_yields_raw_counts_and_reupsert_preserves_enrichment() {
        // Scholar parse must emit raw counts (0) so DB enrichment survives re-sync.
        let (_, _, papers) = parse_scholar_profile_html(
            "ADA01",
            "https://scholar.google.com/citations?user=ADA01",
            DAY1_HTML,
            "2026-11-01",
            "2026-11-01T00:00:00+00:00",
        )
        .unwrap();
        assert!(!papers.is_empty());
        assert!(
            papers
                .iter()
                .all(|p| p.independent_citations == 0 && p.self_citations == 0),
            "scholar parse must leave independent/self citations at raw 0"
        );

        let db = Database::open_in_memory().unwrap();
        db.upsert_profile(&stub_profile("u1")).unwrap();
        let p = stub_paper("u1:p1", "u1", "Enrichment Survivor Paper", 60);
        db.record_snapshot_and_papers(
            &stub_snapshot("u1", "2026-11-01", 60, &[]),
            std::slice::from_ref(&p),
        )
        .unwrap();
        db.update_paper_enrichment("u1:p1", None, None, None, &[], 50, 10, 3)
            .unwrap();

        // Next sync upserts the same paper with raw (zero) independent/self counts.
        let mut p2 = p.clone();
        p2.citation_count = 65;
        p2.independent_citations = 0;
        p2.self_citations = 0;
        db.record_snapshot_and_papers(&stub_snapshot("u1", "2026-11-08", 65, &[]), &[p2])
            .unwrap();

        let stored = db.list_papers("u1").unwrap();
        assert_eq!(stored[0].citation_count, 65);
        assert_eq!(
            stored[0].independent_citations, 50,
            "enriched independent count must survive re-upsert"
        );
        assert_eq!(stored[0].self_citations, 10);
    }

    #[test]
    fn new_papers_count_as_growth_in_paper_deltas() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_profile(&stub_profile("u1")).unwrap();
        let a = stub_paper("u1:a", "u1", "Existing Older Paper Title", 40);
        db.record_snapshot_and_papers(
            &stub_snapshot("u1", "2026-10-01", 40, &[]),
            std::slice::from_ref(&a),
        )
        .unwrap();
        let b = stub_paper("u1:b", "u1", "Brand New Paper Title Here", 12);
        db.record_snapshot_and_papers(&stub_snapshot("u1", "2026-11-08", 52, &[]), &[a, b])
            .unwrap();

        let deltas = db
            .compute_paper_deltas_since("u1", 30, NaiveDate::from_ymd_opt(2026, 11, 8).unwrap())
            .unwrap();
        assert_eq!(deltas.get("u1:a"), Some(&0));
        assert_eq!(
            deltas.get("u1:b"),
            Some(&12),
            "a new paper's citations count as 30d growth"
        );
    }

    #[test]
    fn db_size_bytes_includes_wal_sidecar_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("size.db");
        let db = Database::open(&path).unwrap();
        db.upsert_profile(&stub_profile("u1")).unwrap();

        let main = std::fs::metadata(&path).unwrap().len();
        let wal = std::fs::metadata(dir.path().join("size.db-wal"))
            .map(|m| m.len())
            .unwrap_or(0);
        assert!(wal > 0, "expected WAL content after writes");
        assert!(
            db.db_size_bytes() >= main + wal,
            "db_size_bytes must count the -wal file (got {}, main {} + wal {})",
            db.db_size_bytes(),
            main,
            wal
        );
    }

    #[test]
    fn schema_user_version_set_and_newer_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ver.db");

        let db = Database::open(&path).unwrap();
        let probe = rusqlite::Connection::open(&path).unwrap();
        let v: i64 = probe
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 2, "fresh DB must carry schema user_version 2");
        drop(probe);
        drop(db);

        let newer = rusqlite::Connection::open(&path).unwrap();
        newer.pragma_update(None, "user_version", 999).unwrap();
        drop(newer);
        assert!(
            Database::open(&path).is_err(),
            "databases with a newer schema version must be rejected"
        );
    }

    #[test]
    fn latex_macros_escape_special_characters() {
        let db = Database::open_in_memory().unwrap();
        let mut prof = stub_profile("u1");
        prof.display_name = "Ada {Lovelace} 100% & Co\nLLC".to_string();
        db.upsert_profile(&prof).unwrap();
        let p = stub_paper("u1:p1", "u1", "Escaping Latex Macros Safely", 10);
        db.record_snapshot_and_papers(
            &stub_snapshot("u1", "2026-11-08", 10, &[("2026", 10)]),
            &[p],
        )
        .unwrap();

        let tex = generate_latex_cv_macros(&db, "u1").unwrap();
        assert!(
            tex.contains("Ada \\{Lovelace\\}"),
            "braces must be escaped:\n{tex}"
        );
        assert!(tex.contains("100\\%"));
        assert!(tex.contains("\\&"));
        assert!(
            tex.contains("Co LLC"),
            "newlines must be flattened to spaces"
        );
        assert!(!tex.contains("Ada {Lovelace}"));
    }

    #[test]
    fn corrupt_settings_json_returns_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.db");
        {
            let db = Database::open(&path).unwrap();
            drop(db);
        }
        let raw = rusqlite::Connection::open(&path).unwrap();
        raw.execute(
            "INSERT INTO app_settings (key, value_json) VALUES ('core_settings', '{definitely not json')",
            [],
        )
        .unwrap();
        drop(raw);
        let db = Database::open(&path).unwrap();
        assert_eq!(db.get_settings().unwrap(), AppSettings::default());
    }

    #[test]
    fn group_widget_reports_real_7d_delta_and_current_year_totals() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let db = svc.db();
        for (pid, oct, nov1, latest) in [("m1", 5i64, 10i64, 15i64), ("m2", 8, 20, 22)] {
            db.upsert_profile(&stub_profile(pid)).unwrap();
            db.record_snapshot_and_papers(&stub_snapshot(pid, "2026-10-01", oct, &[]), &[])
                .unwrap();
            db.record_snapshot_and_papers(&stub_snapshot(pid, "2026-11-01", nov1, &[]), &[])
                .unwrap();
            db.record_snapshot_and_papers(
                &stub_snapshot(pid, "2026-11-08", latest, &[("2026", latest)]),
                &[],
            )
            .unwrap();
        }
        svc.create_or_update_group(
            Some("g1"),
            "Lab Group",
            vec!["m1".to_string(), "m2".to_string()],
            true,
        )
        .unwrap();
        svc.update_settings(&AppSettings {
            active_target_id: Some("group:g1".to_string()),
            ..AppSettings::default()
        })
        .unwrap();

        let ws = svc
            .get_widget_snapshot(Some(NaiveDate::from_ymd_opt(2026, 11, 8).unwrap()))
            .unwrap();
        assert_eq!(ws.target_id, "group:g1");
        assert_eq!(
            ws.delta_7d, 7,
            "group 7d delta must be a real 7-day sum (5+2)"
        );
        assert_eq!(ws.delta_30d, 24);
        assert_eq!(
            ws.current_year_citations, 37,
            "current-year citations must be summed yearly counts (15+22)"
        );
        assert_eq!(ws.current_year_label, "2026");
    }

    #[tokio::test]
    async fn sync_all_continues_after_single_profile_failure() {
        let mock = MockServer::start().await;

        for user in ["OKAY1", "OKAY2"] {
            Mock::given(method("GET"))
                .and(path("/citations"))
                .and(query_param("user", user))
                .respond_with(ResponseTemplate::new(200).set_body_string(mini_scholar_html("10")))
                .mount(&mock)
                .await;
        }
        Mock::given(method("GET"))
            .and(path("/citations"))
            .and(query_param("user", "BADP1"))
            .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
            .mount(&mock)
            .await;

        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: None,
        };
        let svc = CiteTrackService::in_memory(endpoints).unwrap();
        svc.add_profiles_input("OKAY1\nBADP1\nOKAY2").unwrap();
        svc.update_settings(&AppSettings {
            enable_enrichment: false,
            ..AppSettings::default()
        })
        .unwrap();

        let rep = svc.sync_all(None).await.unwrap();
        assert_eq!(
            rep.synced_profiles, 2,
            "healthy profiles must still sync after a failure"
        );
        assert!(
            rep.warnings.iter().any(|w| w.contains("BADP1")),
            "failure must be recorded as a warning: {:?}",
            rep.warnings
        );
        assert!(svc.db().latest_snapshot("OKAY1").unwrap().is_some());
        assert!(svc.db().latest_snapshot("OKAY2").unwrap().is_some());
        assert!(svc.db().latest_snapshot("BADP1").unwrap().is_none());
    }

    #[tokio::test]
    async fn paper_crossing_i10_and_i100_emits_both_events() {
        let mock = MockServer::start().await;
        let day1 = Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_string(mini_scholar_html("9")))
            .mount_as_scoped(&mock)
            .await;

        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: None,
        };
        let svc = CiteTrackService::in_memory(endpoints).unwrap();
        svc.add_profiles_input("EVT1").unwrap();
        svc.update_settings(&AppSettings {
            enable_enrichment: false,
            ..AppSettings::default()
        })
        .unwrap();
        svc.sync_all(Some("2026-11-01")).await.unwrap();
        drop(day1);

        let _day2 = Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_string(mini_scholar_html("105")))
            .mount_as_scoped(&mock)
            .await;
        let rep = svc.sync_all(Some("2026-11-08")).await.unwrap();

        let kinds: Vec<&str> = rep
            .new_notable_events
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect();
        assert!(
            kinds.contains(&"paper_i10"),
            "i10 crossing must fire: {kinds:?}"
        );
        assert!(
            kinds.contains(&"paper_i100"),
            "i100 crossing must also fire in the same sync: {kinds:?}"
        );
    }

    #[test]
    fn import_rejects_unsupported_bundle_version() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let json = serde_json::json!({
            "bundle_version": 2,
            "exported_at": "2026-11-08T00:00:00+00:00",
            "settings": AppSettings::default(),
            "profiles": [],
            "groups": [],
        })
        .to_string();
        assert!(
            svc.import_json(&json).is_err(),
            "bundle_version 2 must be rejected"
        );
    }

    #[test]
    fn import_rolls_back_atomically_on_mid_bundle_failure() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let db = svc.db();
        db.upsert_profile(&stub_profile("src1")).unwrap();
        let p = stub_paper("src1:p1", "src1", "Atomicity Probe Paper Title", 5);
        db.record_snapshot_and_papers(&stub_snapshot("src1", "2026-11-01", 5, &[]), &[p])
            .unwrap();

        let exported = export_json_string(db).unwrap();
        let mut bundle: serde_json::Value = serde_json::from_str(&exported).unwrap();
        let profiles = bundle["profiles"].as_array_mut().unwrap();
        let mut ghost = profiles[0].clone();
        ghost["profile"]["id"] = serde_json::json!("ghost");
        ghost["papers"] = serde_json::json!([]);
        ghost["snapshots"] = serde_json::json!([]);
        ghost["citing_works"] = serde_json::json!([{
            "id": "cw:bad",
            "cited_paper_id": "no-such-paper",
            "cited_paper_title": null,
            "title": "FK Violation Work",
            "authors": [],
            "venue": "",
            "pub_year": 2025,
            "doi_or_url": null,
            "intents": [],
            "is_influential": false,
            "is_self_citation": false,
            "institutions": [],
            "discovered_at": "2026-11-08T00:00:00+00:00"
        }]);
        profiles.push(ghost);

        let result = svc.import_json(&serde_json::to_string(&bundle).unwrap());
        assert!(
            result.is_err(),
            "FK-violating citing work must fail the import"
        );
        assert!(
            !svc.db()
                .list_profiles()
                .unwrap()
                .iter()
                .any(|p| p.id == "ghost"),
            "import must be atomic: no partial data may survive a failed import"
        );
    }

    #[test]
    fn import_accepts_legacy_bundles_without_paper_history() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let db = svc.db();
        db.upsert_profile(&stub_profile("src1")).unwrap();
        let p = stub_paper("src1:p1", "src1", "Legacy Bundle Compat Paper", 7);
        db.record_snapshot_and_papers(&stub_snapshot("src1", "2026-11-01", 7, &[]), &[p])
            .unwrap();

        let exported = export_json_string(db).unwrap();
        let mut bundle: serde_json::Value = serde_json::from_str(&exported).unwrap();
        for rec in bundle["profiles"].as_array_mut().unwrap() {
            rec.as_object_mut().unwrap().remove("paper_history");
        }
        let legacy = serde_json::to_string(&bundle).unwrap();

        let target = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let summary = target.import_json(&legacy).unwrap();
        assert_eq!(summary.profiles_merged, 1);
        assert_eq!(
            target
                .db()
                .latest_snapshot("src1")
                .unwrap()
                .unwrap()
                .total_citations,
            7
        );
    }

    #[test]
    fn count_self_citations_counts_only_matching_paper() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_profile(&stub_profile("u1")).unwrap();
        let p1 = stub_paper("u1:p1", "u1", "Self Citation Counting Paper", 30);
        let p2 = stub_paper("u1:p2", "u1", "Other Paper For Contrast Title", 20);
        db.record_snapshot_and_papers(&stub_snapshot("u1", "2026-11-01", 50, &[]), &[p1, p2])
            .unwrap();
        db.upsert_citing_work(&stub_citing_work("cw:1", "u1:p1", true))
            .unwrap();
        db.upsert_citing_work(&stub_citing_work("cw:2", "u1:p1", false))
            .unwrap();
        db.upsert_citing_work(&stub_citing_work("cw:3", "u1:p2", true))
            .unwrap();

        assert_eq!(db.count_self_citations("u1:p1").unwrap(), 1);
        assert_eq!(db.count_self_citations("u1:p2").unwrap(), 1);
        assert_eq!(db.count_self_citations("u1:missing").unwrap(), 0);
    }

    const DAY1_HTML: &str = r#"
    <html><body>
      <div id="gsc_prf_in">Dr. Ada Lovelace</div>
      <div class="gsc_prf_il">Professor of Computer Science, Analytical Lab</div>
      <table id="gsc_rsb_st">
        <tr><td class="gsc_rsb_std">98</td><td class="gsc_rsb_std">90</td></tr>
        <tr><td class="gsc_rsb_std">3</td><td class="gsc_rsb_std">3</td></tr>
        <tr><td class="gsc_rsb_std">2</td><td class="gsc_rsb_std">2</td></tr>
      </table>
      <div class="gsc_md_hist_b">
        <span class="gsc_g_t">2024</span><span class="gsc_g_t">2025</span><span class="gsc_g_t">2026</span>
        <a class="gsc_g_a"><span class="gsc_g_al">20</span></a>
        <a class="gsc_g_a"><span class="gsc_g_al">38</span></a>
        <a class="gsc_g_a"><span class="gsc_g_al">40</span></a>
      </div>
      <table id="gsc_a_b">
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P1">Agentic Security in Large Language Models</a>
            <div class="gs_gray">A Lovelace, C Babbage</div>
            <div class="gs_gray">IEEE Symposium on Security and Privacy</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">60</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2024</span></td>
        </tr>
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P2">Formal Verification of Neural Compilers</a>
            <div class="gs_gray">A Lovelace</div>
            <div class="gs_gray">POPL</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">25*</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2025</span></td>
        </tr>
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P3">Privacy-Preserving Federated Edge Inference</a>
            <div class="gs_gray">A Lovelace, G Hopper</div>
            <div class="gs_gray">USENIX Security</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">9</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2025</span></td>
        </tr>
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P4">Benchmarking Autonomous Multi-Agent Workflows</a>
            <div class="gs_gray">A Lovelace</div>
            <div class="gs_gray">NeurIPS</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">4</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2026</span></td>
        </tr>
      </table>
    </body></html>
    "#;

    const DAY2_HTML: &str = r#"
    <html><body>
      <div id="gsc_prf_in">Dr. Ada Lovelace</div>
      <div class="gsc_prf_il">Professor of Computer Science, Analytical Lab</div>
      <table id="gsc_rsb_st">
        <tr><td class="gsc_rsb_std">105</td><td class="gsc_rsb_std">97</td></tr>
        <tr><td class="gsc_rsb_std">4</td><td class="gsc_rsb_std">4</td></tr>
        <tr><td class="gsc_rsb_std">3</td><td class="gsc_rsb_std">3</td></tr>
      </table>
      <div class="gsc_md_hist_b">
        <span class="gsc_g_t">2024</span><span class="gsc_g_t">2025</span><span class="gsc_g_t">2026</span>
        <a class="gsc_g_a"><span class="gsc_g_al">20</span></a>
        <a class="gsc_g_a"><span class="gsc_g_al">38</span></a>
        <a class="gsc_g_a"><span class="gsc_g_al">47</span></a>
      </div>
      <table id="gsc_a_b">
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P1">Agentic Security in Large Language Models</a>
            <div class="gs_gray">A Lovelace, C Babbage</div>
            <div class="gs_gray">IEEE Symposium on Security and Privacy</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">65</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2024</span></td>
        </tr>
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P2">Formal Verification of Neural Compilers</a>
            <div class="gs_gray">A Lovelace</div>
            <div class="gs_gray">POPL</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">25</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2025</span></td>
        </tr>
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P3">Privacy-Preserving Federated Edge Inference</a>
            <div class="gs_gray">A Lovelace, G Hopper</div>
            <div class="gs_gray">USENIX Security</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">11</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2025</span></td>
        </tr>
        <tr class="gsc_a_tr">
          <td class="gsc_a_t">
            <a class="gsc_a_at" href="/citations?view_op=view_citation&citation_for_view=ADA01:P4">Benchmarking Autonomous Multi-Agent Workflows</a>
            <div class="gs_gray">A Lovelace</div>
            <div class="gs_gray">NeurIPS</div>
          </td>
          <td class="gsc_a_c"><a class="gsc_a_ac">4</a></td>
          <td class="gsc_a_y"><span class="gsc_a_h">2026</span></td>
        </tr>
      </table>
    </body></html>
    "#;

    #[test]
    fn parses_scholar_urls_and_batches() {
        let batch = "
            https://scholar.google.com/citations?user=ABC_123-xyz&hl=en
            # comment line
            DEF987654
        ";
        let ids = extract_multiple_scholar_ids(batch).unwrap();
        assert_eq!(ids, vec!["ABC_123-xyz", "DEF987654"]);
    }

    #[tokio::test]
    async fn end_to_end_sync_enrichment_milestones_share_cards_and_portability() {
        let mock = MockServer::start().await;

        // Mock OpenAlex search + citing works
        Mock::given(method("GET"))
            .and(path("/works"))
            .and(query_param("per-page", "3"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "results": [{
                    "id": "https://openalex.org/W1001",
                    "title": "Agentic Security in Large Language Models",
                    "doi": "https://doi.org/10.1109/SP.2024.01",
                    "publication_year": 2024,
                    "topics": [
                        {"display_name": "Agentic AI Security", "score": 0.96},
                        {"display_name": "Large Language Models", "score": 0.91}
                    ]
                }]
            })))
            .mount(&mock)
            .await;

        Mock::given(method("GET"))
            .and(path("/works"))
            .and(query_param("filter", "cites:W1001"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "results": [
                    {
                        "id": "https://openalex.org/W9001",
                        "title": "Defending Tool-Calling Agents Against Prompt Injection",
                        "publication_year": 2026,
                        "authorships": [{
                            "author": {"display_name": "Alan Turing"},
                            "institutions": [{"display_name": "MIT CSAIL", "country_code": "US"}]
                        }],
                        "primary_location": {"source": {"display_name": "ACM CCS"}}
                    },
                    {
                        "id": "https://openalex.org/W9002",
                        "title": "Follow-up Notes on Analytical Engines",
                        "publication_year": 2026,
                        "authorships": [{
                            "author": {"display_name": "Ada Lovelace"},
                            "institutions": [{"display_name": "Analytical Lab", "country_code": "GB"}]
                        }],
                        "primary_location": {"source": {"display_name": "ArXiv"}}
                    }
                ]
            })))
            .mount(&mock)
            .await;

        // Mock Semantic Scholar search + intents
        Mock::given(method("GET"))
            .and(path("/paper/search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{
                    "paperId": "S2_1001",
                    "title": "Agentic Security in Large Language Models",
                    "influentialCitationCount": 8,
                    "s2FieldsOfStudy": [{"category": "Computer Science"}]
                }]
            })))
            .mount(&mock)
            .await;

        Mock::given(method("GET"))
            .and(path("/paper/S2_1001/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{
                    "intents": ["methodology", "extends"],
                    "isInfluential": true,
                    "citingPaper": {
                        "paperId": "S2_9001",
                        "title": "Defending Tool-Calling Agents Against Prompt Injection",
                        "venue": "ACM CCS",
                        "year": 2026,
                        "authors": [{"name": "Alan Turing"}],
                        "externalIds": {"DOI": "10.1145/ccs.2026.99"}
                    }
                }]
            })))
            .mount(&mock)
            .await;

        // Mount Day 1 Scholar HTML
        let scholar_day1 = Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_string(DAY1_HTML))
            .mount_as_scoped(&mock)
            .await;

        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: None,
        };

        let svc = CiteTrackService::in_memory(endpoints.clone()).unwrap();
        let added = svc.add_profiles_input("ADA01").unwrap();
        assert_eq!(added.len(), 1);

        // Sync Day 1 (2026-10-15)
        let rep1 = svc.sync_all(Some("2026-10-15")).await.unwrap();
        assert_eq!(rep1.synced_profiles, 1);

        // Star Paper P1 and verify Road to h+1 on Day 1:
        // Day 1 counts: [60, 25, 9, 4], explicit h=3 -> target h=4!
        // Papers >= 4 is ALREADY 4 ([60, 25, 9, 4]) if computed, wait: Day 1 P4 has 4, let's check h_index_plan!
        svc.set_paper_starred("ADA01:P1", true).unwrap();

        let state1 = svc
            .get_dashboard_state(
                Some("ADA01"),
                Some(NaiveDate::from_ymd_opt(2026, 10, 15).unwrap()),
            )
            .unwrap();
        assert_eq!(state1.latest_snapshot.as_ref().unwrap().total_citations, 98);
        assert_eq!(state1.starred_papers.len(), 1);

        // Verify Year Snapshot was automatically created for 2026
        assert!(state1
            .time_machine_points
            .iter()
            .any(|pt| pt.is_year_snapshot));

        drop(scholar_day1);

        // Mount Day 2 Scholar HTML (Total crosses 100 -> 105, h-index 3 -> 4, P3 crosses i10 9 -> 11, starred P1 +5)
        let scholar_day2 = Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_string(DAY2_HTML))
            .mount_as_scoped(&mock)
            .await;

        let rep2 = svc.sync_all(Some("2026-11-06")).await.unwrap();
        assert_eq!(rep2.total_new_citations, 7);

        // Check notable events emitted on Day 2
        let kinds: Vec<&str> = rep2
            .new_notable_events
            .iter()
            .map(|e| e.event_kind.as_str())
            .collect();
        assert!(kinds.contains(&"milestone_total")); // crossed 100!
        assert!(kinds.contains(&"h_index_up")); // 3 -> 4!
        assert!(kinds.contains(&"starred_cited")); // P1 starred +5!
        assert!(kinds.contains(&"paper_i10")); // P3 9 -> 11!

        let ref_day2 = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        let state2 = svc
            .get_dashboard_state(Some("ADA01"), Some(ref_day2))
            .unwrap();
        assert_eq!(state2.delta_30d, 7);
        // Day-2 sync IS today's snapshot: +7 since the day-open baseline
        // (Day 1's 98) renders with the arrow, not a stale 30-day number.
        assert_eq!(state2.menu_bar_label, "105 ↑7");

        let analytics = state2.analytics.unwrap();
        // Verify OpenAlex + S2 fused citing works & self-citation detection!
        assert_eq!(analytics.self_citations, 1);
        assert_eq!(analytics.independent_citations, 104);
        assert_eq!(analytics.intent_breakdown.methodology, 1);
        assert_eq!(analytics.intent_breakdown.extends, 1);
        assert_eq!(analytics.intent_breakdown.influential_count, 1);
        assert_eq!(analytics.top_institutions[0].institution, "MIT CSAIL");

        // Verify Road to h+1 (h=4 -> target 5; counts are [65, 25, 11, 4]; 3 papers >= 5, P4 has 4 -> needs +1 AND 1 new paper!)
        assert_eq!(analytics.h_index_plan.current_h_index, 4);
        assert_eq!(analytics.h_index_plan.target_h_index, 5);

        // Verify CAPTCHA / 429 safe abort preserves 105 citations!
        drop(scholar_day2);
        let _captcha_mock = Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(429).set_body_string("Too Many Requests"))
            .mount_as_scoped(&mock)
            .await;
        let rep_captcha = svc.sync_all(Some("2026-11-07")).await.unwrap();
        assert_eq!(rep_captcha.synced_profiles, 0);
        assert_eq!(rep_captcha.warnings.len(), 1);
        assert_eq!(
            svc.db
                .latest_snapshot("ADA01")
                .unwrap()
                .unwrap()
                .total_citations,
            105
        );

        // Verify all 5 Share Card PNG themes render crisp valid PNG headers
        for &theme in ShareCardTheme::all() {
            let png = svc.render_share_card_png_bytes("ADA01", theme).unwrap();
            assert!(png.len() > 5_000, "PNG too small for {:?}", theme);
            assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n");
        }

        // Verify LaTeX CV & Tenure Markdown export
        let tex = svc.export_latex_macros("ADA01").unwrap();
        assert!(tex.contains("\\newcommand{\\TotalCitations}{105}"));
        assert!(tex.contains("\\newcommand{\\IndependentCitations}{104}"));

        let md = svc.export_tenure_markdown("ADA01").unwrap();
        assert!(md.contains("MIT CSAIL"));

        // Verify WidgetSnapshot generation
        let wsnap = svc.get_widget_snapshot(Some(ref_day2)).unwrap();
        assert_eq!(wsnap.formatted_total, "105");
        assert_eq!(wsnap.formatted_delta, "+7");
        assert!(!wsnap.highlighted_papers.is_empty());

        // Verify lossless JSON export & non-destructive merge import into a fresh DB
        let exported = svc.export_json().unwrap();
        let svc_restored = CiteTrackService::in_memory(endpoints).unwrap();
        let imp = svc_restored.import_json(&exported).unwrap();
        assert_eq!(imp.profiles_merged, 1);
        assert!(imp.snapshots_merged >= 2);
        let restored_state = svc_restored
            .get_dashboard_state(Some("ADA01"), Some(ref_day2))
            .unwrap();
        assert_eq!(restored_state.latest_snapshot.unwrap().total_citations, 105);
        assert_eq!(restored_state.starred_papers.len(), 1);

        // Historical per-paper counts must survive round-trip: day-1 snapshot (2026-10-15)
        // recorded P1=60, P3=9; after import the day-1 snapshot must still show those
        // counts rather than today's day-2 numbers.
        let restored_db = svc_restored.db();
        let day1_snaps: Vec<_> = restored_db
            .list_snapshots("ADA01")
            .unwrap()
            .into_iter()
            .filter(|s| s.captured_date == "2026-10-15" && !s.is_year_snapshot)
            .collect();
        assert_eq!(day1_snaps.len(), 1);
        let day1_state = restored_db
            .get_time_machine_state(day1_snaps[0].id)
            .unwrap();
        let day1_papers = day1_state.unwrap().papers_at_date;
        let p1_day1 = day1_papers
            .iter()
            .find(|(pid, ..)| pid == "ADA01:P1")
            .expect("P1 present in day-1 history");
        assert_eq!(
            p1_day1.2, 60,
            "historical per-paper count must survive round-trip (was being clobbered with day-2 65)"
        );
        let p3_day1 = day1_papers
            .iter()
            .find(|(pid, ..)| pid == "ADA01:P3")
            .expect("P3 present in day-1 history");
        assert_eq!(p3_day1.2, 9, "P3 day-1 count must be 9, not day-2 11");
    }

    #[test]
    fn swift_widgetkit_snapshot_schema_parity() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let snap = svc.get_widget_snapshot(None).unwrap();
        let val = serde_json::to_value(&snap).unwrap();
        let obj = val.as_object().unwrap();

        // Exact snake_case keys expected by platforms/macos/CiteTrackWidgets/Sources/CiteTrackWidgets/WidgetSnapshot.swift
        let swift_coding_keys = [
            "schema_version",
            "generated_at",
            "target_id",
            "display_name",
            "subtitle",
            "menu_bar_text",
            "total_citations",
            "formatted_total",
            "delta_7d",
            "delta_30d",
            "formatted_delta",
            "h_index",
            "i10_index",
            "independent_ratio_pct",
            "sparkline_points",
            "sparkline_labels",
            "h_index_road_line",
            "rising_topic",
            "notable_headline",
            "highlighted_papers",
        ];
        for key in swift_coding_keys {
            assert!(
                obj.contains_key(key),
                "Missing Swift WidgetKit CodingKey `{key}` in Rust WidgetSnapshot JSON"
            );
        }
    }

    #[tokio::test]
    async fn handles_sparse_scholar_histogram_and_null_api_arrays() {
        let sparse_html = r#"
        <html><body>
          <div id="gsc_prf_in">Dr. Donald Knuth</div>
          <div class="gsc_prf_il">Stanford University</div>
          <table id="gsc_rsb_st">
            <tr><td class="gsc_rsb_std">77</td><td class="gsc_rsb_std">77</td></tr>
            <tr><td class="gsc_rsb_std">1</td><td class="gsc_rsb_std">1</td></tr>
            <tr><td class="gsc_rsb_std">1</td><td class="gsc_rsb_std">1</td></tr>
          </table>
          <div class="gsc_md_hist_b">
            <span class="gsc_g_t">2022</span>
            <span class="gsc_g_t">2023</span>
            <span class="gsc_g_t">2024</span>
            <span class="gsc_g_t">2025</span>
            <a class="gsc_g_a" style="top:8px;left:10px;z-index:4"><span class="gsc_g_al">12</span></a>
            <a class="gsc_g_a" style="top:8px;left:60px;z-index:2"><span class="gsc_g_al">25</span></a>
            <a class="gsc_g_a" style="top:8px;left:90px;z-index:1"><span class="gsc_g_al">40</span></a>
          </div>
          <table id="gsc_a_b">
            <tr class="gsc_a_tr">
              <td class="gsc_a_t">
                <a class="gsc_a_at" href="/citations?citation_for_view=DK01:P1">Literate Programming Revisited</a>
                <div class="gs_gray">D Knuth</div>
                <div class="gs_gray">CACM</div>
              </td>
              <td class="gsc_a_c"><a class="gsc_a_ac">77*</a></td>
              <td class="gsc_a_y"><span class="gsc_a_h">2022</span></td>
            </tr>
          </table>
        </body></html>
        "#;

        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_string(sparse_html))
            .mount(&mock)
            .await;

        // Live-style OpenAlex & S2 payloads containing explicit JSON `null` arrays
        Mock::given(method("GET"))
            .and(path("/works"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "results": [{
                    "id": "https://openalex.org/W777",
                    "title": "Literate Programming Revisited",
                    "doi": null,
                    "publication_year": 2022,
                    "topics": null,
                    "concepts": [{"display_name": "Programming Languages", "level": 1, "score": 0.9}],
                    "authorships": [{"author": {"display_name": "Donald Knuth"}, "institutions": null}]
                }]
            })))
            .mount(&mock)
            .await;

        Mock::given(method("GET"))
            .and(path("/paper/search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{
                    "paperId": "S2_777",
                    "title": "Literate Programming Revisited",
                    "influentialCitationCount": null,
                    "s2FieldsOfStudy": null
                }]
            })))
            .mount(&mock)
            .await;

        Mock::given(method("GET"))
            .and(path("/paper/S2_777/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": [{
                    "intents": null,
                    "isInfluential": null,
                    "citingPaper": {
                        "paperId": "S2_CITE1",
                        "title": "Structured Documentation in Compilers",
                        "venue": null,
                        "year": 2025,
                        "authors": null,
                        "externalIds": null
                    }
                }]
            })))
            .mount(&mock)
            .await;

        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: None,
        };
        let svc = CiteTrackService::in_memory(endpoints).unwrap();
        svc.add_profiles_input("DK01").unwrap();
        let rep = svc.sync_all(Some("2026-11-07")).await.unwrap();
        assert_eq!(rep.synced_profiles, 1);

        let dash = svc.get_dashboard_state(Some("DK01"), None).unwrap();
        let snap = dash.latest_snapshot.unwrap();
        assert_eq!(snap.yearly_counts.get("2022"), Some(&12));
        assert_eq!(snap.yearly_counts.get("2023"), Some(&0)); // omitted bar accurately filled with 0!
        assert_eq!(snap.yearly_counts.get("2024"), Some(&25));
        assert_eq!(snap.yearly_counts.get("2025"), Some(&40));
        assert_eq!(dash.all_papers[0].citation_count, 77); // stripped '*' cleanly!
        assert!(!dash.recent_citing_works.is_empty());
    }

    #[tokio::test]
    async fn polite_pool_email_persists_and_forwards_mailto_to_openalex() {
        let mock = MockServer::start().await;

        Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_string(DAY1_HTML))
            .mount(&mock)
            .await;

        Mock::given(method("GET"))
            .and(path("/works"))
            .and(query_param("mailto", "ada@analytical.org"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "results": [{
                    "id": "https://openalex.org/W1001",
                    "title": "Agentic Security in Large Language Models",
                    "doi": "10.1109/SP.2024.01",
                    "publication_year": 2024,
                    "topics": [{"display_name": "Agentic AI Security", "score": 0.95}]
                }]
            })))
            .expect(1..)
            .mount(&mock)
            .await;

        Mock::given(method("GET"))
            .and(path("/paper/search"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "data": []
            })))
            .mount(&mock)
            .await;

        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: Some("default-pool@citetrack.org".to_string()),
        };
        let svc = CiteTrackService::in_memory(endpoints).unwrap();
        let mut settings = svc.db().get_settings().unwrap();
        assert_eq!(settings.polite_pool_email, None);
        settings.polite_pool_email = Some("  ada@analytical.org  ".to_string());
        svc.update_settings(&settings).unwrap();

        let loaded = svc.db().get_settings().unwrap();
        assert_eq!(
            loaded.polite_pool_email.as_deref(),
            Some("  ada@analytical.org  ")
        );

        svc.add_profiles_input("ADA01").unwrap();
        let rep = svc.sync_all(Some("2026-10-15")).await.unwrap();
        assert_eq!(rep.synced_profiles, 1);

        let dash = svc.get_dashboard_state(Some("ADA01"), None).unwrap();
        assert_eq!(
            dash.all_papers[0].doi.as_deref(),
            Some("https://doi.org/10.1109/SP.2024.01")
        );
    }

    #[tokio::test]
    async fn s2_rate_limit_short_circuits_enrichment_for_remaining_papers() {
        let mock = MockServer::start().await;

        // Two distinct papers so enrichment loops twice.
        Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"<html><body><div id="gsc_prf_in">Dr. Two Papers</div>
                <table id="gsc_a_b">
                  <tr class="gsc_a_tr"><td class="gsc_a_t"><a class="gsc_a_at" href="/citations?citation_for_view=T:P1">Alpha Benchmark Systems Paper</a></td><td class="gsc_a_c"><a class="gsc_a_ac">7</a></td><td class="gsc_a_y"><span class="gsc_a_h">2024</span></td></tr>
                  <tr class="gsc_a_tr"><td class="gsc_a_t"><a class="gsc_a_at" href="/citations?citation_for_view=T:P2">Beta Federated Learning Networks Paper</a></td><td class="gsc_a_c"><a class="gsc_a_ac">5</a></td><td class="gsc_a_y"><span class="gsc_a_h">2025</span></td></tr>
                </table></body></html>"#
            ))
            .mount(&mock)
            .await;

        Mock::given(method("GET"))
            .and(path("/works"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "results": [] })))
            .mount(&mock)
            .await;

        // S2 rate-limits the very first search; remaining papers must not
        // keep hammering the endpoint within the same sync cycle.
        Mock::given(method("GET"))
            .and(path("/paper/search"))
            .respond_with(ResponseTemplate::new(429))
            .expect(1)
            .mount(&mock)
            .await;

        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: None,
        };
        let svc = CiteTrackService::in_memory(endpoints).unwrap();
        svc.add_profiles_input("S2T01").unwrap();
        let rep = svc.sync_profile("S2T01", None).await.unwrap();
        assert_eq!(rep.synced_profiles, 1);

        // Verifies every mounted expect(): the S2 search endpoint was hit
        // exactly once despite two papers awaiting enrichment.
        mock.verify().await;
    }

    #[tokio::test]
    async fn sync_if_due_skips_while_manual_sync_in_flight() {
        let mock = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/citations"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(mini_scholar_html("3"))
                    .set_delay(std::time::Duration::from_millis(600)),
            )
            .mount(&mock)
            .await;
        let endpoints = ProviderEndpoints {
            scholar_base_url: mock.uri(),
            openalex_base_url: mock.uri(),
            s2_base_url: mock.uri(),
            polite_pool_email: None,
        };
        let svc = CiteTrackService::in_memory(endpoints).unwrap();
        svc.add_profiles_input("LOCK01").unwrap();

        // A manual sync is running (holds the shared sync lock)...
        let manual_svc = svc.clone();
        let manual = tokio::spawn(async move { manual_svc.sync_all(None).await });
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;

        // ...so a concurrent scheduler tick must skip, not run a second sync.
        let res = svc.sync_if_due().await.unwrap();
        assert!(
            res.is_none(),
            "sync_if_due must skip while a manual sync holds the lock"
        );

        manual.await.unwrap().unwrap();
    }

    #[test]
    fn normalizes_doi_and_rejects_unsafe_url_schemes() {
        use crate::providers::normalize_doi_or_http_url;
        assert_eq!(
            normalize_doi_or_http_url("10.1145/1234.5678").as_deref(),
            Some("https://doi.org/10.1145/1234.5678")
        );
        assert_eq!(
            normalize_doi_or_http_url("DOI:10.1038/nature12373").as_deref(),
            Some("https://doi.org/10.1038/nature12373")
        );
        assert_eq!(
            normalize_doi_or_http_url("https://openalex.org/W123").as_deref(),
            Some("https://openalex.org/W123")
        );
        assert_eq!(normalize_doi_or_http_url("javascript:alert(1)"), None);
        assert_eq!(normalize_doi_or_http_url("file:///C:/Windows/win.ini"), None);
        assert_eq!(normalize_doi_or_http_url("https://evil.com/a b"), None);
    }

    // --- Auto-sync due logic ----------------------------------------------

    #[test]
    fn is_target_due_flags_never_synced_profiles() {
        assert!(is_target_due(None, 24, Utc::now()));
    }

    #[test]
    fn is_target_due_respects_refresh_interval() {
        let now = Utc::now();
        let fresh = (now - chrono::Duration::hours(2)).to_rfc3339();
        let stale = (now - chrono::Duration::hours(25)).to_rfc3339();
        assert!(!is_target_due(Some(&fresh), 24, now));
        assert!(is_target_due(Some(&stale), 24, now));
    }

    #[test]
    fn is_target_due_clamps_zero_interval_to_one_hour() {
        let now = Utc::now();
        let one_minute_ago = (now - chrono::Duration::minutes(1)).to_rfc3339();
        let two_hours_ago = (now - chrono::Duration::hours(2)).to_rfc3339();
        assert!(!is_target_due(Some(&one_minute_ago), 0, now));
        assert!(is_target_due(Some(&two_hours_ago), 0, now));
    }

    #[test]
    fn is_target_due_treats_unparseable_timestamp_as_due() {
        assert!(is_target_due(Some("not-a-date"), 24, Utc::now()));
    }

    #[test]
    fn report_hit_rate_limit_matches_warning_text() {
        assert!(report_hit_rate_limit(&[
            "Profile x: Scholar rate-limited (HTTP status 429)".to_string()
        ]));
        assert!(report_hit_rate_limit(&[
            "Profile x: sync failed: rate limit exceeded".to_string()
        ]));
        assert!(!report_hit_rate_limit(&["Profile x: sync failed: boom".to_string()]));
        assert!(!report_hit_rate_limit(&[]));
    }

    #[tokio::test]
    async fn sync_if_due_is_noop_without_profiles() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        assert!(svc.sync_if_due().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn sync_if_due_skips_freshly_synced_profiles() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let mut p = stub_profile("TEST1");
        p.last_synced_at = Some(Utc::now().to_rfc3339());
        svc.db().upsert_profile(&p).unwrap();
        assert!(svc.sync_if_due().await.unwrap().is_none());
    }
}
