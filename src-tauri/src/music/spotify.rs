use super::source_label;
use reqwest::Url;
use std::ptr;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM},
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            SetForegroundWindow, ShowWindowAsync, SW_RESTORE, SW_SHOWNORMAL,
        },
    },
};

fn spotify_url(query: Option<&str>) -> Url {
    let mut url = Url::parse("https://open.spotify.com/").expect("valid Spotify URL");
    if let Some(query) = query.map(str::trim).filter(|query| !query.is_empty()) {
        let query: String = query.chars().take(160).collect();
        url.path_segments_mut()
            .expect("Spotify URL supports paths")
            .extend(["search", &query]);
    }
    url
}

pub(super) fn open_web(query: Option<&str>) -> Result<(), String> {
    let url: Vec<u16> = spotify_url(query)
        .as_str()
        .encode_utf16()
        .chain([0])
        .collect();
    let open: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    let result = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            open.as_ptr(),
            url.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err("Spotify Web tidak dapat dibuka. Periksa browser bawaan Windows.".into())
    }
}

struct PlayerWindow<'a> {
    app: &'a str,
    title: String,
    handle: HWND,
}

fn player_caption_matches(caption: &str, source: &str, title: &str) -> bool {
    caption.contains("spotify")
        || (source == "Spotify" && !title.is_empty() && caption.contains(title))
}

unsafe extern "system" fn find_player(handle: HWND, context: LPARAM) -> i32 {
    let player = &mut *(context as *mut PlayerWindow<'_>);
    if IsWindowVisible(handle) == 0 {
        return 1;
    }
    let mut caption = [0u16; 512];
    let length = GetWindowTextW(handle, caption.as_mut_ptr(), caption.len() as i32);
    if length <= 0
        || !player_caption_matches(
            &String::from_utf16_lossy(&caption[..length as usize]).to_lowercase(),
            player.app,
            &player.title,
        )
    {
        return 1;
    }
    let mut process_id = 0;
    GetWindowThreadProcessId(handle, &mut process_id);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
    if process.is_null() {
        return 1;
    }
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    let read = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
    CloseHandle(process);
    if read != 0 {
        let path = String::from_utf16_lossy(&path[..length as usize]);
        if path.rsplit('\\').next().and_then(source_label) == Some(player.app) {
            player.handle = handle;
            return 0;
        }
    }
    1
}

pub(super) fn focus_player(app: &str, title: &str) -> bool {
    let mut player = PlayerWindow {
        app,
        title: title.trim().to_lowercase(),
        handle: ptr::null_mut(),
    };
    unsafe {
        // The callback only uses this stack value during the synchronous enumeration.
        EnumWindows(
            Some(find_player),
            (&mut player as *mut PlayerWindow<'_>) as LPARAM,
        );
        if player.handle.is_null() {
            return false;
        }
        if IsIconic(player.handle) != 0 {
            ShowWindowAsync(player.handle, SW_RESTORE);
        }
        SetForegroundWindow(player.handle) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_encodes_the_query_without_changing_the_host() {
        assert_eq!(spotify_url(None).as_str(), "https://open.spotify.com/");
        let url = spotify_url(Some(" musik/a?b#c "));
        assert_eq!(url.host_str(), Some("open.spotify.com"));
        assert_eq!(url.path(), "/search/musik%2Fa%3Fb%23c");
        assert_eq!(url.query(), None);
        assert_eq!(url.fragment(), None);
    }

    #[test]
    fn browser_window_must_identify_spotify_and_native_window_can_use_track_title() {
        assert!(player_caption_matches(
            "spotify – microsoft edge",
            "Microsoft Edge",
            "lagu"
        ));
        assert!(!player_caption_matches(
            "lagu - microsoft edge",
            "Microsoft Edge",
            "lagu"
        ));
        assert!(player_caption_matches("lagu – artis", "Spotify", "lagu"));
        assert!(!player_caption_matches("dokumen", "Spotify", ""));
    }
}
