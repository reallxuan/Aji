//! A Go client's game window on Windows: finding it, reading its title, and taking pictures of
//! its board.
//!
//! Nothing here sends the client a click or a key. [`GameWindow::keep_behind`],
//! [`GameWindow::move_off_screen`] and [`GameWindow::restore`] move its window, and are only for
//! when the user asked for that.

mod capture;

use std::path::Path;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GA_PARENT, GA_ROOT, GetAncestor, GetClassNameW, GetClientRect,
    GetSystemMetrics, GetWindowPlacement, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    HWND_BOTTOM, IsIconic, IsWindow, IsWindowVisible, SM_CXVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPlacement, SetWindowPos, ShowWindowAsync,
    WINDOWPLACEMENT,
};
use windows::core::{BOOL, PWSTR};

use crate::recording::WindowState;
use crate::title;

pub use capture::Capturer;

/// How to know a client's board.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    /// Part of the program's file name, in lower case.
    pub process: &'a str,
    /// The board window's class.
    pub class: &'a str,
    /// The board window's own title, which no user sees.
    pub board_title: &'a str,
}

/// The Fox client (board sync design, "How LizzieYzy does it").
pub const FOX: Target<'static> = Target {
    process: "foxwq",
    class: "#32770",
    board_title: "CChessboardPanel",
};

/// A window with a board in it. The numbers are Windows' handles, kept as numbers so that they
/// can go to another thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameWindow {
    board: isize,
    /// The window the user sees, which holds the board.
    outer: isize,
}

/// Where a window was, to put it back: its placement, and its place on the screen, which the
/// placement of a maximised window does not follow when it moves.
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    place: WINDOWPLACEMENT,
    frame: RECT,
}

impl PartialEq for Placement {
    fn eq(&self, other: &Placement) -> bool {
        self.place.rcNormalPosition == other.place.rcNormalPosition
            && self.place.showCmd == other.place.showCmd
            && self.frame == other.frame
    }
}

fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

/// Finds every board of the client, in minimised windows too.
pub fn find(target: &Target<'_>) -> Vec<GameWindow> {
    let mut found = Vec::new();
    for outer in top_windows() {
        if !program(outer).is_some_and(|name| name.contains(target.process)) {
            continue;
        }
        for window in std::iter::once(outer).chain(children(outer)) {
            // SAFETY: the call only asks; a stale handle answers false.
            let visible = unsafe { IsWindowVisible(window) }.as_bool();
            if visible && class(window) == target.class && text(window) == target.board_title {
                found.push(GameWindow {
                    board: window.0 as isize,
                    outer: outer.0 as isize,
                });
            }
        }
    }
    found
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is the vector `top_windows` or `children` passed, which outlives the call.
    unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

fn top_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: `collect` only pushes to `list`, which lives until the call returns. An error
    // leaves the windows found so far.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut list as isize)) };
    list
}

fn children(parent: HWND) -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: as in `top_windows`. The return value has no meaning.
    let _ =
        unsafe { EnumChildWindows(Some(parent), Some(collect), LPARAM(&raw mut list as isize)) };
    list
}

/// The file name of the program that owns the window, in lower case.
fn program(window: HWND) -> Option<String> {
    let mut id = 0;
    let mut name = [0u16; 1024];
    let mut length = name.len() as u32;
    // SAFETY: the buffers outlive the calls and `length` is the buffer's; the process handle is
    // closed exactly once.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let asked = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        asked.ok()?;
    }
    let path = String::from_utf16_lossy(&name[..length as usize]);
    let file = Path::new(&path).file_name()?;
    Some(file.to_string_lossy().to_lowercase())
}

fn class(window: HWND) -> String {
    let mut name = [0u16; 256];
    // SAFETY: the call writes at most the buffer's length.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length.max(0) as usize])
}

fn text(window: HWND) -> String {
    let mut title = [0u16; 512];
    // SAFETY: as in `class`. For another program's window this reads the title Windows keeps and
    // does not wait for the program.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    String::from_utf16_lossy(&title[..length.max(0) as usize])
}

/// Makes this thread measure in a window's own pixels until it is dropped. Windows stretches a
/// window that does not handle display scaling, and reports its stretched size to one that does.
struct Scaling(DPI_AWARENESS_CONTEXT);

