//! Vẽ ghi chú, thanh công cụ và biểu tượng.
use crate::geom::*;
use crate::gfx::{Frame, Painter, opaque};
use crate::model::*;
use crate::toolbar::{self, CELL, Cmd};
use std::rc::Rc;

pub const ACCENT: u32 = 0xFF1E88E5;
const INK: u32 = 0xFF212121;
const LABEL_BG: u32 = 0xF0262626;

fn f(p: Pt) -> (f32, f32) {
    (p.x as f32 + 0.5, p.y as f32 + 0.5)
}

/// Vẽ lần lượt để ô che mờ phủ được cả những hình nằm dưới nó.
pub fn shapes(frame: &mut Frame, list: &[Rc<Shape>], skip: Option<usize>) {
    let area = frame.area();
    let mut painter = None;
    for (i, s) in list.iter().enumerate() {
        if Some(i) == skip {
            continue;
        }
        if let Kind::Mosaic(r) = s.kind {
            painter = None; // đóng GDI+ trước khi sửa thẳng điểm ảnh
            let w = frame.w;
            pixelate(frame.pixels_mut(), None, w, r, s.size as i32, area);
        } else {
            shape(painter.get_or_insert_with(|| frame.painter(area)), s);
        }
    }
}

/// Mọi loại trừ Mosaic (loại đó cần truy cập điểm ảnh, xem `pixelate`).
pub fn shape(p: &Painter, s: &Shape) {
    let (c, w) = (opaque(s.color), s.size);
    let fr = |r: &Rect| {
        (
            r.l as f32 + 0.5,
            r.t as f32 + 0.5,
            r.w() as f32,
            r.h() as f32,
        )
    };
    match &s.kind {
        Kind::Pen(v) => p.polyline(&v.iter().map(|q| f(*q)).collect::<Vec<_>>(), c, w),
        Kind::Highlight(v) => {
            let v: Vec<_> = v.iter().map(|q| f(*q)).collect();
            p.polyline(&v, 0x6600_0000 | s.color, w);
        }
        Kind::Line(a, b) => p.polyline(&[f(*a), f(*b)], c, w),
        Kind::Arrow(a, b) => arrow(p, f(*a), f(*b), w, arrow_head(w), c),
        Kind::Rect(r) => {
            let (x, y, rw, rh) = fr(r);
            p.stroke_rect(x, y, rw, rh, c, w);
        }
        Kind::Ellipse(r) => {
            let (x, y, rw, rh) = fr(r);
            p.stroke_ellipse(x, y, rw, rh, c, w);
        }
        Kind::Text { at, text, .. } => p.text(text, at.x as f32, at.y as f32, w, true, c),
        Kind::Number { at, n } => {
            let (x, y) = f(*at);
            p.disc(x, y, w, c);
            let digits = n.to_string();
            let px = w * if digits.len() > 2 { 0.85 } else { 1.1 };
            p.text_centered(&digits, x, y, px, true, opaque(contrast(s.color)));
        }
        Kind::Mosaic(_) => {}
    }
}

/// Chữ trắng hoặc đen, tuỳ màu nền sáng hay tối.
fn contrast(rgb: u32) -> u32 {
    let [b, g, r, _] = rgb.to_le_bytes().map(|c| c as u32);
    if r * 299 + g * 587 + b * 114 > 170_000 {
        0x212121
    } else {
        0xFFFFFF
    }
}

fn arrow(p: &Painter, a: (f32, f32), b: (f32, f32), w: f32, head: f32, c: u32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len < 1.0 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let head = head.min(len);
    let base = (b.0 - ux * head, b.1 - uy * head);
    let half = head * 0.48;
    // Thân dừng bên trong đầu mũi tên để không lòi ra ở chóp.
    let end = (base.0 + ux * head * 0.2, base.1 + uy * head * 0.2);
    if len > head {
        p.polyline(&[a, end], c, w);
    }
    let left = (base.0 - uy * half, base.1 + ux * half);
    let right = (base.0 + uy * half, base.1 - ux * half);
    p.polygon(&[b, left, right], c);
}

/// Ô chú thích nền tối; trả về khung đã dùng.
pub fn label_rect(p: &Painter, text: &str, at: Pt, scale: f32) -> Rect {
    let (w, _) = p.measure(text, 15.0 * scale, false);
    Rect::xywh(at.x, at.y, (w + 16.0 * scale) as i32, (28.0 * scale) as i32)
}

