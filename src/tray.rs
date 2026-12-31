//! Значок в трее (Windows) и лог ошибок.
use crate::Ev;
use std::{fs, io::Write, path::Path};
use tao::event_loop::EventLoopProxy;
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

pub fn create(proxy: EventLoopProxy<Ev>) -> Option<TrayIcon> {
    if !cfg!(windows) {
        return None;
    }
    let menu = Menu::new();
    for (id, name) in [("show", "Открыть"), ("pause", "Пауза / играть"), ("prev", "Предыдущий"), ("next", "Следующий"), ("quit", "Выход")] {
        menu.append(&MenuItem::with_id(id, name, true, None)).ok()?;
    }
    // Значок рисуем сами: красный круг.
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32i32 {
        for x in 0..32i32 {
            let inside = (x * 2 - 31).pow(2) + (y * 2 - 31).pow(2) <= 31 * 31;
            rgba.extend_from_slice(&[229, 17, 43, if inside { 255 } else { 0 }]);
        }
    }
    let from_menu = proxy.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        let _ = from_menu.send_event(Ev::Tray(e.id.0));
    }));
    TrayIconEvent::set_event_handler(Some(move |e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = proxy.send_event(Ev::Tray("show".into()));
        }
    }));
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("valplayer")
        .with_icon(Icon::from_rgba(rgba, 32, 32).ok()?)
        .build()
        .ok()
}

/// Дописывает строку в log.txt; при 200 КБ начинает заново.
pub fn log(dir: &Path, line: &str) {
    let path = dir.join("log.txt");
    if fs::metadata(&path).is_ok_and(|m| m.len() > 200_000) {
        let _ = fs::remove_file(&path);
    }
    let _ = fs::create_dir_all(dir);
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{time} v{} {}", env!("CARGO_PKG_VERSION"), line.chars().take(500).collect::<String>());
    }
}
