//! A stand-in for a Go client on a real Windows desktop: found, read while covered, put behind
//! and put back. One test, since all of it shares the one desktop.
#![cfg(windows)]

mod common;

use std::sync::OnceLock;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use aji_sync::recording::{Method, WindowState};
use aji_sync::title::{FoxTitle, GameState, parse};
use aji_sync::windows::{Capturer, GameWindow, Target, find};
use aji_sync::{Picture, read_board};
use common::{Look, SAMSUNG_58_LAST, draw, samsung};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CreateSolidBrush, DIB_RGB_COLORS, EndPaint,
    PAINTSTRUCT, SRCCOPY, StretchDIBits, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW,
    GetWindowRect, IsZoomed, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_MAXIMIZE,
    SW_MINIMIZE, SW_SHOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
    SetWindowPos, ShowWindowAsync, TranslateMessage, WM_CLOSE, WM_DESTROY, WM_PAINT, WNDCLASSW,
    WS_CHILD, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};
use windows::core::{HSTRING, w};

const TITLE: &str = "> [高级房1] > 43581号对弈房 观战中[第58手] - 升降级";

/// The test program is its own client.
const CLIENT: Target<'static> = Target {
    process: "windows_access",
    class: "AjiTestBoard",
    board_title: "CChessboardPanel",
};

/// What the board window paints.
static BOARD: OnceLock<Picture> = OnceLock::new();

unsafe extern "system" fn board_proc(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
) -> LRESULT {
    if message != WM_PAINT {
        // SAFETY: the arguments are passed on as they came.
        return unsafe { DefWindowProcW(window, message, wide, long) };
    }
    let picture = BOARD.get().expect("drawn before the window opens");
    let (width, height) = (picture.width(), picture.height());
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let [r, g, b] = picture.pixel(x, y);
            bytes.extend_from_slice(&[b, g, r, 0]);
        }
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let (w, h) = (width as i32, height as i32);
    let mut paint = PAINTSTRUCT::default();
    // SAFETY: `info` describes `bytes`, and both outlive the calls.
    unsafe {
        let dc = BeginPaint(window, &mut paint);
        let bits = Some(bytes.as_ptr().cast());
        StretchDIBits(
            dc,
            0,
            0,
            w,
            h,
            0,
            0,
            w,
            h,
            bits,
            &info,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        let _ = EndPaint(window, &paint);
    }
    LRESULT(0)
}

unsafe extern "system" fn outer_proc(
    window: HWND,
    message: u32,
    wide: WPARAM,
    long: LPARAM,
) -> LRESULT {
    // SAFETY: the arguments are passed on as they came.
    unsafe {
        if message == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(window, message, wide, long)
    }
}

