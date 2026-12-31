//! Статус «Слушает …» в Discord через локальный IPC клиента, без сторонних библиотек.
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, Sender};

trait Pipe: Read + Write {}
impl<T: Read + Write> Pipe for T {}

#[cfg(windows)]
fn open() -> Option<Box<dyn Pipe>> {
    (0..10).find_map(|i| {
        let path = format!(r"\\?\pipe\discord-ipc-{i}");
        let file = std::fs::OpenOptions::new().read(true).write(true).open(path).ok()?;
        Some(Box::new(file) as Box<dyn Pipe>)
    })
}

#[cfg(unix)]
fn open() -> Option<Box<dyn Pipe>> {
    use std::os::unix::net::UnixStream;
    let dirs = ["XDG_RUNTIME_DIR", "TMPDIR"].iter().filter_map(std::env::var_os).map(std::path::PathBuf::from).chain(["/tmp".into()]);
    for dir in dirs {
        for sub in ["", "app/com.discordapp.Discord", "snap.discord"] {
            for i in 0..10 {
                if let Ok(s) = UnixStream::connect(dir.join(sub).join(format!("discord-ipc-{i}"))) {
                    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                    return Some(Box::new(s));
                }
            }
        }
    }
    None
}

fn call(pipe: &mut Box<dyn Pipe>, op: u32, body: &Value) -> io::Result<()> {
    let data = body.to_string().into_bytes();
    let mut frame = op.to_le_bytes().to_vec();
    frame.extend((data.len() as u32).to_le_bytes());
    frame.extend(data);
    pipe.write_all(&frame)?;
    let mut head = [0u8; 8];
    pipe.read_exact(&mut head)?;
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let mut reply = vec![0; len.min(1 << 20)];
    pipe.read_exact(&mut reply)?;
    let v: Value = serde_json::from_slice(&reply).unwrap_or(Value::Null);
    if head[0] == 2 || v["evt"] == "ERROR" {
        let msg = v["message"].as_str().or(v["data"]["message"].as_str()).unwrap_or("Discord отклонил запрос");
        return Err(io::Error::other(msg.to_owned()));
    }
    Ok(())
}

/// Принимает пары (Application ID, activity). Работает в своём потоке, чтобы не тормозить окно.
pub fn spawn(report: impl Fn(String) + Send + 'static) -> Sender<(String, Value)> {
    let (tx, rx) = channel::<(String, Value)>();
    std::thread::spawn(move || {
        let mut conn: Option<(String, Box<dyn Pipe>)> = None;
        while let Ok(mut msg) = rx.recv() {
            while let Ok(newer) = rx.try_recv() {
                msg = newer;
            }
            let (id, activity) = msg;
            if id.is_empty() {
                conn = None;
                report("Выключено: не указан Application ID".into());
                continue;
            }
            let result = (|| -> io::Result<()> {
                if conn.as_ref().is_none_or(|c| c.0 != id) {
                    let mut pipe = open().ok_or_else(|| io::Error::other("Discord не запущен"))?;
                    call(&mut pipe, 0, &json!({"v": 1, "client_id": id}))?;
                    conn = Some((id.clone(), pipe));
                }
                let pipe = &mut conn.as_mut().ok_or_else(|| io::Error::other("нет соединения"))?.1;
                call(pipe, 1, &json!({"cmd": "SET_ACTIVITY", "args": {"pid": std::process::id(), "activity": activity}, "nonce": "valplayer"}))
            })();
            match result {
                Ok(()) => report("Подключено".into()),
                Err(e) => {
                    conn = None;
                    report(format!("Ошибка: {e}"));
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
    tx
}
