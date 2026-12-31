//! Автозапуск и закруглённые углы (Windows).
use std::process::Command;
use tao::window::Window;

const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

fn quiet(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    c
}

fn reg(args: &[&str]) -> bool {
    cfg!(windows) && quiet("reg").args(args).output().is_ok_and(|o| o.status.success())
}

pub fn autostart() -> bool {
    reg(&["query", RUN, "/v", "valplayer"])
}

pub fn set_autostart(on: bool) {
    match std::env::current_exe() {
        Ok(exe) if on => {
            reg(&["add", RUN, "/v", "valplayer", "/t", "REG_SZ", "/d", &format!("\"{}\" --autostart", exe.display()), "/f"]);
        }
        _ => {
            reg(&["delete", RUN, "/v", "valplayer", "/f"]);
        }
    }
}

/// Углы как у окон Windows 11. На Windows 10 вызов просто ничего не делает.
pub fn round_corners(_window: &Window) {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use tao::platform::windows::{IconExtWindows, WindowExtWindows};
        // Иконка из ресурсов exe (номер 1): заголовок, панель задач и Alt+Tab.
        if let Ok(icon) = tao::window::Icon::from_resource(1, None) {
            _window.set_window_icon(Some(icon.clone()));
            _window.set_taskbar_icon(Some(icon));
        }
        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmSetWindowAttribute(hwnd: *const c_void, attr: u32, value: *const c_void, size: u32) -> i32;
        }
        let round: u32 = 2; // DWMWCP_ROUND
        // 33 = DWMWA_WINDOW_CORNER_PREFERENCE
        unsafe { DwmSetWindowAttribute(_window.hwnd() as *const c_void, 33, &round as *const u32 as *const c_void, 4) };
    }
}

