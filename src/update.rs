//! Автообновление из GitHub Releases (только Windows). Репозиторий задаётся при сборке переменной VAL_REPO.
use crate::{setup::quiet, Ev};
use serde_json::{json, Value};
use std::{fs, sync::Mutex, thread, time::Duration};
use tao::event_loop::EventLoopProxy;

const REPO: Option<&str> = option_env!("VAL_REPO");
static URL: Mutex<String> = Mutex::new(String::new());

fn version(s: &str) -> Vec<u32> {
    s.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

fn latest(repo: &str) -> Option<(String, String)> {
    let out = quiet("curl")
        .args(["-fsSL", "--max-time", "30", "-H", "User-Agent: valplayer"])
        .arg(format!("https://api.github.com/repos/{repo}/releases/latest"))
        .output()
        .ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    let tag = v["tag_name"].as_str()?.to_string();
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"] == "valplayer-setup.exe")?;
    Some((tag, asset["browser_download_url"].as_str()?.to_string()))
}

/// Проверяет релизы после запуска и дальше раз в шесть часов.
pub fn watch(proxy: EventLoopProxy<Ev>) {
    // Остаток прошлого обновления.
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(exe.with_extension("old.exe"));
    }
    let Some(repo) = REPO.filter(|r| cfg!(windows) && !r.is_empty()) else { return };
    thread::spawn(move || loop {
        thread::sleep(Duration::from_secs(10));
        if let Some((tag, url)) = latest(repo) {
            if version(&tag) > version(env!("CARGO_PKG_VERSION")) {
                if let Ok(mut u) = URL.lock() {
                    *u = url;
                }
                let _ = proxy.send_event(Ev::Update(json!({"t": "update", "version": tag})));
            }
        }
        thread::sleep(Duration::from_secs(6 * 3600));
    });
}

fn replace(url: &str) -> Option<()> {
    let exe = std::env::current_exe().ok()?;
    let (new, old) = (exe.with_extension("new.exe"), exe.with_extension("old.exe"));
    let ok = quiet("curl").args(["-fsSL", "--max-time", "300", "-o"]).arg(&new).arg(url).status().ok()?.success();
    if !ok || !fs::read(&new).ok()?.starts_with(b"MZ") {
        return None;
    }
    let _ = fs::remove_file(&old);
    // Работающий exe в Windows можно переименовать, но не перезаписать.
    fs::rename(&exe, &old).ok()?;
    if fs::rename(&new, &exe).is_err() {
        let _ = fs::rename(&old, &exe);
        return None;
    }
    std::process::Command::new(&exe).arg("--updated").spawn().ok()?;
    Some(())
}

pub fn apply(proxy: EventLoopProxy<Ev>) {
    let url = URL.lock().map(|u| u.clone()).unwrap_or_default();
    if url.is_empty() {
        return;
    }
    thread::spawn(move || {
        let done = replace(&url).is_some();
        let _ = proxy.send_event(if done { Ev::Quit } else { Ev::Update(json!({"t": "update", "failed": true})) });
    });
}

/// Проверка по кнопке в настройках: отвечает всегда.
pub fn check_now(proxy: EventLoopProxy<Ev>) {
    thread::spawn(move || {
        let msg = match REPO.filter(|r| cfg!(windows) && !r.is_empty()) {
            None => json!({"t": "update", "error": "Эта сборка без обновлений: соберите релиз через GitHub"}),
            Some(repo) => match latest(repo) {
                None => json!({"t": "update", "error": "Не удалось проверить обновления"}),
                Some((tag, url)) if version(&tag) > version(env!("CARGO_PKG_VERSION")) => {
                    if let Ok(mut u) = URL.lock() {
                        *u = url;
                    }
                    json!({"t": "update", "version": tag})
                }
                Some(_) => json!({"t": "update", "error": "У вас последняя версия"}),
            },
        };
        let _ = proxy.send_event(Ev::Update(msg));
    });
}
