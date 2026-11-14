use cite_track_core::{
    models::{
        AppSettings, DashboardState, Profile, ProfileGroup, ShareCardTheme, SyncReport,
        TimeMachineState, WidgetPreset, WidgetSnapshot,
    },
    CiteTrackService,
};
use cite_track_os::adaptive_cards::{build_win11_adaptive_card, AdaptiveCardSize};
use serde_json::Value;
use tauri::{
    menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, PhysicalPosition, Position, State, WindowEvent,
};

pub struct TrayMenuHandles {
    pub header: MenuItem<tauri::Wry>,
    pub metrics: MenuItem<tauri::Wry>,
    pub indices: MenuItem<tauri::Wry>,
    pub road: MenuItem<tauri::Wry>,
    pub papers: [MenuItem<tauri::Wry>; 3],
    pub sync_item: MenuItem<tauri::Wry>,
}

pub struct AppState {
    pub service: CiteTrackService,
    pub tray_icon: std::sync::Mutex<Option<tauri::tray::TrayIcon<tauri::Wry>>>,
    pub tray_menu: std::sync::Mutex<Option<TrayMenuHandles>>,
}

/// True while a tray-triggered sync is running, so extra menu clicks do not
/// spawn duplicate concurrent syncs (the shared service lock also protects
/// Scholar, but this keeps the tray item state honest).
static TRAY_SYNC_IN_FLIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Resets TRAY_SYNC_IN_FLIGHT when dropped — including on panic unwind, so
/// the tray item cannot be left stuck in "Syncing…" forever.
struct TraySyncGuard;
impl Drop for TraySyncGuard {
    fn drop(&mut self) {
        TRAY_SYNC_IN_FLIGHT.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

#[tauri::command]
fn cmd_host_platform() -> &'static str {
    match cite_track_os::detect_host_platform() {
        cite_track_os::HostPlatform::MacOs => "macos",
        cite_track_os::HostPlatform::Windows => "windows",
        cite_track_os::HostPlatform::Linux => "linux",
    }
}

#[tauri::command]
async fn cmd_get_dashboard(
    service: State<'_, AppState>,
    profile_id: Option<String>,
) -> Result<DashboardState, String> {
    // Heavy query (full dashboard aggregate); runs on tauri's async runtime so
    // it never blocks the UI/main thread. The service is cloned out of State so
    // the command future owns no borrow of the managed state.
    let svc = service.service.clone();
    tauri::async_runtime::spawn_blocking(move || {
        svc.get_dashboard_state(profile_id.as_deref(), None)
    })
    .await
    .map_err(|e| format!("dashboard task failed: {e}"))?
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_get_widget_snapshot(service: State<'_, AppState>) -> Result<WidgetSnapshot, String> {
    let svc = service.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.get_widget_snapshot(None))
        .await
        .map_err(|e| format!("snapshot task failed: {e}"))?
        .map_err(|e| e.to_string())
}

/// Outcome of adding profiles, including the post-add sync result so the UI
/// can surface rate-limits / network failures instead of silently leaving a
/// zero-citation stub profile in the menu bar.
#[derive(serde::Serialize)]
pub struct AddProfilesOutcome {
    pub profiles: Vec<Profile>,
    pub sync_error: Option<String>,
    pub warnings: Vec<String>,
}

#[tauri::command]
async fn cmd_add_profiles(
    app: AppHandle,
    state: State<'_, AppState>,
    input: String,
    sync_immediately: bool,
) -> Result<AddProfilesOutcome, String> {
    let added = state
        .service
        .add_profiles_input(&input)
        .map_err(|e| e.to_string())?;
    let mut sync_error: Option<String> = None;
    let mut warnings: Vec<String> = Vec::new();
    if sync_immediately {
        match state.service.sync_all(None).await {
            Ok(rep) => warnings = rep.warnings,
            Err(e) => sync_error = Some(e.to_string()),
        }
    }
    refresh_tray_and_bridges(&app, &state.service);
    Ok(AddProfilesOutcome {
        profiles: added,
        sync_error,
        warnings,
    })
}

#[tauri::command]
fn cmd_delete_profile(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<(), String> {
    state
        .service
        .db()
        .delete_profile(&profile_id)
        .map_err(|e| e.to_string())?;
    refresh_tray_and_bridges(&app, &state.service);
    Ok(())
}

#[tauri::command]
fn cmd_upsert_group(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    member_profile_ids: Vec<String>,
    deduplicate_shared_papers: bool,
) -> Result<ProfileGroup, String> {
    let grp = state
        .service
        .create_or_update_group(
            id.as_deref(),
            &name,
            member_profile_ids,
            deduplicate_shared_papers,
        )
        .map_err(|e| e.to_string())?;
    refresh_tray_and_bridges(&app, &state.service);
    Ok(grp)
}

#[tauri::command]
async fn cmd_sync_now(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: Option<String>,
) -> Result<SyncReport, String> {
    let rep = if let Some(pid) = profile_id {
        state
            .service
            .sync_profile(&pid, None)
            .await
            .map_err(|e| e.to_string())?
    } else {
        state
            .service
            .sync_all(None)
            .await
            .map_err(|e| e.to_string())?
    };
    refresh_tray_and_bridges(&app, &state.service);
    Ok(rep)
}

#[tauri::command]
fn cmd_set_paper_starred(
    app: AppHandle,
    state: State<'_, AppState>,
    paper_id: String,
    starred: bool,
) -> Result<(), String> {
    state
        .service
        .set_paper_starred(&paper_id, starred)
        .map_err(|e| e.to_string())?;
    refresh_tray_and_bridges(&app, &state.service);
    Ok(())
}

#[tauri::command]
fn cmd_scrub_time_machine(
    state: State<'_, AppState>,
    snapshot_id: i64,
) -> Result<Option<TimeMachineState>, String> {
    state
        .service
        .scrub_time_machine(snapshot_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_render_share_card_svg(
    service: State<'_, AppState>,
    profile_id: String,
    theme: ShareCardTheme,
) -> Result<String, String> {
    let svc = service.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.render_share_card_svg(&profile_id, theme))
        .await
        .map_err(|e| format!("share card task failed: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_render_share_card_png_b64(
    service: State<'_, AppState>,
    profile_id: String,
    theme: ShareCardTheme,
) -> Result<String, String> {
    // PNG rendering (resvg rasterization) is CPU-heavy; keep it off the UI thread.
    let svc = service.service.clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        svc.render_share_card_png_bytes(&profile_id, theme)
    })
    .await
    .map_err(|e| format!("share card task failed: {e}"))?
    .map_err(|e| e.to_string())?;
    Ok(encode_base64(&bytes))
}

fn encode_base64(input: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(input)
}

#[tauri::command]
async fn cmd_get_adaptive_card(
    service: State<'_, AppState>,
    size: AdaptiveCardSize,
) -> Result<Value, String> {
    let svc = service.service.clone();
    let snap = tauri::async_runtime::spawn_blocking(move || svc.get_widget_snapshot(None))
        .await
        .map_err(|e| format!("adaptive card task failed: {e}"))?
        .map_err(|e| e.to_string())?;
    Ok(build_win11_adaptive_card(&snap, size))
}

#[tauri::command]
async fn cmd_save_settings(
    app: AppHandle,
    service: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let svc = service.service.clone();
    let settings_clone = settings.clone();
    tauri::async_runtime::spawn_blocking(move || svc.update_settings(&settings_clone))
        .await
        .map_err(|e| format!("save settings task failed: {e}"))?
        .map_err(|e| e.to_string())?;
    configure_launch_at_login_for_current_exe(settings.launch_at_login);
    apply_widget_preset_geometry(&app, settings.widget_preset);
    apply_desktop_widget_pinning(&app, settings.widget_locked_click_through);
    refresh_tray_and_bridges(&app, &service.service);
    Ok(settings)
}

#[tauri::command]
async fn cmd_set_widget_preset(
    app: AppHandle,
    service: State<'_, AppState>,
    preset: WidgetPreset,
) -> Result<AppSettings, String> {
    let svc = service.service.clone();
    let updated = tauri::async_runtime::spawn_blocking(move || -> Result<AppSettings, String> {
        let mut settings = svc.db().get_settings().map_err(|e| e.to_string())?;
        settings.widget_preset = preset;
        svc.update_settings(&settings).map_err(|e| e.to_string())?;
        Ok(settings)
    })
    .await
    .map_err(|e| format!("set widget preset task failed: {e}"))??;

    apply_widget_preset_geometry(&app, updated.widget_preset);
    refresh_tray_and_bridges(&app, &service.service);
    if let Some(studio) = app.get_webview_window("studio") {
        let _ = studio.eval("window.dispatchEvent(new CustomEvent('citetrack:refresh'))");
    }
    Ok(updated)
}

#[tauri::command]
fn cmd_hide_widget(app: AppHandle) -> Result<(), String> {
    if let Some(wid) = app.get_webview_window("widget") {
        let _ = wid.hide();
    }
    Ok(())
}

#[tauri::command]
fn cmd_start_widget_drag(app: AppHandle) -> Result<(), String> {
    if let Some(wid) = app.get_webview_window("widget") {
        let _ = wid.start_dragging();
    }
    Ok(())
}

#[tauri::command]
fn cmd_sync_window_theme(app: AppHandle, dark: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    for label in ["studio", "popover", "widget"] {
        if let Some(win) = app.get_webview_window(label) {
            if let Ok(hwnd) = win.hwnd() {
                cite_track_os::windows::imp::set_hwnd_dark_mode(hwnd.0 as isize, dark);
            }
        }
    }
    let theme_name = if dark { "dark" } else { "light" };
    let script = format!(
        "window.dispatchEvent(new CustomEvent('citetrack:theme', {{ detail: '{theme_name}' }}))"
    );
    for label in ["popover", "widget"] {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.eval(&script);
        }
    }
    Ok(())
}

fn is_desktop_app_executable(exe: &std::path::Path) -> bool {
    // Compare the bare file name so behavior is identical on every host OS:
    // `Path::file_stem` treats backslashes as ordinary characters on Unix,
    // which made Windows-style paths fail to match off-Windows. Split on both
    // separators, drop a trailing `.exe`, and compare case-insensitively.
    let raw = exe.to_string_lossy();
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(&raw);
    let stem = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .unwrap_or(base);
    stem.eq_ignore_ascii_case("cite-track")
}

fn widget_logical_dimensions_for_preset(preset: WidgetPreset) -> (f64, f64) {
    #[cfg(target_os = "windows")]
    {
        match preset {
            WidgetPreset::MicroPill => (248.0, 50.0),
            WidgetPreset::CompactCard => (316.0, 172.0),
            WidgetPreset::LabCard => (328.0, 256.0),
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        match preset {
            WidgetPreset::MicroPill => (272.0, 74.0),
            WidgetPreset::CompactCard => (340.0, 196.0),
            WidgetPreset::LabCard => (352.0, 280.0),
        }
    }
}

fn apply_widget_preset_geometry(app: &AppHandle, preset: WidgetPreset) {
    let (logical_w, logical_h) = widget_logical_dimensions_for_preset(preset);
    if let Some(wid) = app.get_webview_window("widget") {
        #[cfg(target_os = "windows")]
        {
            let scale = wid.scale_factor().unwrap_or(1.0);
            let width_px = (logical_w * scale).round() as i32;
            let height_px = (logical_h * scale).round() as i32;
            if let Ok(hwnd) = wid.hwnd() {
                cite_track_os::windows::imp::resize_widget_hwnd_preserving_anchor(
                    hwnd.0 as isize,
                    width_px,
                    height_px,
                );
                return;
            }
        }
        let _ = wid.set_size(tauri::Size::Logical(tauri::LogicalSize {
            width: logical_w,
            height: logical_h,
        }));
    }
}

fn apply_desktop_widget_pinning(app: &AppHandle, click_through: bool) {
    #[cfg(target_os = "windows")]
    if let Some(wid) = app.get_webview_window("widget") {
        if let Ok(hwnd) = wid.hwnd() {
            cite_track_os::windows::imp::pin_hwnd_to_desktop_wallpaper(
                hwnd.0 as isize,
                click_through,
            );
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(wid) = app.get_webview_window("widget") {
        if let Ok(ns_win) = wid.ns_window() {
            cite_track_os::macos::imp::pin_nswindow_to_desktop(ns_win as usize, click_through);
        }
    }
    #[cfg(target_os = "linux")]
    let _ = (app, click_through);
}

/// Registers launch-at-login for the *desktop app* binary only. When this
/// process is actually the CLI (e.g. the Studio server), the desktop app's
/// `--background` flag does not exist there and the login item would point at
/// a server process, so registration is skipped entirely.
fn configure_launch_at_login_for_current_exe(enable: bool) {
    let Ok(exe) = std::env::current_exe() else {
        tracing::warn!("launch-at-login: could not resolve current executable path");
        return;
    };
    if !is_desktop_app_executable(&exe) {
        if enable {
            tracing::warn!(
                "launch-at-login requested outside the desktop app binary ({}); \
                 the setting is saved but no login item was registered",
                exe.display()
            );
        }
        return;
    }
    if let Err(e) =
        cite_track_os::configure_launch_at_login(enable, &exe.to_string_lossy())
    {
        tracing::warn!("launch-at-login configuration failed: {e}");
    }
}

#[tauri::command]
async fn cmd_export_latex(
    service: State<'_, AppState>,
    profile_id: String,
) -> Result<String, String> {
    let svc = service.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.export_latex_macros(&profile_id))
        .await
        .map_err(|e| format!("latex export task failed: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_export_tenure_md(
    service: State<'_, AppState>,
    profile_id: String,
) -> Result<String, String> {
    let svc = service.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.export_tenure_markdown(&profile_id))
        .await
        .map_err(|e| format!("tenure export task failed: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_export_json(service: State<'_, AppState>) -> Result<String, String> {
    // Full-history JSON export can be large; keep it off the UI thread.
    let svc = service.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.export_json())
        .await
        .map_err(|e| format!("export task failed: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_import_json(
    app: AppHandle,
    service: State<'_, AppState>,
    json: String,
) -> Result<(), String> {
    // Merge-import walks the whole incoming history; keep it off the UI thread.
    let svc = service.service.clone();
    tauri::async_runtime::spawn_blocking(move || svc.import_json(&json))
        .await
        .map_err(|e| format!("import task failed: {e}"))?
        .map_err(|e| e.to_string())?;
    refresh_tray_and_bridges(&app, &service.service);
    Ok(())
}

fn show_studio_window(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    }
    if let Some(win) = app.get_webview_window("studio") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn cmd_open_studio(app: AppHandle) -> Result<(), String> {
    show_studio_window(&app);
    Ok(())
}

#[tauri::command]
fn cmd_open_external_url(url: String) -> Result<(), String> {
    open_external_url(&url)
}

fn rect_to_physical(rect: tauri::Rect, scale: f64) -> (i32, i32, i32, i32) {
    let p = rect.position.to_physical::<i32>(scale);
    let s = rect.size.to_physical::<u32>(scale);
    (p.x, p.y, s.width as i32, s.height as i32)
}

fn toggle_anchored_popover(app: &AppHandle) {
    toggle_anchored_popover_at(app, None);
}

fn toggle_anchored_popover_at(app: &AppHandle, anchor: Option<tauri::Rect>) {
    if let Some(win) = app.get_webview_window("popover") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            position_popover_near_bar(app, &win, anchor);
            let _ = win.show();
            let _ = win.set_focus();
        }
    }
}

fn position_popover_near_bar(
    app: &AppHandle,
    win: &tauri::WebviewWindow,
    anchor: Option<tauri::Rect>,
) {
    let scale = win.scale_factor().unwrap_or(1.0);
    let win_size = win.outer_size().unwrap_or(tauri::PhysicalSize {
        width: 412,
        height: 556,
    });
    let win_w = win_size.width as i32;
    let win_h = win_size.height as i32;

    let tray_rect = anchor.or_else(|| {
        app.tray_by_id("main-tray")
            .and_then(|t| t.rect().ok().flatten())
    });

    if let Some(rect) = tray_rect {
        let (rx, ry, rw, rh) = rect_to_physical(rect, scale);
        if rw > 0 && rh > 0 {
            #[cfg(target_os = "windows")]
            {
                let (x, y) = cite_track_os::windows::imp::compute_taskbar_flyout_origin(
                    rx + rw / 2,
                    ry,
                    win_w,
                    win_h,
                );
                let _ = win.set_position(Position::Physical(PhysicalPosition { x, y }));
                return;
            }

            #[cfg(not(target_os = "windows"))]
            {
                let monitor = win
                    .current_monitor()
                    .ok()
                    .flatten()
                    .or_else(|| win.primary_monitor().ok().flatten());
                let mut x = rx + rw / 2 - win_w / 2;
                let y = (ry + rh + 6).max(28);
                if let Some(mon) = monitor {
                    let mp = mon.position();
                    let ms = mon.size();
                    x = x
                        .max(mp.x + 12)
                        .min(mp.x + ms.width as i32 - win_w - 12);
                }
                let _ = win.set_position(Position::Physical(PhysicalPosition { x, y }));
                return;
            }
        }
    }

    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    if let Some(mon) = monitor {
        let mon_pos = mon.position();
        let mon_size = mon.size();
        let x = (mon_pos.x + mon_size.width as i32 - win_w - 16).max(12);
        let y = if cfg!(target_os = "windows") {
            (mon_pos.y + mon_size.height as i32 - win_h - 56).max(12)
        } else {
            mon_pos.y + 36
        };
        let _ = win.set_position(Position::Physical(PhysicalPosition { x, y }));
    }
}

#[tauri::command]
fn cmd_toggle_popover(app: AppHandle) -> Result<(), String> {
    toggle_anchored_popover(&app);
    Ok(())
}

fn open_external_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Ok(());
    }
    validate_external_url(url)?;
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("failed to open url: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    {
        // Open validated http/https URLs directly via Win32 ShellExecuteW instead of
        // `cmd /C start`, preventing `&`/`|`/`%` shell metacharacter command injection,
        // multi-parameter Scholar URL truncation, and console window flashes.
        cite_track_os::windows::imp::open_url_windows(url.trim())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("failed to open url: {e}"))?;
    }
    #[allow(unreachable_code)]
    Ok(())
}

/// Only http/https URLs may be handed to the OS opener. Everything else
/// (file:, javascript:, smb:, UNC paths, empty schemes, metacharacter-laden
/// strings that no longer parse as URLs) is rejected. This blocks the Windows
/// `cmd /C start` command-injection vector (`&` chains) and generic
/// scheme-confusion attacks on every platform.
fn validate_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err("refusing to open empty url".to_string());
    }
    // Reject control characters and whitespace outright — a legitimate http(s)
    // URL never contains raw control chars, and they are a classic opener exploit.
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("url contains control or whitespace characters".to_string());
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| format!("invalid url: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => Ok(()),
        other => Err(format!("unsupported url scheme: {other:?} (only http/https allowed)")),
    }
}

fn toggle_desktop_widget_surface(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    {
        let is_e2e = std::env::var("CITETRACK_E2E_SHOW_ALL_WINDOWS")
            .ok()
            .as_deref()
            == Some("1");
        if !is_e2e {
            let local_bin = std::env::var("HOME")
                .ok()
                .map(|h| std::path::PathBuf::from(h).join(".local/bin/cite-track-linux-widget"));
            let bin_path = local_bin
                .filter(|p| p.exists())
                .unwrap_or_else(|| std::path::PathBuf::from("cite-track-linux-widget"));
            if bin_path.exists()
                || std::process::Command::new("which")
                    .arg("cite-track-linux-widget")
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false)
            {
                // Scope pgrep/pkill to the exact executable path instead of a
                // bare `cite-track-linux-widget` substring, so unrelated
                // processes (e.g. an editor with the file open) are not killed.
                // Falls back to `-x` exact-name matching if the path is relative.
                let (running, kill_args): (bool, Vec<String>) = {
                    let canon = std::fs::canonicalize(&bin_path).ok();
                    match &canon {
                        Some(abs) => {
                            let pat = abs.to_string_lossy().to_string();
                            let running = std::process::Command::new("pgrep")
                                .args(["-f", &pat])
                                .output()
                                .map(|o| o.status.success())
                                .unwrap_or(false);
                            (running, vec!["-f".to_string(), pat])
                        }
                        None => {
                            let running = std::process::Command::new("pgrep")
                                .args(["-x", "cite-track-linux-widget"])
                                .output()
                                .map(|o| o.status.success())
                                .unwrap_or(false);
                            (
                                running,
                                vec!["-x".to_string(), "cite-track-linux-widget".to_string()],
                            )
                        }
                    }
                };
                if running {
                    let _ = std::process::Command::new("pkill")
                        .args(&kill_args)
                        .status();
                } else {
                    if let Err(e) = std::process::Command::new(&bin_path)
                        .args(["--preset", "compact"])
                        .spawn()
                    {
                        tracing::warn!("failed to spawn linux widget: {e}");
                    }
                }
                return;
            }
        }
    }
    if let Some(win) = app.get_webview_window("widget") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            let (preset, click_through) = app
                .try_state::<AppState>()
                .and_then(|st| st.service.db().get_settings().ok())
                .map(|s| (s.widget_preset, s.widget_locked_click_through))
                .unwrap_or((WidgetPreset::CompactCard, false));
            apply_widget_preset_geometry(app, preset);
            let _ = win.show();
            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = win.hwnd() {
                cite_track_os::windows::imp::reveal_widget_hwnd(hwnd.0 as isize, click_through);
            }
            #[cfg(not(target_os = "windows"))]
            apply_desktop_widget_pinning(app, click_through);
        }
    }
}

