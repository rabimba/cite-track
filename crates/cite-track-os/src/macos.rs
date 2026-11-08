use cite_track_core::models::WidgetSnapshot;
use std::path::PathBuf;

pub fn macos_app_group_snapshot_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| {
        h.join("Library")
            .join("Group Containers")
            .join("group.org.citetrack.shared")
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

    pub fn set_macos_launch_agent(enable: bool, binary_path: &str) -> std::io::Result<()> {
        let Some(home) = dirs::home_dir() else {
            return Ok(());
        };
        let plist_path = home
            .join("Library")
            .join("LaunchAgents")
            .join("org.citetrack.app.plist");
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
        <string>{binary_path}</string>
        <string>--background</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
            );
            std::fs::write(plist_path, plist)?;
        } else if plist_path.exists() {
            let _ = std::fs::remove_file(plist_path);
        }
        Ok(())
    }
}
