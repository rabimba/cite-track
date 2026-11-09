#[cfg(target_os = "linux")]
pub mod imp {
    use std::ffi::c_void;
    use x11rb::connection::Connection;
    use x11rb::protocol::shape::{ConnectionExt as ShapeExt, SK, SO};
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask, PropMode,
        Rectangle,
    };
    use x11rb::wrapper::ConnectionExt as WrapperExt;

    /// Pins an X11 window to the desktop layer (`_NET_WM_STATE_BELOW` + `_NET_WM_STATE_STICKY`
    /// + `_NET_WM_STATE_SKIP_TASKBAR` + `_NET_WM_STATE_SKIP_PAGER`) and optionally applies
    /// a click-through XShape empty input mask when locked.
    pub fn pin_x11_window_to_desktop(xid: u32, click_through: bool) -> Result<(), String> {
        let (conn, screen_num) =
            x11rb::connect(None).map_err(|e| format!("X11 connect error: {e}"))?;
        let screen = &conn.setup().roots[screen_num];
        let root = screen.root;
        let screen_width = screen.width_in_pixels as i32;

        // Place newly realized (0, 0) desktop widgets gracefully in the top-right desktop margin
        if let Ok(cookie) = conn.get_geometry(xid) {
            if let Ok(geom) = cookie.reply() {
                if geom.x == 0 && geom.y == 0 && geom.width > 40 {
                    let target_x = (screen_width - geom.width as i32 - 36).max(24);
                    let _ = conn.configure_window(
                        xid,
                        &ConfigureWindowAux::new().x(target_x).y(56),
                    );
                }
            }
        }

        let intern = |name: &[u8]| -> Result<u32, String> {
            conn.intern_atom(false, name)
                .map_err(|e| e.to_string())?
                .reply()
                .map(|r| r.atom)
                .map_err(|e| e.to_string())
        };

        let wm_state = intern(b"_NET_WM_STATE")?;
        let state_below = intern(b"_NET_WM_STATE_BELOW")?;
        let state_sticky = intern(b"_NET_WM_STATE_STICKY")?;
        let state_skip_taskbar = intern(b"_NET_WM_STATE_SKIP_TASKBAR")?;
        let state_skip_pager = intern(b"_NET_WM_STATE_SKIP_PAGER")?;
        let wm_window_type = intern(b"_NET_WM_WINDOW_TYPE")?;
        let type_utility = intern(b"_NET_WM_WINDOW_TYPE_UTILITY")?;

        // Set initial property atoms directly (for unmapped windows) AND send _NET_WM_STATE client messages (for mapped windows)
        let states = [state_below, state_sticky, state_skip_taskbar, state_skip_pager];
        conn.change_property32(PropMode::REPLACE, xid, wm_state, AtomEnum::ATOM, &states)
            .map_err(|e| e.to_string())?;
        conn.change_property32(
            PropMode::REPLACE,
            xid,
            wm_window_type,
            AtomEnum::ATOM,
            &[type_utility],
        )
        .map_err(|e| e.to_string())?;

        for pair in states.chunks(2) {
            let atom1 = pair[0];
            let atom2 = pair.get(1).copied().unwrap_or(0);
            let ev = ClientMessageEvent::new(32, xid, wm_state, [1, atom1, atom2, 1, 0]);
            conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ev,
            )
            .map_err(|e| e.to_string())?;
        }

        // Click-through input shape mask
        if click_through {
            conn.shape_rectangles(SO::SET, SK::INPUT, 0.into(), xid, 0, 0, &[])
                .map_err(|e| e.to_string())?;
        } else {
            let full = [Rectangle {
                x: 0,
                y: 0,
                width: 8192,
                height: 8192,
            }];
            conn.shape_rectangles(SO::SET, SK::INPUT, 0.into(), xid, 0, 0, &full)
                .map_err(|e| e.to_string())?;
        }

        conn.flush().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn position_x11_menubar_card(xid: u32) {
        if let Ok((conn, screen_num)) = x11rb::connect(None) {
            let screen = &conn.setup().roots[screen_num];
            let sw = screen.width_in_pixels as i32;
            if let Ok(cookie) = conn.get_geometry(xid) {
                if let Ok(geom) = cookie.reply() {
                    let x = (sw - geom.width as i32 - 20).max(16);
                    let _ = conn.configure_window(xid, &ConfigureWindowAux::new().x(x).y(38));
                    let _ = conn.flush();
                }
            }
        }
    }

    /// Dynamically loads `libgtk4-layer-shell.so.0` on Wayland compositors supporting
    /// `zwlr_layer_shell_v1` (KDE Plasma, Sway, Hyprland) without requiring compile-time linkage.
    pub fn try_attach_wayland_layer_shell(
        gtk_window_ptr: *mut c_void,
        margin_top: i32,
        margin_right: i32,
    ) -> bool {
        if gtk_window_ptr.is_null() {
            return false;
        }
        unsafe {
            let Ok(lib) = libloading::Library::new("libgtk4-layer-shell.so.0") else {
                return false;
            };
            type IsSupported = unsafe extern "C" fn() -> i32;
            type InitForWindow = unsafe extern "C" fn(*mut c_void);
            type SetLayer = unsafe extern "C" fn(*mut c_void, i32);
            type SetAnchor = unsafe extern "C" fn(*mut c_void, i32, i32);
            type SetMargin = unsafe extern "C" fn(*mut c_void, i32, i32);
            type SetKeyboardMode = unsafe extern "C" fn(*mut c_void, i32);

            let Ok(is_supported) = lib.get::<IsSupported>(b"gtk_layer_is_supported\0") else {
                return false;
            };
            if is_supported() == 0 {
                return false;
            }
            let Ok(init_win) = lib.get::<InitForWindow>(b"gtk_layer_init_for_window\0") else {
                return false;
            };
            let Ok(set_layer) = lib.get::<SetLayer>(b"gtk_layer_set_layer\0") else {
                return false;
            };
            let Ok(set_anchor) = lib.get::<SetAnchor>(b"gtk_layer_set_anchor\0") else {
                return false;
            };
            let Ok(set_margin) = lib.get::<SetMargin>(b"gtk_layer_set_margin\0") else {
                return false;
            };
            let Ok(set_kb) = lib.get::<SetKeyboardMode>(b"gtk_layer_set_keyboard_mode\0") else {
                return false;
            };

            init_win(gtk_window_ptr);
            set_layer(gtk_window_ptr, 1); // GTK_LAYER_SHELL_LAYER_BOTTOM = 1
            // Edges: LEFT=0, RIGHT=1, TOP=2, BOTTOM=3
            set_anchor(gtk_window_ptr, 2, 1); // TOP
            set_anchor(gtk_window_ptr, 1, 1); // RIGHT
            set_margin(gtk_window_ptr, 2, margin_top);
            set_margin(gtk_window_ptr, 1, margin_right);
            set_kb(gtk_window_ptr, 0); // GTK_LAYER_SHELL_KEYBOARD_MODE_NONE = 0

            // Keep library loaded for process lifetime
            std::mem::forget(lib);
            true
        }
    }

    /// Escapes a string for use in a desktop-file `Exec=` value (spec quoting:
    /// backslash, double quote, `$`, and backtick must be escaped).
    fn escape_desktop_exec_arg(arg: &str) -> String {
        let mut out = String::with_capacity(arg.len() + 2);
        for c in arg.chars() {
            match c {
                '\\' | '"' | '$' | '`' => {
                    out.push('\\');
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }

    /// Test-only re-export of the pure Exec escaping helper.
    #[doc(hidden)]
    pub fn escape_desktop_exec_arg_for_test(arg: &str) -> String {
        escape_desktop_exec_arg(arg)
    }

    pub fn set_linux_autostart(enable: bool, binary_path: &str) -> std::io::Result<()> {
        // Use CITETRACK_AUTOSTART_DIR when running hermetic tests; otherwise always
        // use the real per-user XDG config dir so GNOME/KDE autostart scans it.
        let desktop_file = if let Some(override_dir) = crate::autostart_override_dir() {
            override_dir.join("org.citetrack.App.desktop")
        } else {
            let Some(cfg) = dirs::config_dir() else {
                return Ok(());
            };
            cfg.join("autostart").join("org.citetrack.App.desktop")
        };
        if enable {
            if let Some(parent) = desktop_file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let content = format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Name=CiteTrack\n\
                 Comment=Academic Citation Tracker & Desktop Widget\n\
                 Exec=\"{}\" --background\n\
                 Terminal=false\n\
                 Categories=Science;Education;Utility;\n\
                 X-GNOME-Autostart-enabled=true\n",
                escape_desktop_exec_arg(binary_path)
            );
            std::fs::write(desktop_file, content)?;
        } else if desktop_file.exists() {
            let _ = std::fs::remove_file(desktop_file);
        }
        Ok(())
    }
}