#[tauri::command]
fn cmd_toggle_widget(app: AppHandle) -> Result<(), String> {
    toggle_desktop_widget_surface(&app);
    Ok(())
}

fn short_menu_title(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let prefix: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

fn format_menu_rows(snap: &WidgetSnapshot) -> (String, String, String, String, [Option<String>; 3]) {
    let header = if snap.subtitle.is_empty() {
        snap.display_name.clone()
    } else {
        format!("{} · {}", snap.display_name, snap.subtitle)
    };
    let metrics = format!(
        "Citations: {} (+{} {})  ·  5y: {}  ·  {}: {}",
        snap.formatted_total,
        snap.formatted_delta,
        snap.delta_label,
        snap.total_citations_5y,
        snap.current_year_label,
        snap.current_year_citations
    );
    let indices = format!(
        "h-index: {} (5y: {})  ·  i10: {}  ·  {:.0}% indep.",
        snap.h_index, snap.h_index_5y, snap.i10_index, snap.independent_ratio_pct
    );
    let road = if !snap.h_index_road_line.is_empty() {
        format!("🎯 {}", short_menu_title(&snap.h_index_road_line, 54))
    } else if !snap.notable_headline.is_empty() {
        format!("✨ {}", short_menu_title(&snap.notable_headline, 54))
    } else {
        "🎯 Citation metrics synced".to_string()
    };
    let papers = std::array::from_fn(|idx| {
        snap.highlighted_papers.get(idx).map(|p| {
            let star = if p.is_starred { "★ " } else { "• " };
            let delta = if p.delta > 0 {
                format!(" [+{}]", p.delta)
            } else {
                String::new()
            };
            format!(
                "{}{} — {}{}",
                star,
                short_menu_title(&p.title, 38),
                p.citations,
                delta
            )
        })
    });
    (header, metrics, indices, road, papers)
}

#[allow(unused_variables)]
fn push_tray_label(
    app: &AppHandle,
    label: String,
    tooltip: String,
    total_citations: i64,
    delta_today: i64,
    configured: bool,
) {
    #[cfg(target_os = "linux")]
    {
        // Ubuntu GNOME's `ubuntu-appindicators@ubuntu.com` comments out `XAyatanaLabel` in
        // `StatusNotifierItem.xml`, so `Gio.DBusProxy.init_async` drops any label set before
        // the proxy finishes connecting, and `libayatana-appindicator3` skips emitting
        // `XAyatanaNewLabel` if the string matches `priv->label`. Pulsing with a zero-width
        // space on the GTK main thread guarantees `XAyatanaNewLabel` is emitted with zero
        // visual shift in the top bar.
        let app_async = app.clone();
        tauri::async_runtime::spawn(async move {
            if label.is_empty() {
                let a = app_async.clone();
                let t = tooltip.clone();
                let _ = app_async.run_on_main_thread(move || {
                    if let Some(tray) = a.tray_by_id("main-tray") {
                        let _ = tray.set_title(Some(""));
                        let _ = tray.set_tooltip(Some(&t));
                    }
                });
                return;
            }

            let a1 = app_async.clone();
            let pulsed = format!("{label}\u{200B}");
            let t1 = tooltip.clone();
            let _ = app_async.run_on_main_thread(move || {
                if let Some(tray) = a1.tray_by_id("main-tray") {
                    let _ = tray.set_title(Some(&pulsed));
                    let _ = tray.set_tooltip(Some(&t1));
                }
            });

            tokio::time::sleep(std::time::Duration::from_millis(140)).await;

            let a2 = app_async.clone();
            let _ = app_async.run_on_main_thread(move || {
                if let Some(tray) = a2.tray_by_id("main-tray") {
                    let _ = tray.set_title(Some(&label));
                }
            });
        });
    }

    #[cfg(target_os = "macos")]
    {
        let a = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(tray) = a.tray_by_id("main-tray") {
                let _ = tray.set_title(Some(&label));
                let _ = tray.set_tooltip(Some(&tooltip));
            }
        });
    }

    #[cfg(target_os = "windows")]
    {
        // Win32 `Shell_NotifyIconW` does not display text titles (`set_title` is a no-op on Windows).
        // Dynamically render a crisp 64×64 HiDPI count badge HICON when a profile is active.
        let badge_img = if configured && !label.is_empty() {
            cite_track_core::share_card::render_tray_badge_rgba(total_citations, delta_today)
                .ok()
                .map(|(rgba, w, h)| tauri::image::Image::new_owned(rgba, w, h))
        } else {
            None
        };
        let a = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(tray) = a.tray_by_id("main-tray") {
                let _ = tray.set_tooltip(Some(&tooltip));
                if let Some(img) = badge_img {
                    let _ = tray.set_icon(Some(img));
                } else if let Some(default_icon) = a.default_window_icon().cloned() {
                    let _ = tray.set_icon(Some(default_icon));
                }
            }
        });
    }
}

