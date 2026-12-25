//! Ảnh ghim: cửa sổ nhỏ luôn nổi trên các cửa sổ khác.
use crate::geom::*;
use crate::gfx::wide;
use crate::lang::tr;
use crate::output::Image;
use crate::overlay::report;
use std::cell::Cell;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ChupManHinhPin";
const BORDER: i32 = 1;

const COPY: i32 = 1;
const SAVE: i32 = 2;
const ACTUAL: i32 = 3;
const CLOSE: i32 = 4;

struct Pin {
    img: Image,
    /// Phần trăm so với kích thước gốc.
    zoom: Cell<i32>,
}

pub fn register() {
    let class = wide(CLASS);
    unsafe {
        let wc = WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()) as _,
            hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
}

/// Ghim ảnh ngay tại chỗ vừa chụp (`at` là toạ độ màn hình).
pub fn open(img: Image, at: Pt) {
    let (class, title) = (wide(CLASS), wide(tr("Ảnh ghim", "Pinned image")));
    let (w, h) = (img.w + 2 * BORDER, img.h + 2 * BORDER);
    let pin = Rc::new(Pin {
        img,
        zoom: Cell::new(100),
    });
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            at.x - BORDER,
            at.y - BORDER,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()) as _,
            null(),
        );
        if hwnd.is_null() {
            return report(
                null_mut(),
                Err(tr("Không ghim được ảnh.", "Could not pin the image.").into()),
            );
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(pin) as isize);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

/// Mượn thêm một tham chiếu: menu và hộp thoại lưu chạy vòng lặp thông điệp riêng,
/// trong lúc đó cửa sổ có thể đã bị đóng.
unsafe fn state(hwnd: HWND) -> Option<Rc<Pin>> {
    unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Pin;
        (!p.is_null()).then(|| {
            Rc::increment_strong_count(p);
            Rc::from_raw(p)
        })
    }
}

fn point(lp: LPARAM) -> Pt {
    pt(lp as i16 as i32, (lp >> 16) as i16 as i32)
}

/// Phóng quanh con trỏ để điểm đang nhìn đứng yên.
unsafe fn set_zoom(hwnd: HWND, pin: &Pin, percent: i32, around: Pt) {
    let percent = percent.clamp(20, 400);
    if percent == pin.zoom.replace(percent) {
        return;
    }
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r);
        let w = (pin.img.w * percent / 100).max(8) + 2 * BORDER;
        let h = (pin.img.h * percent / 100).max(8) + 2 * BORDER;
        let x = around.x - (around.x - r.left) * w / (r.right - r.left).max(1);
        let y = around.y - (around.y - r.top) * h / (r.bottom - r.top).max(1);
        SetWindowPos(hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

unsafe fn paint(hwnd: HWND, pin: &Pin) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r);
        let inner = rect(r.left, r.top, r.right, r.bottom).inflate(-BORDER);
        pin.img.draw(dc, inner);
        let brush = CreateSolidBrush(0x00E5_881E); // COLORREF là BGR
        FrameRect(dc, &r, brush);
        DeleteObject(brush as _);
        EndPaint(hwnd, &ps);
    }
}

unsafe fn command(hwnd: HWND, pin: &Pin, id: i32, at: Pt) {
    match id {
        COPY => report(null_mut(), pin.img.copy(hwnd)),
        SAVE => {
            if let Some(path) = crate::app::ask_save_path(hwnd) {
                report(null_mut(), pin.img.save(&path));
            }
        }
        ACTUAL => unsafe { set_zoom(hwnd, pin, 100, at) },
        CLOSE => unsafe {
            DestroyWindow(hwnd);
        },
        _ => {}
    }
}

unsafe fn menu(hwnd: HWND, pin: &Pin, at: Pt) {
    unsafe {
        let m = CreatePopupMenu();
        for (id, text) in [
            (COPY, tr("Sao chép\tCtrl+C", "Copy\tCtrl+C")),
            (SAVE, tr("Lưu thành tệp…\tCtrl+S", "Save to file…\tCtrl+S")),
            (ACTUAL, tr("Kích thước gốc\t0", "Actual size\t0")),
            (CLOSE, tr("Đóng\tEsc", "Close\tEsc")),
        ] {
            AppendMenuW(m, MF_STRING, id as usize, wide(text).as_ptr());
        }
        SetForegroundWindow(hwnd);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let id = TrackPopupMenu(m, flags, at.x, at.y, 0, hwnd, null());
        DestroyMenu(m);
        command(hwnd, pin, id, at);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(pin) = state(hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_ERASEBKGND => return 1,
            WM_PAINT => paint(hwnd, &pin),
            // Coi cả ảnh là thanh tiêu đề: Windows tự lo việc kéo cửa sổ.
            WM_NCHITTEST => return HTCAPTION as LRESULT,
            WM_SETCURSOR => {
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                return 1;
            }
            WM_NCLBUTTONDBLCLK => command(hwnd, &pin, CLOSE, point(lp)),
            // Để mặc định xử lý thì Windows giữ luôn sự kiện nhả chuột, menu không hiện được.
            WM_NCRBUTTONDOWN => {}
            WM_NCRBUTTONUP => menu(hwnd, &pin, point(lp)),
            WM_MOUSEWHEEL => {
                let step = if (wp >> 16) as i16 > 0 { 10 } else { -10 };
                set_zoom(hwnd, &pin, pin.zoom.get() + step, point(lp));
            }
            WM_KEYDOWN => {
                let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                let mut r = RECT::default();
                GetWindowRect(hwnd, &mut r);
                let id = match wp as VIRTUAL_KEY {
                    VK_ESCAPE | VK_DELETE => CLOSE,
                    VK_C if ctrl => COPY,
                    VK_S if ctrl => SAVE,
                    VK_0 => ACTUAL,
                    _ => 0,
                };
                command(hwnd, &pin, id, pt(r.left, r.top));
            }
            WM_NCDESTROY => {
                let raw = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *const Pin;
                drop(Rc::from_raw(raw));
                return DefWindowProcW(hwnd, msg, wp, lp);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    0
}

fn find(after: HWND) -> HWND {
    unsafe { FindWindowExW(null_mut(), after, wide(CLASS).as_ptr(), null()) }
}

pub fn any() -> bool {
    !find(null_mut()).is_null()
}

pub fn close_all() {
    loop {
        let hwnd = find(null_mut());
        if hwnd.is_null() || unsafe { DestroyWindow(hwnd) } == 0 {
            break;
        }
    }
}
