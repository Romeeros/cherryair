mod context_menu;

use crate::{
    notes::Storage,
    performance::{Monitor, ReportLevel},
};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent,
};
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows::core::Interface;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{CreateEllipticRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_STYLE, STYLESTRUCT,
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
            WM_NCDESTROY, WM_STYLECHANGING, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
            WS_THICKFRAME,
        },
    },
};

const WINDOW_FRAME: u32 = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MINIMIZEBOX;

unsafe extern "system" fn suppress_native_frame(
    handle: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    _: usize,
) -> LRESULT {
    if message == WM_STYLECHANGING && wparam as i32 == GWL_STYLE && lparam != 0 {
        (*(lparam as *mut STYLESTRUCT)).styleNew &= !WINDOW_FRAME;
    } else if message == WM_NCDESTROY {
        RemoveWindowSubclass(handle, Some(suppress_native_frame), subclass_id);
    }
    DefSubclassProc(handle, message, wparam, lparam)
}

fn install_borderless_frame(window: &WebviewWindow) -> tauri::Result<()> {
    let handle = window.hwnd()?.0;
    // Tao retains caption styles on borderless windows and can reapply them on show.
    // Strip them on the UI thread so the system buttons cannot paint over the logo.
    unsafe {
        if SetWindowSubclass(handle, Some(suppress_native_frame), 1, 0) == 0 {
            return Err(std::io::Error::other("Gagal menonaktifkan bingkai Windows.").into());
        }
        let style = GetWindowLongW(handle, GWL_STYLE) as u32;
        SetWindowLongW(handle, GWL_STYLE, (style & !WINDOW_FRAME) as i32);
        if SetWindowPos(
            handle,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayMode {
    Compact,
    Logo,
    Expanded,
}

#[derive(Default)]
pub struct Overlay(Mutex<Option<OverlayMode>>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct OverlaySize {
    width: i32,
    height: i32,
}

#[derive(Serialize)]
pub struct OverlayReady {
    size: OverlaySize,
    visible: bool,
}

#[tauri::command]
pub fn get_collapsed_mode(storage: State<'_, Storage>) -> Result<OverlayMode, String> {
    Ok(match storage.setting("overlay_mode")?.as_deref() {
        Some("logo") => OverlayMode::Logo,
        _ => OverlayMode::Compact,
    })
}

fn layout(
    mode: OverlayMode,
    work_width: i32,
    work_height: i32,
    scale: f64,
) -> (OverlaySize, i32, i32) {
    let px = |logical: f64| (logical * scale).round() as i32;
    let (width, height, diameter) = match mode {
        OverlayMode::Expanded => (480., 592., 42.),
        OverlayMode::Compact => (308., 50., 50.),
        OverlayMode::Logo => (50., 50., 50.),
    };
    let margin = px(12.);
    let mut width = px(width).min((work_width - 2 * margin).max(1));
    let mut height = px(height).min((work_height - 2 * margin).max(1));
    if mode == OverlayMode::Logo {
        width = width.min(height);
        height = width;
    }
    let diameter = px(diameter).min(width).min(height);
    (OverlaySize { width, height }, diameter, margin)
}

fn place(window: &WebviewWindow, mode: OverlayMode) -> Result<OverlaySize, String> {
    let monitor = window
        .primary_monitor()
        .map_err(|error| error.to_string())?
        .ok_or("Monitor utama tidak ditemukan.")?;
    let work = monitor.work_area();
    let (size, diameter, margin) = layout(
        mode,
        work.size.width as i32,
        work.size.height as i32,
        monitor.scale_factor(),
    );
    let x = work.position.x + (work.size.width as i32 - size.width) / 2;
    let y = work.position.y + margin;
    let handle = window.hwnd().map_err(|error| error.to_string())?.0;
    apply_frame(handle, (x, y), mode, size, diameter)
}

fn apply_frame(
    handle: HWND,
    (x, y): (i32, i32),
    mode: OverlayMode,
    size: OverlaySize,
    diameter: i32,
) -> Result<OverlaySize, String> {
    let OverlaySize { width, height } = size;
    // Use the same physical bounds for the native shape and the WebView handshake.
    unsafe {
        let region = if mode == OverlayMode::Logo {
            CreateEllipticRgn(0, 0, width, height)
        } else {
            CreateRoundRectRgn(0, 0, width, height, diameter, diameter)
        };
        if region.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        if SetWindowPos(
            handle,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOCOPYBITS,
        ) == 0
        {
            let error = std::io::Error::last_os_error();
            DeleteObject(region);
            return Err(error.to_string());
        }
        if SetWindowRgn(handle, region, 1) == 0 {
            let error = std::io::Error::last_os_error();
            DeleteObject(region);
            return Err(error.to_string());
        }
        let mut client = RECT::default();
        if GetClientRect(handle, &mut client) != 0 {
            return Ok(OverlaySize {
                width: client.right,
                height: client.bottom,
            });
        }
    }
    Ok(size)
}

fn set_memory_target(window: &WebviewWindow, panel_active: bool) {
    let level = if panel_active {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    };
    let _ = window.with_webview(move |platform| {
        // The runtime may not support this interface. The overlay remains usable in that case.
        unsafe {
            if let Ok(webview) = platform.controller().CoreWebView2() {
                if let Ok(webview) = webview.cast::<ICoreWebView2_19>() {
                    let _ = webview.SetMemoryUsageTargetLevel(level);
                }
            }
        }
    });
}

async fn on_ui<T: Send + 'static>(
    window: WebviewWindow,
    action: impl FnOnce(&WebviewWindow) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (sender, receiver) = tauri::async_runtime::channel(1);
    let target = window.clone();
    window
        .run_on_main_thread(move || {
            let _ = sender.try_send(action(&target));
        })
        .map_err(|error| error.to_string())?;
    let mut receiver = receiver;
    receiver
        .recv()
        .await
        .ok_or("Jendela CherryAir telah ditutup.")?
}

#[tauri::command]
pub async fn set_overlay(
    window: WebviewWindow,
    mode: OverlayMode,
    remember: bool,
) -> Result<OverlaySize, String> {
    if remember {
        let preference = match mode {
            OverlayMode::Compact => "compact",
            OverlayMode::Logo => "logo",
            OverlayMode::Expanded => return Err("Panel terbuka bukan mode ringkas.".into()),
        };
        window
            .state::<Storage>()
            .save_setting("overlay_mode", preference)?;
    }
    on_ui(window, move |window| {
        let overlay = window.state::<Overlay>();
        let size = place(window, mode).map_err(|error| {
            if let Some(previous) = current_mode(window) {
                let _ = place(window, previous);
            }
            error
        })?;
        *overlay
            .0
            .lock()
            .map_err(|_| "Status jendela tidak tersedia.")? = Some(mode);
        let expanded = mode == OverlayMode::Expanded && window.is_visible().unwrap_or(false);
        set_memory_target(window, expanded);
        if expanded {
            let _ = window.set_focus();
        }
        Ok(size)
    })
    .await
}

#[tauri::command]
pub async fn overlay_ready(
    window: WebviewWindow,
    mode: OverlayMode,
) -> Result<OverlayReady, String> {
    on_ui(window, move |window| {
        let previous = current_mode(window);
        // A reloaded WebView starts in its saved compact mode while its HWND still exists.
        let size = place(window, mode)?;
        if previous.is_none() {
            window.show().map_err(|error| error.to_string())?;
        }
        *window
            .state::<Overlay>()
            .0
            .lock()
            .map_err(|_| "Status jendela tidak tersedia.")? = Some(mode);
        let visible = window.is_visible().map_err(|error| error.to_string())?;
        set_memory_target(window, visible && mode == OverlayMode::Expanded);
        Ok(OverlayReady { size, visible })
    })
    .await
}

#[tauri::command]
pub async fn finish_lifecycle(window: WebviewWindow, action: String) -> Result<(), String> {
    match action.as_str() {
        "hide" => {
            on_ui(window, |window| {
                window.hide().map_err(|error| error.to_string())?;
                window.state::<Monitor>().report(ReportLevel::Silent);
                set_memory_target(window, false);
                Ok(())
            })
            .await
        }
        "exit" => {
            window.app_handle().exit(0);
            Ok(())
        }
        _ => Err("Aksi jendela tidak dikenal.".into()),
    }
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let mode = current_mode(&window);
        if let Some(mode) = mode {
            let _ = place(&window, mode);
        }
        let _ = window.show();
        set_memory_target(&window, mode == Some(OverlayMode::Expanded));
        let _ = window.set_focus();
        let _ = window.emit_to("main", "overlay-visible", ());
    }
}

fn current_mode(window: &WebviewWindow) -> Option<OverlayMode> {
    *window.state::<Overlay>().0.lock().ok()?
}

pub fn setup(app: &App, window: &WebviewWindow) -> tauri::Result<()> {
    install_borderless_frame(window)?;
    context_menu::install(window)?;
    let show_item = MenuItem::with_id(app, "show", "Tampilkan CherryAir", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "Sembunyikan", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "exit", "Keluar", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &hide, &exit])?;

    TrayIconBuilder::with_id("cherryair")
        .icon(tauri::image::Image::from_bytes(include_bytes!(
            "../icons/icon.png"
        ))?)
        .tooltip("CherryAir")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show(app),
            action @ ("hide" | "exit") => {
                let _ = app.emit_to("main", "overlay-lifecycle", action);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(tray.app_handle());
            }
        })
        .build(app)?;

    let target = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let _ = target.emit_to("main", "overlay-lifecycle", "hide");
        }
        WindowEvent::Focused(false) if current_mode(&target) == Some(OverlayMode::Expanded) => {
            let _ = target.emit_to("main", "overlay-blur", ());
        }
        WindowEvent::ScaleFactorChanged { .. } => {
            let window = target.clone();
            let _ = target.run_on_main_thread(move || {
                if let Some(mode) = current_mode(&window) {
                    let _ = place(&window, mode);
                }
            });
        }
        _ => {}
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_is_square_at_windows_display_scales() {
        for (scale, expected) in [(1.0, 50), (1.25, 63), (1.5, 75), (2.0, 100)] {
            let bounds = |mode| layout(mode, 1920, 1080, scale).0;
            let logo = bounds(OverlayMode::Logo);
            assert_eq!(
                logo,
                OverlaySize {
                    width: expected,
                    height: expected
                }
            );
            assert!(bounds(OverlayMode::Expanded).height > logo.height);
            assert_eq!(bounds(OverlayMode::Compact).height, logo.height);
        }
    }

    #[test]
    fn logo_remains_square_when_work_area_clamps_one_dimension() {
        let (size, diameter, _) = layout(OverlayMode::Logo, 66, 120, 1.5);
        assert_eq!(
            size,
            OverlaySize {
                width: 30,
                height: 30
            }
        );
        assert_eq!(diameter, 30);
    }

    #[test]
    #[ignore = "requires a Windows desktop that can create a native window"]
    fn native_window_uses_the_new_bounds_and_region_after_each_mode_change() {
        use windows_sys::Win32::{
            Graphics::Gdi::{CreateRectRgn, GetWindowRgn, PtInRegion},
            UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP},
        };

        let handle = unsafe {
            CreateWindowExW(
                0,
                windows::core::w!("STATIC").as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                50,
                50,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert!(!handle.is_null(), "{}", std::io::Error::last_os_error());
        let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
        assert!(!region.is_null());
        for mode in [
            OverlayMode::Logo,
            OverlayMode::Expanded,
            OverlayMode::Logo,
            OverlayMode::Compact,
            OverlayMode::Expanded,
            OverlayMode::Logo,
        ] {
            let (size, diameter, _) = layout(mode, 1920, 1080, 1.5);
            assert_eq!(
                apply_frame(handle, (0, 0), mode, size, diameter).unwrap(),
                size
            );
            unsafe {
                assert!(GetWindowRgn(handle, region) > 0);
                assert_eq!(PtInRegion(region, 0, 0), 0);
                assert_ne!(PtInRegion(region, size.width / 2, size.height / 2), 0);
                assert_eq!(PtInRegion(region, size.width, size.height / 2), 0);
            }
        }
        unsafe {
            DeleteObject(region);
            DestroyWindow(handle);
        }
    }
}