fn refresh_tray_and_bridges(app: &AppHandle, service: &CiteTrackService) {
    if let Ok(snap) = service.refresh_widget_snapshot_disk() {
        // Record the signature so the periodic if-changed loop treats this
        // publish as fresh and does not immediately rewrite/re-render again.
        snapshot_signature_changed(&snap);
        publish_snapshot_to_bridges_and_tray(app, &snap);
    }
}

/// Last serialized snapshot signature seen by the periodic refresh loop, so
/// unchanged data skips disk rewrites and tray badge re-renders entirely.
static LAST_SNAPSHOT_SIG: std::sync::OnceLock<std::sync::Mutex<Option<Vec<u8>>>> =
    std::sync::OnceLock::new();

fn snapshot_signature_changed(snap: &WidgetSnapshot) -> bool {
    // `generated_at` is regenerated on every call, so it is blanked before
    // comparing; everything else (metrics, labels, papers) participates.
    let mut sig_snap = snap.clone();
    sig_snap.generated_at = String::new();
    let Ok(sig) = serde_json::to_vec(&sig_snap) else {
        return true;
    };
    let cell = LAST_SNAPSHOT_SIG.get_or_init(|| std::sync::Mutex::new(None));
    match cell.lock() {
        Ok(mut guard) => {
            if guard.as_deref() == Some(sig.as_slice()) {
                false
            } else {
                *guard = Some(sig);
                true
            }
        }
        Err(_) => true,
    }
}

