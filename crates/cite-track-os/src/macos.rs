use cite_track_core::models::WidgetSnapshot;
use std::path::PathBuf;

pub fn macos_app_group_snapshot_path() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("CITETRACK_MACOS_APP_GROUP_DIR") {
        if !custom.trim().is_empty() {
            return Some(PathBuf::from(custom).join("widget_snapshot.json"));
        }
    }
    dirs::home_dir().map(|h| {
        h.join("Library")
            .join("Application Support")
            .join("CiteTrack")
            .join("widget_snapshot.json")
    })
}

pub fn sync_macos_widgetkit_container(snapshot: &WidgetSnapshot) -> std::io::Result<()> {
    if let Some(path) = macos_app_group_snapshot_path() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(snapshot)?)?;
        std::fs::rename(&tmp, &path)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub mod imp {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowLevelForKey(key: i32) -> i32;
    }

    const K_CG_DESKTOP_ICON_WINDOW_LEVEL_KEY: i32 = 4;

    pub fn pin_nswindow_to_desktop(ns_window_ptr: usize, click_through: bool) {
        if ns_window_ptr == 0 {
            return;
        }
        unsafe {
            let ns_window = &*(ns_window_ptr as *const AnyObject);
            let desktop_level = CGWindowLevelForKey(K_CG_DESKTOP_ICON_WINDOW_LEVEL_KEY) as isize + 1;
            let _: () = msg_send![ns_window, setLevel: desktop_level];

            // NSWindowCollectionBehaviorCanJoinAllSpaces (1<<0)
            // | NSWindowCollectionBehaviorStationary (1<<4)
            // | NSWindowCollectionBehaviorIgnoresCycle (1<<6)
            let behavior: usize = (1 << 0) | (1 << 4) | (1 << 6);
            let _: () = msg_send![ns_window, setCollectionBehavior: behavior];
            let _: () = msg_send![ns_window, setIgnoresMouseEvents: click_through];
        }
    }

    /// Escapes a string for embedding in an XML plist `<string>` element.
    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }

    /// Test-only re-export of the pure XML escaping helper.
    #[doc(hidden)]
    pub fn xml_escape_for_test(s: &str) -> String {
        xml_escape(s)
    }

    pub fn set_macos_launch_agent(enable: bool, binary_path: &str) -> std::io::Result<()> {
        let plist_path = if let Some(override_dir) = crate::autostart_override_dir() {
            override_dir.join("org.citetrack.app.plist")
        } else {
            let Some(home) = dirs::home_dir() else {
                return Ok(());
            };
            home.join("Library")
                .join("LaunchAgents")
                .join("org.citetrack.app.plist")
        };
        if enable {
            if let Some(parent) = plist_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let plist = format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>org.citetrack.app</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
        <string>--background</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
                xml_escape(binary_path)
            );
            std::fs::write(plist_path, plist)?;
        } else if plist_path.exists() {
            let _ = std::fs::remove_file(plist_path);
        }
        Ok(())
    }
}
