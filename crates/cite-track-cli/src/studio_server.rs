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

    // Security: no CORS layer is applied on purpose. The Studio UI is served from
    // this same origin, so it needs no Access-Control-Allow-* headers. Without a
    // CORS layer, browsers block cross-origin reads/writes of this unauthenticated
    // local API (e.g. a malicious website reading /api/export.json or POSTing to
    // destructive endpoints), while non-browser clients (curl, the e2e suite) are
    // unaffected since CORS is a browser-only mechanism.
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
    // Profiles are already committed at this point, so a later sync failure must
    // NOT turn into a 500 (the client would believe the add itself failed).
    // Instead report partial success: the added list is always returned; a sync
    // failure downgrades the status to 207 (multi-status, still `ok` for fetch)
    // and surfaces the message via the X-CiteTrack-Sync-Error header.
    let mut sync_error: Option<String> = None;
    if body.sync_immediately.unwrap_or(true) {
        if let Err(e) = st.service.sync_all(body.override_date.as_deref()).await {
            sync_error = Some(e.to_string());
        }
    }
    if let Ok(wsnap) = st.service.get_widget_snapshot(None) {
        let _ = cite_track_os::sync_all_os_widget_bridges(&wsnap);
    }
    let status = if sync_error.is_some() {
        StatusCode::MULTI_STATUS
    } else {
        StatusCode::OK
    };
    let mut resp = (status, Json(added)).into_response();
    if let Some(err) = sync_error {
        if let Ok(v) = header::HeaderValue::from_str(&err) {
            resp.headers_mut().insert("x-citetrack-sync-error", v);
        }
    }
    Ok(resp)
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

fn resolve_desktop_autostart_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let stem = exe.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    if stem.eq_ignore_ascii_case("cite-track") {
        return Some(exe);
    }
    let sibling_name = if cfg!(target_os = "windows") {
        "cite-track.exe"
    } else {
        "cite-track"
    };
    if let Some(sibling) = exe.parent().map(|p| p.join(sibling_name)) {
        if sibling.is_file() {
            return Some(sibling);
        }
    }
    let has_hermetic_override = std::env::var("CITETRACK_AUTOSTART_DIR")
        .ok()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if has_hermetic_override {
        Some(exe)
    } else {
        None
    }
}

async fn save_settings(
    State(st): State<StudioApiState>,
    Json(settings): Json<AppSettings>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    st.service.update_settings(&settings).map_err(internal_err)?;
    if let Some(target_exe) = resolve_desktop_autostart_binary() {
        let _ = cite_track_os::configure_launch_at_login(
            settings.launch_at_login,
            &target_exe.to_string_lossy(),
        );
    } else if settings.launch_at_login {
        tracing::warn!(
            "launch-at-login enabled in CLI Studio server without adjacent desktop binary; \
             setting saved to SQLite without registering CLI server as an OS login item"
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

fn is_safe_ui_relative_path(rel: &str) -> bool {
    if rel.is_empty() {
        return true;
    }
    if rel.contains('\\') || rel.contains(':') || rel.contains('\0') {
        return false;
    }
    if rel
        .split('/')
        .any(|seg| seg.is_empty() || seg == "." || seg == ".." || seg.contains(".."))
    {
        return false;
    }
    std::path::Path::new(rel)
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
}

async fn serve_ui_fallback(
    State(st): State<StudioApiState>,
    uri: axum::http::Uri,
) -> impl IntoResponse {
    // Unknown /api/* routes must never fall through to the SPA index.html;
    // answer with a JSON 404 instead.
    if uri.path().starts_with("/api/") || uri.path() == "/api" {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "application/json")],
            Json(json!({ "error": "not found", "path": uri.path() })),
        )
            .into_response();
    }
    let Some(root) = &st.ui_dist else {
        return (StatusCode::NOT_FOUND, "UI dist not configured").into_response();
    };
    let rel = uri.path().trim_start_matches('/');
    // Reject traversal, Windows drive prefixes (`C:`), backslashes, and any
    // non-normal path component before touching the filesystem.
    if !is_safe_ui_relative_path(rel) {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }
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
    // Defence in depth: canonicalize the served file and require it to live
    // inside the canonicalized ui_dist root (handles symlinks and any other
    // escaping trick).
    if let (Ok(file_canon), Ok(root_canon)) = (final_path.canonicalize(), root.canonicalize()) {
        if !file_canon.starts_with(&root_canon) {
            return (StatusCode::NOT_FOUND, "Not found").into_response();
        }
    } else {
        return (StatusCode::NOT_FOUND, "Not found").into_response();
    }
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
            (StatusCode::OK, [(header::CONTENT_TYPE, mime)], bytes).into_response()
        }
        Err(_) => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