/// Opens the client's window and a window that covers it, hidden at first, on a thread that
/// handles their messages. Returns both.
fn open_windows() -> (isize, isize) {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: the classes' procedures are the functions above, and every string is static or
        // outlives its call.
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
            let board_class = WNDCLASSW {
                lpfnWndProc: Some(board_proc),
                hInstance: instance,
                lpszClassName: w!("AjiTestBoard"),
                ..Default::default()
            };
            let outer_class = WNDCLASSW {
                lpfnWndProc: Some(outer_proc),
                hInstance: instance,
                lpszClassName: w!("AjiTestClient"),
                ..Default::default()
            };
            let cover_class = WNDCLASSW {
                lpfnWndProc: Some(outer_proc),
                hInstance: instance,
                hbrBackground: CreateSolidBrush(COLORREF(0x00ff_ffff)),
                lpszClassName: w!("AjiTestCover"),
                ..Default::default()
            };
            for class in [&board_class, &outer_class, &cover_class] {
                assert_ne!(RegisterClassW(class), 0);
            }
            let board = BOARD.get().unwrap();
            let (width, height) = (board.width() as i32, board.height() as i32);
            let outer = CreateWindowExW(
                Default::default(),
                w!("AjiTestClient"),
                &HSTRING::from(TITLE),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                40,
                30,
                width + 120,
                height + 100,
                None,
                None,
                Some(instance),
                None,
            )
            .unwrap();
            let inner = CreateWindowExW(
                Default::default(),
                w!("AjiTestBoard"),
                w!("CChessboardPanel"),
                WS_CHILD | WS_VISIBLE,
                20,
                10,
                width,
                height,
                Some(outer),
                None,
                Some(instance),
                None,
            )
            .unwrap();
            let _ = UpdateWindow(inner);
            let cover = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("AjiTestCover"),
                w!("Cover"),
                WS_POPUP,
                0,
                0,
                width + 300,
                height + 300,
                None,
                None,
                Some(instance),
                None,
            )
            .unwrap();
            send.send((outer.0 as isize, cover.0 as isize)).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    });
    receive.recv_timeout(Duration::from_secs(20)).unwrap()
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The board's own surface must give the position. The other two methods depend on the machine's
/// graphics, so they only must not give a wrong one, and must read again within the usual wait
/// once they have: those in `working`. A frame right after a window comes back may be blank.
/// Returns the methods that read.
fn assert_reads(capturer: &mut Capturer, when: &str, working: &[Method]) -> Vec<Method> {
    let expected = samsung(24.0, Look::Flat).expected();
    let mut surface = Err("never tried".to_owned());
    wait_for(&format!("{when}: the surface shows the board"), || {
        surface = capturer
            .capture(Method::Surface)
            .and_then(|p| read_board(&p).map_err(|e| format!("{e:?}")));
        println!("{when}, surface: {:?}", surface.as_ref().map(|_| "read"));
        surface.is_ok()
    });
    let (_, reading) = surface.unwrap();
    assert_eq!(reading.stones, expected, "{when}");
    assert_eq!(reading.last, Some(SAMSUNG_58_LAST), "{when}");
    let mut read = vec![Method::Surface];
    for method in [Method::GraphicsCapture, Method::PrintWindow] {
        let deadline = Instant::now() + Duration::from_secs(10);
        let seen = loop {
            let seen = capturer
                .capture(method)
                .and_then(|p| read_board(&p).map_err(|e| format!("{e:?}")));
            match &seen {
                Err(e) if working.contains(&method) && Instant::now() < deadline => {
                    println!("{when}, {}: {e}, again", method.name());
                    std::thread::sleep(Duration::from_millis(100));
                }
                _ => break seen,
            }
        };
        match seen {
            Err(e) => {
                println!("{when}, {}: {e}", method.name());
                assert!(!working.contains(&method), "{when}, {}: {e}", method.name());
            }
            Ok((_, reading)) => {
                println!("{when}, {}: read", method.name());
                assert_eq!(reading.stones, expected, "{when}, {}", method.name());
                read.push(method);
            }
        }
    }
    read
}

