//! Các ghi chú vẽ trên ảnh và lịch sử hoàn tác.
use crate::geom::*;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Move,
    Pen,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Highlight,
    Text,
    Number,
    Mosaic,
}

pub const COLORS: [u32; 7] = [
    0xE53935, 0xFB8C00, 0xFDD835, 0x43A047, 0x1E88E5, 0x212121, 0xFFFFFF,
];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Pen(Vec<Pt>),
    Highlight(Vec<Pt>),
    Line(Pt, Pt),
    Arrow(Pt, Pt),
    Rect(Rect),
    Ellipse(Rect),
    /// Góc trên trái, nội dung và kích thước đã đo (điểm ảnh).
    Text {
        at: Pt,
        text: String,
        size: (i32, i32),
    },
    Number {
        at: Pt,
        n: u32,
    },
    Mosaic(Rect),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub color: u32,
    /// Bề dày nét, cỡ chữ, bán kính số hoặc cạnh ô che mờ, tuỳ loại hình.
    pub size: f32,
}

/// Kích thước theo công cụ, mức nét (0..=2) và tỉ lệ DPI.
pub fn tool_size(tool: Tool, level: usize, scale: f32) -> f32 {
    let table: [f32; 3] = match tool {
        Tool::Highlight => [12.0, 20.0, 32.0],
        Tool::Text => [18.0, 26.0, 38.0],
        Tool::Number => [14.0, 20.0, 28.0],
        Tool::Mosaic => [10.0, 14.0, 22.0],
        _ => [2.0, 4.0, 8.0],
    };
    (table[level.min(2)] * scale).round().max(1.0)
}

impl Shape {
    pub fn tool(&self) -> Tool {
        match self.kind {
            Kind::Pen(_) => Tool::Pen,
            Kind::Highlight(_) => Tool::Highlight,
            Kind::Line(..) => Tool::Line,
            Kind::Arrow(..) => Tool::Arrow,
            Kind::Rect(_) => Tool::Rect,
            Kind::Ellipse(_) => Tool::Ellipse,
            Kind::Text { .. } => Tool::Text,
            Kind::Number { .. } => Tool::Number,
            Kind::Mosaic(_) => Tool::Mosaic,
        }
    }

    /// Khung bao mọi điểm ảnh mà hình có thể chạm tới.
    pub fn bounds(&self) -> Rect {
        let pad = self.size as i32 / 2 + 2;
        match &self.kind {
            Kind::Pen(p) | Kind::Highlight(p) => {
                let first = p.first().copied().unwrap_or_default();
                p.iter()
                    .fold(Rect::span(first, first), |r, q| {
                        rect(r.l.min(q.x), r.t.min(q.y), r.r.max(q.x), r.b.max(q.y))
                    })
                    .inflate(pad)
            }
            Kind::Line(a, b) => Rect::span(*a, *b).inflate(pad),
            Kind::Arrow(a, b) => Rect::span(*a, *b).inflate(arrow_head(self.size) as i32 + 2),
            Kind::Rect(r) | Kind::Ellipse(r) => r.inflate(pad),
            Kind::Text { at, size, .. } => Rect::xywh(at.x, at.y, size.0, size.1).inflate(2),
            Kind::Number { at, .. } => Rect::span(*at, *at).inflate(self.size as i32 + 2),
            Kind::Mosaic(r) => *r,
        }
    }

    /// Hình rỗng (bấm mà không kéo) thì không đáng giữ lại.
    pub fn is_trivial(&self) -> bool {
        match &self.kind {
            Kind::Line(a, b) | Kind::Arrow(a, b) => (a.x - b.x).abs() + (a.y - b.y).abs() < 4,
            Kind::Rect(r) | Kind::Ellipse(r) => r.w() + r.h() < 4,
            Kind::Mosaic(r) => r.is_empty(),
            Kind::Text { text, .. } => text.trim().is_empty(),
            Kind::Pen(p) | Kind::Highlight(p) => p.is_empty(),
            Kind::Number { .. } => false,
        }
    }

