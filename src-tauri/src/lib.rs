use cite_track_core::{
    models::{
        AppSettings, DashboardState, Profile, ProfileGroup, ShareCardTheme, SyncReport,
        TimeMachineState, WidgetSnapshot,
    },
    CiteTrackService,
};
use cite_track_os::adaptive_cards::{build_win11_adaptive_card, AdaptiveCardSize};
use serde_json::Value;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, PhysicalPosition, Position, State, WindowEvent,
};

pub struct TrayMenuHandles {
    pub header: MenuItem<tauri::Wry>,
    pub metrics: MenuItem<tauri::Wry>,
    pub indices: MenuItem<tauri::Wry>,
    pub road: MenuItem<tauri::Wry>,
    pub papers: [MenuItem<tauri::Wry>; 3],
}

pub struct AppState {
    pub service: CiteTrackService,
    pub tray_icon: std::sync::Mutex<Option<tauri::tray::TrayIcon<tauri::Wry>>>,
    pub tray_menu: std::sync::Mutex<Option<TrayMenuHandles>>,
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
fn cmd_get_dashboard(
    state: State<'_, AppState>,
    profile_id: Option<String>,
) -> Result<DashboardState, String> {
    state
        .service
        .get_dashboard_state(profile_id.as_deref(), None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_get_widget_snapshot(state: State<'_, AppState>) -> Result<WidgetSnapshot, String> {
    state
        .service
        .get_widget_snapshot(None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cmd_add_profiles(
    app: AppHandle,
    state: State<'_, AppState>,
    input: String,
    sync_immediately: bool,
) -> Result<Vec<Profile>, String> {
    let added = state
        .service
        .add_profiles_input(&input)
        .map_err(|e| e.to_string())?;
    if sync_immediately {
        let _ = state.service.sync_all(None).await;
    }
    refresh_tray_and_bridges(&app, &state.service);
    Ok(added)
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
fn cmd_render_share_card_svg(
    state: State<'_, AppState>,
    profile_id: String,
    theme: ShareCardTheme,
) -> Result<String, String> {
    state
        .service
        .render_share_card_svg(&profile_id, theme)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_render_share_card_png_b64(
    state: State<'_, AppState>,
    profile_id: String,
    theme: ShareCardTheme,
) -> Result<String, String> {
    let bytes = state
        .service
        .render_share_card_png_bytes(&profile_id, theme)
        .map_err(|e| e.to_string())?;
    Ok(encode_base64(&bytes))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[tauri::command]
fn cmd_get_adaptive_card(
    state: State<'_, AppState>,
    size: AdaptiveCardSize,
) -> Result<Value, String> {
    let snap = state
        .service
        .get_widget_snapshot(None)
        .map_err(|e| e.to_string())?;
    Ok(build_win11_adaptive_card(&snap, size))
}

#[tauri::command]
fn cmd_save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    state
        .service
        .update_settings(&settings)
        .map_err(|e| e.to_string())?;
    if let Ok(exe) = std::env::current_exe() {
        let _ = cite_track_os::configure_launch_at_login(
            settings.launch_at_login,
            &exe.to_string_lossy(),
        );
    }
    refresh_tray_and_bridges(&app, &state.service);
    Ok(settings)
}

#[tauri::command]
fn cmd_export_latex(state: State<'_, AppState>, profile_id: String) -> Result<String, String> {
    state
        .service
        .export_latex_macros(&profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_export_tenure_md(state: State<'_, AppState>, profile_id: String) -> Result<String, String> {
    state
        .service
        .export_tenure_markdown(&profile_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_export_json(state: State<'_, AppState>) -> Result<String, String> {
    state.service.export_json().map_err(|e| e.to_string())
}

#[tauri::command]
fn cmd_import_json(
    app: AppHandle,
    state: State<'_, AppState>,
    json: String,
) -> Result<(), String> {
    state.service.import_json(&json).map_err(|e| e.to_string())?;
    refresh_tray_and_bridges(&app, &state.service);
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
    open_external_url(&url);
    Ok(())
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
        if rw > 0 || rh > 0 {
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

fn open_external_url(url: &str) {
    if url.is_empty() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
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
                let running = std::process::Command::new("pgrep")
                    .args(["-f", "cite-track-linux-widget"])
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                if running {
                    let _ = std::process::Command::new("pkill")
                        .args(["-f", "cite-track-linux-widget"])
                        .status();
                } else {
                    let _ = std::process::Command::new(bin_path)
                        .args(["--preset", "compact"])
                        .spawn();
                }
                return;
            }
        }
    }
    if let Some(win) = app.get_webview_window("widget") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            let _ = win.show();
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
        "Citations: {} ({})  ·  5y: {}  ·  {}: {}",
        snap.formatted_total,
        snap.formatted_delta,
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
    delta_30d: i64,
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
            cite_track_core::share_card::render_tray_badge_rgba(total_citations, delta_30d)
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
        let _ = cite_track_os::sync_all_os_widget_bridges(&snap);
        let (header, metrics, indices, road, papers) = format_menu_rows(&snap);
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
            "{} — {} ({} 30d) · h-index {}",
            snap.display_name, snap.formatted_total, snap.formatted_delta, snap.h_index
        );
        let configured = snap.target_id != "unconfigured";
        push_tray_label(
            app,
            snap.menu_bar_text,
            tooltip,
            snap.total_citations,
            snap.delta_30d,
            configured,
        );
    }
}

pub fn run_desktop(start_in_background: bool) {
    let service = CiteTrackService::open_default().expect("Failed to open local CiteTrack database");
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
            // Auto-dismiss CiteBar Quick Card when clicking outside (unless in 3-window screenshot E2E mode)
            WindowEvent::Focused(false) if window.label() == "popover" && !is_e2e_all_windows => {
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();

            // Configure OS-native window materials & wallpaper pinning
            #[cfg(target_os = "windows")]
            {
                if let Some(studio) = app.get_webview_window("studio") {
                    if let Ok(hwnd) = studio.hwnd() {
                        cite_track_os::windows::imp::apply_win11_surface_style(
                            hwnd.0 as isize,
                            false,
                            true,
                        );
                    }
                }
                if let Some(pop) = app.get_webview_window("popover") {
                    if let Ok(hwnd) = pop.hwnd() {
                        cite_track_os::windows::imp::apply_win11_surface_style(
                            hwnd.0 as isize,
                            true,
                            true,
                        );
                    }
                }
                if let Some(wid) = app.get_webview_window("widget") {
                    if let Ok(hwnd) = wid.hwnd() {
                        cite_track_os::windows::imp::apply_win11_surface_style(
                            hwnd.0 as isize,
                            true,
                            true,
                        );
                        cite_track_os::windows::imp::pin_hwnd_to_desktop_wallpaper(
                            hwnd.0 as isize,
                            false,
                        );
                    }
                }
            }

            #[cfg(target_os = "macos")]
            {
                if let Some(wid) = app.get_webview_window("widget") {
                    if let Ok(ns_win) = wid.ns_window() {
                        cite_track_os::macos::imp::pin_nswindow_to_desktop(ns_win as usize, false);
                    }
                }
                if start_in_background && !is_e2e_all_windows {
                    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                }
            }

            if start_in_background {
                if let Some(studio) = app.get_webview_window("studio") {
                    let _ = studio.hide();
                }
            }

            let initial_snap = service.refresh_widget_snapshot_disk().ok();
            if let Some(ref snap) = initial_snap {
                let _ = cite_track_os::sync_all_os_widget_bridges(snap);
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

            // Build Native CiteBar-Style System Tray / Menu Bar Dropdown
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

            if let Some(state) = app.try_state::<AppState>() {
                if let Ok(mut guard) = state.tray_menu.lock() {
                    *guard = Some(TrayMenuHandles {
                        header: i_header.clone(),
                        metrics: i_metrics.clone(),
                        indices: i_indices.clone(),
                        road: i_road.clone(),
                        papers: [i_paper0.clone(), i_paper1.clone(), i_paper2.clone()],
                    });
                }
            }

            let sep_actions = PredefinedMenuItem::separator(app)?;
            let i_popover = MenuItem::with_id(
                app,
                "popover",
                "📊 Open CiteBar Card (Yearly Chart + Time Machine)",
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
            let sep_quit = PredefinedMenuItem::separator(app)?;
            let i_quit = MenuItem::with_id(app, "quit", "Quit CiteTrack", true, None::<&str>)?;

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
                            open_external_url(&url);
                        }
                        "widget" => {
                            toggle_desktop_widget_surface(app);
                        }
                        "studio" => {
                            show_studio_window(app);
                        }
                        "sync" => {
                            let app_clone = app.clone();
                            let svc_clone = svc.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = svc_clone.sync_all(None).await;
                                refresh_tray_and_bridges(&app_clone, &svc_clone);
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
                        snap.delta_30d,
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
            let bg_handle = handle.clone();
            let bg_service = service.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(450)).await;
                refresh_tray_and_bridges(&bg_handle, &bg_service);

                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                refresh_tray_and_bridges(&bg_handle, &bg_service);

                loop {
                    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
                    refresh_tray_and_bridges(&bg_handle, &bg_service);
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
        ])
        .run(tauri::generate_context!())
        .expect("Error while running CiteTrack desktop application");
}
