//! Cửa sổ phủ toàn màn hình: chọn vùng, vẽ ghi chú, xuất ảnh.
use crate::capture::{Monitor, Shot, Window};
use crate::config::Config;
use crate::geom::*;
use crate::gfx::{Frame, opaque, wide};
use crate::lang::tr;
use crate::model::*;
use crate::output::{self, Image};
use crate::render::{self, BarState};
use crate::textedit::TextEdit;
use crate::toolbar::{self, Cmd};
use std::cell::{Cell, RefCell};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::{NormalizationC, NormalizeString};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::MK_LBUTTON;
use windows_sys::Win32::UI::Input::Ime::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ChupManHinhOverlay";
const CARET_TIMER: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Region,
    FullScreen,
    ActiveWindow,
    /// Đúng vùng của lần chụp trước.
    LastArea,
}

/// Việc cần làm sau khi đã trả lại quyền mượn `Overlay`: các lệnh này tự chạy vòng lặp
/// thông điệp riêng hoặc huỷ cửa sổ, nên không được gọi khi còn đang giữ `&mut Overlay`.
#[derive(Clone, Copy, PartialEq)]
enum Act {
    None,
    Copy,
    Save,
    Pin,
    Close,
    CopyColor(u32),
}

enum Drag {
    None,
    Select {
        from: Pt,
    },
    Resize {
        handle: Handle,
        from: Rect,
    },
    MoveArea {
        from: Pt,
        area: Rect,
    },
    MoveShape {
        from: Pt,
        index: usize,
        shape: Shape,
    },
    Draw {
        from: Pt,
        shape: Shape,
    },
}

struct Edit {
    at: Pt,
    buf: TextEdit,
    /// Đang sửa chữ đã có thay vì viết mới.
    index: Option<usize>,
}

/// Một mảng giao diện trên màn hình. Khi khung hoặc nội dung (`state`) đổi thì cả chỗ
/// cũ lẫn chỗ mới cần vẽ lại; nhờ vậy rê chuột không phải vẽ lại toàn màn hình 4K.
type Patch = (Rect, u64);

/// Hàm của `app` để ghi lại màu và nét vừa dùng khi đóng overlay.
type UpdateConfig = fn(&dyn Fn(&mut Config));

struct Overlay {
    hwnd: HWND,
    origin: Pt,
    /// Vùng vừa xuất ảnh, để lần sau chụp lại.
    exported: Option<Rect>,
    original: Frame,
    dimmed: Frame,
    /// Ảnh gốc cộng các ghi chú đã hoàn tất.
    canvas: Frame,
    back: Frame,
    monitors: Vec<Monitor>,
    windows: Vec<Window>,

    area: Option<Rect>,
    drag: Drag,
    doc: Doc,
    selected: Option<usize>,
    edit: Option<Edit>,
    caret_on: bool,
    mouse: Pt,
    hover: Option<Cmd>,

    tool: Tool,
    color: usize,
    highlight: usize,
    level: usize,

    /// Tăng khi canvas đổi, và khi hình đang vẽ dở đổi.
    canvas_rev: u64,
    draft_rev: u64,
    looks: Vec<Patch>,
}

thread_local! {
    static CURRENT: RefCell<Option<Overlay>> = const { RefCell::new(None) };
    static ON_CLOSE: Cell<Option<UpdateConfig>> = const { Cell::new(None) };
}

/// Chạy `f` nếu có overlay và nó không đang bận (cửa sổ có thể nhận thông điệp lồng nhau).
fn with<R>(f: impl FnOnce(&mut Overlay) -> R) -> Option<R> {
    CURRENT.with(|c| c.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn is_open() -> bool {
    CURRENT.with(|c| c.try_borrow().map_or(true, |o| o.is_some()))
}

pub fn register(update_config: UpdateConfig) {
    ON_CLOSE.set(Some(update_config));
    let class = wide(CLASS);
    unsafe {
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(std::ptr::null()) as _,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
}

pub fn open(shot: Shot, mode: Mode, cfg: &Config) -> Result<(), String> {
    let (w, h) = (shot.image.w, shot.image.h);
    let frame = || {
        Frame::new(w, h).ok_or(tr(
            "Không đủ bộ nhớ để chụp màn hình.",
            "Not enough memory to capture the screen.",
        ))
    };
    let (canvas, back, mut dimmed) = (frame()?, frame()?, frame()?);
    canvas.copy_from(&shot.image, canvas.area());
    for (d, s) in dimmed.pixels_mut().iter_mut().zip(shot.image.pixels()) {
        *d = (s >> 1) & 0x7F7F7F;
    }
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) };
    let mouse = pt(p.x - shot.origin.x, p.y - shot.origin.y);

    let mut o = Overlay {
        hwnd: null_mut(),
        origin: shot.origin,
        exported: None,
        original: shot.image,
        dimmed,
        canvas,
        back,
        monitors: shot.monitors,
        windows: shot.windows,
        area: None,
        drag: Drag::None,
        doc: Doc::default(),
        selected: None,
        edit: None,
        caret_on: true,
        mouse,
        hover: None,
        tool: Tool::Move,
        color: cfg.color,
        highlight: cfg.highlight,
        level: cfg.level,
        canvas_rev: 0,
        draft_rev: 0,
        looks: Vec::new(),
    };
    o.area = match mode {
        Mode::Region => None,
        // Màn hình chứa vùng cũ có thể đã rút ra; khi đó quay về chọn vùng như thường.
        Mode::LastArea => cfg
            .last_area
            .map(|r| {
                r.offset(-shot.origin.x, -shot.origin.y)
                    .intersect(o.canvas.area())
            })
            .filter(|r| !r.is_empty()),
        Mode::FullScreen => Some(o.monitor(mouse).area),
        Mode::ActiveWindow => {
            let apps = || o.windows.iter().filter(|w| !w.shell);
            let front = apps()
                .find(|w| w.hwnd == shot.foreground)
                .or_else(|| apps().next());
            Some(front.map_or(o.monitor(mouse).area, |w| w.area))
        }
    };

    let (class, title) = (wide(CLASS), wide(crate::app::name()));
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            shot.origin.x,
            shot.origin.y,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(std::ptr::null()) as _,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err(tr(
                "Không tạo được cửa sổ chụp.",
                "Could not create the capture window.",
            )
            .into());
        }
        o.hwnd = hwnd;
        o.looks = o.patches();
        CURRENT.set(Some(o));
        ShowWindow(hwnd, SW_SHOW);
        take_focus(hwnd);
        UpdateWindow(hwnd);
    }
    Ok(())
}

