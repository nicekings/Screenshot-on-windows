//! Chụp màn hình ảo (mọi màn hình ghép lại) và liệt kê màn hình, cửa sổ.
use crate::geom::*;
use crate::gfx::Frame;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

pub struct Monitor {
    pub area: Rect,
    pub scale: f32,
}

pub struct Window {
    pub area: Rect,
    pub hwnd: HWND,
    /// Taskbar hoặc nền desktop: bấm chọn được nhưng không tính là "cửa sổ đang mở".
    pub shell: bool,
}

/// Mọi toạ độ đều tính từ góc trên trái của màn hình ảo.
pub struct Shot {
    pub origin: Pt,
    pub image: Frame,
    pub monitors: Vec<Monitor>,
    /// Theo thứ tự từ trên xuống dưới.
    pub windows: Vec<Window>,
    pub foreground: HWND,
}

fn from_win(r: RECT, o: Pt) -> Rect {
    rect(r.left - o.x, r.top - o.y, r.right - o.x, r.bottom - o.y)
}

pub fn take() -> Option<Shot> {
    unsafe {
        let origin = pt(
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        let (w, h) = (
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let image = Frame::new(w, h)?;
        let screen = GetDC(null_mut());
        // CAPTUREBLT để lấy cả các cửa sổ trong suốt (tooltip, menu có đổ bóng).
        let rop = SRCCOPY | CAPTUREBLT;
        let ok = BitBlt(image.dc, 0, 0, w, h, screen, origin.x, origin.y, rop);
        ReleaseDC(null_mut(), screen);
        if ok == 0 {
            return None;
        }

        let mut monitors: (Pt, Vec<Monitor>) = (origin, Vec::new());
        EnumDisplayMonitors(
            null_mut(),
            std::ptr::null(),
            Some(on_monitor),
            &mut monitors as *mut _ as LPARAM,
        );
        let mut monitors = monitors.1;
        if monitors.is_empty() {
            monitors.push(Monitor {
                area: image.area(),
                scale: 1.0,
            });
        }

        let mut windows: (Pt, Vec<Window>) = (origin, Vec::new());
        EnumWindows(Some(on_window), &mut windows as *mut _ as LPARAM);
        let mut windows = windows.1;
        for win in &mut windows {
            win.area = win.area.intersect(image.area());
        }
        windows.retain(|w| !w.area.is_empty());
        Some(Shot {
            origin,
            image,
            monitors,
            windows,
            foreground: GetForegroundWindow(),
        })
    }
}

unsafe extern "system" fn on_monitor(m: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> BOOL {
    unsafe {
        let (origin, list) = &mut *(data as *mut (Pt, Vec<Monitor>));
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        list.push(Monitor {
            area: from_win(*r, *origin),
            scale: dx.max(96) as f32 / 96.0,
        });
    }
    1
}

unsafe extern "system" fn on_window(hwnd: HWND, data: LPARAM) -> BOOL {
    unsafe {
        let (origin, list) = &mut *(data as *mut (Pt, Vec<Window>));
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let click_through = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0;
        if IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || pid == GetCurrentProcessId()
            || click_through
        {
            return 1;
        }
        // Cửa sổ "cloaked" (ứng dụng UWP ngủ, desktop ảo khác) vẫn báo là đang hiện.
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as _, 4);
        if cloaked != 0 {
            return 1;
        }
        // Khung DWM không tính bóng đổ vô hình quanh cửa sổ như GetWindowRect.
        let mut r = RECT::default();
        let size = size_of::<RECT>() as u32;
        let attr = DWMWA_EXTENDED_FRAME_BOUNDS as u32;
        if DwmGetWindowAttribute(hwnd, attr, &mut r as *mut _ as _, size) != 0 {
            GetWindowRect(hwnd, &mut r);
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        let shell = matches!(
            String::from_utf16_lossy(&class[..n]).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW"
        );
        list.push(Window {
            area: from_win(r, *origin),
            hwnd,
            shell,
        });
    }
    1
}
