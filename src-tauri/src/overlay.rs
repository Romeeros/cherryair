mod context_menu;
mod placement;

use crate::{
    notes::Storage,
    performance::{Monitor, ReportLevel},
};
use placement::{layout, Placement};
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
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY},
        Gdi::{CreateEllipticRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    },
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GetClientRect, GetCursorPos, GetWindowLongW, GetWindowRect, SetWindowLongW,
            SetWindowPos, GWL_EXSTYLE, GWL_STYLE, STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE,
            SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_ERASEBKGND, WM_NCACTIVATE,
            WM_NCDESTROY, WM_NCPAINT, WM_STYLECHANGING, WS_CAPTION, WS_EX_CLIENTEDGE,
            WS_EX_DLGMODALFRAME, WS_EX_STATICEDGE, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX,
            WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
        },
    },
};

const WINDOW_FRAME: u32 = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MINIMIZEBOX;
const WINDOW_EDGES: u32 =
    WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME | WS_EX_STATICEDGE | WS_EX_WINDOWEDGE;

unsafe extern "system" fn suppress_native_frame(
    handle: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    subclass_id: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_STYLECHANGING if lparam != 0 => {
            let style = &mut *(lparam as *mut STYLESTRUCT);
            match wparam as i32 {
                GWL_STYLE => style.styleNew &= !WINDOW_FRAME,
                GWL_EXSTYLE => style.styleNew &= !WINDOW_EDGES,
                _ => {}
            }
        }
        // The WebView owns the entire surface. Keep activation notifications for Tao.
        WM_NCPAINT => return 0,
        WM_ERASEBKGND => return 1,
        WM_NCACTIVATE => return DefSubclassProc(handle, message, wparam, -1),
        WM_NCDESTROY => {
            RemoveWindowSubclass(handle, Some(suppress_native_frame), subclass_id);
        }
        _ => {}
    }
    DefSubclassProc(handle, message, wparam, lparam)
}

