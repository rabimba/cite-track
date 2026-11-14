export type OsStyle = 'macos' | 'windows' | 'linux';
export type ThemeMode = 'light' | 'dark';
export type SurfaceMode = 'studio' | 'popover' | 'widget';

export type MenuBarFormat =
  | 'total_and_delta'
  | 'total_and_h_index'
  | 'total_only'
  | 'delta_only'
  | 'minimal_icon_until_change';

export type WidgetPreset = 'micro_pill' | 'compact_card' | 'lab_card';
export type ShareCardTheme = 'record' | 'night' | 'gazette' | 'certificate' | 'glass';

export interface AppSettings {
  refresh_interval_hours: number;
  menu_bar_format: MenuBarFormat;
  widget_preset: WidgetPreset;
  widget_locked_click_through: boolean;
  launch_at_login: boolean;
  quiet_notifications: boolean;
  auto_backup_dir: string | null;
  latex_metrics_path: string | null;
  enable_enrichment: boolean;
  active_target_id: string | null;
  polite_pool_email: string | null;
}

export interface Profile {
  id: string;
  display_name: string;
  affiliation: string;
  avatar_url: string | null;
  scholar_url: string;
  is_primary: boolean;
  created_at: string;
  last_synced_at: string | null;
}

export interface ProfileGroup {
  id: string;
  name: string;
  deduplicate_shared_papers: boolean;
  member_profile_ids: string[];
  created_at: string;
}

export interface GroupSummary {
  group: ProfileGroup;
  total_citations: number;
  delta_30d: number;
  delta_label?: string;
  combined_h_index: number;
  unique_papers_count: number;
  member_count: number;
}

export interface Snapshot {
  id: number;
  profile_id: string;
  captured_date: string;
  captured_at: string;
  is_year_snapshot: boolean;
  total_citations: number;
  total_citations_5y: number;
  h_index: number;
  h_index_5y: number;
  i10_index: number;
  i10_index_5y: number;
  yearly_counts: Record<string, number>;
}

export interface PaperTopic {
  name: string;
  score: number;
}

export interface Paper {
  id: string;
  profile_id: string;
  title: string;
  normalized_title: string;
  authors_text: string;
  venue: string;
  pub_year: number | null;
  citation_count: number;
  recent_delta: number;
  is_starred: boolean;
  doi: string | null;
  topics: PaperTopic[];
  independent_citations: number;
  self_citations: number;
  influential_citations: number;
}

export interface CitingInstitution {
  name: string;
  country: string | null;
}

export interface CitingWork {
  id: string;
  cited_paper_id: string;
  cited_paper_title: string | null;
  title: string;
  authors: string[];
  venue: string;
  pub_year: number | null;
  doi_or_url: string | null;
  intents: string[];
  is_influential: boolean;
  is_self_citation: boolean;
  institutions: CitingInstitution[];
  discovered_at: string;
}

export interface NotableEvent {
  id: number;
  profile_id: string;
  paper_id: string | null;
  event_kind: string;
  title: string;
  detail: string;
  delta_value: number;
  is_read: boolean;
  created_at: string;
}

export interface HIndexCandidatePaper {
  paper_id: string;
  title: string;
  current_citations: number;
  needed_for_target: number;
  rank: number;
}

export interface HIndexMilestonePlan {
  current_h_index: number;
  target_h_index: number;
  papers_already_meeting_target: number;
  additional_papers_needed: number;
  minimum_total_citations_needed: number;
  summary_line: string;
  closest_papers: HIndexCandidatePaper[];
}

export interface TopicMomentum {
  topic: string;
  total_citations: number;
  delta_30d: number;
  delta_90d: number;
  paper_count: number;
  share_pct: number;
  momentum_score: number;
  top_paper_title: string;
}

export interface IntentBreakdown {
  methodology: number;
  extends: number;
  background: number;
  uncategorized: number;
  influential_count: number;
}

export interface InstitutionImpact {
  institution: string;
  country: string | null;
  citing_works_count: number;
}

export interface CountryImpact {
  country: string;
  citing_works_count: number;
}

export interface CitationAnalytics {
  profile_id: string;
  total_citations: number;
  independent_citations: number;
  self_citations: number;
  independent_ratio_pct: number;
  influential_citations: number;
  delta_7d: number;
  delta_30d: number;
  delta_90d: number;
  delta_label?: string;
  delta_label_90d?: string;
  yearly_counts: Record<string, number>;
  h_index_plan: HIndexMilestonePlan;
  topic_momentum: TopicMomentum[];
  intent_breakdown: IntentBreakdown;
  top_institutions: InstitutionImpact[];
  top_countries: CountryImpact[];
  top_venues: [string, number][];
}

export interface TimeMachinePoint {
  snapshot_id: number;
  captured_date: string;
  is_year_snapshot: boolean;
  total_citations: number;
  h_index: number;
  i10_index: number;
  delta_label_30d?: string | null;
  delta_label_90d?: string | null;
}

export interface TimeMachineState {
  snapshot: Snapshot;
  papers_at_date: [string, string, number, number][];
}

export interface DashboardState {
  active_profile: Profile | null;
  profiles: Profile[];
  groups: GroupSummary[];
  latest_snapshot: Snapshot | null;
  delta_7d: number;
  delta_30d: number;
  delta_today: number;
  delta_label: string;
  starred_papers: Paper[];
  recently_cited_papers: Paper[];
  all_papers: Paper[];
  recent_citing_works: CitingWork[];
  notable_events: NotableEvent[];
  time_machine_points: TimeMachinePoint[];
  analytics: CitationAnalytics | null;
  settings: AppSettings;
  db_size_bytes: number;
  menu_bar_label: string;
}

export interface WidgetPaperItem {
  id: string;
  title: string;
  citations: number;
  delta: number;
  is_starred: boolean;
}

export interface WidgetYearBar {
  year: string;
  count: number;
}

export interface WidgetSnapshot {
  schema_version: number;
  generated_at: string;
  target_id: string;
  display_name: string;
  subtitle: string;
  scholar_url?: string;
  menu_bar_text: string;
  total_citations: number;
  total_citations_5y?: number;
  formatted_total: string;
  delta_7d: number;
  delta_30d: number;
  formatted_delta: string;
  delta_today?: number;
  delta_label?: string;
  h_index: number;
  h_index_5y?: number;
  i10_index: number;
  i10_index_5y?: number;
  independent_ratio_pct: number;
  current_year_label?: string;
  current_year_citations?: number;
  yearly_counts?: WidgetYearBar[];
  sparkline_points: number[];
  sparkline_labels: string[];
  h_index_road_line: string;
  rising_topic: string | null;
  notable_headline: string;
  highlighted_papers: WidgetPaperItem[];
  widget_preset?: WidgetPreset;
}

export interface SyncReport {
  synced_profiles: number;
  total_new_citations: number;
  new_notable_events: NotableEvent[];
  warnings: string[];
}
