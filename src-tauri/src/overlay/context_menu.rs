use tauri::WebviewWindow;
use webview2_com::{
    take_pwstr, ContextMenuRequestedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2ContextMenuRequestedEventArgs, ICoreWebView2_11,
    },
};
use windows::core::{Interface, BOOL, PWSTR};

pub(super) fn install(window: &WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|platform| unsafe {
        let Ok(webview) = platform.controller().CoreWebView2() else {
            return;
        };

        let handler = ContextMenuRequestedEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                if !filter_edit_menu(&args).unwrap_or(false) {
                    args.SetHandled(true)?;
                }
            }
            Ok(())
        }));

        // WebView2 owns the handler for the lifetime of this WebView.
        let mut registration = 0;
        let registered = webview
            .cast::<ICoreWebView2_11>()
            .and_then(|webview| webview.add_ContextMenuRequested(&handler, &mut registration));
        if registered.is_err() {
            if let Ok(settings) = webview.Settings() {
                let _ = settings.SetAreDefaultContextMenusEnabled(false);
            }
        }
    })
}

fn filter_edit_menu(
    args: &ICoreWebView2ContextMenuRequestedEventArgs,
) -> windows::core::Result<bool> {
    unsafe {
        let mut editable = BOOL(0);
        args.ContextMenuTarget()?.IsEditable(&mut editable)?;
        if !editable.as_bool() {
            return Ok(false);
        }

        let items = args.MenuItems()?;
        let mut count = 0;
        items.Count(&mut count)?;
        let mut remaining = count;
        for index in (0..count).rev() {
            let mut name = PWSTR::null();
            items.GetValueAtIndex(index)?.Name(&mut name)?;
            if !is_edit_command(&take_pwstr(name)) {
                items.RemoveValueAtIndex(index)?;
                remaining -= 1;
            }
        }
        Ok(remaining > 0)
    }
}

fn is_edit_command(name: &str) -> bool {
    matches!(
        name,
        "undo" | "redo" | "cut" | "copy" | "paste" | "pasteAsPlainText" | "delete" | "selectAll"
    )
}

#[cfg(test)]
mod tests {
    use super::is_edit_command;

    #[test]
    fn edit_menu_keeps_clipboard_and_excludes_browser_commands() {
        for name in ["cut", "copy", "paste", "selectAll"] {
            assert!(is_edit_command(name));
        }
        for name in ["reload", "back", "forward", "saveImageAs", "inspectElement"] {
            assert!(!is_edit_command(name));
        }
    }
}