impl Scaling {
    /// The window's own pixels, as it draws them.
    fn own(window: HWND) -> Scaling {
        // SAFETY: both calls take plain values; a stale handle gives an invalid context, which
        // the second call refuses without a change.
        Scaling(unsafe { SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(window)) })
    }

    /// The screen's real pixels.
    fn screen() -> Scaling {
        // SAFETY: the context is one of Windows' constants.
        Scaling(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for Scaling {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: the context is the one this thread had before.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

impl GameWindow {
    /// The title of the window around the board that names its game: the nearest one that does,
    /// so a second game window is never mixed in. Else the title the user sees.
    /// A name for the window that stays the same while it lives: its board window's handle.
    pub fn id(&self) -> String {
        self.board.to_string()
    }

    pub fn title(&self) -> String {
        let mut window = handle(self.board);
        loop {
            // SAFETY: the call only asks.
            window = unsafe { GetAncestor(window, GA_PARENT) };
            if window.is_invalid() {
                return text(handle(self.outer));
            }
            let title = text(window);
            if title::parse(&title).is_some() {
                return title;
            }
        }
    }

    pub fn state(&self) -> WindowState {
        // SAFETY: the calls only ask, and answer false for a window that is gone.
        unsafe {
            let outer = handle(self.outer);
            let board = handle(self.board);
            // Windows reuses handles, so the board must still belong to the same window.
            if !IsWindow(Some(board)).as_bool() || GetAncestor(board, GA_ROOT) != outer {
                WindowState::Gone
            } else if IsIconic(outer).as_bool() {
                WindowState::Minimised
            } else {
                WindowState::Normal
            }
        }
    }

    /// The board's width and height in the window's own pixels.
    pub fn size(&self) -> Result<(u32, u32), String> {
        let board = handle(self.board);
        let _scaling = Scaling::own(board);
        let mut rect = RECT::default();
        // SAFETY: `rect` outlives the call.
        unsafe { GetClientRect(board, &mut rect) }.map_err(|e| e.to_string())?;
        match (u32::try_from(rect.right), u32::try_from(rect.bottom)) {
            (Ok(width), Ok(height)) if width > 0 && height > 0 => Ok((width, height)),
            _ => Err("the board has no size".into()),
        }
    }

    pub fn placement(&self) -> Result<Placement, String> {
        let _scaling = Scaling::screen();
        let mut placement = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        let mut frame = RECT::default();
        // SAFETY: `placement` has its length set, and both outlive the calls.
        unsafe {
            GetWindowPlacement(handle(self.outer), &mut placement).map_err(|e| e.to_string())?;
            GetWindowRect(handle(self.outer), &mut frame).map_err(|e| e.to_string())?;
        }
        Ok(Placement {
            place: placement,
            frame,
        })
    }

    /// Shows a minimised window again, behind every other window and without giving it focus.
    pub fn keep_behind(&self) -> Result<(), String> {
        let outer = handle(self.outer);
        if self.state() == WindowState::Minimised {
            // SAFETY: the call posts a request; it does not wait for the program.
            let _ = unsafe { ShowWindowAsync(outer, SW_SHOWNOACTIVATE) };
            let deadline = Instant::now() + Duration::from_secs(2);
            while self.state() == WindowState::Minimised {
                if Instant::now() > deadline {
                    return Err("the window stayed minimised".into());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        // SAFETY: plain values; the flags keep the size, the place and the focus.
        unsafe {
            SetWindowPos(
                outer,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        }
        .map_err(|e| e.to_string())
    }

    /// Moves the window to the right of every screen. Keep its [`Placement`] to bring it back.
    pub fn move_off_screen(&self) -> Result<(), String> {
        let _scaling = Scaling::screen();
        // SAFETY: plain values; the flags keep the size, the order and the focus.
        unsafe {
            let beyond = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
            SetWindowPos(
                handle(self.outer),
                None,
                beyond + 50,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .map_err(|e| e.to_string())
    }

    /// Puts the window back where it was, without giving it focus.
    pub fn restore(&self, placement: &Placement) -> Result<(), String> {
        let _scaling = Scaling::screen();
        let mut back = placement.place;
        // The usual commands would bring the window to the front.
        if back.showCmd == SW_SHOWMINIMIZED.0 as u32 {
            back.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
        } else if back.showCmd == SW_SHOWNORMAL.0 as u32 {
            back.showCmd = SW_SHOWNOACTIVATE.0 as u32;
        }
        // SAFETY: `back` came from `GetWindowPlacement`, with its length set.
        unsafe { SetWindowPlacement(handle(self.outer), &back) }.map_err(|e| e.to_string())?;
        if back.showCmd == SW_SHOWMINNOACTIVE.0 as u32 {
            return Ok(());
        }
        // A maximised window that was moved still has its placement, so the line above leaves it
        // where it is. A window shown normally is already back, and this does not move it.
        let RECT { left, top, .. } = placement.frame;
        // SAFETY: plain values; the flags keep the size, the order and the focus.
        unsafe {
            SetWindowPos(
                handle(self.outer),
                None,
                left,
                top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .map_err(|e| e.to_string())
    }
}
