//! Звук играет дочерний процесс WebView2, и микшер Windows не знает, что это valplayer.
//! Поэтому сами задаём имя и иконку аудиосессиям наших дочерних процессов.
use std::{collections::HashSet, path::PathBuf, thread, time::Duration};
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::*;

/// Наш процесс и все его потомки.
fn family() -> windows::core::Result<HashSet<u32>> {
    let mut pairs = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            pairs.push((e.th32ProcessID, e.th32ParentProcessID));
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    let mut ours = HashSet::from([std::process::id()]);
    loop {
        let before = ours.len();
        for (id, parent) in &pairs {
            if ours.contains(parent) {
                ours.insert(*id);
            }
        }
        if ours.len() == before {
            return Ok(ours);
        }
    }
}

fn apply(icon: &HSTRING) -> windows::core::Result<()> {
    let ours = family()?;
    let name = HSTRING::from("valplayer");
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for d in 0..list.GetCount()? {
            let manager: IAudioSessionManager2 = list.Item(d)?.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for i in 0..sessions.GetCount()? {
                let session = sessions.GetSession(i)?;
                let Ok(info) = session.cast::<IAudioSessionControl2>() else { continue };
                if info.GetProcessId().is_ok_and(|id| ours.contains(&id)) {
                    let _ = session.SetDisplayName(&name, std::ptr::null());
                    let _ = session.SetIconPath(icon, std::ptr::null());
                }
            }
        }
    }
    Ok(())
}

pub fn brand(dir: PathBuf) {
    thread::spawn(move || {
        let icon = dir.join("icon.ico");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&icon, include_bytes!("../assets/icon.ico"));
        let icon = HSTRING::from(icon.as_os_str());
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        // Сессия появляется только с первым звуком и может смениться вместе с наушниками.
        loop {
            let _ = apply(&icon);
            thread::sleep(Duration::from_secs(10));
        }
    });
}