/// Periodic-refresh variant that is a no-op when the snapshot is unchanged:
/// avoids rewriting widget_snapshot.json / adaptive-card bundles and avoids
/// re-rendering the Windows tray badge every 15 seconds for idle data.
fn refresh_tray_and_bridges_if_changed(app: &AppHandle, service: &CiteTrackService) {
    let Ok(snap) = service.get_widget_snapshot(None) else {
        return;
    };
    if !snapshot_signature_changed(&snap) {
        return;
    }
    if let Ok(fresh) = service.refresh_widget_snapshot_disk() {
        publish_snapshot_to_bridges_and_tray(app, &fresh);
    }
}

fn publish_snapshot_to_bridges_and_tray(app: &AppHandle, snap: &WidgetSnapshot) {
    if let Err(e) = cite_track_os::sync_all_os_widget_bridges(snap) {
        tracing::warn!("failed to sync OS widget bridges: {e}");
    }
    apply_widget_preset_geometry(app, snap.widget_preset);
    for label in ["widget", "popover", "studio"] {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.eval("window.dispatchEvent(new CustomEvent('citetrack:refresh'))");
        }
    }
    let (header, metrics, indices, road, papers) = format_menu_rows(snap);
    let app_menu = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(state) = app_menu.try_state::<AppState>() {
            if let Ok(guard) = state.tray_menu.lock() {
                if let Some(m) = guard.as_ref() {
                    let _ = m.header.set_text(&header);
                    let _ = m.metrics.set_text(&metrics);
                    let _ = m.indices.set_text(&indices);
                    let _ = m.road.set_text(&road);
                    for (idx, p_opt) in papers.iter().enumerate() {
                        if let Some(txt) = p_opt {
                            let _ = m.papers[idx].set_text(txt);
                            let _ = m.papers[idx].set_enabled(true);
                        } else {
                            let _ = m.papers[idx].set_text("• No synced papers yet");
                            let _ = m.papers[idx].set_enabled(idx == 0);
                        }
                    }
                }
            }
        }
    });

    let tooltip = format!(
        "{} — {} (+{} {}) · h-index {}",
        snap.display_name, snap.formatted_total, snap.formatted_delta, snap.delta_label, snap.h_index
    );
    let configured = snap.target_id != "unconfigured";
    push_tray_label(
        app,
        snap.menu_bar_text.clone(),
        tooltip,
        snap.total_citations,
        snap.delta_today,
        configured,
    );
}