#[test]
fn a_game_window_is_found_read_and_put_back() {
    let mut scene = samsung(24.0, Look::Flat);
    scene.dots = vec![SAMSUNG_58_LAST];
    BOARD.set(draw(&scene)).unwrap();
    let (outer, cover) = open_windows();
    let handle = |window: isize| HWND(window as *mut _);

    let mut found: Vec<GameWindow> = Vec::new();
    wait_for("the window is found", || {
        found = find(&CLIENT);
        !found.is_empty()
    });
    assert_eq!(found.len(), 1);
    let window = found[0];
    assert!(
        find(&Target {
            process: "foxwq",
            ..CLIENT
        })
        .is_empty()
    );
    assert_eq!(window.title(), TITLE);
    assert_eq!(
        parse(&window.title()),
        Some(FoxTitle::Room {
            room: "43581号".into(),
            state: GameState::Watching,
            number: Some(58),
            total: None,
            result: None,
        })
    );
    assert_eq!(window.state(), WindowState::Normal);
    let picture = BOARD.get().unwrap();
    assert_eq!(window.size(), Ok((picture.width(), picture.height())));

    let mut capturer = Capturer::new(window);
    let working = assert_reads(&mut capturer, "in sight", &[]);

    // The live loop starts a line from the drawn position, with its move number and turn.
    let (sent, received) = mpsc::channel();
    let live = aji_sync::live::spawn(window, move |tracked| sent.send(tracked).is_ok());
    let started = received
        .iter()
        .take(50)
        .find(|tracked| tracked.line.is_some())
        .expect("the live loop starts a line");
    live.stop();
    assert_eq!(started.number, Some(58));
    assert_eq!(started.line.unwrap().start.setup.len(), scene.stones.len());
    let placement = window.placement().unwrap();

    // SAFETY: both windows belong to this test and stay open until the end.
    unsafe {
        let _ = ShowWindowAsync(handle(cover), SW_SHOW);
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        SetWindowPos(handle(cover), None, 0, 0, 0, 0, flags).unwrap();
        let _ = SetForegroundWindow(handle(cover));
    }
    std::thread::sleep(Duration::from_millis(500));
    assert_reads(&mut capturer, "covered", &working);

    // SAFETY: as above.
    let _ = unsafe { ShowWindowAsync(handle(outer), SW_MINIMIZE) };
    wait_for("minimised", || window.state() == WindowState::Minimised);
    assert_eq!(find(&CLIENT), [window], "a minimised window is found too");
    assert_eq!(window.title(), TITLE, "its title can still be read");
    for method in Method::ALL {
        let seen = capturer
            .capture(method)
            .map(|p| read_board(&p).map(|_| "read"));
        println!("minimised, {}: {seen:?}", method.name());
    }

    // SAFETY: the call only asks.
    let front = unsafe { GetForegroundWindow() };
    window.keep_behind().unwrap();
    assert_eq!(window.state(), WindowState::Normal);
    // SAFETY: the call only asks.
    assert_eq!(unsafe { GetForegroundWindow() }, front, "the focus stays");
    assert_reads(&mut capturer, "behind", &working);

    window.move_off_screen().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let seen = capturer
        .capture(Method::Surface)
        .map(|p| read_board(&p).map(|_| "read"));
    println!("off the screen, surface: {seen:?}");
    assert_ne!(window.placement().unwrap(), placement);
    window.restore(&placement).unwrap();
    wait_for("back in place", || window.placement().unwrap() == placement);
    assert_reads(&mut capturer, "put back", &working);

    // Fox is usually maximised, and a maximised window keeps its placement when it moves.
    // SAFETY: as above.
    let _ = unsafe { ShowWindowAsync(handle(outer), SW_MAXIMIZE) };
    // SAFETY: the calls only ask.
    wait_for("maximised", || unsafe { IsZoomed(handle(outer)) }.as_bool());
    std::thread::sleep(Duration::from_millis(300));
    let maximised = window.placement().unwrap();
    let frame = |w: isize| {
        let mut r = RECT::default();
        // SAFETY: `r` outlives the call.
        unsafe { GetWindowRect(handle(w), &mut r) }.unwrap();
        (r.left, r.top)
    };
    let corner = frame(outer);
    window.move_off_screen().unwrap();
    wait_for("maximised, moved off", || frame(outer) != corner);
    assert_ne!(window.placement().unwrap(), maximised, "the move shows");
    window.restore(&maximised).unwrap();
    wait_for("maximised, back in place", || frame(outer) == corner);
    assert!(
        // SAFETY: as above.
        unsafe { IsZoomed(handle(outer)) }.as_bool(),
        "still maximised"
    );
    assert_reads(&mut capturer, "maximised, put back", &working);

    // SAFETY: as above.
    unsafe { PostMessageW(Some(handle(outer)), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
    wait_for("gone", || window.state() == WindowState::Gone);
    assert!(capturer.capture(Method::Surface).is_err());
    assert!(window.placement().is_err());
}
