//! Hình học trên lưới điểm ảnh.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Pt {
    pub x: i32,
    pub y: i32,
}

pub fn pt(x: i32, y: i32) -> Pt {
    Pt { x, y }
}

/// Hình chữ nhật nửa mở: chứa `l..r` và `t..b`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

pub fn rect(l: i32, t: i32, r: i32, b: i32) -> Rect {
    Rect { l, t, r, b }
}

impl Rect {
    pub fn xywh(x: i32, y: i32, w: i32, h: i32) -> Rect {
        rect(x, y, x + w, y + h)
    }
    /// Hình chữ nhật có hai góc đối nhau là `a` và `b`, kéo theo hướng nào cũng được.
    pub fn span(a: Pt, b: Pt) -> Rect {
        rect(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }
    pub fn contains(&self, p: Pt) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
    pub fn center(&self) -> Pt {
        pt((self.l + self.r) / 2, (self.t + self.b) / 2)
    }
    pub fn inflate(&self, d: i32) -> Rect {
        rect(self.l - d, self.t - d, self.r + d, self.b + d)
    }
    pub fn offset(&self, dx: i32, dy: i32) -> Rect {
        rect(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
    pub fn intersect(&self, o: Rect) -> Rect {
        rect(
            self.l.max(o.l),
            self.t.max(o.t),
            self.r.min(o.r),
            self.b.min(o.b),
        )
    }
    /// Dời (không co giãn) để nằm trong `area`; nếu lớn hơn thì căn theo mép trái/trên.
    pub fn moved_inside(&self, area: Rect) -> Rect {
        let dx = (area.r - self.r).min(0).max(area.l - self.l);
        let dy = (area.b - self.b).min(0).max(area.t - self.t);
        self.offset(dx, dy)
    }
}

/// Tám nút kéo giãn: -1 là mép trái/trên, 1 là mép phải/dưới, 0 là điểm giữa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    pub hx: i32,
    pub hy: i32,
}

pub const HANDLES: [Handle; 8] = [
    Handle { hx: -1, hy: -1 },
    Handle { hx: 1, hy: -1 },
    Handle { hx: -1, hy: 1 },
    Handle { hx: 1, hy: 1 },
    Handle { hx: 0, hy: -1 },
    Handle { hx: 0, hy: 1 },
    Handle { hx: -1, hy: 0 },
    Handle { hx: 1, hy: 0 },
];

impl Handle {
    pub fn pos(&self, r: Rect) -> Pt {
        let pick = |h: i32, a: i32, b: i32| match h {
            -1 => a,
            1 => b,
            _ => (a + b) / 2,
        };
        pt(pick(self.hx, r.l, r.r), pick(self.hy, r.t, r.b))
    }

    /// Kéo nút tới `p`. Kéo vượt qua mép đối diện thì vùng chọn lật lại chứ không âm.
    pub fn resize(&self, r: Rect, p: Pt) -> Rect {
        let (mut a, mut b) = (pt(r.l, r.t), pt(r.r, r.b));
        match self.hx {
            -1 => a.x = p.x,
            1 => b.x = p.x,
            _ => {}
        }
        match self.hy {
            -1 => a.y = p.y,
            1 => b.y = p.y,
            _ => {}
        }
        Rect::span(a, b)
    }
}

pub fn hit_handle(r: Rect, p: Pt, tol: i32) -> Option<Handle> {
    HANDLES.into_iter().find(|h| {
        let q = h.pos(r);
        (q.x - p.x).abs() <= tol && (q.y - p.y).abs() <= tol
    })
}

pub fn dist_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (px, py) = ((p.x - a.x) as f32, (p.y - a.y) as f32);
    let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
    };
    (px - t * dx).hypot(py - t * dy)
}

/// Giữ Shift: ép đoạn thẳng về bội số 45°.
pub fn snap_45(a: Pt, b: Pt) -> Pt {
    let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
    let step = std::f32::consts::FRAC_PI_4;
    let ang = (dy.atan2(dx) / step).round() * step;
    let len = dx * ang.cos() + dy * ang.sin();
    pt(
        a.x + (len * ang.cos()).round() as i32,
        a.y + (len * ang.sin()).round() as i32,
    )
}

/// Giữ Shift: ép khung về hình vuông (hình tròn).
pub fn snap_square(a: Pt, b: Pt) -> Pt {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let d = dx.abs().max(dy.abs());
    pt(
        a.x + if dx < 0 { -d } else { d },
        a.y + if dy < 0 { -d } else { d },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_normalizes_any_direction() {
        assert_eq!(Rect::span(pt(9, 2), pt(1, 7)), rect(1, 2, 9, 7));
    }

    #[test]
    fn moved_inside_keeps_size() {
        let area = rect(0, 0, 100, 100);
        assert_eq!(
            rect(90, -5, 110, 15).moved_inside(area),
            rect(80, 0, 100, 20)
        );
        assert_eq!(
            rect(-30, 95, 170, 105).moved_inside(area),
            rect(0, 90, 200, 100)
        );
    }

    #[test]
    fn handles_resize_and_flip() {
        let r = rect(10, 10, 50, 50);
        let right = Handle { hx: 1, hy: 0 };
        assert_eq!(right.resize(r, pt(70, 999)), rect(10, 10, 70, 50));
        assert_eq!(right.resize(r, pt(5, 0)), rect(5, 10, 10, 50));
        assert_eq!(hit_handle(r, pt(51, 29), 4), Some(right));
        assert_eq!(hit_handle(r, pt(30, 30), 4), None);
    }

    #[test]
    fn shift_constraints() {
        assert_eq!(snap_45(pt(0, 0), pt(100, 8)), pt(100, 0));
        assert_eq!(snap_45(pt(0, 0), pt(50, 48)), pt(49, 49));
        assert_eq!(snap_square(pt(10, 10), pt(0, 30)), pt(-10, 30));
    }

    #[test]
    fn segment_distance() {
        assert_eq!(dist_to_segment(pt(5, 3), pt(0, 0), pt(10, 0)), 3.0);
        assert_eq!(dist_to_segment(pt(13, 4), pt(0, 0), pt(10, 0)), 5.0);
        assert_eq!(dist_to_segment(pt(3, 4), pt(0, 0), pt(0, 0)), 5.0);
    }
}
