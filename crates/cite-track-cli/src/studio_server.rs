use axum::{
    extract::{Query, State},
    http::{header, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use cite_track_core::{
    models::{AppSettings, ShareCardTheme},
    CiteTrackService,
};
use cite_track_os::adaptive_cards::{build_win11_adaptive_card, AdaptiveCardSize};
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
use tower_http::cors::CorsLayer;

#[derive(Clone)]
pub struct StudioApiState {
    pub service: CiteTrackService,
    pub ui_dist: Option<PathBuf>,
}

#[derive(Deserialize)]
pub struct DashboardQuery {
    pub profile_id: Option<String>,
}

#[derive(Deserialize)]
pub struct AddProfilesBody {
    pub input: String,
    pub sync_immediately: Option<bool>,
    pub override_date: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateGroupBody {
    pub id: Option<String>,
    pub name: String,
    pub member_profile_ids: Vec<String>,
    pub deduplicate_shared_papers: bool,
}

#[derive(Deserialize)]
pub struct SyncBody {
    pub profile_id: Option<String>,
    pub override_date: Option<String>,
}

#[derive(Deserialize)]
pub struct StarBody {
    pub paper_id: String,
    pub starred: bool,
}

#[derive(Deserialize)]
pub struct TimeMachineQuery {
    pub snapshot_id: i64,
}

#[derive(Deserialize)]
pub struct ShareCardQuery {
    pub profile_id: String,
    pub theme: ShareCardTheme,
}

#[derive(Deserialize)]
pub struct AdaptiveCardQuery {
    pub size: AdaptiveCardSize,
}

#[derive(Deserialize)]
pub struct ImportBody {
    pub json: String,
}

#[derive(Deserialize)]
pub struct ProfileQuery {
    pub profile_id: String,
}

pub fn build_studio_api_router(service: CiteTrackService, ui_dist: Option<PathBuf>) -> Router {
    let st = StudioApiState { service, ui_dist };

    Router::new()
        .route("/api/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/api/host-platform", get(get_host_platform))
        .route("/api/dashboard", get(get_dashboard))
        .route("/api/widget-snapshot", get(get_widget_snapshot))
        .route("/api/profiles/add", post(add_profiles))
        .route("/api/profiles/delete", post(delete_profile))
        .route("/api/groups/upsert", post(upsert_group))
        .route("/api/sync", post(trigger_sync))
        .route("/api/papers/star", post(toggle_star))
        .route("/api/time-machine", get(scrub_time_machine))
        .route("/api/share-card.svg", get(get_share_card_svg))
        .route("/api/share-card.png", get(get_share_card_png))
        .route("/api/adaptive-card", get(get_adaptive_card))
        .route("/api/settings", post(save_settings))
        .route("/api/export.json", get(export_json))
        .route("/api/import.json", post(import_json))
        .route("/api/export-cv.tex", get(export_latex))
        .route("/api/export-tenure.md", get(export_tenure))
        .fallback(get(serve_ui_fallback))
        .layer(CorsLayer::permissive())
        .with_state(st)
}

async fn get_host_platform() -> impl IntoResponse {
    let os = match cite_track_os::detect_host_platform() {
        cite_track_os::HostPlatform::MacOs => "macos",
        cite_track_os::HostPlatform::Windows => "windows",
        cite_track_os::HostPlatform::Linux => "linux",
    };
    Json(json!({ "os": os }))
}

async fn get_dashboard(
    State(st): State<StudioApiState>,
    Query(q): Query<DashboardQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let dash = st
        .service
        .get_dashboard_state(q.profile_id.as_deref(), None)
        .map_err(internal_err)?;
    Ok(Json(dash))
}

async fn get_widget_snapshot(
    State(st): State<StudioApiState>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let snap = st.service.get_widget_snapshot(None).map_err(internal_err)?;
    Ok(Json(snap))
}

async fn add_profiles(
    State(st): State<StudioApiState>,
    Json(body): Json<AddProfilesBody>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let added = st
        .service
        .add_profiles_input(&body.input)
        .map_err(internal_err)?;
    if body.sync_immediately.unwrap_or(true) {
        let _ = st
            .service
            .sync_all(body.override_date.as_deref())
            .await
            .map_err(internal_err)?;
    }
    if let Ok(wsnap) = st.service.get_widget_snapshot(None) {
        let _ = cite_track_os::sync_all_os_widget_bridges(&wsnap);
    }
    Ok(Json(added))
}

async fn delete_profile(
    State(st): State<StudioApiState>,
    Json(q): Json<ProfileQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    st.service
        .db()
        .delete_profile(&q.profile_id)
        .map_err(internal_err)?;
    let _ = st.service.refresh_widget_snapshot_disk();
    Ok(Json(json!({ "deleted": q.profile_id })))
}

async fn upsert_group(
    State(st): State<StudioApiState>,
    Json(body): Json<CreateGroupBody>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let grp = st
        .service
        .create_or_update_group(
            body.id.as_deref(),
            &body.name,
            body.member_profile_ids,
            body.deduplicate_shared_papers,
        )
        .map_err(internal_err)?;
    Ok(Json(grp))
}

async fn trigger_sync(
    State(st): State<StudioApiState>,
    Json(body): Json<SyncBody>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let report = if let Some(pid) = &body.profile_id {
        st.service
            .sync_profile(pid, body.override_date.as_deref())
            .await
            .map_err(internal_err)?
    } else {
        st.service
            .sync_all(body.override_date.as_deref())
            .await
            .map_err(internal_err)?
    };
    if let Ok(wsnap) = st.service.get_widget_snapshot(None) {
        let _ = cite_track_os::sync_all_os_widget_bridges(&wsnap);
    }
    Ok(Json(report))
}

async fn toggle_star(
    State(st): State<StudioApiState>,
    Json(body): Json<StarBody>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    st.service
        .set_paper_starred(&body.paper_id, body.starred)
        .map_err(internal_err)?;
    Ok(Json(json!({ "ok": true })))
}

async fn scrub_time_machine(
    State(st): State<StudioApiState>,
    Query(q): Query<TimeMachineQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let state = st
        .service
        .scrub_time_machine(q.snapshot_id)
        .map_err(internal_err)?;
    Ok(Json(state))
}

async fn get_share_card_svg(
    State(st): State<StudioApiState>,
    Query(q): Query<ShareCardQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let svg = st
        .service
        .render_share_card_svg(&q.profile_id, q.theme)
        .map_err(internal_err)?;
    Ok(([(header::CONTENT_TYPE, "image/svg+xml")], svg))
}

async fn get_share_card_png(
    State(st): State<StudioApiState>,
    Query(q): Query<ShareCardQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let png = st
        .service
        .render_share_card_png_bytes(&q.profile_id, q.theme)
        .map_err(internal_err)?;
    Ok(([(header::CONTENT_TYPE, "image/png")], png))
}

async fn get_adaptive_card(
    State(st): State<StudioApiState>,
    Query(q): Query<AdaptiveCardQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let snap = st.service.get_widget_snapshot(None).map_err(internal_err)?;
    Ok(Json(build_win11_adaptive_card(&snap, q.size)))
}

async fn save_settings(
    State(st): State<StudioApiState>,
    Json(settings): Json<AppSettings>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    st.service.update_settings(&settings).map_err(internal_err)?;
    if let Ok(exe) = std::env::current_exe() {
        let _ = cite_track_os::configure_launch_at_login(
            settings.launch_at_login,
            &exe.to_string_lossy(),
        );
    }
    if let Ok(wsnap) = st.service.refresh_widget_snapshot_disk() {
        let _ = cite_track_os::sync_all_os_widget_bridges(&wsnap);
    }
    Ok(Json(settings))
}

async fn export_json(
    State(st): State<StudioApiState>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let json = st.service.export_json().map_err(internal_err)?;
    Ok(([(header::CONTENT_TYPE, "application/json")], json))
}

async fn import_json(
    State(st): State<StudioApiState>,
    Json(body): Json<ImportBody>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let summary = st.service.import_json(&body.json).map_err(internal_err)?;
    Ok(Json(summary))
}

async fn export_latex(
    State(st): State<StudioApiState>,
    Query(q): Query<ProfileQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let tex = st
        .service
        .export_latex_macros(&q.profile_id)
        .map_err(internal_err)?;
    Ok(([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], tex))
}

async fn export_tenure(
    State(st): State<StudioApiState>,
    Query(q): Query<ProfileQuery>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let md = st
        .service
        .export_tenure_markdown(&q.profile_id)
        .map_err(internal_err)?;
    Ok((
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
        md,
    ))
}

async fn serve_ui_fallback(
    State(st): State<StudioApiState>,
    uri: axum::http::Uri,
) -> impl IntoResponse {
    let Some(root) = &st.ui_dist else {
        return (StatusCode::NOT_FOUND, "UI dist not configured".into_response());
    };
    let rel = uri.path().trim_start_matches('/');
    let candidate = if rel.is_empty() {
        root.join("index.html")
    } else {
        root.join(rel)
    };
    let final_path = if candidate.is_file() {
        candidate
    } else {
        root.join("index.html")
    };
    match tokio::fs::read(&final_path).await {
        Ok(bytes) => {
            let mime = match final_path.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("js") => "application/javascript; charset=utf-8",
                Some("css") => "text/css; charset=utf-8",
                Some("svg") => "image/svg+xml",
                Some("png") => "image/png",
                Some("json") => "application/json",
                _ => "application/octet-stream",
            };
            (StatusCode::OK, ([(header::CONTENT_TYPE, mime)], bytes).into_response())
        }
        Err(_) => (StatusCode::NOT_FOUND, "Not found".into_response()),
    }
}

fn internal_err<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}
