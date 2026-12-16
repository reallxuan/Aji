//! Three ways to get a picture of the board's window (board sync design, section 2).

use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC,
    HGDIOBJ, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};
use windows::core::Interface;

use super::{GameWindow, Scaling, handle};
use crate::Picture;
use crate::recording::{Method, WindowState};

/// `PW_RENDERFULLCONTENT`: also what a window draws with the graphics card. The `windows` crate
/// has no name for it.
const FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
/// How long to wait for Windows Graphics Capture's first picture.
const FIRST_FRAME: Duration = Duration::from_millis(1000);

/// Takes pictures of one window's board.
pub struct Capturer {
    window: GameWindow,
    /// Windows Graphics Capture runs from its first use on, since starting it shows a border.
    session: Option<Session>,
}

impl Capturer {
    pub fn new(window: GameWindow) -> Capturer {
        Capturer {
            window,
            session: None,
        }
    }

    /// A picture of the board alone. The error says why there is none; a picture of one flat
    /// colour means that the method does not work for this window.
    pub fn capture(&mut self, method: Method) -> Result<Picture, String> {
        if self.window.state() == WindowState::Gone {
            self.session = None;
            return Err("the window is gone".into());
        }
        match method {
            Method::Surface => surface(handle(self.window.board)),
            Method::PrintWindow => print_window(&self.window),
            Method::GraphicsCapture => self.graphics_capture(),
        }
    }

    /// A frame can come late: one taken while the window was minimised may arrive after it is
    /// back, and a window that does not change sends none newer. A new session starts with a frame
    /// of the window as it is, so a stale frame of a window in sight costs one restart.
    fn graphics_capture(&mut self) -> Result<Picture, String> {
        match self.graphics_capture_once() {
            Err(Stale::Yes(_)) if self.window.state() == WindowState::Normal => {
                self.session = None;
                self.graphics_capture_once().map_err(Stale::into_message)
            }
            other => other.map_err(Stale::into_message),
        }
    }

    fn graphics_capture_once(&mut self) -> Result<Picture, Stale> {
        let outer = handle(self.window.outer);
        if self.session.is_none() {
            let started = Session::start(outer).map_err(|e| Stale::No(e.to_string()))?;
            self.session = Some(started);
        }
        let session = self.session.as_mut().expect("started above");
        match session.frame() {
            Ok(fresh) => {
                // A window that does not change gives no new frame. A minimised one gives none
                // either, and its old frame must not pass for a new one.
                if !fresh && self.window.state() == WindowState::Minimised {
                    return Err(Stale::No("no new picture while minimised".into()));
                }
            }
            Err(e) => {
                self.session = None;
                return Err(Stale::No(e.to_string()));
            }
        }
        let whole = session
            .last
            .as_ref()
            .ok_or_else(|| Stale::No("Windows Graphics Capture gave no picture".into()))?;
        // The picture is in the screen's pixels and starts at the window's visible edge.
        let _scaling = Scaling::screen();
        let mut frame = RECT::default();
        // SAFETY: `frame` is as large as the call is told and outlives it.
        unsafe {
            DwmGetWindowAttribute(
                outer,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut frame).cast(),
                size_of::<RECT>() as u32,
            )
        }
        .map_err(|e| Stale::No(e.to_string()))?;
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        if (whole.width() as i32 - width).abs() > 2 || (whole.height() as i32 - height).abs() > 2 {
            return Err(Stale::Yes(format!(
                "the newest picture is {}x{}, the window {width}x{height}",
                whole.width(),
                whole.height()
            )));
        }
        cut(whole, handle(self.window.board), frame).map_err(Stale::No)
    }
}

/// Why Windows Graphics Capture gave no board, and whether a new session may help.
enum Stale {
    /// The newest frame is not the window's size: it was taken before the window last changed.
    Yes(String),
    No(String),
}

