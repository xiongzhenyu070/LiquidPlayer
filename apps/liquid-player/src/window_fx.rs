use winit::window::Window;

#[cfg(target_os = "windows")]
mod win32_frameless {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, SetWindowLongPtrW, GWLP_WNDPROC, WM_ERASEBKGND, WM_NCACTIVATE,
        WM_NCCALCSIZE, WM_NCPAINT, WNDPROC,
    };

    static HOOKED_HWND: AtomicIsize = AtomicIsize::new(0);
    static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "system" fn frameless_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            // Claim 100% of the window rect as client area so Windows NEVER reserves or paints
            // a classic Win7/Basic non-client titlebar or system caption buttons.
            WM_NCCALCSIZE if wparam.0 != 0 => return LRESULT(0),
            // Suppress all legacy GDI non-client frame painting & caption redraws on focus/title changes.
            WM_NCPAINT => return LRESULT(0),
            // Let DefWindowProc update DWM's foreground/activation state while lParam = -1
            // suppresses classic GDI non-client titlebar repainting.
            WM_NCACTIVATE => {
                let orig = ORIG_WNDPROC.load(Ordering::Acquire);
                if orig != 0 {
                    let proc_fn: WNDPROC = Some(std::mem::transmute(orig));
                    return CallWindowProcW(proc_fn, hwnd, msg, wparam, LPARAM(-1));
                }
                return LRESULT(1);
            }
            // Never let GDI paint an opaque white background behind our translucent DirectComposition swapchain.
            WM_ERASEBKGND => return LRESULT(1),
            _ => {}
        }

        let orig = ORIG_WNDPROC.load(Ordering::Acquire);
        if orig != 0 {
            let proc_fn: WNDPROC = Some(std::mem::transmute(orig));
            CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam)
        } else {
            LRESULT(0)
        }
    }

    pub unsafe fn ensure_frameless_hook(hwnd: HWND) {
        let raw = hwnd.0 as isize;
        if HOOKED_HWND.load(Ordering::Acquire) == raw {
            return;
        }
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, frameless_wndproc as *const () as isize);
        if prev != 0 {
            ORIG_WNDPROC.store(prev, Ordering::Release);
            HOOKED_HWND.store(raw, Ordering::Release);
        }
    }
}

#[cfg(target_os = "windows")]
pub fn apply_window_theme(window: &Window, is_dark: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut std::ffi::c_void);
    let val: u32 = if is_dark { 1 } else { 0 };
    unsafe {
        let hr = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        log::info!("dwm immersive_dark_mode is_dark={is_dark} hr={hr:?}");
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_window_theme(_window: &Window, _is_dark: bool) {}

#[cfg(target_os = "windows")]
pub fn apply_window_rounding(window: &Window, radius_logical: f32) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
        DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetClassLongPtrW, SetWindowLongW, SetWindowPos, GCLP_HBRBACKGROUND,
        GWL_STYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
        WS_BORDER, WS_CAPTION, WS_DLGFRAME,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return false;
    };
    let hwnd = HWND(win32.hwnd.get() as *mut std::ffi::c_void);
    let rounded = !window.is_maximized() && window.fullscreen().is_none();

    unsafe {
        // 1. Install WndProc hook first so WM_NCCALCSIZE / WM_NCPAINT / WM_NCACTIVATE / WM_ERASEBKGND
        //    can NEVER paint a classic Win7 Basic titlebar or opaque GDI background.
        win32_frameless::ensure_frameless_hook(hwnd);

        // 2. Clear any default GDI class background brush.
        let _ = SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, 0);

        // 3. Strip all non-client titlebar/border style bits while preserving WS_THICKFRAME
        //    for smooth edge resizing & Win11 Aero Snap (prevents Win11 DWM from drawing a ghost '×').
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        let strip_bits = (WS_CAPTION.0 | WS_DLGFRAME.0 | WS_BORDER.0) as i32;
        if (style & strip_bits) != 0 {
            let _ = SetWindowLongW(hwnd, GWL_STYLE, style & !strip_bits);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }

        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let hr_extend = DwmExtendFrameIntoClientArea(hwnd, &margins);
        log::info!("dwm extend_frame hr={hr_extend:?}");

        // Official Win11 DWM Acrylic (`DWMSBT_TRANSIENTWINDOW`) — reliable with DX12 DxgiFromVisual.
        let backdrop = DWMSBT_TRANSIENTWINDOW.0 as u32;
        let hr_backdrop = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let backdrop_ok = hr_backdrop.is_ok();
        log::info!("dwm systembackdrop_type transient hr={hr_backdrop:?} ok={backdrop_ok}");

        let pref = if rounded {
            DWMWCP_ROUND.0 as u32
        } else {
            DWMWCP_DONOTROUND.0 as u32
        };
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
        {
            return backdrop_ok;
        }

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
                if !hrgn.is_invalid() && SetWindowRgn(hwnd, Some(hrgn), true) == 0 {
                    let _ = DeleteObject(hrgn.into());
                }
            }
        } else {
            let _ = SetWindowRgn(hwnd, None, true);
        }
        backdrop_ok
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_window_rounding(_window: &Window, _radius_logical: f32) -> bool {
    false
}
