use winit::window::Window;

#[cfg(target_os = "windows")]
#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut core::ffi::c_void,
    cb_data: usize,
}

#[cfg(target_os = "windows")]
unsafe fn apply_light_blur_behind(hwnd: *mut core::ffi::c_void) -> bool {
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_BLURBEHIND: u32 = 3;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleA(lp_module_name: *const u8) -> *mut core::ffi::c_void;
        fn GetProcAddress(
            h_module: *mut core::ffi::c_void,
            lp_proc_name: *const u8,
        ) -> *mut core::ffi::c_void;
    }

    let user32 = unsafe { GetModuleHandleA(b"user32.dll\0".as_ptr()) };
    if user32.is_null() {
        return false;
    }
    let proc_ptr = unsafe { GetProcAddress(user32, b"SetWindowCompositionAttribute\0".as_ptr()) };
    if proc_ptr.is_null() {
        return false;
    }

    type SetWcaFn =
        unsafe extern "system" fn(*mut core::ffi::c_void, *mut WindowCompositionAttribData) -> i32;
    let set_wca: SetWcaFn = unsafe { core::mem::transmute(proc_ptr) };

    let mut policy = AccentPolicy {
        accent_state: ACCENT_ENABLE_BLURBEHIND,
        accent_flags: 2,
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: &mut policy as *mut AccentPolicy as *mut core::ffi::c_void,
        cb_data: core::mem::size_of::<AccentPolicy>(),
    };
    unsafe { set_wca(hwnd, &mut data) != 0 }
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
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &val as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_window_theme(_window: &Window, _is_dark: bool) {}

#[cfg(target_os = "windows")]
pub fn apply_window_rounding(window: &Window, radius_logical: f32) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
        DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_WINDOW_CORNER_PREFERENCE,
    };
    use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, GWL_STYLE, WS_CAPTION,
    };
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let raw_hwnd = win32.hwnd.get() as *mut std::ffi::c_void;
    let hwnd = HWND(raw_hwnd);
    let rounded = !window.is_maximized() && window.fullscreen().is_none();

    unsafe {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        // Prefer lightweight DWM BlurBehind (cleaner, more transparent, zero heavy Acrylic noise veil).
        // Clear DWMSBT_SYSTEMBACKDROP_TYPE first so Win11 doesn't stack heavy Acrylic on top.
        let none_backdrop = DWMSBT_NONE.0 as u32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &none_backdrop as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        if !apply_light_blur_behind(raw_hwnd) {
            let fallback = DWMSBT_TRANSIENTWINDOW.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &fallback as *const u32 as *const std::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }

        // Windows 11 supports DWMWA_WINDOW_CORNER_PREFERENCE natively without SetWindowRgn;
        // calling SetWindowRgn on Win11 disables DWM non-client styling and triggers classic XP caption buttons.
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
            return;
        }

        // Windows 10 fallback: strip WS_CAPTION so classic non-client buttons cannot paint, then clip rounded corners.
        let style = GetWindowLongW(hwnd, GWL_STYLE);
        let caption_bits = WS_CAPTION.0 as i32;
        if (style & caption_bits) != 0 {
            let _ = SetWindowLongW(hwnd, GWL_STYLE, style & !caption_bits);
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
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_window_rounding(_window: &Window, _radius_logical: f32) {}
