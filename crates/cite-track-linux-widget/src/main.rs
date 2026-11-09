#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("cite-track-linux-widget is only built on Linux targets.");
}

#[cfg(target_os = "linux")]
mod linux_app {
    use anyhow::Result;
    use cite_track_core::{
        models::{WidgetPreset, WidgetSnapshot, WidgetYearBar},
        CiteTrackService,
    };
    use clap::{Parser, ValueEnum};
    use gtk4::gdk;
    use gtk4::glib;
    use gtk4::gsk;
    use gtk4::prelude::*;
    use libadwaita as adw;
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::Duration;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum MetricLens {
        Overview = 0,
        ImpactIndices = 1,
        YearlyVelocity = 2,
        TopPapers = 3,
    }

    impl MetricLens {
        pub fn from_index(idx: u8) -> Self {
            match idx % 4 {
                0 => Self::Overview,
                1 => Self::ImpactIndices,
                2 => Self::YearlyVelocity,
                _ => Self::TopPapers,
            }
        }

        pub fn next(self) -> Self {
            Self::from_index((self as u8) + 1)
        }

        pub fn index(self) -> usize {
            self as usize
        }
    }

    #[derive(Clone, Copy, Debug, ValueEnum)]
    pub enum CliPreset {
        Micro,
        Compact,
        Lab,
    }

    impl From<CliPreset> for WidgetPreset {
        fn from(v: CliPreset) -> Self {
            match v {
                CliPreset::Micro => WidgetPreset::MicroPill,
                CliPreset::Compact => WidgetPreset::CompactCard,
                CliPreset::Lab => WidgetPreset::LabCard,
            }
        }
    }

    #[derive(Clone, Copy, Debug, ValueEnum)]
    pub enum CliTheme {
        System,
        Dark,
        Light,
    }

