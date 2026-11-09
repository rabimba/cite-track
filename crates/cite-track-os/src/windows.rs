#[cfg(target_os = "windows")]
pub mod imp {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        REG_SZ,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE,
        HWND_BOTTOM, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNORMAL,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
    const DWMWCP_ROUND: i32 = 2;
    const DWMSBT_MAINWINDOW_MICA: i32 = 2;
    const DWMSBT_TRANSIENTWINDOW_ACRYLIC: i32 = 3;

    pub fn apply_win11_surface_style(hwnd: isize, transient_acrylic: bool, is_dark: bool) {
        unsafe {
            let dark_val: i32 = if is_dark { 1 } else { 0 };
            let corner_val: i32 = DWMWCP_ROUND;
            let backdrop_val: i32 = if transient_acrylic {
                DWMSBT_TRANSIENTWINDOW_ACRYLIC
            } else {
                DWMSBT_MAINWINDOW_MICA
            };

            let _ = DwmSetWindowAttribute(
                hwnd as *mut c_void,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const _ as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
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

    pub fn pin_hwnd_to_desktop_wallpaper(hwnd: isize, click_through: bool) {
        unsafe {
            let hwnd_ptr = hwnd as *mut c_void;
            let current = GetWindowLongPtrW(hwnd_ptr, GWL_EXSTYLE) as usize;
            let mut desired = current | (WS_EX_TOOLWINDOW as usize) | (WS_EX_NOACTIVATE as usize);
            if click_through {
                desired |= (WS_EX_LAYERED as usize) | (WS_EX_TRANSPARENT as usize);
            } else {
                desired &= !(WS_EX_TRANSPARENT as usize);
            }
            SetWindowLongPtrW(hwnd_ptr, GWL_EXSTYLE, desired as isize);

            // Place newly realized (0, 0) desktop widgets gracefully in the top-right desktop work area
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let has_rect = GetWindowRect(hwnd_ptr, &mut rect) != 0;
            let width = rect.right - rect.left;
            if has_rect && rect.left == 0 && rect.top == 0 && width > 40 {
                let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST);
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
                let target_x = (mi.rcWork.right - width - 32).max(mi.rcWork.left + 24);
                let target_y = mi.rcWork.top + 40;
                SetWindowPos(
                    hwnd_ptr,
                    HWND_BOTTOM,
                    target_x,
                    target_y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            } else {
                SetWindowPos(
                    hwnd_ptr,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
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
