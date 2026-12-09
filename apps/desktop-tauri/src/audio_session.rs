use crate::Host;
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_core::{GUID, HSTRING, Interface, w};

fn owned_pids(root_pid: u32, browser_pid: u32) -> HashSet<u32> {
    let mut pids = HashSet::new();
    pids.insert(root_pid);
    if browser_pid != 0 {
        pids.insert(browser_pid);
    }
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return pids;
    };
    let mut parents: Vec<(u32, u32)> = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe {
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                parents.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    // Expand 2 levels so WebView2's browser -> audio utility child processes are included
    for _ in 0..3 {
        let mut added = false;
        for &(pid, ppid) in &parents {
            if pids.contains(&ppid) && pids.insert(pid) {
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    pids
}

fn brand_once(pids: &HashSet<u32>, icon_path: &HSTRING) {
    unsafe {
        let Ok(enumerator): windows_core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return;
        };
        let Ok(manager): windows_core::Result<IAudioSessionManager2> =
            device.Activate(CLSCTX_ALL, None)
        else {
            return;
        };
        let Ok(sessions) = manager.GetSessionEnumerator() else {
            return;
        };
        let Ok(count) = sessions.GetCount() else {
            return;
        };
        let ctx = GUID::zeroed();
        for index in 0..count {
            let Ok(control): windows_core::Result<IAudioSessionControl> =
                sessions.GetSession(index)
            else {
                continue;
            };
            let Ok(control2): windows_core::Result<IAudioSessionControl2> = control.cast() else {
                continue;
            };
            let Ok(pid) = control2.GetProcessId() else {
                continue;
            };
            if pid != 0 && pids.contains(&pid) {
                let _ = control.SetDisplayName(w!("Dorham"), &ctx);
                let _ = control.SetIconPath(icon_path, &ctx);
            }
        }
    }
}

pub fn start(app: AppHandle) {
    let exe_icon = std::env::current_exe()
        .ok()
        .map(|p| format!("{},0", p.display()))
        .unwrap_or_default();
    if exe_icon.is_empty() {
        return;
    }
    let root_pid = std::process::id();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let icon_hstring = HSTRING::from(exe_icon);
        loop {
            let browser_pid = app
                .state::<Host>()
                .browser_process
                .load(Ordering::Acquire);
            let pids = owned_pids(root_pid, browser_pid);
            brand_once(&pids, &icon_hstring);
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}