impl Stale {
    fn into_message(self) -> String {
        match self {
            Stale::Yes(message) | Stale::No(message) => message,
        }
    }
}

/// The board's part of a picture of its whole window, which starts at `frame`'s corner.
fn cut(whole: &Picture, board: HWND, frame: RECT) -> Result<Picture, String> {
    let mut corner = POINT::default();
    let mut rect = RECT::default();
    // SAFETY: both outlive the calls.
    unsafe {
        GetClientRect(board, &mut rect).map_err(|e| e.to_string())?;
        if !ClientToScreen(board, &mut corner).as_bool() {
            return Err("the board has no place on the screen".into());
        }
    }
    let place = |v: i32| u32::try_from(v).map_err(|_| "the board is outside its window");
    let (x, y) = (place(corner.x - frame.left)?, place(corner.y - frame.top)?);
    let (width, height) = (place(rect.right)?, place(rect.bottom)?);
    whole
        .crop(x, y, width, height)
        .ok_or_else(|| "the board is outside its window".into())
}

/// Memory Windows can draw into and Aji can read.
struct Sheet {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *const u8,
    width: u32,
    height: u32,
}

impl Sheet {
    fn new(width: u32, height: u32) -> Result<Sheet, String> {
        let side = |v: u32| i32::try_from(v).map_err(|_| "the window is too large");
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side(width)?,
                // Negative: the first row is the top one.
                biHeight: -side(height)?,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `info` outlives the call and describes the bitmap; what is made here is
        // released once, on failure or by `drop`.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err("Windows gave no drawing surface".into());
            }
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) if !bits.is_null() => bitmap,
                other => {
                    let _ = DeleteDC(dc);
                    return Err(format!("Windows gave no bitmap: {:?}", other.err()));
                }
            };
            Ok(Sheet {
                dc,
                bitmap,
                before: SelectObject(dc, bitmap.into()),
                bits: bits.cast(),
                width,
                height,
            })
        }
    }

    fn picture(&self) -> Result<Picture, String> {
        let length = self.width as usize * self.height as usize * 4;
        // SAFETY: a 32-bit bitmap has exactly four bytes a pixel and no gaps between rows, and
        // `GdiFlush` finishes all drawing into it first.
        let bytes = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, length)
        };
        Picture::from_bgrx(self.width, self.height, bytes).ok_or_else(|| "an empty picture".into())
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: all three were made in `new` and are released once.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Copies what Windows keeps of the board's own window, covered or not.
fn surface(board: HWND) -> Result<Picture, String> {
    let _scaling = Scaling::own(board);
    let mut rect = RECT::default();
    // SAFETY: `rect` outlives the call.
    unsafe { GetClientRect(board, &mut rect) }.map_err(|e| e.to_string())?;
    let sheet = Sheet::new(rect.right.max(0) as u32, rect.bottom.max(0) as u32)?;
    // SAFETY: the window's surface is released once, after the copy.
    unsafe {
        let window = GetDC(Some(board));
        if window.is_invalid() {
            return Err("the board has no surface".into());
        }
        let copied = BitBlt(
            sheet.dc,
            0,
            0,
            rect.right,
            rect.bottom,
            Some(window),
            0,
            0,
            SRCCOPY,
        );
        ReleaseDC(Some(board), window);
        copied.map_err(|e| e.to_string())?;
    }
    sheet.picture()
}

/// Asks the window to draw itself, and cuts out the board.
fn print_window(window: &GameWindow) -> Result<Picture, String> {
    let outer = handle(window.outer);
    let _scaling = Scaling::own(outer);
    let mut frame = RECT::default();
    // SAFETY: `frame` outlives the call.
    unsafe { GetWindowRect(outer, &mut frame) }.map_err(|e| e.to_string())?;
    let side = |v: i32| u32::try_from(v).unwrap_or(0);
    let sheet = Sheet::new(
        side(frame.right - frame.left),
        side(frame.bottom - frame.top),
    )?;
    // SAFETY: the sheet is as large as the window.
    if !unsafe { PrintWindow(outer, sheet.dc, FULL_CONTENT) }.as_bool() {
        return Err("the window did not draw itself".into());
    }
    cut(&sheet.picture()?, handle(window.board), frame)
}

