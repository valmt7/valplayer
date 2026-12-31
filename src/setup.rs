//! Установщик, автозапуск и закруглённые углы (Windows).
use serde_json::{json, Value};
use std::{fs, path::PathBuf, process::Command};
use tao::{event::{Event, WindowEvent}, event_loop::{ControlFlow, EventLoopBuilder}, window::{Window, WindowBuilder}};
use wry::{WebContext, WebViewBuilder};

const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const UNINSTALL: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\valplayer";

pub(crate) fn quiet(program: &str) -> Command {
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

fn install_dir() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("Programs").join("valplayer"))
}

fn powershell(script: &str) -> bool {
    use std::process::Stdio;
    let child = quiet("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    // Ждём не дольше 30 секунд: антивирус может надолго задержать PowerShell.
    for _ in 0..300 {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    false
}

type Report<'a> = &'a dyn Fn(u8, &str);

fn install(desktop: bool, auto: bool, launch: bool, step: Report) -> Result<(), String> {
    let dir = install_dir().ok_or("Не найдена папка для установки")?;
    let exe = dir.join("valplayer.exe");
    let icon = dir.join("icon.ico");
    step(10, "Создаю папку");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    step(30, "Копирую плеер");
    if me != exe {
        fs::copy(me, &exe).map_err(|_| "Не удалось скопировать файл. Закройте valplayer и повторите.")?;
    }
    fs::write(&icon, include_bytes!("../assets/icon.ico")).map_err(|e| e.to_string())?;
    step(55, "Создаю ярлыки");
    let q = |p: &PathBuf| p.display().to_string().replace('\'', "''");
    let folders = if desktop { "'Programs','Desktop'" } else { "'Programs'" };
    let script = format!(
        "$w=New-Object -ComObject WScript.Shell; foreach($f in {folders}){{$l=$w.CreateShortcut((Join-Path ([Environment]::GetFolderPath($f)) 'valplayer.lnk')); $l.TargetPath='{}'; $l.IconLocation='{}'; $l.Save()}}",
        q(&exe), q(&icon)
    );
    if !powershell(&script) {
        return Err("Не удалось создать ярлыки. Проверьте, не блокирует ли антивирус PowerShell.".into());
    }
    step(80, "Записываю настройки Windows");
    let path = exe.display().to_string();
    let remove = format!("\"{path}\" --uninstall");
    let icon = icon.display().to_string();
    for (name, value) in [("DisplayName", "valplayer"), ("DisplayIcon", icon.as_str()), ("UninstallString", remove.as_str()), ("Publisher", "valplayer")] {
        reg(&["add", UNINSTALL, "/v", name, "/t", "REG_SZ", "/d", value, "/f"]);
    }
    if auto {
        reg(&["add", RUN, "/v", "valplayer", "/t", "REG_SZ", "/d", &format!("\"{path}\" --autostart"), "/f"]);
    } else {
        reg(&["delete", RUN, "/v", "valplayer", "/f"]);
    }
    step(100, "Почти готово");
    if launch {
        let _ = Command::new(&exe).spawn();
    }
    Ok(())
}

fn uninstall(step: Report) -> Result<(), String> {
    let dir = install_dir().ok_or("Не найдена папка установки")?;
    // Удаляем папку, только если запущены именно из неё.
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me.parent() != Some(dir.as_path()) {
        return Err("Запустите удаление из «Параметры → Приложения»".into());
    }
    step(30, "Убираю ярлыки");
    powershell("foreach($f in 'Programs','Desktop'){Remove-Item (Join-Path ([Environment]::GetFolderPath($f)) 'valplayer.lnk') -ErrorAction SilentlyContinue}");
    reg(&["delete", RUN, "/v", "valplayer", "/f"]);
    step(70, "Очищаю настройки Windows");
    reg(&["delete", UNINSTALL, "/f"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Запущенный exe удалить нельзя, поэтому это делает cmd после нашего выхода.
        quiet("cmd")
            .raw_arg(format!("/c ping -n 4 127.0.0.1 >nul & rmdir /s /q \"{}\"", dir.display()))
            .current_dir(std::env::temp_dir())
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Журнал установки: %TEMP%\valplayer-setup.log
fn log(text: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("valplayer-setup.log")) {
        let _ = writeln!(f, "{text}");
    }
}

/// Окно установки или удаления.
pub fn run(remove: bool) {
    let event_loop = EventLoopBuilder::<String>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title("Установка valplayer")
        .with_decorations(false)
        .with_resizable(false)
        .with_inner_size(tao::dpi::LogicalSize::new(440.0, 590.0))
        .build(&event_loop)
        .expect("не удалось создать окно");
    round_corners(&window);
    let proxy = event_loop.create_proxy();
    let worker = event_loop.create_proxy();
    let mut context = WebContext::new(Some(std::env::temp_dir().join("valplayer-setup")));
    let html = include_str!("../assets/setup.html").replace("/*MODE*/", if remove { "remove" } else { "install" });
    let view = crate::attach(
        WebViewBuilder::new_with_web_context(&mut context)
            .with_html(html)
            .with_background_color((5, 1, 2, 255))
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(req.body().clone());
            }),
        &window,
    );
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _ = &context;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            Event::UserEvent(text) => {
                let m: Value = serde_json::from_str(&text).unwrap_or_default();
                let flag = |k: &str| m[k].as_bool().unwrap_or(false);
                match m["t"].as_str().unwrap_or("") {
                    "drag" => {
                        let _ = window.drag_window();
                    }
                    "close" => *flow = ControlFlow::Exit,
                    // Ответы рабочего потока передаём странице.
                    "step" | "done" => {
                        let _ = view.evaluate_script(&format!("fromApp({m})"));
                    }
                    kind @ ("install" | "uninstall") => {
                        let remove = kind == "uninstall";
                        let (desktop, auto, launch) = (flag("desktop"), flag("auto"), flag("launch"));
                        // Отдельный поток, чтобы окно и анимация не замирали.
                        let proxy = worker.clone();
                        std::thread::spawn(move || {
                            let step = |p: u8, text: &str| {
                                log(text);
                                let _ = proxy.send_event(json!({"t": "step", "p": p, "text": text}).to_string());
                                std::thread::sleep(std::time::Duration::from_millis(350));
                            };
                            let result = if remove { uninstall(&step) } else { install(desktop, auto, launch, &step) };
                            log(&format!("result: {result:?}"));
                            let _ = proxy.send_event(json!({"t": "done", "ok": result.is_ok(), "error": result.err()}).to_string());
                        });
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    });
}
