#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! valplayer: собственный интерфейс поверх music.youtube.com.
//! Скрытое окно с сайтом даёт вход, список лайков и звук, а видимое окно рисует плеер.
mod discord;
mod setup;
mod update;
mod tray;
#[cfg(windows)]
mod audio;

use global_hotkey::{hotkey::HotKey, GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use serde_json::{json, Value};
use std::{cell::{Cell, RefCell}, fs, path::PathBuf, sync::mpsc::Sender};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{ResizeDirection, Theme, Window, WindowBuilder},
};
use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebView, WebViewBuilder};

const SITE: &str = "https://music.youtube.com";
const LOGIN: &str = "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
/// Тот же Application ID «YouTube Music», что у pear-desktop: пользователю ничего не нужно создавать.
const DISCORD_ID: &str = "1177081335727267940";
const UI_HTML: &str = include_str!("../assets/ui.html");
const PARSE_JS: &str = include_str!("../assets/parse.js");
const ENGINE_JS: &str = include_str!("../assets/engine.js");

/// Браузерный UA: Google не пускает на вход во «встроенные» браузеры.
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

enum Ev {
    Update(Value),
    Tray(String),
    Quit,
    Ui(String),
    Engine(String),
    Hotkey(u32),
    Discord(String),
    SiteOpened,
}

/// Домены, которые открываются внутри окон (сайт и вход Google). Остальное уходит в браузер.
fn is_internal(url: &str) -> bool {
    // Отладка: VAL_DEV=1 разрешает локальную тестовую страницу вместо сайта.
    if std::env::var_os("VAL_DEV").is_some() && url.starts_with("http://127.0.0.1:") {
        return true;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return url.starts_with("about:") || url.starts_with("blob:") || url.starts_with("data:");
    };
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
    ["youtube.com", "google.com", "gstatic.com", "googleusercontent.com", "ytimg.com", "googlevideo.com", "gvt1.com"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Во время входа Google проходит через домен страны, например accounts.google.com.ua.
fn is_google_accounts(url: &str) -> bool {
    let host = url.strip_prefix("https://").unwrap_or("").split(['/', '?', '#', ':']).next().unwrap_or("");
    let Some(rest) = host.strip_prefix("accounts.google.") else { return false };
    match rest.split('.').collect::<Vec<_>>()[..] {
        [cc] => cc.len() == 2,
        [second, cc] => (second == "com" || second == "co") && cc.len() == 2,
        _ => false,
    }
}

fn allow(url: &str) -> bool {
    if is_internal(url) {
        return true;
    }
    if url.starts_with("https://") {
        let _ = open::that(url);
    }
    false
}

fn data_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("valplayer")
}

fn engine_script() -> String {
    ENGINE_JS.replace("/*PARSE*/", PARSE_JS)
}

fn attach(builder: WebViewBuilder, window: &Window) -> WebView {
    #[cfg(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android"))]
    {
        builder.build(window).expect("не удалось создать webview")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "ios", target_os = "android")))]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().expect("нет gtk-контейнера")).expect("не удалось создать webview")
    }
}

struct App {
    hotkeys: Option<GlobalHotKeyManager>,
    binds: RefCell<Vec<(HotKey, &'static str)>>,
    discord: Sender<(String, Value)>,
    window: Window,
    ui: WebView,
    engine: WebView,
    engine_window: Window,
    dir: PathBuf,
    synced: Cell<bool>,
    updater: tao::event_loop::EventLoopProxy<Ev>,
}

impl App {
    fn to_ui(&self, v: &Value) {
        let _ = self.ui.evaluate_script(&format!("window.__valUi&&window.__valUi({v})"));
    }

    fn to_engine(&self, js: &str) {
        let _ = self.engine.evaluate_script(&format!("window.__val&&window.__val.{js}"));
    }

    fn cache(&self) -> PathBuf {
        self.dir.join("library.json")
    }

