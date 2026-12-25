//! Bố cục thanh công cụ: hai hàng, mỗi ô 42 điểm ở tỉ lệ 100%.
use crate::geom::*;
use crate::model::{COLORS, Tool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Tool(Tool),
    Undo,
    Redo,
    Copy,
    Save,
    Close,
    Pin,
    Color(usize),
    Level(usize),
}

pub const ROW1: [Cmd; 15] = [
    Cmd::Tool(Tool::Move),
    Cmd::Tool(Tool::Pen),
    Cmd::Tool(Tool::Line),
    Cmd::Tool(Tool::Arrow),
    Cmd::Tool(Tool::Rect),
    Cmd::Tool(Tool::Ellipse),
    Cmd::Tool(Tool::Highlight),
    Cmd::Tool(Tool::Text),
    Cmd::Tool(Tool::Number),
    Cmd::Tool(Tool::Mosaic),
    Cmd::Undo,
    Cmd::Redo,
    Cmd::Copy,
    Cmd::Save,
    Cmd::Close,
];

const PIN_COLUMN: usize = 12;
pub const CELL: f32 = 42.0;

fn row2() -> impl Iterator<Item = Cmd> {
    (0..COLORS.len())
        .map(Cmd::Color)
        .chain((0..3).map(Cmd::Level))
}

/// Mọi nút cùng vị trí tuyệt đối, với `at` là góc trên trái của thanh.
pub fn buttons(at: Pt, scale: f32) -> Vec<(Cmd, Rect)> {
    let c = (CELL * scale).round() as i32;
    let cell = |i: usize, row: i32| Rect::xywh(at.x + i as i32 * c, at.y + row * c, c, c);
    let first = ROW1.into_iter().enumerate().map(|(i, b)| (b, cell(i, 0)));
    // Ghim nằm ở cuối hàng hai, ngay dưới nhóm nút xuất ảnh.
    let pin = (Cmd::Pin, cell(PIN_COLUMN, 1));
    let second = row2()
        .enumerate()
        .map(move |(i, b)| (b, cell(i, 1)))
        .chain([pin]);
    first.chain(second).collect()
}

/// Đặt thanh dưới vùng chọn, căn mép phải. Hết chỗ thì lên trên, rồi mới vào trong.
pub fn place(sel: Rect, screen: Rect, scale: f32) -> Rect {
    let c = (CELL * scale).round() as i32;
    let (w, h) = (ROW1.len() as i32 * c, 2 * c);
    let gap = (10.0 * scale).round() as i32;
    // Chừa một dòng chú thích phía dưới thanh.
    let tip = (32.0 * scale).round() as i32;
    let y = if sel.b + gap + h + tip <= screen.b {
        sel.b + gap
    } else if sel.t - gap - h >= screen.t {
        sel.t - gap - h
    } else {
        sel.b.min(screen.b) - gap - h - tip
    };
    Rect::xywh(sel.r - w, y, w, h).moved_inside(screen)
}

pub fn tooltip(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::Tool(t) => match t {
            Tool::Move => "Di chuyển vùng chọn hoặc hình đã vẽ (V)",
            Tool::Pen => "Bút vẽ tự do (P)",
            Tool::Line => "Đường thẳng (L), giữ Shift để vẽ thẳng góc",
            Tool::Arrow => "Mũi tên (A)",
            Tool::Rect => "Khung chữ nhật (R), giữ Shift để vẽ vuông",
            Tool::Ellipse => "Hình elip (E), giữ Shift để vẽ tròn",
            Tool::Highlight => "Bút dạ quang (H)",
            Tool::Text => "Viết chữ (T), Shift+Enter để xuống dòng",
            Tool::Number => "Đánh số thứ tự (N)",
            Tool::Mosaic => "Che mờ thông tin (M)",
        },
        Cmd::Undo => "Hoàn tác (Ctrl+Z)",
        Cmd::Redo => "Làm lại (Ctrl+Y)",
        Cmd::Copy => "Sao chép để dán vào chat (Enter hoặc Ctrl+C)",
        Cmd::Save => "Lưu thành tệp (Ctrl+S)",
        Cmd::Close => "Đóng (Esc)",
        Cmd::Pin => "Ghim ảnh nổi trên màn hình (G)",
        Cmd::Color(i) => ["Đỏ", "Cam", "Vàng", "Xanh lá", "Xanh dương", "Đen", "Trắng"][i],
        Cmd::Level(i) => ["Nét mảnh", "Nét vừa", "Nét đậm"][i],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        l: 0,
        t: 0,
        r: 1920,
        b: 1080,
    };

    #[test]
    fn placement_prefers_below_then_above_then_inside() {
        let below = place(rect(400, 300, 1500, 700), SCREEN, 1.0);
        assert_eq!((below.r, below.t), (1500, 710));
        let above = place(rect(400, 300, 1500, 1060), SCREEN, 1.0);
        assert_eq!(above.b, 290);
        let inside = place(SCREEN, SCREEN, 1.0);
        assert!(inside.b < 1080 && inside.r == 1920);
    }

    #[test]
    fn always_inside_its_screen() {
        let second = rect(-1280, 200, 0, 1224);
        for s in [1.0, 1.25, 1.5] {
            for sel in [
                rect(-1280, 200, -1270, 210),
                rect(-20, 1200, 0, 1224),
                second,
            ] {
                let r = place(sel, second, s);
                assert_eq!(r.intersect(second), r);
            }
        }
    }

    #[test]
    fn buttons_fill_the_bar_without_overlap() {
        let bar = place(rect(400, 300, 1500, 700), SCREEN, 1.25);
        let all = buttons(pt(bar.l, bar.t), 1.25);
        assert_eq!(all.len(), 26);
        for (i, (_, a)) in all.iter().enumerate() {
            assert_eq!(a.intersect(bar), *a);
            assert!(all[i + 1..].iter().all(|(_, b)| a.intersect(*b).is_empty()));
        }
    }
}
