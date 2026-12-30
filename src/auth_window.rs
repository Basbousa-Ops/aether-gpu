//! On-demand native Windows WebView2 sign-in popup for YouTube (Google) & Spotify.
//!
//! Architecture benefits:
//! - ZERO WebView2 processes and ZERO extra RAM at startup or during normal playback!
//! - WebView2 COM is initialized ONLY on a dedicated Win32 thread when the user explicitly clicks
//!   "Sign in with YouTube" or "Sign in with Spotify", and is completely closed/freed as soon as
//!   sign-in succeeds or the window closes.
//! - Uses Microsoft Edge WebView2 Runtime (built into Windows 10/11) and `ICoreWebView2CookieManager`
//!   to read the user's freshly signed-in session cookies cleanly (including HttpOnly cookies) without
//!   ever touching Chrome's or Spotify Desktop's private local databases.

#[derive(Debug, Clone)]
pub struct CapturedYoutubeSession {
    pub cookie_header: String,
    pub sapisid: String,
    pub netscape_cookies_txt: String,
}

#[derive(Debug, Clone)]
pub struct CapturedSpotifySession {
    pub sp_dc: String,
}

#[cfg(windows)]
mod win_impl {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
        ICoreWebView2Cookie, ICoreWebView2Settings2, ICoreWebView2_2,
    };
    use webview2_com::{
        take_pwstr, CreateCoreWebView2ControllerCompletedHandler,
        CreateCoreWebView2EnvironmentCompletedHandler, GetCookiesCompletedHandler,
    };
    use windows::core::{Interface, BOOL, HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateSolidBrush, HBRUSH};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
        GetMessageW, GetSystemMetrics, KillTimer, LoadCursorW, PostMessageW, PostQuitMessage,
        RegisterClassW, SetForegroundWindow, SetTimer, ShowWindow, TranslateMessage, CS_HREDRAW,
        CS_VREDRAW, IDC_ARROW, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE,
        WM_DESTROY, WM_SIZE, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    use super::{CapturedSpotifySession, CapturedYoutubeSession};
    use crate::db::app_cache_dir;

    const GOOGLE_YTM_LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?service=youtube&uilel=3&passive=true&continue=https%3A%2F%2Fwww.youtube.com%2Fsignin%3Faction_handle_signin%3Dtrue%26app%3Ddesktop%26hl%3Den%26next%3Dhttps%253A%252F%252Fmusic.youtube.com%252F";
    const SPOTIFY_LOGIN_URL: &str =
        "https://accounts.spotify.com/en/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
    const DESKTOP_CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36";

    const TIMER_ID: usize = 1001;
    static WINDOW_ACTIVE: AtomicBool = AtomicBool::new(false);

    #[derive(Clone, Copy)]
    enum AuthKind {
        YouTube,
        Spotify,
    }

    enum AuthOutcome {
        YouTube(CapturedYoutubeSession),
        Spotify(CapturedSpotifySession),
    }

    thread_local! {
        static TL_CONTROLLER: RefCell<Option<ICoreWebView2Controller>> = const { RefCell::new(None) };
        static TL_WEBVIEW: RefCell<Option<ICoreWebView2>> = const { RefCell::new(None) };
        static TL_POLL: RefCell<Option<Box<dyn FnMut()>>> = const { RefCell::new(None) };
    }

    struct RawCookie {
        name: String,
        value: String,
        domain: String,
        path: String,
        is_secure: bool,
        expires: i64,
    }

    pub fn open_youtube_login_window<F>(on_done: F) -> Result<(), String>
    where
        F: FnOnce(Result<CapturedYoutubeSession, String>) + Send + 'static,
    {
        spawn_auth_window(
            AuthKind::YouTube,
            "Sign in to YouTube (Google) — Aether GPU",
            GOOGLE_YTM_LOGIN_URL,
            move |res| match res {
                Ok(AuthOutcome::YouTube(s)) => on_done(Ok(s)),
                Ok(_) => on_done(Err("Unexpected auth outcome".into())),
                Err(e) => on_done(Err(e)),
            },
        )
    }

    pub fn open_spotify_login_window<F>(on_done: F) -> Result<(), String>
    where
        F: FnOnce(Result<CapturedSpotifySession, String>) + Send + 'static,
    {
        spawn_auth_window(
            AuthKind::Spotify,
            "Sign in to Spotify — Aether GPU",
            SPOTIFY_LOGIN_URL,
            move |res| match res {
                Ok(AuthOutcome::Spotify(s)) => on_done(Ok(s)),
                Ok(_) => on_done(Err("Unexpected auth outcome".into())),
                Err(e) => on_done(Err(e)),
            },
        )
    }

    fn spawn_auth_window<F>(
        kind: AuthKind,
        title: &'static str,
        start_url: &'static str,
        on_done: F,
    ) -> Result<(), String>
    where
        F: FnOnce(Result<AuthOutcome, String>) + Send + 'static,
    {
        if WINDOW_ACTIVE
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("A sign-in window is already open".to_string());
        }

        let callback: Arc<Mutex<Option<Box<dyn FnOnce(Result<AuthOutcome, String>) + Send>>>> =
            Arc::new(Mutex::new(Some(Box::new(on_done))));

        std::thread::Builder::new()
            .name("aether-auth-webview".to_string())
            .spawn(move || {
                let res = run_webview_window(kind, title, start_url, callback.clone());
                WINDOW_ACTIVE.store(false, Ordering::SeqCst);
                // If callback hasn't fired yet (e.g. user closed window early or init error), deliver cleanly
                if let Ok(mut guard) = callback.lock() {
                    if let Some(cb) = guard.take() {
                        match res {
                            Ok(()) => cb(Err("Sign-in window closed before completing login".into())),
                            Err(e) => cb(Err(e)),
                        }
                    }
                }
            })
            .map_err(|e| {
                WINDOW_ACTIVE.store(false, Ordering::SeqCst);
                format!("Failed to start sign-in thread: {e}")
            })?;

        Ok(())
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_SIZE => {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                TL_CONTROLLER.with(|c| {
                    if let Some(ref ctrl) = *c.borrow() {
                        let _ = ctrl.SetBounds(rc);
                    }
                });
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_ID {
                    TL_POLL.with(|p| {
                        if let Some(ref mut f) = *p.borrow_mut() {
                            f();
                        }
                    });
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(Some(hwnd), TIMER_ID);
                TL_POLL.with(|p| {
                    *p.borrow_mut() = None;
                });
                TL_WEBVIEW.with(|w| {
                    *w.borrow_mut() = None;
                });
                TL_CONTROLLER.with(|c| {
                    if let Some(ctrl) = c.borrow_mut().take() {
                        let _ = ctrl.Close();
                    }
                });
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn run_webview_window(
        kind: AuthKind,
        title: &str,
        start_url: &str,
        callback: Arc<Mutex<Option<Box<dyn FnOnce(Result<AuthOutcome, String>) + Send>>>>,
    ) -> Result<(), String> {
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if hr.is_err() {
                return Err(format!("COM initialization failed: {hr:?}"));
            }
        }
        struct ComGuard;
        impl Drop for ComGuard {
            fn drop(&mut self) {
                unsafe { CoUninitialize() };
            }
        }
        let _com = ComGuard;

        let class_name = HSTRING::from("AetherGpuAuthWebViewClass");
        let title_h = HSTRING::from(title);

        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None)
                .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
            let bg_brush: HBRUSH = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x001B1111));
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: bg_brush,
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let win_w = 540;
            let win_h = 740;
            let scr_w = GetSystemMetrics(SM_CXSCREEN);
            let scr_h = GetSystemMetrics(SM_CYSCREEN);
            let pos_x = ((scr_w - win_w) / 2).max(40);
            let pos_y = ((scr_h - win_h) / 2).max(40);

            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title_h.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                pos_x,
                pos_y,
                win_w,
                win_h,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .map_err(|e| format!("Failed to create sign-in window: {e}"))?
        };

        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }

        let user_data_dir = app_cache_dir().join("auth_webview");
        let _ = std::fs::create_dir_all(&user_data_dir);
        let data_dir_h = HSTRING::from(user_data_dir.to_string_lossy().as_ref());
        let start_url_owned = start_url.to_string();
        let captured = Arc::new(AtomicBool::new(false));
        let poll_in_flight = Arc::new(AtomicBool::new(false));

        let hwnd_raw = hwnd.0 as isize;
        let cb_env = callback.clone();
        let cap_env = captured.clone();
        let inflight_env = poll_in_flight.clone();

        let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |hr, env_opt| {
                if hr.is_err() {
                    tracing::error!("[AuthWindow] WebView2 env failed: {hr:?}");
                    if let Ok(mut g) = cb_env.lock() {
                        if let Some(cb) = g.take() {
                            cb(Err(format!(
                                "Edge WebView2 Runtime could not start ({hr:?}). Make sure Microsoft Edge WebView2 Runtime is installed."
                            )));
                        }
                    }
                    unsafe {
                        let _ = PostMessageW(Some(HWND(hwnd_raw as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    return Ok(());
                }

                let Some(env) = env_opt else {
                    return Ok(());
                };

                let start_url_nav = start_url_owned.clone();
                let cb_ctrl = cb_env.clone();
                let cap_ctrl = cap_env.clone();
                let inflight_ctrl = inflight_env.clone();

                let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                    move |hr2, ctrl_opt| {
                        if hr2.is_err() {
                            tracing::error!("[AuthWindow] WebView2 controller failed: {hr2:?}");
                            return Ok(());
                        }
                        let Some(ctrl) = ctrl_opt else {
                            return Ok(());
                        };

                        let hwnd_local = HWND(hwnd_raw as *mut _);
                        unsafe {
                            let mut rc = RECT::default();
                            let _ = GetClientRect(hwnd_local, &mut rc);
                            let _ = ctrl.SetBounds(rc);
                            let _ = ctrl.SetIsVisible(true);
                        }

                        if let Ok(wv) = unsafe { ctrl.CoreWebView2() } {
                            // Standard desktop Chrome UA so Google & Spotify trust the sign-in flow
                            if let Ok(settings) = unsafe { wv.Settings() } {
                                if let Ok(settings2) = settings.cast::<ICoreWebView2Settings2>() {
                                    let ua_h = HSTRING::from(DESKTOP_CHROME_UA);
                                    let _ = unsafe { settings2.SetUserAgent(PCWSTR(ua_h.as_ptr())) };
                                }
                            }

                            let nav_h = HSTRING::from(start_url_nav.as_str());
                            let _ = unsafe { wv.Navigate(PCWSTR(nav_h.as_ptr())) };

                            // Register 1-second cookie check timer
                            let wv_poll = wv.clone();
                            let cb_poll = cb_ctrl.clone();
                            let cap_poll = cap_ctrl.clone();
                            let inflight_poll = inflight_ctrl.clone();

                            TL_WEBVIEW.with(|w| *w.borrow_mut() = Some(wv));
                            TL_CONTROLLER.with(|c| *c.borrow_mut() = Some(ctrl));
                            TL_POLL.with(|p| {
                                *p.borrow_mut() = Some(Box::new(move || {
                                    poll_cookies(
                                        &wv_poll,
                                        hwnd_raw,
                                        kind,
                                        &cb_poll,
                                        &cap_poll,
                                        &inflight_poll,
                                    );
                                }));
                            });

                            unsafe {
                                let _ = SetTimer(Some(hwnd_local), TIMER_ID, 900, None);
                            }
                        }
                        Ok(())
                    },
                ));

                unsafe {
                    let _ = env.CreateCoreWebView2Controller(
                        HWND(hwnd_raw as *mut _),
                        &ctrl_handler,
                    );
                }
                Ok(())
            },
        ));

        let create_res = unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                PCWSTR(data_dir_h.as_ptr()),
                None,
                &env_handler,
            )
        };
        if let Err(e) = create_res {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return Err(format!(
                "Failed to initialize Microsoft Edge WebView2 ({e}). Ensure Edge WebView2 Runtime is installed."
            ));
        }

        // Dedicated Win32 message loop for the sign-in window
        unsafe {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        Ok(())
    }

    fn poll_cookies(
        wv: &ICoreWebView2,
        hwnd_raw: isize,
        kind: AuthKind,
        callback: &Arc<Mutex<Option<Box<dyn FnOnce(Result<AuthOutcome, String>) + Send>>>>,
        captured: &Arc<AtomicBool>,
        in_flight: &Arc<AtomicBool>,
    ) {
        if captured.load(Ordering::SeqCst) || in_flight.swap(true, Ordering::SeqCst) {
            return;
        }

        // Verify current URL has reached the post-login destination!
        let mut src_pwstr = PWSTR::null();
        let current_url = if unsafe { wv.Source(&mut src_pwstr) }.is_ok() && !src_pwstr.is_null() {
            take_pwstr(src_pwstr)
        } else {
            in_flight.store(false, Ordering::SeqCst);
            return;
        };

        let lower = current_url.to_ascii_lowercase();
        let landed = match kind {
            AuthKind::YouTube => {
                (lower.starts_with("https://music.youtube.com")
                    || lower.starts_with("https://www.youtube.com"))
                    && !lower.contains("/signin")
                    && !lower.contains("accounts.google.com")
            }
            AuthKind::Spotify => {
                lower.starts_with("https://open.spotify.com")
                    && !lower.contains("accounts.spotify.com")
            }
        };

        if !landed {
            in_flight.store(false, Ordering::SeqCst);
            return;
        }

        let Ok(wv2) = wv.cast::<ICoreWebView2_2>() else {
            in_flight.store(false, Ordering::SeqCst);
            return;
        };
        let Ok(cm) = (unsafe { wv2.CookieManager() }) else {
            in_flight.store(false, Ordering::SeqCst);
            return;
        };

        let cb_h = callback.clone();
        let cap_h = captured.clone();
        let inf_h = in_flight.clone();

        let handler = GetCookiesCompletedHandler::create(Box::new(move |hr, list_opt| {
            inf_h.store(false, Ordering::SeqCst);
            if hr.is_err() || cap_h.load(Ordering::SeqCst) {
                return Ok(());
            }
            let Some(list) = list_opt else {
                return Ok(());
            };

            let mut count = 0u32;
            if unsafe { list.Count(&mut count) }.is_err() || count == 0 {
                return Ok(());
            }

            let mut cookies = Vec::with_capacity(count as usize);
            for i in 0..count {
                if let Ok(c) = unsafe { list.GetValueAtIndex(i) } {
                    if let Some(rc) = read_cookie(&c) {
                        cookies.push(rc);
                    }
                }
            }

            match kind {
                AuthKind::YouTube => {
                    if let Some(sess) = extract_youtube_session(&cookies) {
                        if cap_h
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok()
                        {
                            tracing::info!(
                                "[AuthWindow] Captured YouTube session ({} cookies)",
                                cookies.len()
                            );
                            if let Ok(mut g) = cb_h.lock() {
                                if let Some(cb) = g.take() {
                                    cb(Ok(AuthOutcome::YouTube(sess)));
                                }
                            }
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_CLOSE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
                AuthKind::Spotify => {
                    if let Some(sp_dc) = cookies.iter().find_map(|c| {
                        if c.name == "sp_dc"
                            && c.domain.to_ascii_lowercase().contains("spotify.com")
                            && !c.value.trim().is_empty()
                        {
                            Some(c.value.clone())
                        } else {
                            None
                        }
                    }) {
                        if cap_h
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok()
                        {
                            tracing::info!("[AuthWindow] Captured Spotify sp_dc session");
                            if let Ok(mut g) = cb_h.lock() {
                                if let Some(cb) = g.take() {
                                    cb(Ok(AuthOutcome::Spotify(CapturedSpotifySession { sp_dc })));
                                }
                            }
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(hwnd_raw as *mut _)),
                                    WM_CLOSE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
            }

            Ok(())
        }));

        // Empty/null URI returns ALL cookies in this profile across .youtube.com & .google.com!
        let _ = unsafe { cm.GetCookies(PCWSTR::null(), &handler) };
    }

    fn read_cookie(c: &ICoreWebView2Cookie) -> Option<RawCookie> {
        unsafe {
            let mut n = PWSTR::null();
            let mut v = PWSTR::null();
            let mut d = PWSTR::null();
            let mut p = PWSTR::null();
            let mut sec = BOOL(0);
            let mut exp = 0.0f64;

            c.Name(&mut n).ok()?;
            c.Value(&mut v).ok()?;
            c.Domain(&mut d).ok()?;
            c.Path(&mut p).ok()?;
            let _ = c.IsSecure(&mut sec);
            let _ = c.Expires(&mut exp);

            let name = if n.is_null() { String::new() } else { take_pwstr(n) };
            let value = if v.is_null() { String::new() } else { take_pwstr(v) };
            let domain = if d.is_null() { String::new() } else { take_pwstr(d) };
            let path = if p.is_null() { "/".to_string() } else { take_pwstr(p) };

            if name.is_empty() || value.is_empty() {
                return None;
            }
            let expires = if exp.is_finite() && exp > 0.0 {
                exp as i64
            } else {
                0
            };
            Some(RawCookie {
                name,
                value,
                domain,
                path,
                is_secure: sec.as_bool(),
                expires,
            })
        }
    }

    fn extract_youtube_session(cookies: &[RawCookie]) -> Option<CapturedYoutubeSession> {
        let mut yt_map: HashMap<String, String> = HashMap::new();
        let mut netscape_lines = Vec::new();
        netscape_lines.push("# Netscape HTTP Cookie File".to_string());
        netscape_lines.push("# Generated by Aether GPU YouTube Sign-In".to_string());

        for c in cookies {
            let dom_l = c.domain.to_ascii_lowercase();
            let is_yt = dom_l.contains("youtube.com");
            let is_google = dom_l.contains("google.com");
            if !is_yt && !is_google {
                continue;
            }

            // Netscape format: domain \t include_subdomains \t path \t secure \t expires \t name \t value
            let dom_field = if c.domain.starts_with('.') {
                c.domain.clone()
            } else {
                format!(".{}", c.domain)
            };
            let include_sub = if dom_field.starts_with('.') { "TRUE" } else { "FALSE" };
            let sec_flag = if c.is_secure { "TRUE" } else { "FALSE" };
            let path_field = if c.path.is_empty() { "/" } else { &c.path };
            netscape_lines.push(format!(
                "{dom_field}\t{include_sub}\t{path_field}\t{sec_flag}\t{}\t{}\t{}",
                c.expires, c.name, c.value
            ));

            // Prefer `.youtube.com` cookies for the Cookie header (overwrite .google.com if same key)
            if is_yt || !yt_map.contains_key(&c.name) {
                yt_map.insert(c.name.clone(), c.value.clone());
            }
        }

        let sapisid = yt_map
            .get("SAPISID")
            .or_else(|| yt_map.get("__Secure-3PAPISID"))
            .cloned()?;

        let has_session = yt_map.contains_key("SID")
            || yt_map.contains_key("__Secure-3PSID")
            || yt_map.contains_key("LOGIN_INFO");
        if !has_session {
            return None;
        }

        let mut pairs: Vec<String> = yt_map
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        pairs.sort();
        let cookie_header = pairs.join("; ");

        Some(CapturedYoutubeSession {
            cookie_header,
            sapisid,
            netscape_cookies_txt: netscape_lines.join("\n") + "\n",
        })
    }
}

#[cfg(windows)]
pub use win_impl::{open_spotify_login_window, open_youtube_login_window};

#[cfg(not(windows))]
pub fn open_youtube_login_window<F>(on_done: F) -> Result<(), String>
where
    F: FnOnce(Result<CapturedYoutubeSession, String>) + Send + 'static,
{
    on_done(Err("Native WebView2 sign-in is only supported on Windows".into()));
    Ok(())
}

#[cfg(not(windows))]
pub fn open_spotify_login_window<F>(on_done: F) -> Result<(), String>
where
    F: FnOnce(Result<CapturedSpotifySession, String>) + Send + 'static,
{
    on_done(Err("Native WebView2 sign-in is only supported on Windows".into()));
    Ok(())
}
