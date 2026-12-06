use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SW_HIDE, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE,
    SW_SHOWNORMAL, SW_SHOWNOACTIVATE, SetWindowPlacement, WINDOWPLACEMENT,
};

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
pub struct Placement {
    normal_bounds: [i32; 4],
    pub maximized: bool,
}

impl Placement {
    pub fn read(window: &WebviewWindow, was_maximized: bool) -> tauri::Result<Self> {
        let hwnd = window.hwnd()?;
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        unsafe { GetWindowPlacement(hwnd, &mut placement) }.map_err(std::io::Error::other)?;
        let RECT { left, top, right, bottom } = placement.rcNormalPosition;
        let show = placement.showCmd as i32;
        Ok(Self {
            normal_bounds: [left, top, right, bottom],
            maximized: show == SW_SHOWMAXIMIZED.0 || (show == SW_SHOWMINIMIZED.0 && was_maximized),
        })
    }

    pub fn restore(self, window: &WebviewWindow, opening: bool) -> tauri::Result<()> {
        let [left, top, right, bottom] = self.normal_bounds;
        let show = if self.maximized {
            SW_SHOWMAXIMIZED
        } else if opening {
            SW_SHOWNORMAL
        } else if !window.is_visible()? {
            SW_HIDE
        } else if window.is_minimized()? {
            SW_SHOWMINNOACTIVE
        } else {
            SW_SHOWNOACTIVATE
        };
        let placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            showCmd: show.0 as u32,
            ptMaxPosition: POINT { x: -1, y: -1 },
            rcNormalPosition: RECT { left, top, right, bottom },
            ..Default::default()
        };
        // Keep Win32's workspace coordinates so Windows can handle taskbar and monitor changes.
        unsafe { SetWindowPlacement(window.hwnd()?, &placement) }.map_err(std::io::Error::other)?;
        Ok(())
    }
}