    pub fn hit(&self, p: Pt, tol: f32) -> bool {
        let reach = self.size / 2.0 + tol;
        match &self.kind {
            Kind::Pen(v) | Kind::Highlight(v) => match v.as_slice() {
                [only] => dist_to_segment(p, *only, *only) <= reach,
                v => v
                    .windows(2)
                    .any(|s| dist_to_segment(p, s[0], s[1]) <= reach),
            },
            Kind::Line(a, b) | Kind::Arrow(a, b) => dist_to_segment(p, *a, *b) <= reach,
            // Chỉ bắt vào viền, để phần ruột vẫn kéo được cả vùng chọn.
            Kind::Rect(r) => {
                let d = reach.ceil() as i32;
                r.inflate(d).contains(p) && !r.inflate(-d).contains(p)
            }
            Kind::Ellipse(r) => {
                let (rx, ry) = (r.w() as f32 / 2.0, r.h() as f32 / 2.0);
                let (x, y) = (p.x as f32 - r.l as f32 - rx, p.y as f32 - r.t as f32 - ry);
                let inside = |rx: f32, ry: f32| {
                    rx > 0.0 && ry > 0.0 && (x / rx).powi(2) + (y / ry).powi(2) <= 1.0
                };
                inside(rx + reach, ry + reach) && !inside(rx - reach, ry - reach)
            }
            Kind::Number { at, .. } => dist_to_segment(p, *at, *at) <= self.size + tol,
            Kind::Text { .. } | Kind::Mosaic(_) => self.bounds().contains(p),
        }
    }

    pub fn moved(&self, dx: i32, dy: i32) -> Shape {
        let m = |p: &Pt| pt(p.x + dx, p.y + dy);
        let kind = match &self.kind {
            Kind::Pen(v) => Kind::Pen(v.iter().map(m).collect()),
            Kind::Highlight(v) => Kind::Highlight(v.iter().map(m).collect()),
            Kind::Line(a, b) => Kind::Line(m(a), m(b)),
            Kind::Arrow(a, b) => Kind::Arrow(m(a), m(b)),
            Kind::Rect(r) => Kind::Rect(r.offset(dx, dy)),
            Kind::Ellipse(r) => Kind::Ellipse(r.offset(dx, dy)),
            Kind::Text { at, text, size } => Kind::Text {
                at: m(at),
                text: text.clone(),
                size: *size,
            },
            Kind::Number { at, n } => Kind::Number { at: m(at), n: *n },
            Kind::Mosaic(r) => Kind::Mosaic(r.offset(dx, dy)),
        };
        Shape { kind, ..*self }
    }
}

/// Chiều dài đầu mũi tên theo bề dày nét.
pub fn arrow_head(width: f32) -> f32 {
    width * 4.0 + 8.0
}

/// Danh sách hình kèm lịch sử. Mỗi bước là một ảnh chụp danh sách; các hình dùng
/// chung qua `Rc` nên thêm, sửa, xoá, di chuyển đều hoàn tác được theo cùng một cách.
pub struct Doc {
    history: Vec<Vec<Rc<Shape>>>,
    at: usize,
}

impl Default for Doc {
    fn default() -> Self {
        Doc {
            history: vec![Vec::new()],
            at: 0,
        }
    }
}

impl Doc {
    pub fn shapes(&self) -> &[Rc<Shape>] {
        &self.history[self.at]
    }
    fn commit(&mut self, next: Vec<Rc<Shape>>) {
        self.history.truncate(self.at + 1);
        self.history.push(next);
        self.at += 1;
    }
    pub fn push(&mut self, s: Shape) {
        let mut v = self.shapes().to_vec();
        v.push(Rc::new(s));
        self.commit(v);
    }
    pub fn replace(&mut self, i: usize, s: Shape) {
        let mut v = self.shapes().to_vec();
        v[i] = Rc::new(s);
        self.commit(v);
    }
    pub fn remove(&mut self, i: usize) {
        let mut v = self.shapes().to_vec();
        v.remove(i);
        self.commit(v);
    }
    pub fn can_undo(&self) -> bool {
        self.at > 0
    }
    pub fn can_redo(&self) -> bool {
        self.at + 1 < self.history.len()
    }
    pub fn undo(&mut self) -> bool {
        let ok = self.can_undo();
        self.at -= ok as usize;
        ok
    }
    pub fn redo(&mut self) -> bool {
        let ok = self.can_redo();
        self.at += ok as usize;
        ok
    }
    /// Hình trên cùng nằm dưới con trỏ.
    pub fn hit(&self, p: Pt, tol: f32) -> Option<usize> {
        self.shapes().iter().rposition(|s| s.hit(p, tol))
    }
    pub fn next_number(&self) -> u32 {
        let max = self.shapes().iter().filter_map(|s| match s.kind {
            Kind::Number { n, .. } => Some(n),
            _ => None,
        });
        max.max().unwrap_or(0) + 1
    }
}

/// Màu tô cho một ô che mờ, từ màu trung bình của ô.
///
/// Trung bình thuần tuý vẫn để lộ thông tin: với chuỗi ngắn như số điện thoại, có thể
/// thử từng khả năng rồi so màu. Làm tròn về 16 mức mỗi kênh bỏ bớt phần thông tin đó
/// mà ảnh nhìn vẫn tự nhiên.
pub fn mosaic_color(avg: [u32; 3]) -> [u32; 3] {
    avg.map(|c| (c + 8) / 17 * 17)
}