fn make_borderless(handle: HWND) -> std::io::Result<()> {
    // Tao retains caption styles on borderless windows and can reapply them on show.
    // Strip them on the UI thread so the system buttons cannot paint over the logo.
    unsafe {
        if SetWindowSubclass(handle, Some(suppress_native_frame), 1, 0) == 0 {
            return Err(std::io::Error::other(
                "Gagal menonaktifkan bingkai Windows.",
            ));
        }
        for (index, mask) in [(GWL_STYLE, WINDOW_FRAME), (GWL_EXSTYLE, WINDOW_EDGES)] {
            let style = GetWindowLongW(handle, index) as u32;
            SetWindowLongW(handle, index, (style & !mask) as i32);
        }
        let policy = DWMNCRP_DISABLED;
        DwmSetWindowAttribute(
            handle,
            DWMWA_NCRENDERING_POLICY as u32,
            (&policy as *const i32).cast(),
            std::mem::size_of_val(&policy) as u32,
        );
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
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayMode {
    Compact,
    Logo,
    Player,
    Expanded,
}

#[derive(Default)]
pub struct Overlay(Mutex<Option<PlacedOverlay>>);

#[derive(Clone, Copy)]
struct PlacedOverlay {
    mode: OverlayMode,
    placement: Placement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct OverlaySize {
    width: i32,
    height: i32,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayView {
    size: OverlaySize,
    opens_up: bool,
}

#[derive(Serialize)]
pub struct OverlayReady {
    view: OverlayView,
    visible: bool,
}

#[tauri::command]
pub fn get_collapsed_mode(storage: State<'_, Storage>) -> Result<OverlayMode, String> {
    Ok(match storage.setting("overlay_mode")?.as_deref() {
        Some("logo") => OverlayMode::Logo,
        _ => OverlayMode::Compact,
    })
}

fn window_origin(handle: HWND) -> Option<(i32, i32)> {
    let mut bounds = RECT::default();
    (unsafe { GetWindowRect(handle, &mut bounds) } != 0).then_some((bounds.left, bounds.top))
}

fn place(window: &WebviewWindow, mode: OverlayMode) -> Result<OverlayView, String> {
    let handle = window.hwnd().map_err(|error| error.to_string())?.0;
    let overlay = window.state::<Overlay>();
    let previous = *overlay
        .0
        .lock()
        .map_err(|_| "Status jendela tidak tersedia.")?;
    let origin = window_origin(handle);
    let anchor = previous.map(|last| {
        last.placement
            .anchor_at(origin.unwrap_or(last.placement.origin))
    });
    let monitor = anchor
        .and_then(|(x, y)| {
            window
                .monitor_from_point(f64::from(x), f64::from(y))
                .ok()
                .flatten()
        })
        .or_else(|| anchor.and_then(|_| window.current_monitor().ok().flatten()))
        .or_else(|| window.primary_monitor().ok().flatten())
        .ok_or("Monitor CherryAir tidak ditemukan.")?;
    let work = monitor.work_area();
    let bounds = RECT {
        left: work.position.x,
        top: work.position.y,
        right: work.position.x + work.size.width as i32,
        bottom: work.position.y + work.size.height as i32,
    };
    let mut placement = layout(mode, bounds, monitor.scale_factor(), anchor);
    let size = apply_frame(handle, placement, mode).inspect_err(|_| {
        if let Some(mut last) = previous {
            last.placement.origin = origin.unwrap_or(last.placement.origin);
            let _ = apply_frame(handle, last.placement, last.mode);
        }
    })?;
    placement.origin = window_origin(handle).unwrap_or(placement.origin);
    *overlay
        .0
        .lock()
        .map_err(|_| "Status jendela tidak tersedia.")? = Some(PlacedOverlay { mode, placement });
    Ok(OverlayView {
        size,
        opens_up: placement.opens_up,
    })
}

fn apply_frame(
    handle: HWND,
    placement: Placement,
    mode: OverlayMode,
) -> Result<OverlaySize, String> {
    let Placement {
        origin: (x, y),
        size,
        diameter,
        ..
    } = placement;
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
pub async fn drag_overlay(
    window: WebviewWindow,
    grab_x: f64,
    grab_y: f64,
    done: bool,
) -> Result<(), String> {
    on_ui(window, move |window| {
        let handle = window.hwnd().map_err(|error| error.to_string())?.0;
        let scale = window.scale_factor().map_err(|error| error.to_string())?;
        let mut cursor = POINT::default();
        // Move the client surface directly. A native caption drag can paint the system frame.
        unsafe {
            if GetCursorPos(&mut cursor) == 0
                || SetWindowPos(
                    handle,
                    std::ptr::null_mut(),
                    cursor.x.saturating_sub((grab_x * scale).round() as i32),
                    cursor.y.saturating_sub((grab_y * scale).round() as i32),
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                ) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        if done {
            if let Some(mode) = current_mode(window) {
                refresh_placement(window, mode);
            }
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn set_overlay(
    window: WebviewWindow,
    mode: OverlayMode,
    preference: Option<OverlayMode>,
) -> Result<OverlayView, String> {
    if let Some(preference) = preference {
        let preference = match preference {
            OverlayMode::Compact => "compact",
            OverlayMode::Logo => "logo",
            OverlayMode::Player | OverlayMode::Expanded => {
                return Err("Pilihan mode ringkas tidak valid.".into())
            }
        };
        window
            .state::<Storage>()
            .save_setting("overlay_mode", preference)?;
    }
    on_ui(window, move |window| {
        let view = place(window, mode)?;
        let expanded = mode == OverlayMode::Expanded && window.is_visible().unwrap_or(false);
        set_memory_target(window, expanded);
        if expanded {
            let _ = window.set_focus();
        }
        Ok(view)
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
        let view = place(window, mode)?;
        if previous.is_none() {
            window.show().map_err(|error| error.to_string())?;
        }
        let visible = window.is_visible().map_err(|error| error.to_string())?;
        set_memory_target(window, visible && mode == OverlayMode::Expanded);
        Ok(OverlayReady { view, visible })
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
            refresh_placement(&window, mode);
        }
        let _ = window.show();
        set_memory_target(&window, mode == Some(OverlayMode::Expanded));
        let _ = window.set_focus();
        let _ = window.emit_to("main", "overlay-visible", ());
    }
}

fn current_mode(window: &WebviewWindow) -> Option<OverlayMode> {
    window
        .state::<Overlay>()
        .0
        .lock()
        .ok()?
        .map(|current| current.mode)
}

fn refresh_placement(window: &WebviewWindow, mode: OverlayMode) {
    if let Ok(view) = place(window, mode) {
        let _ = window.emit_to("main", "overlay-opens-up", view.opens_up);
    }
}

pub fn setup(app: &App, window: &WebviewWindow) -> tauri::Result<()> {
    make_borderless(window.hwnd()?.0)?;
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
                    refresh_placement(&window, mode);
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
        make_borderless(handle).unwrap();
        let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
        assert!(!region.is_null());
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let mut placed: Option<Placement> = None;
        for mode in [
            OverlayMode::Logo,
            OverlayMode::Expanded,
            OverlayMode::Logo,
            OverlayMode::Compact,
            OverlayMode::Expanded,
            OverlayMode::Logo,
        ] {
            let anchor = placed.map(|last| last.anchor_at(window_origin(handle).unwrap()));
            let placement = layout(mode, work, 1.5, anchor);
            let size = placement.size;
            assert_eq!(apply_frame(handle, placement, mode).unwrap(), size);
            assert_eq!(window_origin(handle), Some(placement.origin));
            unsafe {
                assert!(GetWindowRgn(handle, region) > 0);
                assert_eq!(PtInRegion(region, 0, 0), 0);
                assert_ne!(PtInRegion(region, size.width / 2, size.height / 2), 0);
                assert_eq!(PtInRegion(region, size.width, size.height / 2), 0);
            }
            placed = Some(placement);
        }
        unsafe {
            DeleteObject(region);
            DestroyWindow(handle);
        }
    }
}
