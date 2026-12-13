use winit::window::Window;

#[cfg(target_os = "windows")]
pub fn apply_window_rounding(window: &Window, radius_logical: f32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWA_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut std::ffi::c_void);
    let rounded = !window.is_maximized() && window.fullscreen().is_none();

    unsafe {
        let pref = if rounded {
            DWMWCP_ROUND.0 as u32
        } else {
            DWMWCP_DONOTROUND.0 as u32
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );

        if rounded {
            let sz = window.inner_size();
            if sz.width > 8 && sz.height > 8 {
                let r = ((radius_logical * window.scale_factor() as f32).round() as i32).max(2);
                let hrgn = CreateRoundRectRgn(
                    0,
                    0,
                    sz.width as i32 + 1,
                    sz.height as i32 + 1,
                    r * 2,
                    r * 2,
                );
                if !hrgn.is_invalid() {
                    if SetWindowRgn(hwnd, Some(hrgn), true) == 0 {
                        let _ = DeleteObject(hrgn.into());
                    }
                }
            }
        } else {
            let _ = SetWindowRgn(hwnd, None, true);
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_window_rounding(_window: &Window, _radius_logical: f32) {}
