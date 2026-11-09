#[cfg(target_os = "windows")]
pub mod imp {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_SZ,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE,
        HWND_BOTTOM, HWND_TOP, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SW_SHOWNORMAL, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT,
    };

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWCP_ROUND: i32 = 2;
    const DWMSBT_MAINWINDOW_MICA: i32 = 2;
    const DWMSBT_TRANSIENTWINDOW_ACRYLIC: i32 = 3;

    /// Queries `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`
    /// (`0` = Dark, `1` = Light), defaulting to `true` (Dark) if unavailable.
    pub fn is_windows_dark_mode() -> bool {
        unsafe {
            let subkey =
                wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
            let value_name = wide_null("AppsUseLightTheme");
            let mut hkey: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
                return true;
            }
            let mut data: u32 = 0;
            let mut data_len: u32 = std::mem::size_of::<u32>() as u32;
            let mut data_type: u32 = 0;
            let st = RegQueryValueExW(
                hkey,
                value_name.as_ptr(),
                std::ptr::null(),
                &mut data_type,
                &mut data as *mut u32 as *mut u8,
                &mut data_len,
            );
            RegCloseKey(hkey);
            if st == 0 && data_type == REG_DWORD {
                data == 0
            } else {
                true
            }
        }
    }

    pub fn set_hwnd_dark_mode(hwnd: isize, is_dark: bool) {
        unsafe {
            let dark_val: i32 = if is_dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    pub fn apply_win11_surface_style(hwnd: isize, transient_acrylic: bool, is_dark: bool) {
        set_hwnd_dark_mode(hwnd, is_dark);
        unsafe {
            let corner_val: i32 = DWMWCP_ROUND;
            let backdrop_val: i32 = if transient_acrylic {
                DWMSBT_TRANSIENTWINDOW_ACRYLIC
            } else {
                DWMSBT_MAINWINDOW_MICA
            };

            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner_val as *const _ as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &backdrop_val as *const _ as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
    }

    /// Places the desktop widget cleanly in the top-right corner of the primary/nearest
    /// monitor work area so Windows `CW_USEDEFAULT` never cascades it into the center.
    pub fn place_hwnd_top_right(hwnd: isize) {
        unsafe {
            let hwnd_ptr = hwnd as *mut c_void;
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd_ptr, &mut rect) == 0 {
                return;
            }
            let width = (rect.right - rect.left).max(120);
            let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST);
            let mut mi = default_monitor_info();
            let _ = GetMonitorInfoW(hmon, &mut mi);
            let target_x = (mi.rcWork.right - width - 24).max(mi.rcWork.left + 16);
            let target_y = mi.rcWork.top + 24;
            SetWindowPos(
                hwnd_ptr,
                std::ptr::null_mut(),
                target_x,
                target_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Resizes the widget HWND to exact physical dimensions while keeping its right edge
    /// anchored when docked near the right side of the monitor and clamping inside `rcWork`.
    pub fn resize_widget_hwnd_preserving_anchor(hwnd: isize, width_px: i32, height_px: i32) {
        unsafe {
            let hwnd_ptr = hwnd as *mut c_void;
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd_ptr, &mut rect) == 0 {
                SetWindowPos(
                    hwnd_ptr,
                    std::ptr::null_mut(),
                    0,
                    0,
                    width_px,
                    height_px,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                return;
            }
            let center = POINT {
                x: (rect.left + rect.right) / 2,
                y: (rect.top + rect.bottom) / 2,
            };
            let hmon = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
            let mut mi = default_monitor_info();
            let _ = GetMonitorInfoW(hmon, &mut mi);

            let near_right_edge = (mi.rcWork.right - rect.right).abs() <= 96;
            let raw_x = if near_right_edge {
                rect.right - width_px
            } else {
                rect.left
            };
            let margin = 12;
            let target_x = raw_x
                .max(mi.rcWork.left + margin)
                .min((mi.rcWork.right - width_px - margin).max(mi.rcWork.left + margin));
            let target_y = rect
                .top
                .max(mi.rcWork.top + margin)
                .min((mi.rcWork.bottom - height_px - margin).max(mi.rcWork.top + margin));

            SetWindowPos(
                hwnd_ptr,
                std::ptr::null_mut(),
                target_x,
                target_y,
                width_px,
                height_px,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn pin_hwnd_to_desktop_wallpaper(hwnd: isize, click_through: bool) {
        unsafe {
            let hwnd_ptr = hwnd as *mut c_void;
            let current = GetWindowLongPtrW(hwnd_ptr, GWL_EXSTYLE) as usize;
            let mut desired = current | (WS_EX_TOOLWINDOW as usize);
            if click_through {
                desired |= (WS_EX_NOACTIVATE as usize)
                    | (WS_EX_LAYERED as usize)
                    | (WS_EX_TRANSPARENT as usize);
                SetWindowLongPtrW(hwnd_ptr, GWL_EXSTYLE, desired as isize);
                SetWindowPos(
                    hwnd_ptr,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            } else {
                desired &= !((WS_EX_TRANSPARENT as usize) | (WS_EX_NOACTIVATE as usize));
                SetWindowLongPtrW(hwnd_ptr, GWL_EXSTYLE, desired as isize);
                SetWindowPos(
                    hwnd_ptr,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub fn reveal_widget_hwnd(hwnd: isize, click_through: bool) {
        pin_hwnd_to_desktop_wallpaper(hwnd, click_through);
        if !click_through {
            unsafe {
                SetWindowPos(
                    hwnd as *mut c_void,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn default_monitor_info() -> MONITORINFO {
        MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1032,
            },
            dwFlags: 0,
        }
    }

    /// Opens a validated `http`/`https` URL via `ShellExecuteW` without spawning
    /// `cmd.exe`, avoiding shell metacharacter (`&`, `|`, `<`, `>`, `%`) parsing
    /// and console window flashes on both x64 and ARM64 Windows.
    pub fn open_url_windows(url: &str) -> Result<(), String> {
        unsafe {
            let verb = wide_null("open");
            let target = wide_null(url);
            let ret = ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            ) as isize;
            if ret <= 32 {
                Err(format!("ShellExecuteW failed with code {ret}"))
            } else {
                Ok(())
            }
        }
    }

    pub fn compute_taskbar_flyout_origin(
        anchor_x: i32,
        anchor_y: i32,
        flyout_w: i32,
        flyout_h: i32,
    ) -> (i32, i32) {
        unsafe {
            let pt = POINT {
                x: anchor_x,
                y: anchor_y,
            };
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                rcWork: RECT {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1032,
                },
                dwFlags: 0,
            };
            let _ = GetMonitorInfoW(hmon, &mut mi);
            let margin = 12;
            let x = (anchor_x - flyout_w / 2)
                .max(mi.rcWork.left + margin)
                .min(mi.rcWork.right - flyout_w - margin);
            let y = (anchor_y - flyout_h - margin)
                .max(mi.rcWork.top + margin)
                .min(mi.rcWork.bottom - flyout_h - margin);
            (x, y)
        }
    }

    fn format_windows_run_command(exe_path: &str) -> String {
        // Sanitize: embedded double quotes would terminate the quoted path early
        // and let the rest of the string be interpreted as extra arguments.
        let safe = exe_path.replace('"', "");
        format!("\"{safe}\" --background")
    }

    #[doc(hidden)]
    pub fn format_windows_run_command_for_test(exe_path: &str) -> String {
        format_windows_run_command(exe_path)
    }

    pub fn set_windows_launch_at_login(enable: bool, exe_path: &str) -> Result<(), String> {
        let command = format_windows_run_command(exe_path);
        if let Some(override_dir) = crate::autostart_override_dir() {
            let manifest = override_dir.join("CiteTrack.run.json");
            if enable {
                std::fs::create_dir_all(&override_dir).map_err(|e| e.to_string())?;
                let payload = serde_json::json!({
                    "key": r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "name": "CiteTrack",
                    "command": command,
                });
                std::fs::write(
                    &manifest,
                    serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            } else if manifest.exists() {
                let _ = std::fs::remove_file(&manifest);
            }
            return Ok(());
        }

        unsafe {
            let subkey = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
            let value_name = wide_null("CiteTrack");
            let mut hkey: HKEY = std::ptr::null_mut();
            let status = RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey);
            if status != 0 {
                return Err(format!("RegCreateKeyW failed: {status}"));
            }
            let res = if enable {
                let quoted = wide_null(&command);
                let st = RegSetValueExW(
                    hkey,
                    value_name.as_ptr(),
                    0,
                    REG_SZ,
                    quoted.as_ptr() as *const u8,
                    (quoted.len() * 2) as u32,
                );
                if st == 0 {
                    Ok(())
                } else {
                    Err(format!("RegSetValueExW failed: {st}"))
                }
            } else {
                let _ = RegDeleteValueW(hkey, value_name.as_ptr());
                Ok(())
            };
            RegCloseKey(hkey);
            res
        }
    }

    fn wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
}