pub fn run_desktop(start_in_background: bool) {
    let service = match CiteTrackService::open_default() {
        Ok(svc) => svc,
        Err(e) => {
            // A native dialog isn't available this early (no app instance yet),
            // so surface the failure clearly on stderr and exit cleanly instead
            // of panicking with an obscure backtrace.
            eprintln!("CiteTrack failed to open its local database and cannot start.");
            eprintln!("Error: {e}");
            eprintln!(
                "The database lives under the OS data directory (override with the \
                 CITETRACK_DATA_DIR environment variable). If another CiteTrack \
                 instance is running, quit it first."
            );
            std::process::exit(1);
        }
    };
    let is_e2e_all_windows = std::env::var("CITETRACK_E2E_SHOW_ALL_WINDOWS")
        .ok()
        .as_deref()
        == Some("1");

    tauri::Builder::default()
        .manage(AppState {
            service: service.clone(),
            tray_icon: std::sync::Mutex::new(None),
            tray_menu: std::sync::Mutex::new(None),
        })
        .menu(|app_handle| {
            let pkg_info = app_handle.package_info();
            let about_metadata = AboutMetadata {
                name: Some("CiteTrack".to_string()),
                version: Some(pkg_info.version.to_string()),
                authors: Some(vec!["Rabimba Karanjai".to_string()]),
                website: Some("https://rabimba.github.io".to_string()),
                website_label: Some("rabimba.github.io".to_string()),
                credits: Some(
                    "Author: Rabimba Karanjai\nWebsite: https://rabimba.github.io".to_string(),
                ),
                copyright: Some("© Rabimba Karanjai — https://rabimba.github.io".to_string()),
                ..Default::default()
            };

            let i_author_web = MenuItem::with_id(
                app_handle,
                "author_website",
                "Author Website — Rabimba Karanjai (rabimba.github.io) ↗",
                true,
                None::<&str>,
            )?;

            let edit_menu = Submenu::with_items(
                app_handle,
                "Edit",
                true,
                &[
                    &PredefinedMenuItem::undo(app_handle, None)?,
                    &PredefinedMenuItem::redo(app_handle, None)?,
                    &PredefinedMenuItem::separator(app_handle)?,
                    &PredefinedMenuItem::cut(app_handle, None)?,
                    &PredefinedMenuItem::copy(app_handle, None)?,
                    &PredefinedMenuItem::paste(app_handle, None)?,
                    &PredefinedMenuItem::select_all(app_handle, None)?,
                ],
            )?;

            let window_menu = Submenu::with_items(
                app_handle,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app_handle, None)?,
                    &PredefinedMenuItem::maximize(app_handle, None)?,
                    &PredefinedMenuItem::separator(app_handle)?,
                    &PredefinedMenuItem::close_window(app_handle, None)?,
                ],
            )?;

            let help_menu = Submenu::with_items(
                app_handle,
                "Help",
                true,
                &[
                    #[cfg(not(target_os = "macos"))]
                    &PredefinedMenuItem::about(app_handle, None, Some(about_metadata.clone()))?,
                    &i_author_web,
                ],
            )?;

            Menu::with_items(
                app_handle,
                &[
                    #[cfg(target_os = "macos")]
                    &Submenu::with_items(
                        app_handle,
                        "CiteTrack",
                        true,
                        &[
                            &PredefinedMenuItem::about(app_handle, None, Some(about_metadata))?,
                            &i_author_web,
                            &PredefinedMenuItem::separator(app_handle)?,
                            &PredefinedMenuItem::services(app_handle, None)?,
                            &PredefinedMenuItem::separator(app_handle)?,
                            &PredefinedMenuItem::hide(app_handle, None)?,
                            &PredefinedMenuItem::hide_others(app_handle, None)?,
                            &PredefinedMenuItem::separator(app_handle)?,
                            &PredefinedMenuItem::quit(app_handle, None)?,
                        ],
                    )?,
                    &edit_menu,
                    &window_menu,
                    &help_menu,
                ],
            )
        })
        .on_menu_event(|_app, ev| {
            if ev.id().as_ref() == "author_website" {
                let _ = open_external_url("https://rabimba.github.io");
            }
        })
        .on_window_event(move |window, event| match event {
            // Keep CiteTrack alive in Menu Bar / System Tray when the user closes Analytics Studio
            WindowEvent::CloseRequested { api, .. } if window.label() == "studio" => {
                api.prevent_close();
                let _ = window.hide();
                #[cfg(target_os = "macos")]
                if !is_e2e_all_windows {
                    let _ = window
                        .app_handle()
                        .set_activation_policy(tauri::ActivationPolicy::Accessory);
                }
            }
            // Auto-dismiss Quick Summary Card when clicking outside (unless in 3-window screenshot E2E mode)
            WindowEvent::Focused(false) if window.label() == "popover" && !is_e2e_all_windows => {
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            let (initial_preset, initial_click_through) = service
                .db()
                .get_settings()
                .map(|s| (s.widget_preset, s.widget_locked_click_through))
                .unwrap_or((WidgetPreset::CompactCard, false));

            // Configure OS-native window materials & wallpaper pinning
            #[cfg(target_os = "windows")]
            {
                let is_dark = cite_track_os::windows::imp::is_windows_dark_mode();
                if let Some(studio) = app.get_webview_window("studio") {
                    if let Ok(hwnd) = studio.hwnd() {
                        cite_track_os::windows::imp::apply_win11_surface_style(
                            hwnd.0 as isize,
                            false,
                            is_dark,
                        );
                    }
                }
                if let Some(pop) = app.get_webview_window("popover") {
                    if let Ok(hwnd) = pop.hwnd() {
                        cite_track_os::windows::imp::apply_win11_surface_style(
                            hwnd.0 as isize,
                            true,
                            is_dark,
                        );
                    }
                }
                apply_widget_preset_geometry(&handle, initial_preset);
                if let Some(wid) = app.get_webview_window("widget") {
                    if let Ok(hwnd) = wid.hwnd() {
                        cite_track_os::windows::imp::apply_win11_surface_style(
                            hwnd.0 as isize,
                            true,
                            is_dark,
                        );
                        if !is_e2e_all_windows {
                            cite_track_os::windows::imp::place_hwnd_top_right(hwnd.0 as isize);
                        }
                        cite_track_os::windows::imp::pin_hwnd_to_desktop_wallpaper(
                            hwnd.0 as isize,
                            initial_click_through,
                        );
                    }
                }
            }

            #[cfg(target_os = "macos")]
            {
                apply_widget_preset_geometry(&handle, initial_preset);
                if let Some(wid) = app.get_webview_window("widget") {
                    if let Ok(ns_win) = wid.ns_window() {
                        cite_track_os::macos::imp::pin_nswindow_to_desktop(
                            ns_win as usize,
                            initial_click_through,
                        );
                    }
                }
                if start_in_background && !is_e2e_all_windows {
                    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                }
            }

            if start_in_background {
                if let Some(studio) = app.get_webview_window("studio") {
                    let _ = studio.hide();
                }
            }

            let initial_snap = service.refresh_widget_snapshot_disk().ok();
            if let Some(snap_bg) = initial_snap.clone() {
                std::thread::spawn(move || {
                    if let Err(e) = cite_track_os::sync_all_os_widget_bridges(&snap_bg) {
                        tracing::warn!("failed to sync OS widget bridges at startup: {e}");
                    }
                });
            }
            let (init_hdr, init_metrics, init_indices, init_road, init_papers) = initial_snap
                .as_ref()
                .map(format_menu_rows)
                .unwrap_or_else(|| {
                    (
                        "CiteTrack · Local Citation Companion".to_string(),
                        "Citations: 0 (+0)".to_string(),
                        "h-index: 0 · i10: 0".to_string(),
                        "🎯 Paste your Google Scholar URL in Studio".to_string(),
                        [Some("• Add profile in Analytics Studio".to_string()), None, None],
                    )
                });

            // Build Native System Tray / Menu Bar Summary Dropdown
            let i_header = MenuItem::with_id(app, "popover_hdr", &init_hdr, true, None::<&str>)?;
            let i_metrics =
                MenuItem::with_id(app, "popover_metrics", &init_metrics, true, None::<&str>)?;
            let i_indices =
                MenuItem::with_id(app, "popover_indices", &init_indices, true, None::<&str>)?;
            let i_road = MenuItem::with_id(app, "popover_road", &init_road, true, None::<&str>)?;

            let sep_papers = PredefinedMenuItem::separator(app)?;
            let p0_txt = init_papers[0]
                .as_deref()
                .unwrap_or("• No synced papers yet");
            let p1_txt = init_papers[1].as_deref().unwrap_or("—");
            let p2_txt = init_papers[2].as_deref().unwrap_or("—");
            let i_paper0 = MenuItem::with_id(app, "paper_0", p0_txt, true, None::<&str>)?;
            let i_paper1 = MenuItem::with_id(
                app,
                "paper_1",
                p1_txt,
                init_papers[1].is_some(),
                None::<&str>,
            )?;
            let i_paper2 = MenuItem::with_id(
                app,
                "paper_2",
                p2_txt,
                init_papers[2].is_some(),
                None::<&str>,
            )?;

            let sep_actions = PredefinedMenuItem::separator(app)?;
            let i_popover = MenuItem::with_id(
                app,
                "popover",
                "📊 Open Quick Card (Yearly Chart + Time Machine)",
                true,
                None::<&str>,
            )?;
            let i_studio =
                MenuItem::with_id(app, "studio", "📈 Open Analytics Studio", true, None::<&str>)?;
            let i_widget =
                MenuItem::with_id(app, "widget", "🖥 Toggle Desktop Widget", true, None::<&str>)?;
            let i_sync =
                MenuItem::with_id(app, "sync", "↻ Sync Citations Now", true, None::<&str>)?;
            let i_scholar = MenuItem::with_id(
                app,
                "scholar",
                "🌐 Open Google Scholar Profile ↗",
                true,
                None::<&str>,
            )?;
            let i_about = MenuItem::with_id(
                app,
                "about_author",
                "ℹ️ About CiteTrack — Rabimba Karanjai (rabimba.github.io) ↗",
                true,
                None::<&str>,
            )?;
            let sep_quit = PredefinedMenuItem::separator(app)?;
            let i_quit = MenuItem::with_id(app, "quit", "Quit CiteTrack", true, None::<&str>)?;

            if let Some(state) = app.try_state::<AppState>() {
                if let Ok(mut guard) = state.tray_menu.lock() {
                    *guard = Some(TrayMenuHandles {
                        header: i_header.clone(),
                        metrics: i_metrics.clone(),
                        indices: i_indices.clone(),
                        road: i_road.clone(),
                        papers: [i_paper0.clone(), i_paper1.clone(), i_paper2.clone()],
                        sync_item: i_sync.clone(),
                    });
                }
            }

            let menu = Menu::with_items(
                app,
                &[
                    &i_header,
                    &i_metrics,
                    &i_indices,
                    &i_road,
                    &sep_papers,
                    &i_paper0,
                    &i_paper1,
                    &i_paper2,
                    &sep_actions,
                    &i_popover,
                    &i_studio,
                    &i_widget,
                    &i_sync,
                    &i_scholar,
                    &i_about,
                    &sep_quit,
                    &i_quit,
                ],
            )?;

            let mut builder = TrayIconBuilder::with_id("main-tray")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event({
                    let svc = service.clone();
                    move |app, ev| match ev.id().as_ref() {
                        "popover" | "popover_hdr" | "popover_metrics" | "popover_indices"
                        | "popover_road" => {
                            toggle_anchored_popover(app);
                        }
                        "paper_0" | "paper_1" | "paper_2" | "scholar" => {
                            let url = svc
                                .get_widget_snapshot(None)
                                .ok()
                                .map(|s| s.scholar_url)
                                .filter(|u| !u.is_empty())
                                .unwrap_or_else(|| "https://scholar.google.com".to_string());
                            if let Err(e) = open_external_url(&url) {
                                tracing::warn!("failed to open external url {url:?}: {e}");
                            }
                        }
                        "widget" => {
                            toggle_desktop_widget_surface(app);
                        }
                        "studio" => {
                            show_studio_window(app);
                        }
                        "about_author" => {
                            show_studio_window(app);
                            let _ = open_external_url("https://rabimba.github.io");
                        }
                        "sync" => {
                            if TRAY_SYNC_IN_FLIGHT
                                .compare_exchange(
                                    false,
                                    true,
                                    std::sync::atomic::Ordering::SeqCst,
                                    std::sync::atomic::Ordering::SeqCst,
                                )
                                .is_err()
                            {
                                return; // a tray sync is already running
                            }
                            let app_clone = app.clone();
                            let svc_clone = svc.clone();
                            tauri::async_runtime::spawn(async move {
                                // Reset TRAY_SYNC_IN_FLIGHT on scope exit —
                                // including panic unwind.
                                let _guard = TraySyncGuard;
                                // Show visible in-progress feedback in the tray menu.
                                {
                                    let runner = app_clone.clone();
                                    let state_handle = app_clone.clone();
                                    let _ = runner.run_on_main_thread(move || {
                                        if let Some(state) = state_handle.try_state::<AppState>() {
                                            if let Ok(guard) = state.tray_menu.lock() {
                                                if let Some(m) = guard.as_ref() {
                                                    let _ = m.sync_item.set_text("↻ Syncing Citations…");
                                                    let _ = m.sync_item.set_enabled(false);
                                                }
                                            }
                                        }
                                    });
                                }
                                let sync_result = svc_clone.sync_all(None).await;
                                if let Err(e) = &sync_result {
                                    tracing::warn!("tray-triggered sync failed: {e}");
                                }
                                refresh_tray_and_bridges(&app_clone, &svc_clone);
                                {
                                    let runner = app_clone.clone();
                                    let state_handle = app_clone.clone();
                                    let _ = runner.run_on_main_thread(move || {
                                        if let Some(state) = state_handle.try_state::<AppState>() {
                                            if let Ok(guard) = state.tray_menu.lock() {
                                                if let Some(m) = guard.as_ref() {
                                                    let _ = m.sync_item.set_text("↻ Sync Citations Now");
                                                    let _ = m.sync_item.set_enabled(true);
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                        }
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        rect,
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_anchored_popover_at(tray.app_handle(), Some(rect));
                    }
                });

            #[cfg(target_os = "macos")]
            if let Some(ref snap) = initial_snap {
                builder = builder.title(&snap.menu_bar_text);
            }

            if let Some(icon) = app.default_window_icon().cloned() {
                builder = builder.icon(icon);
            }

            #[cfg(target_os = "windows")]
            if let Some(ref snap) = initial_snap {
                if snap.target_id != "unconfigured" && !snap.menu_bar_text.is_empty() {
                    if let Ok((rgba, w, h)) = cite_track_core::share_card::render_tray_badge_rgba(
                        snap.total_citations,
                        snap.delta_today,
                    ) {
                        builder = builder.icon(tauri::image::Image::new_owned(rgba, w, h));
                    }
                }
            }
            if let Ok(tray) = builder.build(app) {
                if let Some(state) = app.try_state::<AppState>() {
                    if let Ok(mut guard) = state.tray_icon.lock() {
                        *guard = Some(tray);
                    }
                }
            }

            // Publish menu bar label after StatusNotifierWatcher / AppIndicatorProxy handshake
            // and keep menu bar synced with CLI / desktop widget updates & screen lock/unlock.
            // The steady-state loop is a no-op while data is unchanged (no disk
            // rewrites, no badge re-render).
            let bg_handle = handle.clone();
            let bg_service = service.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(450)).await;
                refresh_tray_and_bridges(&bg_handle, &bg_service);

                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                refresh_tray_and_bridges(&bg_handle, &bg_service);

                // Catch a stale database shortly after launch (e.g. laptop was
                // asleep past the refresh interval) without blocking startup.
                tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                if bg_service.sync_if_due().await.map(|r| r.is_some()).unwrap_or(false) {
                    refresh_tray_and_bridges(&bg_handle, &bg_service);
                }

                // Steady state: attempt a polite auto-sync every minute (the
                // sync_if_due interval check makes this cheap; the 60s cadence
                // also absorbs macOS sleep/wake without timer drift) and keep
                // refreshing bridges when anything else changed the DB.
                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    let synced = bg_service
                        .sync_if_due()
                        .await
                        .map(|r| r.is_some())
                        .unwrap_or(false);
                    if synced {
                        refresh_tray_and_bridges(&bg_handle, &bg_service);
                    } else {
                        refresh_tray_and_bridges_if_changed(&bg_handle, &bg_service);
                    }
                }
            });

            if std::env::var("CITETRACK_E2E_SHOW_ALL_WINDOWS")
                .ok()
                .as_deref()
                == Some("1")
            {
                use tauri::{PhysicalPosition, Position};
                if let Some(studio) = app.get_webview_window("studio") {
                    let _ = studio.set_position(Position::Physical(PhysicalPosition { x: 24, y: 24 }));
                    let _ = studio.show();
                }
                if let Some(pop) = app.get_webview_window("popover") {
                    let _ = pop.set_position(Position::Physical(PhysicalPosition { x: 1210, y: 40 }));
                    let _ = pop.show();
                }
                if let Some(wid) = app.get_webview_window("widget") {
                    let _ = wid.set_position(Position::Physical(PhysicalPosition { x: 1210, y: 630 }));
                    let _ = wid.show();
                }
                if let Ok(data_dir) = std::env::var("CITETRACK_DATA_DIR") {
                    let marker = std::path::PathBuf::from(data_dir).join("tauri_ready.json");
                    let _ = std::fs::write(
                        marker,
                        r#"{"ready":true,"windows":["studio","popover","widget"]}"#,
                    );
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            cmd_host_platform,
            cmd_get_dashboard,
            cmd_get_widget_snapshot,
            cmd_add_profiles,
            cmd_delete_profile,
            cmd_upsert_group,
            cmd_sync_now,
            cmd_set_paper_starred,
            cmd_scrub_time_machine,
            cmd_render_share_card_svg,
            cmd_render_share_card_png_b64,
            cmd_get_adaptive_card,
            cmd_save_settings,
            cmd_export_latex,
            cmd_export_tenure_md,
            cmd_export_json,
            cmd_import_json,
            cmd_open_studio,
            cmd_open_external_url,
            cmd_toggle_popover,
            cmd_toggle_widget,
            cmd_set_widget_preset,
            cmd_hide_widget,
            cmd_start_widget_drag,
            cmd_sync_window_theme,
        ])
        .run(tauri::generate_context!())
        .expect("Error while running CiteTrack desktop application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_only_http_https_urls() {
        assert!(validate_external_url("https://scholar.google.com/citations?user=ADA01").is_ok());
        assert!(validate_external_url("http://example.com/paper").is_ok());
        assert!(validate_external_url("https://example.com/a&b=c").is_ok());
    }

    #[test]
    fn rejects_url_with_shell_metacharacters() {
        // The Windows `cmd /C start` injection vector: `&` chains a second
        // command. Because the whole string must still parse as a clean http(s)
        // URL without whitespace/control chars, raw metacharacter payloads fail.
        assert!(validate_external_url("https://example.com/a&calc.exe").is_ok()); // benign query
        assert!(validate_external_url("https://example.com/a & calc.exe").is_err());
        assert!(validate_external_url("https://example.com/a&start calc").is_err());
        assert!(validate_external_url("https://evil.com/#\u{0000}").is_err());
    }

    #[test]
    fn rejects_non_http_schemes() {
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("data:text/html,hi").is_err());
        assert!(validate_external_url("smb://host/share").is_err());
        assert!(validate_external_url("ftp://example.com/f").is_err());
        assert!(validate_external_url("mailto:a@b.c").is_err());
    }

    #[test]
    fn rejects_missing_or_empty_scheme() {
        assert!(validate_external_url("").is_err());
        assert!(validate_external_url("   ").is_err());
        // No scheme at all: `Url::parse` fails with RelativeUrlWithoutBase.
        assert!(validate_external_url("example.com/paper").is_err());
        assert!(validate_external_url("//example.com/paper").is_err());
        assert!(validate_external_url("example.com?x=1").is_err());
        // UNC / backslash paths do not parse as http(s) URLs.
        assert!(validate_external_url("\\\\host\\share").is_err());
        assert!(validate_external_url("C:\\Windows\\System32").is_err());
    }

    #[test]
    fn open_external_url_propagates_validation_errors() {
        assert!(open_external_url("file:///etc/passwd").is_err());
        assert!(open_external_url("").is_ok()); // no-op for empty, by design
    }

    #[test]
    fn base64_encoding_matches_standard() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        // RFC 4648 test vectors
        assert_eq!(encode_base64(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn snapshot_signature_detects_only_real_changes() {
        let snap = sample_snapshot_for_tests();
        // First sighting is a change.
        assert!(snapshot_signature_changed(&snap));
        // Same snapshot (even with a fresh generated_at) is NOT a change.
        let mut bumped = snap.clone();
        bumped.generated_at = "2099-01-01T00:00:00Z".to_string();
        assert!(!snapshot_signature_changed(&bumped));
        // A real metric change IS a change.
        let mut changed = snap.clone();
        changed.total_citations += 1;
        assert!(snapshot_signature_changed(&changed));
        // Back to the previous value: change again (relative to last seen).
        assert!(snapshot_signature_changed(&snap));
    }

    #[test]
    fn recognizes_desktop_app_binary_across_platforms() {
        use std::path::Path;
        assert!(is_desktop_app_executable(Path::new("/usr/bin/cite-track")));
        assert!(is_desktop_app_executable(Path::new(
            r"C:\Program Files\CiteTrack\cite-track.exe"
        )));
        assert!(is_desktop_app_executable(Path::new(
            r"C:\Program Files\CiteTrack\Cite-Track.EXE"
        )));
        assert!(!is_desktop_app_executable(Path::new("/usr/bin/citetrack")));
        assert!(!is_desktop_app_executable(Path::new(
            r"C:\Program Files\CiteTrack\citetrack.exe"
        )));
    }

    fn sample_snapshot_for_tests() -> cite_track_core::models::WidgetSnapshot {
        use cite_track_core::models::{WidgetPaperItem, WidgetSnapshot};
        WidgetSnapshot {
            schema_version: 1,
            generated_at: "2026-11-06T12:00:00Z".to_string(),
            target_id: "ADA01".to_string(),
            display_name: "Dr. Ada Lovelace".to_string(),
            subtitle: "Analytical Lab".to_string(),
            scholar_url: "https://scholar.google.com/citations?user=ADA01".to_string(),
            menu_bar_text: "1,428 +6".to_string(),
            total_citations: 1428,
            total_citations_5y: 1210,
            formatted_total: "1,428".to_string(),
            delta_7d: 2,
            delta_30d: 6,
            formatted_delta: "+6".to_string(),
            delta_today: 1,
            delta_label: "since 2026-10-15".to_string(),
            h_index: 18,
            h_index_5y: 16,
            i10_index: 27,
            i10_index_5y: 24,
            independent_ratio_pct: 94.2,
            current_year_label: "2026".to_string(),
            current_year_citations: 340,
            yearly_counts: Vec::new(),
            sparkline_points: vec![0.1, 0.3, 0.45, 0.7, 1.0],
            sparkline_labels: vec!["2022".into(), "2023".into(), "2024".into()],
            h_index_road_line: "+1 cite to reach h19".to_string(),
            rising_topic: Some("Agentic AI Security (+4)".to_string()),
            notable_headline: "Crossed 1,400 Total Citations!".to_string(),
            highlighted_papers: vec![WidgetPaperItem {
                id: "P1".to_string(),
                title: "Agentic Security in LLMs".to_string(),
                citations: 312,
                delta: 4,
                is_starred: true,
            }],
            widget_preset: Default::default(),
        }
    }
}