pub fn label(p: &Painter, text: &str, r: Rect, scale: f32) {
    p.fill_rect(r, LABEL_BG);
    let (_, h) = p.measure(text, 15.0 * scale, false);
    let y = r.t as f32 + (r.h() as f32 - h) / 2.0;
    p.text(
        text,
        r.l as f32 + 8.0 * scale,
        y,
        15.0 * scale,
        false,
        0xFFFFFFFF,
    );
}

pub fn handles(p: &Painter, r: Rect, scale: f32) {
    for h in HANDLES {
        let (x, y) = f(h.pos(r));
        p.disc(x, y, 5.5 * scale, 0xFFFFFFFF);
        p.disc(x, y, 4.2 * scale, ACCENT);
    }
}

/// Khung nét đứt quanh hình đang chọn hoặc chữ đang gõ.
pub fn marquee(p: &Painter, r: Rect) {
    let (dash, gap) = (4, 3);
    let seg = |r: Rect, i: i32| p.fill_rect(r, if i % 2 == 0 { ACCENT } else { 0xFFFFFFFF });
    for (i, x) in (r.l..r.r).step_by((dash + gap) as usize).enumerate() {
        let e = (x + dash).min(r.r);
        seg(rect(x, r.t, e, r.t + 1), i as i32);
        seg(rect(x, r.b - 1, e, r.b), i as i32);
    }
    for (i, y) in (r.t..r.b).step_by((dash + gap) as usize).enumerate() {
        let e = (y + dash).min(r.b);
        seg(rect(r.l, y, r.l + 1, e), i as i32);
        seg(rect(r.r - 1, y, r.r, e), i as i32);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct BarState {
    pub tool: Tool,
    pub color: usize,
    pub level: usize,
    pub undo: bool,
    pub redo: bool,
    pub hover: Option<Cmd>,
}

pub fn bar(p: &Painter, r: Rect, scale: f32, st: &BarState) {
    p.frame_rect(r, 1, 0x40000000);
    p.fill_rect(r, 0xFFF5F5F5);
    for (cmd, cell) in toolbar::buttons(pt(r.l, r.t), scale) {
        let on = match cmd {
            Cmd::Tool(t) => t == st.tool,
            Cmd::Color(i) => i == st.color,
            Cmd::Level(i) => i == st.level,
            _ => false,
        };
        let enabled = match cmd {
            Cmd::Undo => st.undo,
            Cmd::Redo => st.redo,
            _ => true,
        };
        let hover = st.hover == Some(cmd) && enabled;
        let bg = match (cmd, on, hover) {
            (Cmd::Copy, _, false) => 0xFF0A63BD,
            (Cmd::Copy, _, true) => 0xFF2B7FD4,
            (Cmd::Close, _, true) => 0xFFFFD9D6,
            (_, true, _) => 0xFFBFE0FB,
            (_, _, true) => 0xFFE2E2E2,
            _ => 0,
        };
        if bg != 0 {
            p.fill_rect(cell.inflate(-(2.0 * scale) as i32), bg);
        }
        icon(p, cmd, cell, enabled);
    }
}

fn icon(p: &Painter, cmd: Cmd, cell: Rect, enabled: bool) {
    // Toạ độ biểu tượng nằm trên lưới 42x42, co giãn theo ô.
    let k = cell.w() as f32 / CELL;
    let at = |x: f32, y: f32| (cell.l as f32 + x * k, cell.t as f32 + y * k);
    let ink = if enabled { INK } else { 0xFFBDBDBD };
    let line = |pts: &[(f32, f32)], c: u32, w: f32| {
        p.polyline(
            &pts.iter().map(|q| at(q.0, q.1)).collect::<Vec<_>>(),
            c,
            w * k,
        );
    };
    let fill = |pts: &[(f32, f32)], c: u32| {
        p.polygon(&pts.iter().map(|q| at(q.0, q.1)).collect::<Vec<_>>(), c);
    };
    let boxed = |x: f32, y: f32, w: f32, h: f32, c: u32, pen: f32| {
        let (x, y) = at(x, y);
        p.stroke_rect(x, y, w * k, h * k, c, pen * k);
    };
    // Mũi tên cong của Hoàn tác; Làm lại là hình soi gương.
    let turn = |m: &dyn Fn(f32) -> f32| {
        fill(&[(m(11.0), 16.0), (m(20.0), 9.5), (m(20.0), 22.5)], ink);
        line(
            &[
                (m(18.0), 16.0),
                (m(31.0), 16.0),
                (m(31.0), 29.0),
                (m(16.0), 29.0),
            ],
            ink,
            2.0,
        );
    };
    match cmd {
        Cmd::Tool(Tool::Move) => {
            line(&[(21.0, 11.0), (21.0, 31.0)], ink, 2.0);
            line(&[(11.0, 21.0), (31.0, 21.0)], ink, 2.0);
            for (x, y) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
                let tip = (21.0 + x * 13.0, 21.0 + y * 13.0);
                let b = (21.0 + x * 8.0, 21.0 + y * 8.0);
                line(
                    &[
                        (b.0 + y * 4.5, b.1 + x * 4.5),
                        tip,
                        (b.0 - y * 4.5, b.1 - x * 4.5),
                    ],
                    ink,
                    2.0,
                );
            }
        }
        Cmd::Tool(Tool::Pen) => {
            line(&[(18.0, 24.0), (29.5, 12.5)], ink, 6.0);
            fill(&[(10.0, 32.0), (13.5, 23.0), (19.0, 28.5)], ink);
        }
        Cmd::Tool(Tool::Line) => line(&[(11.0, 31.0), (31.0, 11.0)], ink, 2.2),
        Cmd::Tool(Tool::Arrow) => arrow(p, at(11.0, 31.0), at(32.0, 10.0), 2.6 * k, 14.0 * k, ink),
        Cmd::Tool(Tool::Rect) => boxed(9.5, 12.5, 23.0, 17.0, ink, 2.4),
        Cmd::Tool(Tool::Ellipse) => {
            let (x, y) = at(9.0, 12.5);
            p.stroke_ellipse(x, y, 24.0 * k, 17.0 * k, ink, 2.4 * k);
        }
        Cmd::Tool(Tool::Highlight) => {
            line(&[(12.0, 30.0), (30.0, 30.0)], 0xFFFDD835, 6.0);
            line(&[(21.0, 21.5), (30.0, 12.0)], ink, 6.0);
            fill(&[(14.0, 27.5), (17.0, 20.0), (22.5, 25.5)], ink);
        }
        Cmd::Tool(Tool::Text) => {
            let (x, y) = at(21.0, 20.5);
            p.text_centered("Text", x, y, 15.0 * k, true, ink);
        }
        Cmd::Tool(Tool::Number) => {
            let (x, y) = at(21.0, 21.0);
            p.disc(x, y, 12.0 * k, ink);
            p.text_centered("1", x, y, 15.0 * k, true, 0xFFFFFFFF);
        }
        Cmd::Tool(Tool::Mosaic) => {
            for i in 0..16 {
                let (cx, cy) = (i % 4, i / 4);
                let c = if (cx + cy) % 2 == 0 { ink } else { 0xFFBDBDBD };
                let (x0, y0) = at(10.0 + cx as f32 * 5.5, 10.0 + cy as f32 * 5.5);
                let (x1, y1) = at(15.5 + cx as f32 * 5.5, 15.5 + cy as f32 * 5.5);
                p.fill_rect(rect(x0 as i32, y0 as i32, x1 as i32, y1 as i32), c);
            }
        }
        Cmd::Undo => turn(&|x| x),
        Cmd::Redo => turn(&|x| 42.0 - x),
        Cmd::Copy => {
            let w = 0xFFFFFFFF;
            line(
                &[
                    (15.0, 26.0),
                    (11.0, 26.0),
                    (11.0, 10.0),
                    (24.0, 10.0),
                    (24.0, 13.0),
                ],
                w,
                2.2,
            );
            boxed(17.0, 15.0, 14.0, 17.0, w, 2.4);
        }
        Cmd::Pin => {
            fill(&[(16.0, 9.0), (26.0, 9.0), (25.0, 20.0), (17.0, 20.0)], ink);
            line(&[(12.5, 21.0), (29.5, 21.0)], ink, 3.0);
            line(&[(21.0, 22.0), (21.0, 33.0)], ink, 2.0);
        }
        Cmd::Save => {
            boxed(10.0, 10.0, 22.0, 22.0, ink, 2.4);
            boxed(15.0, 10.0, 12.0, 7.0, ink, 2.0);
            boxed(14.0, 22.0, 14.0, 10.0, ink, 2.0);
        }
        Cmd::Close => {
            line(&[(12.0, 12.0), (30.0, 30.0)], 0xFFE53935, 2.6);
            line(&[(30.0, 12.0), (12.0, 30.0)], 0xFFE53935, 2.6);
        }
        Cmd::Color(i) => {
            let (x, y) = at(21.0, 21.0);
            p.disc(x, y, 12.5 * k, INK);
            p.disc(x, y, 11.5 * k, opaque(COLORS[i]));
        }
        Cmd::Level(i) => {
            let half = [11.0, 11.0, 10.0][i];
            line(
                &[(21.0 - half, 21.0), (21.0 + half, 21.0)],
                ink,
                [2.0, 5.0, 9.0][i],
            );
        }
    }
}