/// Windows chỉ cho tiến trình vừa nhận thao tác của người dùng chiếm bàn phím. Khi chụp
/// hẹn giờ thì quyền đó đã hết, overlay hiện ra mà phím Esc không ăn. Tự gửi một thao tác
/// chuột rỗng (không di chuyển gì) để lấy lại quyền rồi thử lần nữa.
unsafe fn take_focus(hwnd: HWND) {
    unsafe {
        if SetForegroundWindow(hwnd) == 0 || GetForegroundWindow() != hwnd {
            let nothing = INPUT {
                r#type: INPUT_MOUSE,
                ..Default::default()
            };
            SendInput(1, &nothing, size_of::<INPUT>() as i32);
            SetForegroundWindow(hwnd);
        }
        SetFocus(hwnd);
    }
}

fn close() {
    // Lấy trạng thái ra trước: DestroyWindow gửi thông điệp ngược lại vào `proc`.
    let Some(o) = CURRENT.with(|c| c.try_borrow_mut().ok()?.take()) else {
        return;
    };
    let (color, highlight, level) = (o.color, o.highlight, o.level);
    let exported = o.exported.map(|r| r.offset(o.origin.x, o.origin.y));
    if let Some(update) = ON_CLOSE.get() {
        update(&move |c| {
            (c.color, c.highlight, c.level) = (color, highlight, level);
            c.last_area = exported.or(c.last_area);
        });
    }
    unsafe { DestroyWindow(o.hwnd) };
}

fn perform(hwnd: HWND, act: Act) {
    match act {
        Act::None => {}
        Act::Close => close(),
        Act::CopyColor(rgb) => {
            close();
            report(
                null_mut(),
                output::copy_text(null_mut(), &format!("#{rgb:06X}")),
            );
        }
        Act::Copy => {
            if let Some(Some(img)) = with(|o| o.export()) {
                // Đóng trước rồi mới nén PNG để người dùng thấy phản hồi ngay.
                close();
                crate::app::deliver(img);
            }
        }
        Act::Pin => {
            let shot = with(|o| {
                let img = o.export()?;
                let r = o.exported?;
                Some((img, pt(r.l + o.origin.x, r.t + o.origin.y)))
            });
            if let Some(Some((img, at))) = shot {
                close();
                crate::pin::open(img, at);
            }
        }
        Act::Save => {
            if let Some(Some(img)) = with(|o| o.export())
                && let Some(path) = crate::app::ask_save_path(hwnd)
            {
                match img.save(&path) {
                    Ok(()) => close(),
                    // Giữ nguyên overlay để không mất ghi chú; còn lưu lại chỗ khác được.
                    err => report(hwnd, err),
                }
            }
        }
    }
}

pub fn report(owner: HWND, r: Result<(), String>) {
    if let Err(e) = r {
        let flags = MB_OK | MB_ICONWARNING | MB_TOPMOST;
        unsafe {
            MessageBoxW(
                owner,
                wide(&e).as_ptr(),
                wide(crate::app::name()).as_ptr(),
                flags,
            )
        };
    }
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk as i32) < 0 }
}