    fn settings(&self) -> Value {
        fs::read_to_string(self.dir.join("settings.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| json!({"discord": true, "binds": {"pause": "MediaPlayPause", "next": "MediaTrackNext", "prev": "MediaTrackPrevious"}}))
    }

    fn unbind(&self) {
        for (key, _) in self.binds.borrow_mut().drain(..) {
            if let Some(m) = &self.hotkeys {
                let _ = m.unregister(key);
            }
        }
    }

    /// Регистрирует глобальные клавиши и сообщает интерфейсу, какие заняты.
    fn apply_settings(&self) {
        let s = self.settings();
        self.unbind();
        let mut failed = Vec::new();
        for action in ["pause", "next", "prev"] {
            let Some(text) = s["binds"][action].as_str().filter(|t| !t.is_empty()) else { continue };
            match (&self.hotkeys, text.parse::<HotKey>()) {
                (Some(m), Ok(key)) if m.register(key).is_ok() => self.binds.borrow_mut().push((key, action)),
                _ => failed.push(action),
            }
        }
        self.to_ui(&json!({"t": "settings", "settings": s, "failed": failed}));
    }

    fn on_hotkey(&self, id: u32) {
        if let Some((_, action)) = self.binds.borrow().iter().find(|(k, _)| k.id() == id) {
            self.to_ui(&json!({"t": "hotkey", "action": action}));
        }
    }

    fn on_ui(&self, text: &str) {
        if std::env::var_os("VAL_DEV").is_some() {
            eprintln!("ui -> rust: {}", text.chars().take(120).collect::<String>());
        }
        let Ok(m) = serde_json::from_str::<Value>(text) else { return };
        match m["t"].as_str().unwrap_or("") {
            "ready" => {
                self.apply_settings();
                if let Some(tracks) = fs::read_to_string(self.cache()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
                    self.to_ui(&json!({"t": "library", "tracks": tracks, "cached": true}));
                }
                let read = |name: &str| fs::read_to_string(self.dir.join(name)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
                let auto = std::env::args().any(|a| a == "--autostart");
                self.to_ui(&json!({"t": "session", "q": read("queue.json"), "y": read("years.json"), "st": read("stats.json"), "ver": env!("CARGO_PKG_VERSION"), "s": read("session.json"), "auto": auto}));
                self.to_engine("hello()");
            }
            "login" => {
                self.engine_window.set_visible(true);
                self.engine_window.set_focus();
                let _ = self.engine.load_url(LOGIN);
            }
            "drag" => {
                let _ = self.window.drag_window();
            }
            "resize" => {
                use ResizeDirection::*;
                let d = match m["d"].as_str().unwrap_or("") {
                    "n" => North,
                    "s" => South,
                    "e" => East,
                    "w" => West,
                    "ne" => NorthEast,
                    "nw" => NorthWest,
                    "se" => SouthEast,
                    "sw" => SouthWest,
                    _ => return,
                };
                let _ = self.window.drag_resize_window(d);
            }
            "min" => self.window.set_minimized(true),
            "max" => self.window.set_maximized(!self.window.is_maximized()),
            "search" => self.to_engine(&format!("search({},{},{})", json!(m["q"].as_str().unwrap_or("")), m["seq"].as_u64().unwrap_or(0), json!(m["kind"].as_str().unwrap_or("songs")))),
            "browse" => self.to_engine(&format!("browse({},{})", json!(m["id"].as_str().unwrap_or("")), m["seq"].as_u64().unwrap_or(0))),
            "rate" => self.to_engine(&format!("rate({},{})", json!(m["id"].as_str().unwrap_or("")), json!(m["status"].as_str().unwrap_or("")))),
            "released" => self.to_engine(&format!("released({})", json!(m["id"].as_str().unwrap_or("")))),
            "lyrics" => self.to_engine(&format!("lyrics({})", json!(m["id"].as_str().unwrap_or("")))),
            "stats" => {
                let _ = fs::create_dir_all(&self.dir);
                let _ = fs::write(self.dir.join("stats.json"), m["v"].to_string());
            }
            "mini" => {
                use tao::dpi::LogicalSize;
                let on = m["on"].as_bool().unwrap_or(false);
                let (w, h, min_w, min_h) = if on { (380.0, 170.0, 380.0, 170.0) } else { (1180.0, 760.0, 820.0, 560.0) };
                self.window.set_maximized(false);
                self.window.set_min_inner_size(Some(LogicalSize::new(min_w, min_h)));
                self.window.set_inner_size(LogicalSize::new(w, h));
                self.window.set_always_on_top(on);
            }
            "log" => tray::log(&self.dir, m["text"].as_str().unwrap_or("")),
            "getlog" => {
                let text = fs::read_to_string(self.dir.join("log.txt")).unwrap_or_default();
                let skip = text.lines().count().saturating_sub(100);
                self.to_ui(&json!({"t": "log", "text": text.lines().skip(skip).collect::<Vec<_>>().join("\n")}));
            }
            "years" => self.to_engine(&format!("years({})", m["ids"])),
            "session" => {
                let _ = fs::create_dir_all(&self.dir);
                if m["y"].is_object() {
                    let _ = fs::write(self.dir.join("years.json"), m["y"].to_string());
                }
                let _ = fs::create_dir_all(&self.dir);
                let _ = fs::write(self.dir.join("session.json"), m["s"].to_string());
                if m["q"].is_array() {
                    let _ = fs::write(self.dir.join("queue.json"), m["q"].to_string());
                }
            }
            "save" => {
                if m["tracks"].is_array() {
                    let _ = fs::create_dir_all(&self.dir);
                    let _ = fs::write(self.cache(), m["tracks"].to_string());
                }
            }
            "settings" => {
                let _ = fs::create_dir_all(&self.dir);
                let _ = fs::write(self.dir.join("settings.json"), m["settings"].to_string());
                self.apply_settings();
            }
            // Пока пользователь назначает клавишу, старые бинды не должны её перехватывать.
            "capture" => {
                if m["on"].as_bool().unwrap_or(false) {
                    self.unbind();
                } else {
                    self.apply_settings();
                }
            }
            "presence" => {
                let _ = self.discord.send((DISCORD_ID.to_owned(), m["activity"].clone()));
            }
            "autostart" => {
                if let Some(on) = m["on"].as_bool() {
                    setup::set_autostart(on);
                }
                self.to_ui(&json!({"t": "autostart", "on": setup::autostart(), "supported": cfg!(windows)}));
            }
            "sync" => self.to_engine("library()"),
            "playlists" => self.to_engine("playlists()"),
            "act" => self.to_engine(&format!("act({})", m["a"])),
            "wave" => self.to_engine(&format!("wave({},{})", m["seeds"], m["seq"].as_u64().unwrap_or(0))),
            "play" => self.to_engine(&format!("play({})", json!(m["id"].as_str().unwrap_or("")))),
            "eq" => self.to_engine(&format!("eq({})", m["v"])),
            "check" => update::check_now(self.updater.clone()),
            "update" => update::apply(self.updater.clone()),
            "pause" => self.to_engine("pause()"),
            "resume" => self.to_engine("resume()"),
            "seek" => self.to_engine(&format!("seek({})", m["v"].as_f64().unwrap_or(0.0))),
            "volume" => self.to_engine(&format!("volume({})", m["v"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0))),
            "logout" => {
                let _ = self.engine.clear_all_browsing_data();
                let _ = fs::remove_file(self.cache());
                let _ = fs::remove_file(self.dir.join("queue.json"));
                let _ = fs::remove_file(self.dir.join("session.json"));
                let _ = fs::remove_file(self.dir.join("extra.json"));
                self.synced.set(false);
                let _ = self.engine.load_url(SITE);
                self.to_ui(&json!({"t": "auth", "loggedIn": false}));
                self.to_ui(&json!({"t": "library", "tracks": []}));
            }
            _ => {}
        }
    }

    fn on_engine(&self, text: &str) {
        if std::env::var_os("VAL_DEV").is_some() && !text.contains("\"state\"") {
            eprintln!("engine -> rust: {}", text.chars().take(120).collect::<String>());
        }
        let Ok(m) = serde_json::from_str::<Value>(text) else { return };
        match m["t"].as_str().unwrap_or("") {
            "auth" => {
                let logged = m["loggedIn"].as_bool().unwrap_or(false);
                if logged {
                    self.engine_window.set_visible(false);
                    if !self.synced.replace(true) {
                        self.to_engine("library()");
                    }
                }
                self.to_ui(&m);
            }
            "library" => {
                if let Some(tracks) = m["tracks"].as_array().filter(|t| !t.is_empty()) {
                    let _ = fs::create_dir_all(&self.dir);
                    let _ = fs::write(self.cache(), json!(tracks).to_string());
                }
                self.to_ui(&m);
            }
            "engine" => {}
            _ => self.to_ui(&m),
        }
    }
}

fn main() {
    // Тот же exe служит установщиком, если в имени есть «setup».
    let remove = std::env::args().any(|a| a == "--uninstall");
    let is_setup = std::env::current_exe().ok().and_then(|p| p.file_stem().map(|n| n.to_string_lossy().to_lowercase().contains("setup"))).unwrap_or(false);
    if remove || is_setup {
        return setup::run(remove);
    }
    // После обновления ждём, пока старый процесс закроется и отпустит клавиши.
    if std::env::args().any(|a| a == "--updated") {
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    // Старые записи автозапуска были без --autostart: переписываем.
    if setup::autostart() {
        setup::set_autostart(true);
    }
    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let dir = data_dir();
    #[cfg(windows)]
    audio::brand(dir.clone());

    let builder = WindowBuilder::new()
        .with_title("valplayer")
        .with_decorations(false)
        .with_inner_size(tao::dpi::LogicalSize::new(1180.0, 760.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(820.0, 560.0));
    // Без этого Windows рисует тонкую белую кромку у окна без рамки.
    #[cfg(target_os = "windows")]
    let builder = {
        use tao::platform::windows::WindowBuilderExtWindows;
        builder.with_undecorated_shadow(false)
    };
    let window = builder
        .build(&event_loop)
        .expect("не удалось создать окно");
    setup::round_corners(&window);
    let engine_window = WindowBuilder::new()
        .with_title("valplayer: вход в Google")
        .with_inner_size(tao::dpi::LogicalSize::new(520.0, 740.0))
        .with_visible(false)
        .with_theme(Some(Theme::Dark))
        .build(&event_loop)
        .expect("не удалось создать окно входа");

    let proxy = event_loop.create_proxy();
    let ui = attach(
        WebViewBuilder::new()
            .with_html(UI_HTML)
            .with_background_color((5, 1, 2, 255))
            .with_navigation_handler(|u| allow(&u))
            .with_new_window_req_handler(|u, _| {
                let _ = allow(&u);
                NewWindowResponse::Deny
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(Ev::Ui(req.body().clone()));
            }),
        &window,
    );

    // Куки и вход сохраняются здесь, поэтому входить нужно один раз.
    let mut context = WebContext::new(Some(dir.clone()));
    let loaded = event_loop.create_proxy();
    let proxy = event_loop.create_proxy();
    let start = std::env::var("VAL_ENGINE_URL").unwrap_or_else(|_| SITE.to_owned());
    let engine = attach(
        WebViewBuilder::new_with_web_context(&mut context)
            .with_url(&start)
            .with_user_agent(USER_AGENT)
            .with_initialization_script(engine_script())
            // Скрытое окно никогда не открывает внешний браузер само.
            .with_navigation_handler(|u| is_internal(&u) || is_google_accounts(&u))
            // Вход пройден и начал грузиться сайт: сразу прячем окно, чтобы его не было видно.
            .with_on_page_load_handler(move |event, url| {
                if matches!(event, PageLoadEvent::Started) && url.starts_with("https://music.youtube.com") {
                    let _ = loaded.send_event(Ev::SiteOpened);
                }
            })
            .with_new_window_req_handler(|u, _| {
                if is_internal(&u) {
                    NewWindowResponse::Allow
                } else {
                    let _ = allow(&u);
                    NewWindowResponse::Deny
                }
            })
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(Ev::Engine(req.body().clone()));
            }),
        &engine_window,
    );

    let main_id = window.id();
    let log_dir = dir.clone();
    std::panic::set_hook(Box::new(move |info| tray::log(&log_dir, &format!("panic: {info}"))));
    let icon = tray::create(event_loop.create_proxy());
    // Менеджер клавиш создаётся в потоке цикла событий: этого требуют Windows и macOS.
    let hotkeys = GlobalHotKeyManager::new().ok();
    // Mutex нужен, потому что обработчик обязан быть Sync, а proxy на Windows нет.
    let proxy = std::sync::Mutex::new(event_loop.create_proxy());
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state == HotKeyState::Pressed {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(Ev::Hotkey(e.id));
            }
        }
    }));
    let proxy = event_loop.create_proxy();
    let discord = discord::spawn(move |status| {
        let _ = proxy.send_event(Ev::Discord(status));
    });
    update::watch(event_loop.create_proxy());
    let updater = event_loop.create_proxy();
    let app = App { updater, hotkeys, binds: RefCell::new(Vec::new()), discord, window, ui, engine, engine_window, dir, synced: Cell::new(false) };
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                if window_id == main_id {
                    *flow = ControlFlow::Exit;
                } else {
                    app.engine_window.set_visible(false);
                }
            }
            Event::UserEvent(Ev::Ui(text)) => {
                let m = serde_json::from_str::<Value>(&text).unwrap_or(Value::Null);
                if m["t"] == "close" && m["tray"] == true && icon.is_some() {
                    app.window.set_visible(false);
                } else if m["t"] == "close" {
                    *flow = ControlFlow::Exit;
                } else {
                    app.on_ui(&text);
                }
            }
            Event::UserEvent(Ev::Engine(text)) => app.on_engine(&text),
            Event::UserEvent(Ev::Tray(id)) => match id.as_str() {
                "show" => {
                    app.window.set_visible(true);
                    app.window.set_minimized(false);
                    app.window.set_focus();
                }
                "quit" => *flow = ControlFlow::Exit,
                action => app.to_ui(&json!({"t": "hotkey", "action": action})),
            },
            Event::UserEvent(Ev::Update(msg)) => app.to_ui(&msg),
            Event::UserEvent(Ev::Quit) => *flow = ControlFlow::Exit,
            Event::UserEvent(Ev::SiteOpened) => app.engine_window.set_visible(false),
            Event::UserEvent(Ev::Hotkey(id)) => app.on_hotkey(id),
            Event::UserEvent(Ev::Discord(msg)) => app.to_ui(&json!({"t": "discord", "msg": msg})),
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_hosts() {
        assert!(is_internal("https://music.youtube.com/watch?v=x"));
        assert!(is_internal("https://accounts.google.com/signin"));
        assert!(!is_internal("https://evil-youtube.com/"));
        assert!(!is_internal("https://youtube.com.evil.io/"));
        assert!(!is_internal("http://music.youtube.com/"));
        assert!(!is_internal("https://example.com/"));
    }

    #[test]
    fn google_country_accounts() {
        assert!(is_google_accounts("https://accounts.google.com.ua/accounts/SetSID"));
        assert!(is_google_accounts("https://accounts.google.de/x"));
        assert!(!is_google_accounts("https://accounts.google.evil.io/"));
        assert!(!is_google_accounts("https://google.de.evil.com/"));
    }

    #[test]
    fn engine_script_embeds_parser() {
        let s = engine_script();
        assert!(!s.contains("/*PARSE*/") && s.contains("function parseTracks"));
    }
}