    #[derive(Parser, Debug, Clone)]
    #[command(
        name = "cite-track-linux-widget",
        about = "Native GTK4 + Cairo Desktop Widget, Menu Bar Quick Card & D-Bus Daemon"
    )]
    pub struct WidgetArgs {
        #[arg(long, value_enum)]
        pub preset: Option<CliPreset>,

        /// Initial metric lens (0=Overview, 1=Impact/5y, 2=Yearly Velocity, 3=Top Papers)
        #[arg(long, default_value_t = 0)]
        pub lens: u8,

        /// Open a compact Menu Bar Popover Quick Card instead of the wallpaper widget
        #[arg(long, default_value_t = false)]
        pub popover: bool,

        #[arg(long, value_enum, default_value_t = CliTheme::System)]
        pub theme: CliTheme,

        #[arg(long, default_value_t = false)]
        pub locked: bool,

        #[arg(long)]
        pub screenshot_out: Option<PathBuf>,

        #[arg(long, default_value_t = 450)]
        pub screenshot_after_ms: u64,

        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        pub enable_dbus: bool,
    }

    struct DaemonDbus {
        service: CiteTrackService,
    }

    #[zbus::interface(name = "org.citetrack.Daemon")]
    impl DaemonDbus {
        fn get_snapshot_json(&self) -> String {
            self.service
                .get_widget_snapshot(None)
                .ok()
                .and_then(|s| serde_json::to_string(&s).ok())
                .unwrap_or_else(|| "{}".to_string())
        }

        fn get_menu_bar_text(&self) -> String {
            self.service
                .get_widget_snapshot(None)
                .map(|s| s.menu_bar_text)
                .unwrap_or_else(|_| "CiteTrack".to_string())
        }

        async fn sync_now(
            &self,
            #[zbus(signal_context)] ctxt: zbus::SignalContext<'_>,
        ) -> bool {
            let ok = self.service.sync_all(None).await.is_ok();
            if let Ok(snap) = self.service.get_widget_snapshot(None) {
                let _ = cite_track_os::sync_all_os_widget_bridges(&snap);
                if let Ok(json) = serde_json::to_string(&snap) {
                    let _ = Self::summary_changed(&ctxt, &json).await;
                }
            }
            ok
        }

        #[zbus(signal)]
        async fn summary_changed(
            ctxt: &zbus::SignalContext<'_>,
            snapshot_json: &str,
        ) -> zbus::Result<()>;
    }

    const WIDGET_CSS: &str = r#"
        window.citetrack-widget-win {
            background-color: transparent;
        }
        .citetrack-card {
            border-radius: 20px;
            padding: 18px 20px;
            box-shadow: 0 10px 28px rgba(0, 0, 0, 0.22);
        }
        .citetrack-card.citetrack-dark {
            border: 1px solid rgba(255, 255, 255, 0.11);
            background-color: rgba(34, 34, 38, 0.94);
            color: #f4f4f6;
        }
        .citetrack-card.citetrack-light {
            border: 1px solid rgba(0, 0, 0, 0.11);
            background-color: rgba(251, 251, 253, 0.96);
            color: #18181b;
            box-shadow: 0 8px 24px rgba(0, 0, 0, 0.10);
        }
        .citetrack-card.citetrack-light label {
            color: #18181b;
        }
        .citetrack-card.citetrack-dark label {
            color: #f4f4f6;
        }
        .citetrack-card.micro-pill {
            border-radius: 999px;
            padding: 10px 18px;
        }
        .citetrack-author {
            font-size: 12.5px;
            font-weight: 600;
            opacity: 0.78;
        }
        .citetrack-lens-dots {
            font-size: 9px;
            letter-spacing: 2px;
            opacity: 0.65;
        }
        .citetrack-delta-pill,
        .citetrack-card.citetrack-dark label.citetrack-delta-pill {
            background-color: rgba(16, 185, 129, 0.18);
            color: #10b981;
            border-radius: 999px;
            padding: 2px 9px;
            font-size: 11.5px;
            font-weight: 700;
            font-feature-settings: "tnum";
        }
        .citetrack-card.citetrack-light label.citetrack-delta-pill {
            background-color: rgba(5, 150, 105, 0.14);
            color: #059669;
        }
        .citetrack-hero-num {
            font-size: 38px;
            font-weight: 800;
            letter-spacing: -0.6px;
            font-feature-settings: "tnum";
        }
        .citetrack-subhero {
            font-size: 12px;
            font-weight: 600;
            opacity: 0.80;
            font-feature-settings: "tnum";
        }
        .citetrack-micro-num {
            font-size: 19px;
            font-weight: 800;
            font-feature-settings: "tnum";
        }
        .citetrack-meta-strip {
            font-size: 12px;
            font-weight: 600;
            opacity: 0.76;
            font-feature-settings: "tnum";
        }
        .citetrack-road-banner,
        .citetrack-card.citetrack-dark label.citetrack-road-banner {
            background-color: rgba(16, 185, 129, 0.13);
            color: #34d399;
            border-radius: 10px;
            padding: 6px 10px;
            font-size: 11.5px;
            font-weight: 650;
        }
        .citetrack-card.citetrack-light label.citetrack-road-banner {
            background-color: rgba(5, 150, 105, 0.11);
            color: #047857;
        }
        .citetrack-stat-cell {
            background-color: rgba(128, 128, 140, 0.10);
            border-radius: 12px;
            padding: 8px 10px;
        }
        .citetrack-stat-lbl {
            font-size: 10px;
            font-weight: 700;
            opacity: 0.62;
        }
        .citetrack-stat-val {
            font-size: 18px;
            font-weight: 800;
            font-feature-settings: "tnum";
        }
        .citetrack-stat-5y {
            font-size: 10.5px;
            opacity: 0.68;
            font-feature-settings: "tnum";
        }
        .citetrack-notable {
            font-size: 11.5px;
            opacity: 0.82;
        }
        .citetrack-hint {
            font-size: 10px;
            opacity: 0.48;
        }
        .citetrack-paper-row {
            font-size: 11.5px;
            padding: 2px 0;
        }
        .citetrack-paper-cite {
            font-size: 11.5px;
            font-weight: 700;
            font-feature-settings: "tnum";
        }
        .citetrack-paper-cite.positive,
        .citetrack-card.citetrack-dark label.citetrack-paper-cite.positive {
            color: #10b981;
        }
        .citetrack-card.citetrack-light label.citetrack-paper-cite.positive {
            color: #059669;
        }
        button.citetrack-mini-btn {
            border-radius: 8px;
            padding: 3px 9px;
            font-size: 11.5px;
            font-weight: 650;
            min-height: 24px;
        }
    "#;

    pub fn run() -> Result<()> {
        let args = WidgetArgs::parse();
        let service = CiteTrackService::open_default()?;

        if args.enable_dbus && !args.popover {
            let svc_clone = service.clone();
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap_or_else(|e| {
                        eprintln!("CiteTrack widget: failed to build D-Bus runtime: {e}");
                        return;
                    });
                rt.block_on(async move {
                    let iface = DaemonDbus { service: svc_clone };
                    if let Ok(_conn) = zbus::connection::Builder::session()
                        .and_then(|b| b.name("org.citetrack.Daemon"))
                        .and_then(|b| b.serve_at("/org/citetrack/Daemon", iface))
                    {
                        let _active = _conn.build().await;
                        std::future::pending::<()>().await;
                    }
                });
            });
        }

        let app_id = if args.popover {
            "org.citetrack.MenuBarCard"
        } else {
            "org.citetrack.DesktopWidget"
        };

        let app = adw::Application::builder()
            .application_id(app_id)
            .flags(gtk4::gio::ApplicationFlags::NON_UNIQUE)
            .build();

        let args_rc = Rc::new(args);
        let svc_rc = Rc::new(service);

        app.connect_startup({
            let args_rc = args_rc.clone();
            move |_| {
                let style_mgr = adw::StyleManager::default();
                match args_rc.theme {
                    CliTheme::Dark => style_mgr.set_color_scheme(adw::ColorScheme::ForceDark),
                    CliTheme::Light => style_mgr.set_color_scheme(adw::ColorScheme::ForceLight),
                    CliTheme::System => style_mgr.set_color_scheme(adw::ColorScheme::Default),
                }

                let provider = gtk4::CssProvider::new();
                provider.load_from_data(WIDGET_CSS);
                if let Some(display) = gdk::Display::default() {
                    gtk4::style_context_add_provider_for_display(
                        &display,
                        &provider,
                        gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
                    );
                }
            }
        });

        app.connect_activate(move |app| {
            if args_rc.popover {
                activate_menubar_popover_card(app, &args_rc, &svc_rc);
            } else {
                activate_desktop_widget(app, &args_rc, &svc_rc);
            }
        });

        app.run_with_args::<&str>(&[]);
        Ok(())
    }

    fn load_snapshot(svc: &CiteTrackService) -> WidgetSnapshot {
        svc.get_widget_snapshot(None).unwrap_or_else(|_| {
            cite_track_core::widget_bridge::build_widget_snapshot(
                svc.db(),
                chrono::Utc::now().date_naive(),
            )
            .unwrap_or_else(|_| fallback_snapshot())
        })
    }

    /// Last-resort static snapshot used when both the DB read and the snapshot
    /// build fail (e.g. corrupted store): keeps the widget alive instead of
    /// panicking mid-render.
    fn fallback_snapshot() -> WidgetSnapshot {
        WidgetSnapshot {
            schema_version: 1,
            generated_at: chrono::Utc::now().to_rfc3339(),
            target_id: "unconfigured".to_string(),
            display_name: "CiteTrack".to_string(),
            subtitle: "Add a Google Scholar profile to start".to_string(),
            scholar_url: String::new(),
            menu_bar_text: "CiteTrack".to_string(),
            total_citations: 0,
            total_citations_5y: 0,
            formatted_total: "0".to_string(),
            delta_7d: 0,
            delta_30d: 0,
            formatted_delta: "+0".to_string(),
            h_index: 0,
            h_index_5y: 0,
            i10_index: 0,
            i10_index_5y: 0,
            independent_ratio_pct: 100.0,
            current_year_label: chrono::Utc::now().format("%Y").to_string(),
            current_year_citations: 0,
            yearly_counts: Vec::new(),
            sparkline_points: vec![0.0, 0.0, 0.0, 0.0],
            sparkline_labels: Vec::new(),
            h_index_road_line: "Paste your Google Scholar URL in Studio".to_string(),
            rising_topic: None,
            notable_headline: "Waiting for first profile sync".to_string(),
            highlighted_papers: Vec::new(),
            widget_preset: Default::default(),
        }
    }

    fn activate_menubar_popover_card(
        app: &adw::Application,
        args_rc: &Rc<WidgetArgs>,
        svc_rc: &Rc<CiteTrackService>,
    ) {
        let win = gtk4::Window::builder()
            .application(app)
            .title("CiteTrack Quick Card")
            .decorated(false)
            .resizable(false)
            .css_classes(["citetrack-widget-win"])
            .build();

        let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let snap = load_snapshot(svc_rc);
        let card = build_menubar_popover_surface(&snap, svc_rc, &container, &win);
        container.append(&card);
        win.set_child(Some(&container));

        // Close on Escape key
        let key_ctrl = gtk4::EventControllerKey::new();
        let win_esc = win.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                win_esc.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        win.add_controller(key_ctrl);

        win.present();

        // Anchor right beneath the top bar on X11 (top-right corner)
        {
            let win_pos = win.clone();
            glib::timeout_add_local_once(Duration::from_millis(40), move || {
                if let Some(surface) = win_pos.surface() {
                    if let Ok(x11_surf) = surface.downcast::<gdk4_x11::X11Surface>() {
                        let xid = x11_surf.xid() as u32;
                        cite_track_os::linux::imp::position_x11_menubar_card(xid);
                    }
                }
            });
        }

        if let Some(out_path) = args_rc.screenshot_out.clone() {
            let win_for_shot = win.clone();
            let app_for_shot = app.clone();
            let delay = args_rc.screenshot_after_ms;
            glib::timeout_add_local_once(Duration::from_millis(delay), move || {
                if let Err(e) = save_widget_png(&win_for_shot, &out_path) {
                    eprintln!("Failed to capture popover PNG: {e}");
                    std::process::exit(1);
                }
                app_for_shot.quit();
            });
        }
    }

    fn activate_desktop_widget(
        app: &adw::Application,
        args_rc: &Rc<WidgetArgs>,
        svc_rc: &Rc<CiteTrackService>,
    ) {
        let settings = svc_rc.db().get_settings().unwrap_or_default();
        let initial_preset = args_rc
            .preset
            .map(Into::into)
            .unwrap_or(settings.widget_preset);
        let locked = args_rc.locked || settings.widget_locked_click_through;

        let active_preset = Rc::new(Cell::new(initial_preset));
        let active_lens = Rc::new(Cell::new(MetricLens::from_index(args_rc.lens)));
        let latest_snap = Rc::new(RefCell::new(load_snapshot(svc_rc)));

        let win = gtk4::Window::builder()
            .application(app)
            .title("CiteTrack Desktop Widget")
            .decorated(false)
            .resizable(false)
            .css_classes(["citetrack-widget-win"])
            .build();

        // Attempt Wayland zwlr_layer_shell_v1 attachment before realize if available
        {
            use gtk4::glib::translate::ToGlibPtr;
            let ptr: *mut gtk4::ffi::GtkWindow = win.to_glib_none().0;
            let _ = cite_track_os::linux::imp::try_attach_wayland_layer_shell(
                ptr as *mut std::ffi::c_void,
                48,
                36,
            );
        }

        let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        rerender_widget_container(
            &container,
            &latest_snap.borrow(),
            active_preset.get(),
            active_lens.get(),
        );

        if !locked {
            // Left-click (without dragging) cycles through the 4 Metric Lenses!
            // Using PropagationPhase::Capture without claiming on press allows WindowHandle
            // to initiate smooth window drags whenever pointer moves >= 6px.
            let click_gesture = gtk4::GestureClick::builder()
                .button(gdk::BUTTON_PRIMARY)
                .propagation_phase(gtk4::PropagationPhase::Capture)
                .build();
            let press_origin = Rc::new(Cell::new((0.0_f64, 0.0_f64)));
            {
                let origin = press_origin.clone();
                click_gesture.connect_pressed(move |_, _n, x, y| {
                    origin.set((x, y));
                });
            }
            {
                let origin = press_origin.clone();
                let lens_cell = active_lens.clone();
                let preset_cell = active_preset.clone();
                let snap_cell = latest_snap.clone();
                let cont_ref = container.clone();
                click_gesture.connect_released(move |gesture, _n, x, y| {
                    let (px, py) = origin.get();
                    if (x - px).hypot(y - py) < 6.0 {
                        gesture.set_state(gtk4::EventSequenceState::Claimed);
                        let next = lens_cell.get().next();
                        lens_cell.set(next);
                        rerender_widget_container(
                            &cont_ref,
                            &snap_cell.borrow(),
                            preset_cell.get(),
                            next,
                        );
                    }
                });
            }
            container.add_controller(click_gesture);

            // Right-click opens a compact quick-actions & preset switcher menu
            attach_right_click_menu(
                &container,
                &win,
                svc_rc,
                &active_preset,
                &active_lens,
                &latest_snap,
            );

            let win_handle = gtk4::WindowHandle::new();
            win_handle.set_child(Some(&container));
            win.set_child(Some(&win_handle));
        } else {
            win.set_child(Some(&container));
        }

        let apply_x11_pinning = move |w: &gtk4::Window| {
            if let Some(surface) = w.surface() {
                if let Ok(x11_surf) = surface.clone().downcast::<gdk4_x11::X11Surface>() {
                    let xid = x11_surf.xid() as u32;
                    let _ = cite_track_os::linux::imp::pin_x11_window_to_desktop(xid, locked);
                }
                if locked {
                    let empty_region = gtk4::cairo::Region::create();
                    surface.set_input_region(&empty_region);
                }
            }
        };

        win.connect_realize(move |w| {
            apply_x11_pinning(w);
        });

        win.present();

        // Re-apply _NET_WM_STATE_* atoms right after GDK4 present() maps the X11 surface
        {
            let win_after_map = win.clone();
            glib::timeout_add_local_once(Duration::from_millis(80), move || {
                apply_x11_pinning(&win_after_map);
            });
        }

        // Periodic refresh every 5s watching SQLite / snapshot updates while preserving active lens & preset
        let win_weak = win.downgrade();
        let svc_poll = svc_rc.clone();
        let cont_poll = container.clone();
        let snap_poll = latest_snap.clone();
        let preset_poll = active_preset.clone();
        let lens_poll = active_lens.clone();
        glib::timeout_add_local(Duration::from_secs(5), move || {
            if win_weak.upgrade().is_none() {
                return glib::ControlFlow::Break;
            }
            if let Ok(fresh) = svc_poll.get_widget_snapshot(None) {
                *snap_poll.borrow_mut() = fresh.clone();
                rerender_widget_container(
                    &cont_poll,
                    &fresh,
                    preset_poll.get(),
                    lens_poll.get(),
                );
            }
            glib::ControlFlow::Continue
        });

        // Optional deterministic PNG visual snapshot export for E2E verification
        if let Some(out_path) = args_rc.screenshot_out.clone() {
            let win_for_shot = win.clone();
            let app_for_shot = app.clone();
            let delay = args_rc.screenshot_after_ms;
            glib::timeout_add_local_once(Duration::from_millis(delay), move || {
                if let Err(e) = save_widget_png(&win_for_shot, &out_path) {
                    eprintln!("Failed to capture widget PNG: {e}");
                    std::process::exit(1);
                }
                app_for_shot.quit();
            });
        }
    }

    fn attach_right_click_menu(
        container: &gtk4::Box,
        win: &gtk4::Window,
        svc_rc: &Rc<CiteTrackService>,
        active_preset: &Rc<Cell<WidgetPreset>>,
        active_lens: &Rc<Cell<MetricLens>>,
        latest_snap: &Rc<RefCell<WidgetSnapshot>>,
    ) {
        let pop = gtk4::Popover::new();
        pop.set_has_arrow(true);
        pop.set_parent(container);

        let menu_box = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        menu_box.set_margin_top(6);
        menu_box.set_margin_bottom(6);
        menu_box.set_margin_start(6);
        menu_box.set_margin_end(6);

        let presets = [
            ("Compact Card", WidgetPreset::CompactCard),
            ("Lab & Papers Card", WidgetPreset::LabCard),
            ("Minimal Micro Pill", WidgetPreset::MicroPill),
        ];
        for (label, preset_val) in presets {
            let btn = gtk4::Button::with_label(label);
            btn.add_css_class("flat");
            let p_cell = active_preset.clone();
            let l_cell = active_lens.clone();
            let s_cell = latest_snap.clone();
            let c_ref = container.clone();
            let pop_ref = pop.clone();
            btn.connect_clicked(move |_| {
                p_cell.set(preset_val);
                rerender_widget_container(&c_ref, &s_cell.borrow(), preset_val, l_cell.get());
                pop_ref.popdown();
            });
            menu_box.append(&btn);
        }

        menu_box.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));

        let btn_card = gtk4::Button::with_label("Open Quick Summary Card");
        btn_card.add_css_class("flat");
        {
            let pop_ref = pop.clone();
            btn_card.connect_clicked(move |_| {
                pop_ref.popdown();
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).arg("--popover").spawn();
                }
            });
        }
        menu_box.append(&btn_card);

        let btn_studio = gtk4::Button::with_label("Open Analytics Studio");
        btn_studio.add_css_class("flat");
        {
            let pop_ref = pop.clone();
            btn_studio.connect_clicked(move |_| {
                pop_ref.popdown();
                spawn_studio_binary();
            });
        }
        menu_box.append(&btn_studio);

        let btn_sync = gtk4::Button::with_label("Sync Citations Now");
        btn_sync.add_css_class("flat");
        {
            let pop_ref = pop.clone();
            let svc = svc_rc.clone();
            let s_cell = latest_snap.clone();
            let p_cell = active_preset.clone();
            let l_cell = active_lens.clone();
            let c_ref = container.clone();
            btn_sync.connect_clicked(move |_| {
                pop_ref.popdown();
                let svc_bg: CiteTrackService = (*svc).clone();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(e) => {
                            eprintln!("CiteTrack widget: failed to build sync runtime: {e}");
                            return;
                        }
                    };
                    let _ = rt.block_on(svc_bg.sync_all(None));
                    let _ = tx.send(load_snapshot(&svc_bg));
                });
                let s_ui = s_cell.clone();
                let p_ui = p_cell.clone();
                let l_ui = l_cell.clone();
                let c_ui = c_ref.clone();
                glib::timeout_add_local(Duration::from_millis(150), move || {
                    match rx.try_recv() {
                        Ok(fresh) => {
                            *s_ui.borrow_mut() = fresh.clone();
                            rerender_widget_container(&c_ui, &fresh, p_ui.get(), l_ui.get());
                            glib::ControlFlow::Break
                        }
                        // The sender dropped (thread finished or died without
                        // sending): stop polling so this timer doesn't run forever.
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    }
                });
            });
        }
        menu_box.append(&btn_sync);

        let btn_quit = gtk4::Button::with_label("Close Desktop Widget");
        btn_quit.add_css_class("flat");
        {
            let win_q = win.clone();
            btn_quit.connect_clicked(move |_| {
                win_q.close();
            });
        }
        menu_box.append(&btn_quit);

        pop.set_child(Some(&menu_box));

        let right_click = gtk4::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .propagation_phase(gtk4::PropagationPhase::Capture)
            .build();
        let pop_show = pop.clone();
        right_click.connect_pressed(move |gesture, _, x, y| {
            gesture.set_state(gtk4::EventSequenceState::Claimed);
            pop_show.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop_show.popup();
        });
        container.add_controller(right_click);
    }

    fn spawn_studio_binary() {
        let home = std::env::var("HOME").unwrap_or_default();
        let local_bin = PathBuf::from(&home).join(".local/bin/cite-track");
        if local_bin.exists() {
            let _ = std::process::Command::new(local_bin).arg("--studio").spawn();
        } else {
            let _ = std::process::Command::new("cite-track").arg("--studio").spawn();
        }
    }

    fn rerender_widget_container(
        container: &gtk4::Box,
        snap: &WidgetSnapshot,
        preset: WidgetPreset,
        lens: MetricLens,
    ) {
        while let Some(child) = container.first_child() {
            container.remove(&child);
        }
        let surface = build_widget_surface(snap, preset, lens);
        container.append(&surface);
    }

    fn format_lens_dots(lens: MetricLens) -> String {
        (0..4)
            .map(|i| if i == lens.index() { "●" } else { "○" })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn build_widget_surface(
        snap: &WidgetSnapshot,
        preset: WidgetPreset,
        lens: MetricLens,
    ) -> gtk4::Box {
        let is_dark = adw::StyleManager::default().is_dark();
        let theme_class = if is_dark {
            "citetrack-dark"
        } else {
            "citetrack-light"
        };

        match preset {
            WidgetPreset::MicroPill => {
                let pill = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
                pill.add_css_class("citetrack-card");
                pill.add_css_class(theme_class);
                pill.add_css_class("micro-pill");
                pill.set_margin_top(8);
                pill.set_margin_bottom(8);
                pill.set_margin_start(8);
                pill.set_margin_end(8);

                match lens {
                    MetricLens::Overview => {
                        let num = gtk4::Label::new(Some(&snap.formatted_total));
                        num.add_css_class("citetrack-micro-num");
                        pill.append(&num);
                        if snap.delta_30d != 0 {
                            let badge = gtk4::Label::new(Some(&snap.formatted_delta));
                            badge.add_css_class("citetrack-delta-pill");
                            pill.append(&badge);
                        }
                        pill.append(&build_cairo_sparkline(&snap.sparkline_points, 64, 22));
                    }
                    MetricLens::ImpactIndices => {
                        let lbl = gtk4::Label::new(Some(&format!(
                            "h {}  ·  i10 {}",
                            snap.h_index, snap.i10_index
                        )));
                        lbl.add_css_class("citetrack-micro-num");
                        pill.append(&lbl);
                        let badge = gtk4::Label::new(Some(&format!("5y h{}", snap.h_index_5y)));
                        badge.add_css_class("citetrack-delta-pill");
                        pill.append(&badge);
                    }
                    MetricLens::YearlyVelocity => {
                        let yr = if snap.current_year_label.is_empty() {
                            "Year"
                        } else {
                            &snap.current_year_label
                        };
                        let lbl = gtk4::Label::new(Some(&format!(
                            "{yr}: {}",
                            snap.current_year_citations
                        )));
                        lbl.add_css_class("citetrack-micro-num");
                        pill.append(&lbl);
                        pill.append(&build_cairo_year_bars(&snap.yearly_counts, 64, 22));
                    }
                    MetricLens::TopPapers => {
                        let lbl = gtk4::Label::new(Some(&format!(
                            "{:.1}% indep.",
                            snap.independent_ratio_pct
                        )));
                        lbl.add_css_class("citetrack-micro-num");
                        pill.append(&lbl);
                        let badge = gtk4::Label::new(Some(&format!("{} cites", snap.formatted_total)));
                        badge.add_css_class("citetrack-delta-pill");
                        pill.append(&badge);
                    }
                }
                pill
            }

            WidgetPreset::CompactCard | WidgetPreset::LabCard => {
                let card = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
                card.add_css_class("citetrack-card");
                card.add_css_class(theme_class);
                card.set_width_request(if preset == WidgetPreset::LabCard { 344 } else { 316 });
                card.set_margin_top(10);
                card.set_margin_bottom(10);
                card.set_margin_start(10);
                card.set_margin_end(10);

                match lens {
                    MetricLens::Overview => {
                        // Top Row: Author + Lens Dots + Delta Pill
                        let top_row = build_card_top_row(
                            &snap.display_name,
                            lens,
                            &snap.formatted_delta,
                        );
                        card.append(&top_row);

                        // Hero Row: Total Citations + Smooth Cairo Sparkline
                        let hero_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
                        let hero_num = gtk4::Label::new(Some(&snap.formatted_total));
                        hero_num.add_css_class("citetrack-hero-num");
                        hero_num.set_xalign(0.0);
                        hero_row.append(&hero_num);

                        let spark = build_cairo_sparkline(&snap.sparkline_points, 118, 36);
                        spark.set_hexpand(true);
                        spark.set_valign(gtk4::Align::Center);
                        hero_row.append(&spark);
                        card.append(&hero_row);

                        // Horizon Strip: h-index · i10 · Independent %
                        let meta_text = format!(
                            "h-index {}   ·   i10 {}   ·   {:.1}% indep.",
                            snap.h_index, snap.i10_index, snap.independent_ratio_pct
                        );
                        let meta = gtk4::Label::new(Some(&meta_text));
                        meta.add_css_class("citetrack-meta-strip");
                        meta.set_xalign(0.0);
                        card.append(&meta);

                        if preset == WidgetPreset::LabCard && !snap.highlighted_papers.is_empty() {
                            append_papers_list(&card, snap, 3);
                        }

                        append_footer_with_hint(&card, &snap.notable_headline, "Click to cycle");
                    }

                    MetricLens::ImpactIndices => {
                        let top_row = build_card_top_row(
                            "Impact · All vs 5-Year",
                            lens,
                            &format!("i10: {}", snap.i10_index),
                        );
                        card.append(&top_row);

                        let hero_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
                        let hero_num = gtk4::Label::new(Some(&format!("h {}", snap.h_index)));
                        hero_num.add_css_class("citetrack-hero-num");
                        hero_num.set_xalign(0.0);
                        hero_row.append(&hero_num);

                        let right_col = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
                        right_col.set_valign(gtk4::Align::Center);
                        right_col.set_hexpand(true);
                        let l1 = gtk4::Label::new(Some(&format!(
                            "5y h-index {}  ·  5y i10 {}",
                            snap.h_index_5y, snap.i10_index_5y
                        )));
                        l1.add_css_class("citetrack-subhero");
                        l1.set_xalign(1.0);
                        let l2 = gtk4::Label::new(Some(&format!(
                            "5y cites: {}",
                            cite_track_core::analytics::format_int_thousands(snap.total_citations_5y)
                        )));
                        l2.add_css_class("citetrack-meta-strip");
                        l2.set_xalign(1.0);
                        right_col.append(&l1);
                        right_col.append(&l2);
                        hero_row.append(&right_col);
                        card.append(&hero_row);

                        let road = gtk4::Label::new(Some(&format!("🎯 {}", snap.h_index_road_line)));
                        road.add_css_class("citetrack-road-banner");
                        road.set_xalign(0.0);
                        road.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                        card.append(&road);

                        append_footer_with_hint(
                            &card,
                            &format!("{:.1}% independent (non-self) citations", snap.independent_ratio_pct),
                            "2/4",
                        );
                    }

                    MetricLens::YearlyVelocity => {
                        let yr_lbl = if snap.current_year_label.is_empty() {
                            "Current Year".to_string()
                        } else {
                            format!("{} Citations", snap.current_year_label)
                        };
                        let top_row = build_card_top_row(
                            &yr_lbl,
                            lens,
                            &format!("{} 30d", snap.formatted_delta),
                        );
                        card.append(&top_row);

                        let hero_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
                        let hero_num = gtk4::Label::new(Some(
                            &cite_track_core::analytics::format_int_thousands(snap.current_year_citations),
                        ));
                        hero_num.add_css_class("citetrack-hero-num");
                        hero_num.set_xalign(0.0);
                        hero_row.append(&hero_num);

                        let bars = build_cairo_year_bars(&snap.yearly_counts, 132, 40);
                        bars.set_hexpand(true);
                        bars.set_valign(gtk4::Align::Center);
                        hero_row.append(&bars);
                        card.append(&hero_row);

                        let meta = gtk4::Label::new(Some(&format!(
                            "7d: {:+}   ·   30d: {:+}   ·   Total: {}",
                            snap.delta_7d, snap.delta_30d, snap.formatted_total
                        )));
                        meta.add_css_class("citetrack-meta-strip");
                        meta.set_xalign(0.0);
                        card.append(&meta);

                        let topic_line = snap
                            .rising_topic
                            .as_deref()
                            .map(|t| format!("Top Topic: {t}"))
                            .unwrap_or_else(|| snap.notable_headline.clone());
                        append_footer_with_hint(&card, &topic_line, "3/4");
                    }

                    MetricLens::TopPapers => {
                        let top_row = build_card_top_row(
                            "Top & Newly Cited",
                            lens,
                            &format!("{:.0}% indep.", snap.independent_ratio_pct),
                        );
                        card.append(&top_row);

                        if snap.highlighted_papers.is_empty() {
                            let empty = gtk4::Label::new(Some("Sync a Scholar profile to view top papers."));
                            empty.add_css_class("citetrack-notable");
                            empty.set_xalign(0.0);
                            card.append(&empty);
                        } else {
                            append_papers_list(&card, snap, 4);
                        }

                        append_footer_with_hint(&card, &snap.display_name, "4/4");
                    }
                }

                card
            }
        }
    }

    fn build_card_top_row(title: &str, lens: MetricLens, pill_text: &str) -> gtk4::Box {
        let top_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let author = gtk4::Label::new(Some(title));
        author.add_css_class("citetrack-author");
        author.set_hexpand(true);
        author.set_xalign(0.0);
        author.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        top_row.append(&author);

        let dots = gtk4::Label::new(Some(&format_lens_dots(lens)));
        dots.add_css_class("citetrack-lens-dots");
        top_row.append(&dots);

        let delta = gtk4::Label::new(Some(pill_text));
        delta.add_css_class("citetrack-delta-pill");
        top_row.append(&delta);
        top_row
    }

    fn append_papers_list(card: &gtk4::Box, snap: &WidgetSnapshot, limit: usize) {
        let sep = gtk4::Separator::new(gtk4::Orientation::Horizontal);
        sep.set_margin_top(2);
        sep.set_margin_bottom(2);
        card.append(&sep);

        for p in snap.highlighted_papers.iter().take(limit) {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            row.add_css_class("citetrack-paper-row");
            let title_txt = if p.is_starred {
                format!("★ {}", p.title)
            } else {
                p.title.clone()
            };
            let t_lbl = gtk4::Label::new(Some(&title_txt));
            t_lbl.set_hexpand(true);
            t_lbl.set_xalign(0.0);
            t_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

            let c_txt = if p.delta > 0 {
                format!("{} (+{})", p.citations, p.delta)
            } else {
                p.citations.to_string()
            };
            let c_lbl = gtk4::Label::new(Some(&c_txt));
            c_lbl.add_css_class("citetrack-paper-cite");
            if p.delta > 0 {
                c_lbl.add_css_class("positive");
            }

            row.append(&t_lbl);
            row.append(&c_lbl);
            card.append(&row);
        }
    }

    fn append_footer_with_hint(card: &gtk4::Box, left_text: &str, right_hint: &str) {
        let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let footer = gtk4::Label::new(Some(left_text));
        footer.add_css_class("citetrack-notable");
        footer.set_hexpand(true);
        footer.set_xalign(0.0);
        footer.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        row.append(&footer);

        let hint = gtk4::Label::new(Some(right_hint));
        hint.add_css_class("citetrack-hint");
        hint.set_xalign(1.0);
        row.append(&hint);
        card.append(&row);
    }

    fn build_menubar_popover_surface(
        snap: &WidgetSnapshot,
        svc_rc: &Rc<CiteTrackService>,
        container: &gtk4::Box,
        win: &gtk4::Window,
    ) -> gtk4::Box {
        let is_dark = adw::StyleManager::default().is_dark();
        let theme_class = if is_dark {
            "citetrack-dark"
        } else {
            "citetrack-light"
        };

        let card = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        card.add_css_class("citetrack-card");
        card.add_css_class(theme_class);
        card.set_width_request(380);
        card.set_margin_top(8);
        card.set_margin_bottom(8);
        card.set_margin_start(8);
        card.set_margin_end(8);

        // Header: Author + Affiliation + Sync + Studio + Close
        let hdr = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let title_col = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
        title_col.set_hexpand(true);
        let name_lbl = gtk4::Label::new(Some(&snap.display_name));
        name_lbl.set_xalign(0.0);
        name_lbl.add_css_class("citetrack-subhero");
        name_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        let sub_lbl = gtk4::Label::new(Some(&snap.subtitle));
        sub_lbl.set_xalign(0.0);
        sub_lbl.add_css_class("citetrack-hint");
        sub_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        title_col.append(&name_lbl);
        title_col.append(&sub_lbl);
        hdr.append(&title_col);

        let sync_btn = gtk4::Button::with_label("↻ Sync");
        sync_btn.add_css_class("citetrack-mini-btn");
        {
            let svc = svc_rc.clone();
            let cont_ref = container.clone();
            let win_ref = win.clone();
            sync_btn.connect_clicked(move |btn| {
                btn.set_label("…");
                btn.set_sensitive(false);
                let svc_bg: CiteTrackService = (*svc).clone();
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let rt = match tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(e) => {
                            eprintln!("CiteTrack widget: failed to build sync runtime: {e}");
                            return;
                        }
                    };
                    let _ = rt.block_on(svc_bg.sync_all(None));
                    let _ = tx.send(load_snapshot(&svc_bg));
                });
                let svc_ui = svc.clone();
                let c_ui = cont_ref.clone();
                let w_ui = win_ref.clone();
                glib::timeout_add_local(Duration::from_millis(150), move || {
                    match rx.try_recv() {
                        Ok(fresh) => {
                            while let Some(ch) = c_ui.first_child() {
                                c_ui.remove(&ch);
                            }
                            c_ui.append(&build_menubar_popover_surface(&fresh, &svc_ui, &c_ui, &w_ui));
                            glib::ControlFlow::Break
                        }
                        // Sender dropped without a result: stop polling.
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            glib::ControlFlow::Break
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    }
                });
            });
        }
        hdr.append(&sync_btn);

        let studio_btn = gtk4::Button::with_label("Studio ↗");
        studio_btn.add_css_class("citetrack-mini-btn");
        {
            let win_c = win.clone();
            studio_btn.connect_clicked(move |_| {
                spawn_studio_binary();
                win_c.close();
            });
        }
        hdr.append(&studio_btn);
        card.append(&hdr);

        // 3-Column Metric Grid (All-Time vs 5-Year)
        let grid = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        grid.set_homogeneous(true);
        grid.append(&build_stat_cell(
            "CITATIONS",
            &snap.formatted_total,
            &format!(
                "5y: {} ({})",
                cite_track_core::analytics::format_int_thousands(snap.total_citations_5y),
                snap.formatted_delta
            ),
        ));
        grid.append(&build_stat_cell(
            "h-INDEX",
            &snap.h_index.to_string(),
            &format!("5y: {}", snap.h_index_5y),
        ));
        grid.append(&build_stat_cell(
            "i10-INDEX",
            &snap.i10_index.to_string(),
            &format!("5y: {} · {:.0}% ind.", snap.i10_index_5y, snap.independent_ratio_pct),
        ));
        card.append(&grid);

        // 6-Year Citations Bar Chart with year labels
        if !snap.yearly_counts.is_empty() {
            let chart_box = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            chart_box.add_css_class("citetrack-stat-cell");
            let chart_hdr = gtk4::Label::new(Some("CITATIONS PER YEAR"));
            chart_hdr.add_css_class("citetrack-stat-lbl");
            chart_hdr.set_xalign(0.0);
            chart_box.append(&chart_hdr);
            chart_box.append(&build_cairo_year_bars_labeled(&snap.yearly_counts, 326, 78));
            card.append(&chart_box);
        }

        // Road to h+1 Banner
        let road = gtk4::Label::new(Some(&format!("🎯 {}", snap.h_index_road_line)));
        road.add_css_class("citetrack-road-banner");
        road.set_xalign(0.0);
        road.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        card.append(&road);

        // Top / Newly Cited Papers
        if !snap.highlighted_papers.is_empty() {
            append_papers_list(&card, snap, 4);
        }

        if let Some(topic) = &snap.rising_topic {
            append_footer_with_hint(&card, &format!("Rising Topic: {topic}"), "Esc to close");
        } else {
            append_footer_with_hint(&card, &snap.notable_headline, "Esc to close");
        }

        card
    }

    fn build_stat_cell(label: &str, main_val: &str, sub_val: &str) -> gtk4::Box {
        let cell = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
        cell.add_css_class("citetrack-stat-cell");
        let l = gtk4::Label::new(Some(label));
        l.add_css_class("citetrack-stat-lbl");
        l.set_xalign(0.0);
        let v = gtk4::Label::new(Some(main_val));
        v.add_css_class("citetrack-stat-val");
        v.set_xalign(0.0);
        let s = gtk4::Label::new(Some(sub_val));
        s.add_css_class("citetrack-stat-5y");
        s.set_xalign(0.0);
        s.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        cell.append(&l);
        cell.append(&v);
        cell.append(&s);
        cell
    }

    fn build_cairo_sparkline(points: &[f64], width: i32, height: i32) -> gtk4::DrawingArea {
        let area = gtk4::DrawingArea::new();
        area.set_content_width(width);
        area.set_content_height(height);
        let pts = Rc::new(RefCell::new(points.to_vec()));

        area.set_draw_func(move |_area, cr, w, h| {
            let data = pts.borrow();
            if data.len() < 2 {
                return;
            }
            let wf = w as f64;
            let hf = h as f64;
            let pad = 4.0;
            let step_x = (wf - pad * 2.0) / ((data.len() - 1) as f64);

            let coords: Vec<(f64, f64)> = data
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let clamped = v.clamp(0.0, 1.0);
                    let x = pad + (i as f64) * step_x;
                    let y = (hf - pad) - clamped * (hf - pad * 2.0);
                    (x, y)
                })
                .collect();

            cr.move_to(coords[0].0, hf - pad);
            cr.line_to(coords[0].0, coords[0].1);
            for i in 1..coords.len() {
                let prev = coords[i - 1];
                let curr = coords[i];
                let mid_x = (prev.0 + curr.0) * 0.5;
                cr.curve_to(mid_x, prev.1, mid_x, curr.1, curr.0, curr.1);
            }
            let last = *coords.last().unwrap();
            cr.line_to(last.0, hf - pad);
            cr.close_path();

            let grad = gtk4::cairo::LinearGradient::new(0.0, 0.0, 0.0, hf);
            grad.add_color_stop_rgba(0.0, 0.063, 0.725, 0.506, 0.24);
            grad.add_color_stop_rgba(1.0, 0.063, 0.725, 0.506, 0.0);
            let _ = cr.set_source(&grad);
            let _ = cr.fill();

            cr.move_to(coords[0].0, coords[0].1);
            for i in 1..coords.len() {
                let prev = coords[i - 1];
                let curr = coords[i];
                let mid_x = (prev.0 + curr.0) * 0.5;
                cr.curve_to(mid_x, prev.1, mid_x, curr.1, curr.0, curr.1);
            }
            cr.set_source_rgba(0.063, 0.725, 0.506, 0.95);
            cr.set_line_width(1.85);
            let _ = cr.stroke();

            cr.arc(last.0, last.1, 2.8, 0.0, std::f64::consts::TAU);
            cr.set_source_rgba(0.204, 0.827, 0.600, 1.0);
            let _ = cr.fill();
        });

        area
    }

    fn build_cairo_year_bars(bars: &[WidgetYearBar], width: i32, height: i32) -> gtk4::DrawingArea {
        let area = gtk4::DrawingArea::new();
        area.set_content_width(width);
        area.set_content_height(height);
        let items = bars.to_vec();

        area.set_draw_func(move |_area, cr, w, h| {
            if items.is_empty() {
                return;
            }
            let wf = w as f64;
            let hf = h as f64;
            let n = items.len();
            let max_c = items.iter().map(|b| b.count).max().unwrap_or(1).max(1) as f64;
            let gap = 5.0;
            let bar_w = ((wf - gap * ((n - 1) as f64)) / (n as f64)).max(4.0);

            for (idx, b) in items.iter().enumerate() {
                let ratio = (b.count as f64 / max_c).clamp(0.08, 1.0);
                let bh = ratio * (hf - 6.0);
                let x = idx as f64 * (bar_w + gap);
                let y = hf - bh - 2.0;

                draw_rounded_rect(cr, x, y, bar_w, bh, 3.0);
                if idx + 1 == n {
                    cr.set_source_rgba(0.063, 0.725, 0.506, 0.95);
                } else {
                    cr.set_source_rgba(0.35, 0.60, 0.96, 0.78);
                }
                let _ = cr.fill();
            }
        });

        area
    }

    fn build_cairo_year_bars_labeled(
        bars: &[WidgetYearBar],
        width: i32,
        height: i32,
    ) -> gtk4::DrawingArea {
        let area = gtk4::DrawingArea::new();
        area.set_content_width(width);
        area.set_content_height(height);
        let items = bars.to_vec();
        let is_dark = adw::StyleManager::default().is_dark();

        area.set_draw_func(move |_area, cr, w, h| {
            if items.is_empty() {
                return;
            }
            let wf = w as f64;
            let hf = h as f64;
            let n = items.len();
            let max_c = items.iter().map(|b| b.count).max().unwrap_or(1).max(1) as f64;
            let gap = 10.0;
            let bar_w = ((wf - gap * ((n - 1) as f64)) / (n as f64)).max(12.0);
            let top_pad = 16.0;
            let bot_pad = 16.0;
            let avail_h = (hf - top_pad - bot_pad).max(16.0);

            cr.select_font_face("Sans", gtk4::cairo::FontSlant::Normal, gtk4::cairo::FontWeight::Bold);
            cr.set_font_size(9.5);

            for (idx, b) in items.iter().enumerate() {
                let ratio = (b.count as f64 / max_c).clamp(0.08, 1.0);
                let bh = ratio * avail_h;
                let x = idx as f64 * (bar_w + gap);
                let y = hf - bot_pad - bh;

                draw_rounded_rect(cr, x, y, bar_w, bh, 4.0);
                if idx + 1 == n {
                    cr.set_source_rgba(0.063, 0.725, 0.506, 0.95);
                } else {
                    cr.set_source_rgba(0.35, 0.60, 0.96, 0.82);
                }
                let _ = cr.fill();

                // Count above bar
                let count_txt = b.count.to_string();
                if let Ok(ext) = cr.text_extents(&count_txt) {
                    if is_dark {
                        cr.set_source_rgba(0.92, 0.94, 0.97, 0.86);
                    } else {
                        cr.set_source_rgba(0.12, 0.14, 0.18, 0.86);
                    }
                    cr.move_to(x + (bar_w - ext.width()) * 0.5, y - 4.0);
                    let _ = cr.show_text(&count_txt);
                }

                // Short year below bar
                let short_yr = if b.year.len() == 4 {
                    format!("'{}", &b.year[2..])
                } else {
                    b.year.clone()
                };
                if let Ok(ext) = cr.text_extents(&short_yr) {
                    if is_dark {
                        cr.set_source_rgba(0.75, 0.78, 0.84, 0.72);
                    } else {
                        cr.set_source_rgba(0.30, 0.33, 0.38, 0.75);
                    }
                    cr.move_to(x + (bar_w - ext.width()) * 0.5, hf - 3.0);
                    let _ = cr.show_text(&short_yr);
                }
            }
        });

        area
    }

    fn draw_rounded_rect(cr: &gtk4::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
        let radius = r.min(w * 0.5).min(h * 0.5);
        cr.new_sub_path();
        cr.arc(x + w - radius, y + radius, radius, -std::f64::consts::FRAC_PI_2, 0.0);
        cr.arc(x + w - radius, y + h - radius, radius, 0.0, std::f64::consts::FRAC_PI_2);
        cr.arc(x + radius, y + h - radius, radius, std::f64::consts::FRAC_PI_2, std::f64::consts::PI);
        cr.arc(x + radius, y + radius, radius, std::f64::consts::PI, 3.0 * std::f64::consts::FRAC_PI_2);
        cr.close_path();
    }

    fn save_widget_png(win: &gtk4::Window, out_path: &PathBuf) -> Result<()> {
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let paintable = gtk4::WidgetPaintable::new(Some(win));
        let w = paintable.intrinsic_width().max(260) as f32;
        let h = paintable.intrinsic_height().max(80) as f32;

        let snapshot = gtk4::Snapshot::new();
        paintable.snapshot(&snapshot, w as f64, h as f64);
        let Some(node) = snapshot.to_node() else {
            anyhow::bail!("WidgetPaintable produced empty render node");
        };

        let renderer = gsk::CairoRenderer::new();
        renderer.realize(win.surface().as_ref())?;
        let rect = gtk4::graphene::Rect::new(0.0, 0.0, w, h);
        let texture = renderer.render_texture(&node, Some(&rect));
        texture.save_to_png(out_path)?;
        renderer.unrealize();
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() -> anyhow::Result<()> {
    linux_app::run()
}
