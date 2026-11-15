use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProviderEndpoints {
    pub scholar_base_url: String,
    pub openalex_base_url: String,
    pub s2_base_url: String,
    pub polite_pool_email: Option<String>,
}

impl Default for ProviderEndpoints {
    fn default() -> Self {
        Self {
            scholar_base_url: "https://scholar.google.com".to_string(),
            openalex_base_url: "https://api.openalex.org".to_string(),
            s2_base_url: "https://api.semanticscholar.org/graph/v1".to_string(),
            polite_pool_email: Some("citetrack-local@citetrack.org".to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MenuBarFormat {
    #[default]
    TotalAndDelta,
    TotalAndHIndex,
    TotalOnly,
    DeltaOnly,
    MinimalIconUntilChange,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WidgetPreset {
    MicroPill,
    #[default]
    CompactCard,
    LabCard,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ShareCardTheme {
    Record,
    Night,
    Gazette,
    Certificate,
    Glass,
}

impl ShareCardTheme {
    pub fn all() -> &'static [ShareCardTheme] {
        &[
            ShareCardTheme::Record,
            ShareCardTheme::Night,
            ShareCardTheme::Gazette,
            ShareCardTheme::Certificate,
            ShareCardTheme::Glass,
        ]
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ShareCardTheme::Record => "record",
            ShareCardTheme::Night => "night",
            ShareCardTheme::Gazette => "gazette",
            ShareCardTheme::Certificate => "certificate",
            ShareCardTheme::Glass => "glass",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppSettings {
    pub refresh_interval_hours: u32,
    pub menu_bar_format: MenuBarFormat,
    pub widget_preset: WidgetPreset,
    pub widget_locked_click_through: bool,
    pub launch_at_login: bool,
    pub quiet_notifications: bool,
    pub auto_backup_dir: Option<String>,
    pub latex_metrics_path: Option<String>,
    pub enable_enrichment: bool,
    pub active_target_id: Option<String>, // profile_id or "group:<id>"
    #[serde(default)]
    pub polite_pool_email: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            refresh_interval_hours: 24,
            menu_bar_format: MenuBarFormat::TotalAndDelta,
            widget_preset: WidgetPreset::CompactCard,
            widget_locked_click_through: false,
            launch_at_login: false,
            quiet_notifications: false,
            auto_backup_dir: None,
            latex_metrics_path: None,
            enable_enrichment: true,
            active_target_id: None,
            polite_pool_email: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub id: String,
    pub display_name: String,
    pub affiliation: String,
    pub avatar_url: Option<String>,
    pub scholar_url: String,
    pub openalex_author_id: Option<String>,
    pub s2_author_id: Option<String>,
    pub orcid: Option<String>,
    pub is_primary: bool,
    pub created_at: String,
    pub last_synced_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileGroup {
    pub id: String,
    pub name: String,
    pub deduplicate_shared_papers: bool,
    pub member_profile_ids: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GroupSummary {
    pub group: ProfileGroup,
    pub total_citations: i64,
    pub delta_30d: i64,
    /// Conservative group label: `30d` only when EVERY member's history
    /// spans the full window; otherwise `since <oldest member baseline>`.
    #[serde(default)]
    pub delta_label: String,
    pub combined_h_index: i64,
    pub unique_papers_count: usize,
    pub member_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub id: i64,
    pub profile_id: String,
    pub captured_date: String,
    pub captured_at: String,
    pub is_year_snapshot: bool,
    pub total_citations: i64,
    pub total_citations_5y: i64,
    pub h_index: i64,
    pub h_index_5y: i64,
    pub i10_index: i64,
    pub i10_index_5y: i64,
    pub yearly_counts: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PaperTopic {
    pub name: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Paper {
    pub id: String,
    pub profile_id: String,
    pub title: String,
    pub normalized_title: String,
    pub authors_text: String,
    pub venue: String,
    pub pub_year: Option<i32>,
    pub citation_count: i64,
    pub recent_delta: i64,
    pub is_starred: bool,
    pub doi: Option<String>,
    pub openalex_work_id: Option<String>,
    pub s2_paper_id: Option<String>,
    pub topics: Vec<PaperTopic>,
    pub independent_citations: i64,
    pub self_citations: i64,
    pub influential_citations: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CitingInstitution {
    pub name: String,
    pub country: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CitingWork {
    pub id: String,
    pub cited_paper_id: String,
    pub cited_paper_title: Option<String>,
    pub title: String,
    pub authors: Vec<String>,
    pub venue: String,
    pub pub_year: Option<i32>,
    pub doi_or_url: Option<String>,
    pub intents: Vec<String>,
    pub is_influential: bool,
    pub is_self_citation: bool,
    pub institutions: Vec<CitingInstitution>,
    pub discovered_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NotableEvent {
    pub id: i64,
    pub profile_id: String,
    pub paper_id: Option<String>,
    pub event_kind: String,
    pub title: String,
    pub detail: String,
    pub delta_value: i64,
    pub is_read: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HIndexCandidatePaper {
    pub paper_id: String,
    pub title: String,
    pub current_citations: i64,
    pub needed_for_target: i64,
    pub rank: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HIndexMilestonePlan {
    pub current_h_index: i64,
    pub target_h_index: i64,
    pub papers_already_meeting_target: usize,
    pub additional_papers_needed: usize,
    pub minimum_total_citations_needed: i64,
    pub summary_line: String,
    pub closest_papers: Vec<HIndexCandidatePaper>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TopicMomentum {
    pub topic: String,
    pub total_citations: i64,
    pub delta_30d: i64,
    pub delta_90d: i64,
    pub paper_count: usize,
    pub share_pct: f64,
    pub momentum_score: f64,
    pub top_paper_title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct IntentBreakdown {
    pub methodology: usize,
    pub extends: usize,
    pub background: usize,
    pub uncategorized: usize,
    pub influential_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InstitutionImpact {
    pub institution: String,
    pub country: Option<String>,
    pub citing_works_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CountryImpact {
    pub country: String,
    pub citing_works_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CitationAnalytics {
    pub profile_id: String,
    pub total_citations: i64,
    pub independent_citations: i64,
    pub self_citations: i64,
    pub independent_ratio_pct: f64,
    pub influential_citations: i64,
    pub delta_7d: i64,
    pub delta_30d: i64,
    pub delta_90d: i64,
    /// Honest label for the 30d delta (`"30d"` once a true 30-day baseline
    /// exists, otherwise `"since YYYY-MM-DD"`).
    #[serde(default)]
    pub delta_label: String,
    /// Same for the 90d delta.
    #[serde(default)]
    pub delta_label_90d: String,
    pub yearly_counts: BTreeMap<String, i64>,
    pub h_index_plan: HIndexMilestonePlan,
    pub topic_momentum: Vec<TopicMomentum>,
    pub intent_breakdown: IntentBreakdown,
    pub top_institutions: Vec<InstitutionImpact>,
    pub top_countries: Vec<CountryImpact>,
    pub top_venues: Vec<(String, usize)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TimeMachinePoint {
    pub snapshot_id: i64,
    pub captured_date: String,
    pub is_year_snapshot: bool,
    pub total_citations: i64,
    pub h_index: i64,
    pub i10_index: i64,
    /// Honest label for this point's 30d delta at its captured date
    /// (`"30d"` or `"since YYYY-MM-DD"`); `None` for year snapshots.
    #[serde(default)]
    pub delta_label_30d: Option<String>,
    /// Same for this point's 90d delta.
    #[serde(default)]
    pub delta_label_90d: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TimeMachineState {
    pub snapshot: Snapshot,
    pub papers_at_date: Vec<(String, String, i64, i64)>, // (paper_id, title, count, delta)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DashboardState {
    pub active_profile: Option<Profile>,
    pub profiles: Vec<Profile>,
    pub groups: Vec<GroupSummary>,
    pub latest_snapshot: Option<Snapshot>,
    pub delta_7d: i64,
    pub delta_30d: i64,
    /// Citations gained today (local calendar day). 0 when no snapshot has
    /// been captured today yet — the daily count auto-resets at midnight.
    #[serde(default)]
    pub delta_today: i64,
    /// Honest label for the multi-day delta: `"30d"` once a true 30-day
    /// baseline exists, otherwise `"since YYYY-MM-DD"`.
    #[serde(default)]
    pub delta_label: String,
    pub starred_papers: Vec<Paper>,
    pub recently_cited_papers: Vec<Paper>,
    pub all_papers: Vec<Paper>,
    pub recent_citing_works: Vec<CitingWork>,
    pub notable_events: Vec<NotableEvent>,
    pub time_machine_points: Vec<TimeMachinePoint>,
    pub analytics: Option<CitationAnalytics>,
    pub settings: AppSettings,
    pub db_size_bytes: u64,
    pub menu_bar_label: String,
}

/// Compact, schema-stable payload consumed identically by macOS WidgetKit (.appex),
/// Linux GTK4/Cairo, GNOME 46 St wallpaper/top-bar extension, KDE Plasma 6 Plasmoid,
/// and Windows 11 Adaptive Cards / DesktopAcrylic card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WidgetPaperItem {
    pub id: String,
    pub title: String,
    pub citations: i64,
    pub delta: i64,
    pub is_starred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WidgetYearBar {
    pub year: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WidgetSnapshot {
    pub schema_version: u32,
    pub generated_at: String,
    pub target_id: String,
    pub display_name: String,
    pub subtitle: String,
    #[serde(default)]
    pub scholar_url: String,
    pub menu_bar_text: String,
    pub total_citations: i64,
    #[serde(default)]
    pub total_citations_5y: i64,
    pub formatted_total: String,
    pub delta_7d: i64,
    pub delta_30d: i64,
    pub formatted_delta: String,
    /// Citations gained today (local calendar day); 0 before today's first sync.
    #[serde(default)]
    pub delta_today: i64,
    /// `"30d"` when a true 30-day baseline exists, else `"since YYYY-MM-DD"`.
    #[serde(default)]
    pub delta_label: String,
    pub h_index: i64,
    #[serde(default)]
    pub h_index_5y: i64,
    pub i10_index: i64,
    #[serde(default)]
    pub i10_index_5y: i64,
    pub independent_ratio_pct: f64,
    #[serde(default)]
    pub current_year_label: String,
    #[serde(default)]
    pub current_year_citations: i64,
    #[serde(default)]
    pub yearly_counts: Vec<WidgetYearBar>,
    pub sparkline_points: Vec<f64>,
    pub sparkline_labels: Vec<String>,
    pub h_index_road_line: String,
    pub rising_topic: Option<String>,
    pub notable_headline: String,
    pub highlighted_papers: Vec<WidgetPaperItem>,
    #[serde(default)]
    pub widget_preset: WidgetPreset,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SyncReport {
    pub synced_profiles: usize,
    pub total_new_citations: i64,
    pub new_notable_events: Vec<NotableEvent>,
    pub warnings: Vec<String>,
}