/// Che mờ `r` trên ảnh rộng `w` điểm, chỉ ghi trong `clip`. Màu lấy từ `src`,
/// hoặc từ chính `dst` nếu không có.
pub fn pixelate(dst: &mut [u32], src: Option<&[u32]>, w: i32, r: Rect, block: i32, clip: Rect) {
    let h = dst.len() as i32 / w.max(1);
    let full = r.intersect(rect(0, 0, w, h));
    let block = block.max(2);
    for y in (r.t..r.b).step_by(block as usize) {
        for x in (r.l..r.r).step_by(block as usize) {
            let cell = Rect::xywh(x, y, block, block).intersect(full);
            let out = cell.intersect(clip);
            if out.is_empty() {
                continue;
            }
            let row = |y: i32, c: Rect| (y * w + c.l) as usize..(y * w + c.r) as usize;
            let from: &[u32] = src.unwrap_or(dst);
            let mut sum = [0u32; 3];
            for cy in cell.t..cell.b {
                for px in &from[row(cy, cell)] {
                    sum[0] += px >> 16 & 255;
                    sum[1] += px >> 8 & 255;
                    sum[2] += px & 255;
                }
            }
            let n = (cell.w() * cell.h()) as u32;
            let [cr, cg, cb] = mosaic_color(sum.map(|c| c / n));
            for oy in out.t..out.b {
                dst[row(oy, out)].fill(cr << 16 | cg << 8 | cb);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(n: u32) -> Shape {
        Shape {
            kind: Kind::Number { at: pt(0, 0), n },
            color: 0,
            size: 20.0,
        }
    }

    #[test]
    fn undo_covers_add_move_delete() {
        let mut d = Doc::default();
        assert!(!d.undo());
        d.push(number(1));
        d.replace(0, d.shapes()[0].moved(5, 5));
        d.remove(0);
        assert!(d.shapes().is_empty());
        d.undo();
        assert_eq!(d.shapes()[0].kind, Kind::Number { at: pt(5, 5), n: 1 });
        d.undo();
        assert_eq!(d.shapes()[0].kind, Kind::Number { at: pt(0, 0), n: 1 });
        assert!(d.redo() && d.can_redo());
        d.push(number(2));
        assert!(!d.can_redo(), "vẽ hình mới phải xoá nhánh làm lại");
    }

    #[test]
    fn numbering_follows_undo() {
        let mut d = Doc::default();
        for i in 1..=3 {
            assert_eq!(d.next_number(), i);
            d.push(number(i));
        }
        d.undo();
        assert_eq!(d.next_number(), 3);
    }

    #[test]
    fn outlines_are_hit_on_the_border_only() {
        for kind in [
            Kind::Rect(rect(0, 0, 100, 60)),
            Kind::Ellipse(rect(0, 0, 100, 60)),
        ] {
            let s = Shape {
                kind,
                color: 0,
                size: 4.0,
            };
            assert!(s.hit(pt(0, 30), 3.0));
            assert!(!s.hit(pt(50, 30), 3.0));
        }
    }

    #[test]
    fn hit_prefers_topmost() {
        let mut d = Doc::default();
        d.push(number(1));
        d.push(number(2));
        assert_eq!(d.hit(pt(3, 3), 2.0), Some(1));
        assert_eq!(d.hit(pt(300, 3), 2.0), None);
    }

    #[test]
    fn mosaic_flattens_blocks_and_respects_clip() {
        // Kẻ sọc đen trắng 8x8, che ô 4x4 ở góc (2,2), chỉ ghi nửa trái.
        let src: Vec<u32> = (0..64)
            .map(|i| if i % 2 == 0 { 0xFFFFFF } else { 0 })
            .collect();
        let mut dst = src.clone();
        pixelate(&mut dst, None, 8, rect(2, 2, 6, 6), 4, rect(0, 0, 4, 8));
        for y in 0..8 {
            for x in 0..8 {
                let i = y * 8 + x;
                if (2..4).contains(&x) && (2..6).contains(&y) {
                    assert_eq!(dst[i], 0x777777);
                } else {
                    assert_eq!(dst[i], src[i]);
                }
            }
        }
    }

    #[test]
    fn mosaic_survives_out_of_bounds() {
        let mut px = vec![0x123456u32; 16];
        pixelate(
            &mut px,
            None,
            4,
            rect(-7, -7, 50, 50),
            5,
            rect(-9, -9, 99, 99),
        );
        assert!(px.iter().all(|p| *p == px[0]));
    }

    #[test]
    fn mosaic_keeps_pure_black_and_white() {
        assert_eq!(mosaic_color([0, 255, 0]), [0, 255, 0]);
    }
}