/// Gộp chữ cái và dấu rời thành ký tự dựng sẵn (NFC).
fn compose(s: &str) -> String {
    let src: Vec<u16> = s.encode_utf16().collect();
    let mut out = vec![0u16; src.len() * 3 + 16];
    let n = unsafe {
        NormalizeString(
            NormalizationC,
            src.as_ptr(),
            src.len() as i32,
            out.as_mut_ptr(),
            out.len() as i32,
        )
    };
    if n > 0 {
        String::from_utf16_lossy(&out[..n as usize])
    } else {
        s.to_string()
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let point = || pt(lp as i16 as i32, (lp >> 16) as i16 as i32);
    let act = match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let r = ps.rcPaint;
                let clip = rect(r.left, r.top, r.right, r.bottom);
                with(|o| {
                    o.paint(clip);
                    BitBlt(
                        dc,
                        clip.l,
                        clip.t,
                        clip.w(),
                        clip.h(),
                        o.back.dc,
                        clip.l,
                        clip.t,
                        SRCCOPY,
                    );
                });
                EndPaint(hwnd, &ps);
            }
            return 0;
        }
        WM_SETCURSOR => {
            if let Some(id) = with(|o| o.cursor()) {
                unsafe { SetCursor(LoadCursorW(null_mut(), id)) };
                return 1;
            }
            None
        }
        WM_MOUSEMOVE => with(|o| {
            // Nút chuột có thể đã nhả trong lúc cửa sổ khác giữ quyền (Alt+Tab khi đang kéo).
            let missed_up = wp as u32 & MK_LBUTTON == 0 && !matches!(o.drag, Drag::None);
            o.event(|o| {
                if missed_up {
                    o.mouse_up(point())
                } else {
                    o.mouse_move(point())
                }
            })
        }),
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            with(|o| o.event(|o| o.mouse_down(point())))
        }
        WM_LBUTTONDBLCLK => {
            unsafe { SetCapture(hwnd) };
            with(|o| o.event(|o| o.double_click(point())))
        }
        WM_LBUTTONUP => {
            let act = with(|o| o.event(|o| o.mouse_up(point())));
            unsafe { ReleaseCapture() };
            act
        }
        WM_RBUTTONUP => with(|o| o.event(|o| o.right_click())),
        WM_MOUSEWHEEL => with(|o| o.event(|o| o.wheel((wp >> 16) as i16))),
        WM_KEYDOWN => with(|o| o.event(|o| o.key(wp as VIRTUAL_KEY))),
        WM_CHAR => with(|o| o.event(|o| o.typed(wp as u16))),
        WM_IME_STARTCOMPOSITION => {
            with(|o| o.place_ime());
            None
        }
        WM_TIMER if wp == CARET_TIMER => with(|o| {
            o.event(|o| {
                o.caret_on = !o.caret_on;
                o.draft_rev += 1;
                Act::None
            })
        }),
        // Alt nhả ra sẽ kích hoạt menu hệ thống và nuốt mất phím kế tiếp.
        WM_SYSCOMMAND if wp as u32 & 0xFFF0 == SC_KEYMENU => return 0,
        // Đổi độ phân giải giữa chừng thì ảnh đã chụp không còn khớp màn hình.
        WM_CLOSE | WM_DISPLAYCHANGE => Some(Act::Close),
        _ => None,
    };
    match act {
        Some(act) => {
            perform(hwnd, act);
            0
        }
        None => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

impl Overlay {
    fn monitor(&self, p: Pt) -> &Monitor {
        self.monitors
            .iter()
            .find(|m| m.area.contains(p))
            .unwrap_or(&self.monitors[0])
    }

    /// Màn hình chứa góc dưới phải của vùng chọn, nơi thanh công cụ sẽ hiện.
    fn area_monitor(&self) -> &Monitor {
        self.monitor(self.area.map_or(self.mouse, |a| pt(a.r - 1, a.b - 1)))
    }

    fn scale(&self) -> f32 {
        self.area_monitor().scale
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.scale()).round() as i32
    }

    fn window_under_mouse(&self) -> Option<Rect> {
        self.windows
            .iter()
            .find(|w| w.area.contains(self.mouse))
            .map(|w| w.area)
    }

    /// Vùng sáng: vùng đã chọn, hoặc cửa sổ đang được gợi ý.
    fn lit(&self) -> Option<Rect> {
        self.area.or_else(|| self.window_under_mouse())
    }

    fn selecting(&self) -> bool {
        self.area.is_none() || matches!(self.drag, Drag::Select { .. })
    }

    fn bar(&self) -> Option<Rect> {
        if self.selecting() {
            return None;
        }
        let m = self.area_monitor();
        Some(toolbar::place(self.area?, m.area, m.scale))
    }

    fn button_at(&self, p: Pt) -> Option<Cmd> {
        let b = self.bar().filter(|b| b.contains(p))?;
        let all = toolbar::buttons(pt(b.l, b.t), self.scale());
        all.into_iter().find(|(_, r)| r.contains(p)).map(|(c, _)| c)
    }

    fn color_for(&self, tool: Tool) -> usize {
        if tool == Tool::Highlight {
            self.highlight
        } else {
            self.color
        }
    }

    fn new_shape(&self, tool: Tool, kind: Kind) -> Shape {
        Shape {
            kind,
            color: COLORS[self.color_for(tool)],
            size: tool_size(tool, self.level, self.scale()),
        }
    }

    /// Hình đang vẽ, đang kéo hoặc đang gõ; chưa nằm trong canvas.
    fn draft(&self) -> Option<Shape> {
        match &self.drag {
            Drag::Draw { shape, .. } => Some(shape.clone()),
            Drag::MoveShape { from, shape, .. } => {
                Some(shape.moved(self.mouse.x - from.x, self.mouse.y - from.y))
            }
            _ => self
                .edit
                .as_ref()
                .map(|e| self.text_shape(e.at, &e.buf.text)),
        }
    }

    fn text_shape(&self, at: Pt, text: &str) -> Shape {
        let mut s = self.new_shape(
            Tool::Text,
            Kind::Text {
                at,
                text: text.into(),
                size: (0, 0),
            },
        );
        self.measure(&mut s);
        s
    }

    fn measure(&self, s: &mut Shape) {
        if let Kind::Text { text, size, .. } = &mut s.kind {
            let (w, h) = self
                .back
                .painter(rect(0, 0, 1, 1))
                .measure(text, s.size, true);
            *size = (w.ceil() as i32, h.ceil() as i32);
        }
    }

    fn rebuild_canvas(&mut self) {
        self.canvas.copy_from(&self.original, self.original.area());
        let skip = match (&self.drag, &self.edit) {
            (Drag::MoveShape { index, .. }, _) => Some(*index),
            (_, Some(e)) => e.index,
            _ => None,
        };
        render::shapes(&mut self.canvas, self.doc.shapes(), skip);
        self.canvas_rev += 1;
        self.draft_rev += 1;
    }

    fn export(&mut self) -> Option<Image> {
        self.event(|o| {
            o.finish_edit();
            Act::None
        });
        let area = self.area?.intersect(self.canvas.area());
        if area.is_empty() {
            return None;
        }
        self.exported = Some(area);
        Some(Image::crop(&self.canvas, area))
    }

    // ---- Vẽ ----

    fn size_label(&self) -> Option<(String, Pt)> {
        let a = self.lit()?;
        let h = self.px(28.0);
        let top = self.monitor(pt(a.l, a.t)).area.t;
        let y = if a.t - h - self.px(4.0) >= top {
            a.t - h - self.px(4.0)
        } else {
            a.t + self.px(4.0)
        };
        Some((format!("{} × {}", a.w(), a.h()), pt(a.l, y)))
    }

    fn magnifier(&self) -> Option<Rect> {
        let show = self.selecting() || matches!(self.drag, Drag::Resize { .. });
        if !show {
            return None;
        }
        let zoom = self.px(8.0);
        let (w, h) = (MAG_W * zoom, MAG_H * zoom + self.px(46.0));
        let screen = self.monitor(self.mouse).area;
        let gap = self.px(22.0);
        let x = if self.mouse.x + gap + w < screen.r {
            self.mouse.x + gap
        } else {
            self.mouse.x - gap - w
        };
        let y = if self.mouse.y + gap + h < screen.b {
            self.mouse.y + gap
        } else {
            self.mouse.y - gap - h
        };
        Some(Rect::xywh(x, y, w, h).moved_inside(screen))
    }

    fn hint(&self) -> Option<(Rect, f32)> {
        let idle = self.area.is_none() && matches!(self.drag, Drag::None);
        idle.then(|| {
            let m = self.monitor(self.mouse);
            let p = self.back.painter(rect(0, 0, 1, 1));
            let r = render::label_rect(
                &p,
                hint_text(),
                pt(0, m.area.t + (24.0 * m.scale) as i32),
                m.scale,
            );
            (r.offset(m.area.center().x - r.w() / 2, 0), m.scale)
        })
    }

    fn tip(&self) -> Option<(&'static str, Rect)> {
        let (text, bar) = (toolbar::tooltip(self.hover?), self.bar()?);
        let screen = self.area_monitor().area;
        let p = self.back.painter(rect(0, 0, 1, 1));
        let r = render::label_rect(&p, text, pt(bar.l, bar.b + self.px(4.0)), self.scale());
        let r = if r.b > screen.b {
            r.offset(0, bar.t - self.px(4.0) - r.b)
        } else {
            r
        };
        Some((text, r.moved_inside(screen)))
    }

    fn bar_state(&self) -> BarState {
        BarState {
            tool: self.tool,
            color: self.color_for(self.tool),
            level: self.level,
            undo: self.doc.can_undo() || self.edit.is_some(),
            redo: self.doc.can_redo(),
            hover: self.hover,
        }
    }

    /// Danh sách mảng theo thứ tự cố định để so sánh từng cặp trước/sau.
    fn patches(&self) -> Vec<Patch> {
        let none = (Rect::default(), 0);
        let mouse = (self.mouse.x as u64) << 32 | self.mouse.y as u32 as u64;
        let edge = self.px(8.0);
        // Kích thước phải nằm trong trạng thái: "400 × 195" và "800 × 390" dài như nhau.
        let size = self
            .lit()
            .map_or(0, |r| (r.w() as u64) << 32 | r.h() as u64);
        let label = self.size_label().map(|(_, at)| {
            // Rộng dư ra, khỏi phải đo chữ ở mỗi lần rê chuột.
            (Rect::xywh(at.x, at.y, self.px(140.0), self.px(28.0)), size)
        });
        let st = self.bar_state();
        let hover = match st.hover {
            None => 0,
            Some(Cmd::Color(i)) => 30 + i,
            Some(Cmd::Level(i)) => 40 + i,
            Some(Cmd::Pin) => 50,
            hover => {
                1 + toolbar::ROW1
                    .iter()
                    .position(|c| Some(*c) == hover)
                    .unwrap_or(0)
            }
        };
        let bar_state = hover as u64
            | (st.tool as u64) << 8
            | (st.color as u64) << 16
            | (st.level as u64) << 24
            | (st.undo as u64) << 32
            | (st.redo as u64) << 33;
        vec![
            // Nút kéo giãn chỉ hiện khi chọn xong, nên trạng thái đó cũng là nội dung.
            self.lit().map_or(none, |r| {
                (
                    r.inflate(edge),
                    self.canvas_rev << 1 | self.selecting() as u64,
                )
            }),
            label.unwrap_or(none),
            self.bar().map_or(none, |r| (r.inflate(1), bar_state)),
            self.tip().map_or(none, |(t, r)| (r, t.as_ptr() as u64)),
            self.draft()
                .map_or(none, |s| (s.bounds().inflate(edge), self.draft_rev)),
            self.selected_bounds().map_or(none, |r| (r.inflate(1), 1)),
            self.magnifier().map_or(none, |r| (r.inflate(2), mouse)),
            self.hint().map_or(none, |(r, _)| (r, 1)),
        ]
    }

    /// Chạy một thao tác rồi chỉ yêu cầu vẽ lại những chỗ đã đổi.
    fn event(&mut self, f: impl FnOnce(&mut Overlay) -> Act) -> Act {
        let act = f(self);
        let new = self.patches();
        for (a, b) in self.looks.iter().zip(&new).filter(|(a, b)| a != b) {
            for r in [a.0, b.0].iter().filter(|r| !r.is_empty()) {
                let r = RECT {
                    left: r.l,
                    top: r.t,
                    right: r.r,
                    bottom: r.b,
                };
                unsafe { InvalidateRect(self.hwnd, &r, 0) };
            }
        }
        self.looks = new;
        act
    }

    fn selected_bounds(&self) -> Option<Rect> {
        if matches!(self.drag, Drag::MoveShape { .. }) {
            return self.draft().map(|s| s.bounds().inflate(3));
        }
        self.selected
            .map(|i| self.doc.shapes()[i].bounds().inflate(3))
    }

    fn paint(&mut self, clip: Rect) {
        self.back.copy_from(&self.dimmed, clip);
        let draft = self.draft();
        if let Some(lit) = self.lit() {
            let inner = lit.intersect(clip);
            self.back.copy_from(&self.canvas, inner);
            if let Some(s) = &draft {
                if let Kind::Mosaic(r) = s.kind {
                    let w = self.back.w;
                    let src = self.canvas.pixels();
                    pixelate(
                        self.back.pixels_mut(),
                        Some(src),
                        w,
                        r,
                        s.size as i32,
                        inner,
                    );
                } else {
                    render::shape(&self.back.painter(inner), s);
                }
            }
        }

        let p = self.back.painter(clip);
        let scale = self.scale();
        if let Some(r) = self.selected_bounds() {
            render::marquee(&p, r);
        }
        if let (Some(e), Some(s)) = (&self.edit, &draft) {
            render::marquee(&p, s.bounds().inflate(3));
            if self.caret_on {
                let c = self.caret_rect(e, s.size);
                p.fill_rect(c, opaque(s.color));
            }
        }
        if let Some(lit) = self.lit() {
            p.frame_rect(
                lit,
                self.px(if self.area.is_some() { 1.0 } else { 3.0 }).max(1),
                render::ACCENT,
            );
            if !self.selecting() {
                render::handles(&p, lit, scale);
            }
        }
        if let Some((text, at)) = self.size_label() {
            render::label(&p, &text, render::label_rect(&p, &text, at, scale), scale);
        }
        if let Some((r, scale)) = self.hint() {
            render::label(&p, hint_text(), r, scale);
        }
        if let Some(bar) = self.bar() {
            render::bar(&p, bar, scale, &self.bar_state());
        }
        if let Some((text, r)) = self.tip() {
            render::label(&p, text, r, scale);
        }
        drop(p);
        if let Some(r) = self.magnifier() {
            self.paint_magnifier(r, clip);
        }
    }

    fn color_under_mouse(&self) -> u32 {
        let (m, f) = (self.mouse, &self.original);
        if !f.area().contains(m) {
            return 0;
        }
        f.pixels()[(m.y * f.w + m.x) as usize] & 0xFFFFFF
    }

    fn paint_magnifier(&self, r: Rect, clip: Rect) {
        let zoom = self.px(8.0);
        let scale = self.scale();
        let (iw, ih) = (MAG_W * zoom, MAG_H * zoom);
        let p = self.back.painter(clip);
        p.frame_rect(r, 1, 0xFFFFFFFF);
        p.fill_rect(r, 0xFF262626);
        drop(p);
        let (sx, sy) = (self.mouse.x - MAG_W / 2, self.mouse.y - MAG_H / 2);
        unsafe {
            // Phần nằm ngoài ảnh gốc để nguyên nền tối.
            let from = Rect::xywh(sx, sy, MAG_W, MAG_H).intersect(self.original.area());
            SetStretchBltMode(self.back.dc, COLORONCOLOR);
            StretchBlt(
                self.back.dc,
                r.l + (from.l - sx) * zoom,
                r.t + (from.t - sy) * zoom,
                from.w() * zoom,
                from.h() * zoom,
                self.original.dc,
                from.l,
                from.t,
                from.w(),
                from.h(),
                SRCCOPY,
            );
        }
        let p = self.back.painter(clip);
        let (cx, cy) = (r.l + MAG_W / 2 * zoom, r.t + MAG_H / 2 * zoom);
        let arm = 0x801E88E5;
        p.fill_rect(rect(r.l, cy, cx, cy + zoom), arm);
        p.fill_rect(rect(cx + zoom, cy, r.l + iw, cy + zoom), arm);
        p.fill_rect(rect(cx, r.t, cx + zoom, cy), arm);
        p.fill_rect(rect(cx, cy + zoom, cx + zoom, r.t + ih), arm);
        let rgb = self.color_under_mouse();
        let (x, y) = ((r.l + self.px(8.0)) as f32, (r.t + ih) as f32);
        let px = 13.0 * scale;
        let swatch = self.px(12.0);
        p.text(
            &format!("{}, {}", self.mouse.x, self.mouse.y),
            x,
            y + 4.0 * scale,
            px,
            false,
            0xFFFFFFFF,
        );
        let sy = r.t + ih + self.px(27.0);
        p.fill_rect(
            Rect::xywh(r.l + self.px(8.0), sy, swatch, swatch),
            opaque(rgb),
        );
        let text = format!("#{rgb:06X}  {}", tr("(C: chép)", "(C: copy)"));
        p.text(
            &text,
            x + 18.0 * scale,
            y + 23.0 * scale,
            px,
            false,
            0xFFFFFFFF,
        );
    }

    // ---- Chuột ----

    fn cursor(&self) -> windows_sys::core::PCWSTR {
        match &self.drag {
            Drag::Resize { handle, .. } => return handle_cursor(*handle),
            Drag::MoveArea { .. } | Drag::MoveShape { .. } => return IDC_SIZEALL,
            Drag::Select { .. } | Drag::Draw { .. } => return IDC_CROSS,
            Drag::None => {}
        }
        let Some(area) = self.area else {
            return IDC_CROSS;
        };
        if self.bar().is_some_and(|b| b.contains(self.mouse)) {
            return IDC_HAND;
        }
        if let Some(h) = hit_handle(area, self.mouse, self.px(HANDLE_REACH)) {
            return handle_cursor(h);
        }
        if !area.contains(self.mouse) {
            return if self.can_reselect() {
                IDC_CROSS
            } else {
                IDC_ARROW
            };
        }
        match self.tool {
            Tool::Move => IDC_SIZEALL,
            Tool::Text => IDC_IBEAM,
            _ => IDC_CROSS,
        }
    }

    /// Chưa vẽ gì thì kéo bên ngoài để chọn lại vùng mới mà không mất công sức nào.
    fn can_reselect(&self) -> bool {
        self.doc.shapes().is_empty() && self.edit.is_none()
    }

    fn hit_shape(&self, p: Pt) -> Option<usize> {
        self.doc.hit(p, 5.0 * self.scale())
    }

    fn mouse_down(&mut self, p: Pt) -> Act {
        self.mouse = p;
        let Some(area) = self.area else {
            self.drag = Drag::Select { from: p };
            return Act::None;
        };
        if self.bar().is_some_and(|b| b.contains(p)) {
            return self.button_at(p).map_or(Act::None, |c| self.command(c));
        }
        if let Some(handle) = hit_handle(area, p, self.px(HANDLE_REACH)) {
            self.drag = Drag::Resize { handle, from: area };
            return Act::None;
        }
        if !area.contains(p) {
            if self.edit.is_some() {
                self.finish_edit();
            } else if self.can_reselect() {
                self.selected = None;
                self.drag = Drag::Select { from: p };
            }
            return Act::None;
        }
        if self.edit.is_some() {
            // Bấm ra ngoài chữ đang gõ là gõ xong; khung còn trống thì dời tới chỗ bấm.
            let empty = self
                .edit
                .as_ref()
                .is_some_and(|e| e.buf.text.trim().is_empty());
            self.finish_edit();
            if !empty {
                return Act::None;
            }
        }
        self.start_tool(p, area)
    }

    fn start_tool(&mut self, p: Pt, area: Rect) -> Act {
        let kind = match self.tool {
            Tool::Move => {
                self.selected = self.hit_shape(p);
                self.drag = match self.selected {
                    Some(index) => {
                        let shape = (*self.doc.shapes()[index]).clone();
                        Drag::MoveShape {
                            from: p,
                            index,
                            shape,
                        }
                    }
                    None => Drag::MoveArea { from: p, area },
                };
                if self.selected.is_some() {
                    self.rebuild_canvas();
                }
                return Act::None;
            }
            Tool::Text => {
                let hit = self.hit_shape(p);
                match hit.filter(|i| self.doc.shapes()[*i].tool() == Tool::Text) {
                    Some(i) => self.edit_existing(i),
                    None => {
                        // Con trỏ nằm giữa dòng chữ đầu tiên thay vì ở mép trên.
                        let h = tool_size(Tool::Text, self.level, self.scale()) * 0.66;
                        self.begin_edit(pt(p.x, p.y - h as i32), String::new(), None);
                    }
                }
                return Act::None;
            }
            Tool::Pen => Kind::Pen(vec![p]),
            Tool::Highlight => Kind::Highlight(vec![p]),
            Tool::Line => Kind::Line(p, p),
            Tool::Arrow => Kind::Arrow(p, p),
            Tool::Rect => Kind::Rect(Rect::span(p, p)),
            Tool::Ellipse => Kind::Ellipse(Rect::span(p, p)),
            Tool::Mosaic => Kind::Mosaic(Rect::span(p, p)),
            Tool::Number => Kind::Number {
                at: p,
                n: self.doc.next_number(),
            },
        };
        self.drag = Drag::Draw {
            from: p,
            shape: self.new_shape(self.tool, kind),
        };
        self.draft_rev += 1;
        Act::None
    }

    fn mouse_move(&mut self, p: Pt) -> Act {
        self.mouse = p;
        let screen = self.canvas.area();
        let shift = key_down(VK_SHIFT);
        match &mut self.drag {
            Drag::None => {}
            Drag::Select { from } => {
                let r = Rect::span(*from, p).intersect(screen);
                // Rung tay dưới 4 điểm vẫn tính là bấm chọn cửa sổ.
                let moved = (p.x - from.x).abs().max((p.y - from.y).abs()) >= 4;
                if (moved || self.area.is_some()) && !r.is_empty() {
                    self.area = Some(r);
                }
            }
            Drag::Resize { handle, from } => {
                let r = handle.resize(*from, p).intersect(screen);
                if !r.is_empty() {
                    self.area = Some(r);
                }
            }
            Drag::MoveArea { from, area } => {
                self.area = Some(area.offset(p.x - from.x, p.y - from.y).moved_inside(screen));
            }
            Drag::MoveShape { .. } => self.draft_rev += 1,
            Drag::Draw { from, shape } => {
                let a = *from;
                let line_end = if shift { snap_45(a, p) } else { p };
                let corner = if shift { snap_square(a, p) } else { p };
                match &mut shape.kind {
                    Kind::Pen(v) | Kind::Highlight(v) => {
                        if shift {
                            v.truncate(1);
                            v.push(line_end);
                        } else if v.last() != Some(&p) {
                            v.push(p);
                        }
                    }
                    Kind::Line(_, b) | Kind::Arrow(_, b) => *b = line_end,
                    Kind::Rect(r) | Kind::Ellipse(r) => *r = Rect::span(a, corner),
                    Kind::Mosaic(r) => *r = Rect::span(a, p),
                    Kind::Number { at, .. } => *at = p,
                    Kind::Text { .. } => {}
                }
                self.draft_rev += 1;
            }
        }
        self.hover = if matches!(self.drag, Drag::None) {
            self.button_at(p)
        } else {
            None
        };
        Act::None
    }

    fn mouse_up(&mut self, p: Pt) -> Act {
        self.mouse_move(p);
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Select { .. } => {
                if self.area.is_none() {
                    self.area = self.window_under_mouse().or(Some(self.monitor(p).area));
                }
            }
            Drag::MoveShape { from, index, shape } => {
                if p != from {
                    self.doc
                        .replace(index, shape.moved(p.x - from.x, p.y - from.y));
                }
                self.rebuild_canvas();
            }
            Drag::Draw { shape, .. } => {
                if !shape.is_trivial() {
                    self.doc.push(shape);
                    self.rebuild_canvas();
                }
                self.draft_rev += 1;
            }
            _ => {}
        }
        self.hover = self.button_at(p);
        Act::None
    }

    fn double_click(&mut self, p: Pt) -> Act {
        let inside = self.area.is_some_and(|a| a.contains(p));
        let on_bar = self.bar().is_some_and(|b| b.contains(p));
        if self.tool == Tool::Move && inside && !on_bar {
            return match self.hit_shape(p) {
                Some(i) if self.doc.shapes()[i].tool() == Tool::Text => {
                    self.tool = Tool::Text;
                    self.edit_existing(i);
                    Act::None
                }
                Some(_) => Act::None,
                None => Act::Copy,
            };
        }
        // Bấm nhanh liên tiếp trên nút hoặc khi vẽ là hai lần bấm riêng.
        self.mouse_down(p)
    }

    /// Chuột phải lùi một bước: thôi thao tác dở, bỏ vùng chọn, rồi đóng.
    fn right_click(&mut self) -> Act {
        if !matches!(self.drag, Drag::None) || self.edit.is_some() {
            self.cancel();
        } else if self.area.is_some() && self.can_reselect() {
            self.area = None;
            self.hover = None;
        } else if self.area.is_none() {
            return Act::Close;
        }
        Act::None
    }

    fn cancel(&mut self) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Select { .. } => self.area = None,
            Drag::Resize { from, .. } => self.area = Some(from),
            Drag::MoveArea { area, .. } => self.area = Some(area),
            Drag::MoveShape { .. } => self.rebuild_canvas(),
            Drag::Draw { .. } => self.draft_rev += 1,
            Drag::None => self.finish_edit(),
        }
    }

    fn wheel(&mut self, delta: i16) -> Act {
        if self.area.is_some() {
            let level = self.level as i32 + if delta > 0 { 1 } else { -1 };
            self.set_level(level.clamp(0, 2) as usize);
        }
        Act::None
    }

    // ---- Lệnh ----

    fn command(&mut self, c: Cmd) -> Act {
        match c {
            Cmd::Tool(t) => {
                self.finish_edit();
                self.tool = t;
                if t != Tool::Move {
                    self.selected = None;
                }
            }
            Cmd::Color(i) => {
                if self.active_tool() == Tool::Highlight {
                    self.highlight = i;
                } else {
                    self.color = i;
                }
                self.draft_rev += 1;
                self.restyle(|s, _, _| s.color = COLORS[i]);
            }
            Cmd::Level(i) => self.set_level(i),
            Cmd::Undo | Cmd::Redo => {
                self.selected = None;
                if self.edit.take().is_some() {
                    self.stop_caret(); // Ctrl+Z khi đang gõ: bỏ phần đang gõ
                } else if c == Cmd::Undo {
                    self.doc.undo();
                } else {
                    self.doc.redo();
                }
                self.rebuild_canvas();
            }
            Cmd::Copy => return Act::Copy,
            Cmd::Save => return Act::Save,
            Cmd::Pin => return Act::Pin,
            Cmd::Close => return Act::Close,
        }
        Act::None
    }

    /// Bảng màu áp cho hình đang chọn nếu có, không thì cho công cụ hiện tại.
    fn active_tool(&self) -> Tool {
        self.selected
            .map_or(self.tool, |i| self.doc.shapes()[i].tool())
    }

    fn set_level(&mut self, level: usize) {
        if level != self.level {
            self.level = level;
            self.draft_rev += 1;
            self.restyle(|s, level, scale| s.size = tool_size(s.tool(), level, scale));
        }
    }

    fn restyle(&mut self, f: impl FnOnce(&mut Shape, usize, f32)) {
        let Some(i) = self.selected else { return };
        let old = &self.doc.shapes()[i];
        let mut s = (**old).clone();
        f(&mut s, self.level, self.scale());
        self.measure(&mut s);
        if s != **old {
            self.doc.replace(i, s);
            self.rebuild_canvas();
        }
    }

    // ---- Chữ ----

    fn begin_edit(&mut self, at: Pt, text: String, index: Option<usize>) {
        self.edit = Some(Edit {
            at,
            buf: TextEdit::new(text),
            index,
        });
        self.selected = None;
        self.caret_on = true;
        unsafe { SetTimer(self.hwnd, CARET_TIMER, 530, None) };
        self.draft_rev += 1;
    }

    fn edit_existing(&mut self, i: usize) {
        let s = self.doc.shapes()[i].clone();
        if let Kind::Text { at, text, .. } = &s.kind {
            // Lấy lại màu và cỡ của chữ cũ để sửa không làm đổi kiểu.
            self.color = COLORS
                .iter()
                .position(|c| *c == s.color)
                .unwrap_or(self.color);
            let scale = self.scale();
            let same = (0..3).find(|l| tool_size(Tool::Text, *l, scale) == s.size);
            self.level = same.unwrap_or(self.level);
            self.begin_edit(*at, text.clone(), Some(i));
            self.rebuild_canvas();
        }
    }

    fn stop_caret(&self) {
        unsafe { KillTimer(self.hwnd, CARET_TIMER) };
    }

    fn finish_edit(&mut self) {
        let Some(e) = self.edit.take() else { return };
        self.stop_caret();
        let s = self.text_shape(e.at, &e.buf.text);
        match (e.index, s.is_trivial()) {
            (Some(i), true) => self.doc.remove(i),
            (Some(i), false) if s != *self.doc.shapes()[i] => self.doc.replace(i, s),
            (None, false) => self.doc.push(s),
            _ => {}
        }
        self.rebuild_canvas();
    }

    fn caret_rect(&self, e: &Edit, px: f32) -> Rect {
        let p = self.back.painter(rect(0, 0, 1, 1));
        let (line, before) = e.buf.caret_line();
        let (w, h) = p.measure(before, px, true);
        let y = e.at.y as f32 + line as f32 * h;
        Rect::xywh(
            e.at.x + w.round() as i32,
            y as i32,
            self.px(2.0).max(1),
            h as i32,
        )
    }

    fn typed(&mut self, unit: u16) -> Act {
        thread_local!(static HIGH: Cell<u16> = const { Cell::new(0) });
        let Some(e) = &mut self.edit else {
            return Act::None;
        };
        // Emoji tới thành hai nửa UTF-16 trong hai thông điệp liên tiếp.
        if (0xD800..0xDC00).contains(&unit) {
            HIGH.set(unit);
            return Act::None;
        }
        let high = HIGH.replace(0);
        let units: &[u16] = if high != 0 { &[high, unit] } else { &[unit] };
        match unit {
            8 => e.buf.backspace(),
            0..32 | 127 => return Act::None,
            _ => {
                e.buf.insert(&String::from_utf16_lossy(units));
                if (0x300..0x370).contains(&unit) {
                    e.buf.map_before_caret(compose);
                }
            }
        }
        self.caret_on = true;
        self.draft_rev += 1;
        Act::None
    }

    /// Cửa sổ gợi ý của bộ gõ phải hiện ngay chỗ đang gõ.
    fn place_ime(&self) {
        let Some(e) = &self.edit else { return };
        let c = self.caret_rect(e, tool_size(Tool::Text, self.level, self.scale()));
        unsafe {
            let ctx = ImmGetContext(self.hwnd);
            if !ctx.is_null() {
                let form = COMPOSITIONFORM {
                    dwStyle: CFS_POINT,
                    ptCurrentPos: POINT { x: c.l, y: c.t },
                    ..Default::default()
                };
                ImmSetCompositionWindow(ctx, &form);
                ImmReleaseContext(self.hwnd, ctx);
            }
        }
    }

    // ---- Bàn phím ----

    fn key(&mut self, vk: VIRTUAL_KEY) -> Act {
        // Đang kéo dở thì chỉ nhận Esc: hoàn tác lúc này có thể xoá mất hình đang kéo.
        if !matches!(self.drag, Drag::None) {
            if vk == VK_ESCAPE {
                self.cancel();
            }
            return Act::None;
        }
        let (ctrl, shift) = (key_down(VK_CONTROL), key_down(VK_SHIFT));
        if ctrl && !key_down(VK_MENU) {
            let has_area = self.area.is_some();
            match vk {
                VK_C if has_area => return Act::Copy,
                VK_S if has_area => return Act::Save,
                VK_Z => return self.command(if shift { Cmd::Redo } else { Cmd::Undo }),
                VK_Y => return self.command(Cmd::Redo),
                VK_A if self.edit.is_none() && self.can_reselect() => {
                    self.area = Some(self.monitor(self.mouse).area);
                    return Act::None;
                }
                _ => {}
            }
        }
        if self.edit.is_some() {
            return self.edit_key(vk, ctrl, shift);
        }
        match vk {
            VK_ESCAPE => return Act::Close,
            VK_RETURN if self.area.is_some() => return Act::Copy,
            VK_LEFT => self.nudge(-1, 0, ctrl, shift),
            VK_RIGHT => self.nudge(1, 0, ctrl, shift),
            VK_UP => self.nudge(0, -1, ctrl, shift),
            VK_DOWN => self.nudge(0, 1, ctrl, shift),
            VK_DELETE | VK_BACK => {
                if let Some(i) = self.selected.take() {
                    self.doc.remove(i);
                    self.rebuild_canvas();
                }
            }
            VK_C if self.area.is_none() => return Act::CopyColor(self.color_under_mouse()),
            _ if ctrl || self.area.is_none() => {}
            VK_G => return Act::Pin,
            _ => {
                let tool = match vk {
                    VK_V => Tool::Move,
                    VK_P => Tool::Pen,
                    VK_L => Tool::Line,
                    VK_A => Tool::Arrow,
                    VK_R => Tool::Rect,
                    VK_E => Tool::Ellipse,
                    VK_H => Tool::Highlight,
                    VK_T => Tool::Text,
                    VK_N => Tool::Number,
                    VK_M => Tool::Mosaic,
                    VK_1..=VK_3 => {
                        self.set_level((vk - VK_1) as usize);
                        return Act::None;
                    }
                    _ => return Act::None,
                };
                return self.command(Cmd::Tool(tool));
            }
        }
        Act::None
    }

    fn edit_key(&mut self, vk: VIRTUAL_KEY, ctrl: bool, shift: bool) -> Act {
        let hwnd = self.hwnd;
        let Some(e) = &mut self.edit else {
            return Act::None;
        };
        match vk {
            VK_ESCAPE => self.finish_edit(),
            VK_RETURN if !shift => self.finish_edit(),
            VK_RETURN => e.buf.insert("\n"),
            VK_LEFT => e.buf.left(),
            VK_RIGHT => e.buf.right(),
            VK_HOME => e.buf.home(),
            VK_END => e.buf.end(),
            VK_DELETE => e.buf.delete(),
            VK_V if ctrl => {
                if let Some(s) = output::paste_text(hwnd) {
                    e.buf.insert(&s);
                }
            }
            _ => return Act::None, // chữ thường tới qua WM_CHAR
        }
        self.caret_on = true;
        self.draft_rev += 1;
        Act::None
    }

    /// Phím mũi tên: dời hình đang chọn, hoặc vùng chọn (Shift: đổi cỡ), hoặc con trỏ.
    fn nudge(&mut self, dx: i32, dy: i32, ctrl: bool, shift: bool) {
        let step = if ctrl { 10 } else { 1 };
        let (dx, dy) = (dx * step, dy * step);
        let screen = self.canvas.area();
        if let Some(i) = self.selected {
            let s = self.doc.shapes()[i].moved(dx, dy);
            self.doc.replace(i, s);
            self.rebuild_canvas();
        } else if let Some(a) = self.area {
            let r = if shift {
                rect(a.l, a.t, a.r + dx, a.b + dy).intersect(screen)
            } else {
                a.offset(dx, dy).moved_inside(screen)
            };
            if !r.is_empty() {
                self.area = Some(r);
            }
        } else {
            let mut p = POINT::default();
            unsafe {
                GetCursorPos(&mut p);
                SetCursorPos(p.x + dx, p.y + dy);
            }
        }
    }
}

fn hint_text() -> &'static str {
    tr(
        "Kéo chuột để chọn vùng  •  Bấm để chọn cửa sổ  •  Esc để thoát",
        "Drag to select an area  •  Click to pick a window  •  Esc to cancel",
    )
}
const HANDLE_REACH: f32 = 8.0;
const MAG_W: i32 = 19;
const MAG_H: i32 = 11;

fn handle_cursor(h: Handle) -> windows_sys::core::PCWSTR {
    match (h.hx, h.hy) {
        (0, _) => IDC_SIZENS,
        (_, 0) => IDC_SIZEWE,
        (x, y) if x == y => IDC_SIZENWSE,
        _ => IDC_SIZENESW,
    }
}