fn internal_err<E: std::fmt::Display>(e: E) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{header, Method, Request},
    };
    use cite_track_core::models::ProviderEndpoints;
    use http_body_util::BodyExt;
    use std::path::PathBuf;
    use tower::ServiceExt; // for `oneshot`

    fn test_ui_dist() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "citetrack-studio-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("index.html"), "<html>citetrack-ui</html>").unwrap();
        std::fs::write(dir.join("assets/app.js"), "console.log(1)").unwrap();
        dir
    }

    async fn send(
        router: &mut Router,
        req: Request<Body>,
    ) -> axum::response::Response {
        router.clone().oneshot(req).await.unwrap()
    }

    async fn read_body(resp: &mut axum::response::Response) -> Vec<u8> {
        let body = std::mem::take(resp.body_mut());
        body.collect().await.unwrap().to_bytes().to_vec()
    }

    #[tokio::test]
    async fn cross_origin_requests_get_no_permissive_cors_headers() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let mut router = build_studio_api_router(svc, Some(test_ui_dist()));

        // Simple cross-origin GET with an Origin header.
        let req = Request::builder()
            .method(Method::GET)
            .uri("/api/health")
            .header(header::ORIGIN, "https://evil.example.com")
            .body(Body::empty())
            .unwrap();
        let resp = send(&mut router, req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(
            resp.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .is_none(),
            "must not emit Access-Control-Allow-Origin for cross-origin requests"
        );

        // Cross-origin preflight for a destructive POST endpoint.
        let req = Request::builder()
            .method(Method::OPTIONS)
            .uri("/api/profiles/add")
            .header(header::ORIGIN, "https://evil.example.com")
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
            .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "content-type")
            .body(Body::empty())
            .unwrap();
        let mut resp = send(&mut router, req).await;
        read_body(&mut resp).await;
        // A preflight may hit a method-not-allowed (405) since no OPTIONS route
        // exists; what matters is that it is NOT answered with permissive CORS.
        assert!(
            resp.status() == StatusCode::OK
                || resp.status() == StatusCode::METHOD_NOT_ALLOWED
                || resp.status() == StatusCode::NO_CONTENT,
            "preflight must not be specially handled, got {}",
            resp.status()
        );
        assert!(resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
        assert!(resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
            .is_none());
        assert!(resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_METHODS)
            .is_none());
    }

    #[tokio::test]
    async fn path_traversal_attempts_are_rejected() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let mut router = build_studio_api_router(svc, Some(test_ui_dist()));

        // Raw literal `..` segments (the browser normally rewrites these, but a
        // crafted client can send them verbatim).
        for path in [
            "/../../etc/passwd",
            "/..%2f..%2fetc/passwd",
            "/../..%2fetc/passwd",
            "/../../../Users/shared/secret.txt",
            "/assets/../../../../etc/passwd",
            "/...",
        ] {
            let req = Request::builder()
                .method(Method::GET)
                .uri(path)
                .body(Body::empty())
                .unwrap();
            let mut resp = send(&mut router, req).await;
            let status = resp.status();
            let body = read_body(&mut resp).await;
            assert!(
                status == StatusCode::NOT_FOUND || status == StatusCode::BAD_REQUEST,
                "traversal path {path} must not resolve to a file, got {status}"
            );
            let body_str = String::from_utf8_lossy(&body);
            assert!(
                !body_str.contains("root:") && !body_str.contains("citetrack-ui"),
                "traversal path {path} must not leak file contents, got: {body_str}"
            );
        }

        // Sanity: legitimate files still serve.
        let req = Request::builder()
            .method(Method::GET)
            .uri("/")
            .body(Body::empty())
            .unwrap();
        let mut resp = send(&mut router, req).await;
        let body = read_body(&mut resp).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(String::from_utf8_lossy(&body), "<html>citetrack-ui</html>");

        let req = Request::builder()
            .method(Method::GET)
            .uri("/assets/app.js")
            .body(Body::empty())
            .unwrap();
        let mut resp = send(&mut router, req).await;
        let body = read_body(&mut resp).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(String::from_utf8_lossy(&body), "console.log(1)");
    }

    #[tokio::test]
    async fn path_traversal_rejected_without_ui_dist() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let mut router = build_studio_api_router(svc, None);
        let req = Request::builder()
            .method(Method::GET)
            .uri("/../../etc/passwd")
            .body(Body::empty())
            .unwrap();
        let mut resp = send(&mut router, req).await;
        let status = resp.status();
        let body = read_body(&mut resp).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(!String::from_utf8_lossy(&body).contains("root:"));
    }

    #[tokio::test]
    async fn unknown_api_routes_return_json_404_not_index_html() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints::default()).unwrap();
        let mut router = build_studio_api_router(svc, Some(test_ui_dist()));

        for path in ["/api/nonexistent", "/api/export.json/extra"] {
            let req = Request::builder()
                .method(Method::GET)
                .uri(path)
                .body(Body::empty())
                .unwrap();
            let mut resp = send(&mut router, req).await;
            let status = resp.status();
            let ctype = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            let body = read_body(&mut resp).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "path {path}");
            assert!(ctype.starts_with("application/json"), "path {path}");
            let parsed: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(parsed["error"], "not found", "path {path}");
        }

        // Non-API unknown paths still fall back to index.html (SPA routing).
        let req = Request::builder()
            .method(Method::GET)
            .uri("/papers")
            .body(Body::empty())
            .unwrap();
        let mut resp = send(&mut router, req).await;
        let body = read_body(&mut resp).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(String::from_utf8_lossy(&body), "<html>citetrack-ui</html>");
    }

    #[tokio::test]
    async fn add_profiles_commits_survive_sync_failure() {
        let svc = CiteTrackService::in_memory(ProviderEndpoints {
            // Unroutable scholar endpoint => sync fails after the add commits.
            scholar_base_url: "http://127.0.0.1:1".to_string(),
            openalex_base_url: "http://127.0.0.1:1".to_string(),
            s2_base_url: "http://127.0.0.1:1".to_string(),
            polite_pool_email: None,
        })
        .unwrap();
        let mut router = build_studio_api_router(svc, None);

        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/profiles/add")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                serde_json::to_string(&serde_json::json!({
                    "input": "ADA01",
                    "sync_immediately": true,
                }))
                .unwrap(),
            ))
            .unwrap();
        let mut resp = send(&mut router, req).await;
        let status = resp.status();
        let sync_err = resp
            .headers()
            .get("x-citetrack-sync-error")
            .cloned()
            .map(|_| true)
            .unwrap_or(false);
        let body = read_body(&mut resp).await;

        // Committed profiles must be returned with a non-5xx status; the sync
        // failure is signalled via 207 + the header, not a 500.
        assert!(status != StatusCode::INTERNAL_SERVER_ERROR && status != StatusCode::BAD_REQUEST);
        let added: Vec<serde_json::Value> = serde_json::from_slice(&body).unwrap();
        assert!(!added.is_empty(), "added profiles must be in the response");
        assert_eq!(added[0]["id"], "ADA01");
        if status == StatusCode::MULTI_STATUS {
            assert!(sync_err, "207 must carry a sync error header");
        } else {
            // OK means the (mocked-away) sync surprisingly succeeded; acceptable.
            assert_eq!(status, StatusCode::OK);
        }
    }

    #[test]
    fn serve_ui_fallback_test_helper_compiles() {
        // Guards the test fixture builder on all platforms.
        let dir = test_ui_dist();
        assert!(dir.join("index.html").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_windows_drive_letters_and_backslashes_in_ui_paths() {
        assert!(super::is_safe_ui_relative_path(""));
        assert!(super::is_safe_ui_relative_path("assets/index-123.js"));
        assert!(!super::is_safe_ui_relative_path("C:/Windows/win.ini"));
        assert!(!super::is_safe_ui_relative_path("C:\\Windows\\win.ini"));
        assert!(!super::is_safe_ui_relative_path("assets\\index.js"));
        assert!(!super::is_safe_ui_relative_path("../Cargo.toml"));
        assert!(!super::is_safe_ui_relative_path("assets/../../Cargo.toml"));
        assert!(!super::is_safe_ui_relative_path("./index.html"));
    }
}