/// Windows Graphics Capture of one window.
struct Session {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    direct: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    /// The whole window, as last seen.
    last: Option<Picture>,
}

impl Session {
    fn start(window: HWND) -> windows::core::Result<Session> {
        let (device, context) = graphics_device()?;
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: `dxgi` is a live device.
        let direct: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()?;
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: a stale handle gives an error.
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(window) }?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &direct,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        // Frames are fetched when wanted. Without a handler some versions of Windows send none.
        pool.FrameArrived(&TypedEventHandler::new(|_, _| Ok(())))?;
        let session = pool.CreateCaptureSession(&item)?;
        // Both are missing from older versions of Windows, which is fine.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Session {
            device,
            context,
            direct,
            pool,
            session,
            size,
            last: None,
        })
    }

    /// Takes the newest frame, if one came since the last call. Returns whether it did.
    fn frame(&mut self) -> windows::core::Result<bool> {
        let deadline = Instant::now() + FIRST_FRAME;
        let mut fresh = false;
        loop {
            // No frame yet is an error with an empty code.
            if let Ok(frame) = self.pool.TryGetNextFrame() {
                let size = frame.ContentSize()?;
                let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                // SAFETY: the frame's surface is a texture of `self.device`.
                let texture: ID3D11Texture2D = unsafe { access.GetInterface() }?;
                self.last = self.read(&texture, size)?;
                fresh = true;
                frame.Close()?;
                if (size.Width, size.Height) != (self.size.Width, self.size.Height) {
                    self.size = size;
                    self.pool.Recreate(
                        &self.direct,
                        DirectXPixelFormat::B8G8R8A8UIntNormalized,
                        2,
                        size,
                    )?;
                }
                continue;
            }
            if fresh || self.last.is_some() || Instant::now() > deadline {
                return Ok(fresh);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Copies a texture's part that holds the window.
    fn read(
        &self,
        texture: &ID3D11Texture2D,
        size: SizeInt32,
    ) -> windows::core::Result<Option<Picture>> {
        let mut shape = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `shape` outlives the call.
        unsafe { texture.GetDesc(&mut shape) };
        let width = shape.Width.min(size.Width.max(0) as u32);
        let height = shape.Height.min(size.Height.max(0) as u32);
        let readable = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
            ..shape
        };
        let mut copy: Option<ID3D11Texture2D> = None;
        // SAFETY: the copy has the texture's shape; between `Map` and `Unmap` its memory holds
        // `RowPitch` bytes for each of its rows, and `width` is not more than its width.
        unsafe {
            self.device
                .CreateTexture2D(&readable, None, Some(&mut copy))?;
            let copy = copy.expect("made above");
            self.context.CopyResource(&copy, texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let mut bytes = Vec::with_capacity(width as usize * height as usize * 4);
            for row in 0..height as usize {
                let start = mapped
                    .pData
                    .cast::<u8>()
                    .add(row * mapped.RowPitch as usize);
                bytes.extend_from_slice(std::slice::from_raw_parts(start, width as usize * 4));
            }
            self.context.Unmap(&copy, 0);
            Ok(Picture::from_bgrx(width, height, &bytes))
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// The graphics card, or Windows' software one where there is none.
fn graphics_device() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let make = |kind| {
        let (mut device, mut context) = (None, None);
        // SAFETY: the two results outlive the call.
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }?;
        Ok((device.expect("made above"), context.expect("made above")))
    };
    make(D3D_DRIVER_TYPE_HARDWARE).or_else(|_: windows::core::Error| make(D3D_DRIVER_TYPE_WARP))
}
