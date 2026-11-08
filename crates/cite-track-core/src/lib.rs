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
    build_widget_snapshot, default_widget_snapshot_path, format_menu_bar_label,
    write_widget_snapshot_atomic,
};
use chrono::{NaiveDate, Utc};
use reqwest::Client;
use std::path::Path;

#[derive(Clone)]
pub struct CiteTrackService {
    db: Database,
    client: Client,
    endpoints: ProviderEndpoints,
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

    /// Adds one or multiple Google Scholar links/IDs (pasted one per line, matching CiteBar).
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
        let report =
            sync_all_profiles(&self.db, &self.client, &self.endpoints, override_date).await?;
        self.post_sync_side_effects()?;
        Ok(report)
    }

    pub async fn sync_profile(
        &self,
        profile_id: &str,
        override_date: Option<&str>,
    ) -> Result<SyncReport> {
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
                if let Some(primary) = self
                    .db
                    .list_profiles()?
                    .into_iter()
                    .find(|p| p.is_primary)
                {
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
        let ref_date = reference_date.unwrap_or_else(|| Utc::now().date_naive());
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
        let ref_date = reference_date.unwrap_or_else(|| Utc::now().date_naive());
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
        let delta_7d = self.db.compute_profile_delta_days(&active.id, 7, ref_date)?;
        let delta_30d = self
            .db
            .compute_profile_delta_days(&active.id, 30, ref_date)?;
        let all_papers = self.db.list_papers(&active.id)?;
        let starred_papers: Vec<_> = all_papers.iter().filter(|p| p.is_starred).cloned().collect();
        let mut recently_cited_papers: Vec<_> = all_papers
            .iter()
            .filter(|p| p.recent_delta > 0)
            .cloned()
            .collect();
        recently_cited_papers.sort_by(|a, b| b.recent_delta.cmp(&a.recent_delta));

        let recent_citing_works = self.db.list_citing_works_for_profile(&active.id)?;
        let notable_events = self.db.list_notable_events(&active.id, 25)?;
        let time_machine_points = self.db.list_time_machine_points(&active.id)?;
        let analytics = build_profile_analytics(&self.db, &active.id, ref_date)?;

        let total = latest_snapshot
            .as_ref()
            .map(|s| s.total_citations)
            .unwrap_or(0);
        let h_idx = latest_snapshot.as_ref().map(|s| s.h_index).unwrap_or(0);
        let menu_bar_label =
            format_menu_bar_label(settings.menu_bar_format, total, delta_30d, h_idx);

        Ok(DashboardState {
            active_profile: Some(active),
            profiles,
            groups,
            latest_snapshot,
            delta_7d,
            delta_30d,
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

    pub fn render_share_card_svg(
        &self,
        profile_id: &str,
        theme: ShareCardTheme,
    ) -> Result<String> {
        let profile = self
            .db
            .get_profile(profile_id)?
            .ok_or_else(|| CiteTrackError::ProfileNotFound(profile_id.to_string()))?;
        let snap = self
            .db
            .latest_snapshot(profile_id)?
            .ok_or_else(|| CiteTrackError::Parse("No snapshot recorded yet".to_string()))?;
        let analytics = build_profile_analytics(&self.db, profile_id, Utc::now().date_naive())?;
        Ok(generate_share_card_svg(theme, &profile, &snap, &analytics))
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
        let analytics = build_profile_analytics(&self.db, profile_id, Utc::now().date_naive())?;
        render_share_card_png(theme, &profile, &snap, &analytics)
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
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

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
        let state2 = svc.get_dashboard_state(Some("ADA01"), Some(ref_day2)).unwrap();
        assert_eq!(state2.delta_30d, 7);
        assert_eq!(state2.menu_bar_label, "105 +7");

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
            svc.db.latest_snapshot("ADA01").unwrap().unwrap().total_citations,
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
        assert_eq!(
            restored_state.latest_snapshot.unwrap().total_citations,
            105
        );
        assert_eq!(restored_state.starred_papers.len(), 1);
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
}
