//! Desktop geometry: displays, exposed edges and edge-position mapping.
//!
//! All coordinates are in the platform's global desktop space with the origin at
//! the top-left and `y` growing downwards (CoreGraphics global points on macOS,
//! virtual-screen pixels on Windows). Two computers never compare raw
//! coordinates: a crossing is described by the side it leaves through and a
//! fraction `t` in `0..=1` along that side's exposed length, which the receiver
//! maps onto its own geometry.

use serde::{Deserialize, Serialize};

/// Tolerance used when deciding whether two display edges touch.
const ADJACENCY_EPS: f64 = 0.5;
/// Exposed pieces shorter than this are ignored (rounding artefacts).
const MIN_SEGMENT: f64 = 1.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn left(&self) -> f64 {
        self.x
    }
    pub fn top(&self) -> f64 {
        self.y
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn is_empty(&self) -> bool {
        self.w < 1.0 || self.h < 1.0
    }
    /// Half-open containment: the right and bottom edges are outside.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    /// Euclidean distance from `p` to the rectangle (0 inside).
    pub fn distance_to(&self, p: Point) -> f64 {
        let dx = (self.x - p.x).max(0.0).max(p.x - (self.right() - 1.0));
        let dy = (self.y - p.y).max(0.0).max(p.y - (self.bottom() - 1.0));
        (dx * dx + dy * dy).sqrt()
    }
    /// Clamp a point into the last addressable pixel of the rectangle.
    pub fn clamp(&self, p: Point) -> Point {
        Point::new(
            p.x.clamp(self.x, (self.right() - 1.0).max(self.x)),
            p.y.clamp(self.y, (self.bottom() - 1.0).max(self.y)),
        )
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let l = self.left().min(o.left());
        let t = self.top().min(o.top());
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        Rect::new(l, t, r - l, b - t)
    }
}

/// A side of a display or desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    pub fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
    pub fn index(self) -> usize {
        self as usize
    }
    /// Left/right edges run vertically, so the coordinate along them is `y`.
    pub fn is_vertical_edge(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
    /// Movement component pointing out of the desktop through this side.
    pub fn outward(self, dx: f64, dy: f64) -> f64 {
        match self {
            Side::Left => -dx,
            Side::Right => dx,
            Side::Top => -dy,
            Side::Bottom => dy,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Top => "top",
            Side::Bottom => "bottom",
        }
    }
}

/// One physical display as seen by the local operating system.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Display {
    pub id: u32,
    pub rect: Rect,
    /// Backing scale factor (pixels per desktop unit).
    pub scale: f64,
    pub primary: bool,
    pub builtin: bool,
    pub name: String,
}

/// A piece of a display side that no other display covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeSegment {
    pub side: Side,
    pub display: Rect,
    /// `x` for left/right edges, `y` for top/bottom edges.
    pub fixed: f64,
    /// Start of the exposed interval along the edge.
    pub start: f64,
    /// End (exclusive) of the exposed interval along the edge.
    pub end: f64,
}

impl EdgeSegment {
    pub fn len(&self) -> f64 {
        self.end - self.start
    }
    pub fn is_empty(&self) -> bool {
        self.len() <= 0.0
    }
}

/// The set of displays that make up one computer's desktop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub displays: Vec<Display>,
}

impl Layout {
    pub fn new(displays: Vec<Display>) -> Self {
        Self { displays }
    }

    pub fn is_empty(&self) -> bool {
        self.displays.is_empty()
    }

    pub fn bounds(&self) -> Rect {
        let mut it = self.displays.iter();
        match it.next() {
            None => Rect::default(),
            Some(first) => it.fold(first.rect, |acc, d| acc.union(&d.rect)),
        }
    }

    pub fn primary(&self) -> Option<&Display> {
        self.displays
            .iter()
            .find(|d| d.primary)
            .or_else(|| self.displays.first())
    }

    pub fn display_at(&self, p: Point) -> Option<&Display> {
        self.displays.iter().find(|d| d.rect.contains(p))
    }

    pub fn nearest_display(&self, p: Point) -> Option<&Display> {
        self.displays.iter().min_by(|a, b| {
            a.rect
                .distance_to(p)
                .partial_cmp(&b.rect.distance_to(p))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    }

    /// Clamp a point onto the nearest display.
    pub fn clamp(&self, p: Point) -> Point {
        match self.nearest_display(p) {
            Some(d) => d.rect.clamp(p),
            None => p,
        }
    }

    /// Exposed segments of `side`: parts of display edges from which a ray
    /// going outwards through that side hits no other display.
    pub fn exposed(&self, side: Side) -> Vec<EdgeSegment> {
        let mut out = Vec::new();
        for (i, d) in self.displays.iter().enumerate() {
            let r = d.rect;
            if r.is_empty() {
                continue;
            }
            let (fixed, start, end) = match side {
                Side::Left => (r.left(), r.top(), r.bottom()),
                Side::Right => (r.right(), r.top(), r.bottom()),
                Side::Top => (r.top(), r.left(), r.right()),
                Side::Bottom => (r.bottom(), r.left(), r.right()),
            };
            let mut covered: Vec<(f64, f64)> = Vec::new();
            for (j, e) in self.displays.iter().enumerate() {
                if i == j || e.rect.is_empty() {
                    continue;
                }
                let o = e.rect;
                // A display blocks the outward ray when part of it lies beyond
                // this edge (adjacent or further away) and it overlaps the edge
                // along its length.
                let beyond = match side {
                    Side::Left => o.left() < fixed - ADJACENCY_EPS,
                    Side::Right => o.right() > fixed + ADJACENCY_EPS,
                    Side::Top => o.top() < fixed - ADJACENCY_EPS,
                    Side::Bottom => o.bottom() > fixed + ADJACENCY_EPS,
                };
                if !beyond {
                    continue;
                }
                let (os, oe) = if side.is_vertical_edge() {
                    (o.top(), o.bottom())
                } else {
                    (o.left(), o.right())
                };
                let s = os.max(start);
                let e2 = oe.min(end);
                if e2 > s {
                    covered.push((s, e2));
                }
            }
            for (s, e) in subtract_intervals(start, end, &mut covered) {
                if e - s >= MIN_SEGMENT {
                    out.push(EdgeSegment {
                        side,
                        display: r,
                        fixed,
                        start: s,
                        end: e,
                    });
                }
            }
        }
        out.sort_by(|a, b| {
            a.start
                .partial_cmp(&b.start)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(
                    a.fixed
                        .partial_cmp(&b.fixed)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        });
        out
    }

    /// If `p` touches an exposed segment of `side` (within `tol`), return the
    /// fraction `t` along that side and the distance to the nearest segment end.
    pub fn edge_contact(&self, side: Side, p: Point, tol: f64) -> Option<EdgeContact> {
        let segs = self.exposed(side);
        contact_on(&segs, side, p, tol)
    }

    /// The point just inside the exposed edge `side` at fraction `t`.
    /// `inset` moves the point that many units into the display.
    pub fn entry_point(&self, side: Side, t: f64, inset: f64) -> Option<Point> {
        let segs = self.exposed(side);
        entry_on(&segs, side, t, inset).or_else(|| self.primary().map(|d| d.rect.center()))
    }
}

/// Where a point touches an exposed edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeContact {
    pub t: f64,
    /// Distance along the edge to the closest end of the touched segment.
    pub to_segment_end: f64,
    /// Whether that closest end is also a corner of the display (not a notch
    /// into another display).
    pub end_is_corner: bool,
}

pub(crate) fn contact_on(
    segs: &[EdgeSegment],
    side: Side,
    p: Point,
    tol: f64,
) -> Option<EdgeContact> {
    let total: f64 = segs.iter().map(EdgeSegment::len).sum();
    if total <= 0.0 {
        return None;
    }
    let (perp, along) = if side.is_vertical_edge() {
        (p.x, p.y)
    } else {
        (p.y, p.x)
    };
    let mut before = 0.0;
    for s in segs {
        // The cursor's last addressable pixel on right/bottom edges is fixed-1.
        let edge_pos = match side {
            Side::Left | Side::Top => s.fixed,
            Side::Right | Side::Bottom => s.fixed - 1.0,
        };
        let inside_along = along >= s.start - tol && along < s.end + tol;
        let near = match side {
            Side::Left | Side::Top => perp <= edge_pos + tol && perp >= edge_pos - tol - 64.0,
            Side::Right | Side::Bottom => perp >= edge_pos - tol && perp <= edge_pos + tol + 64.0,
        };
        if inside_along && near {
            let a = (along - s.start).clamp(0.0, s.len());
            let t = ((before + a) / total).clamp(0.0, 1.0);
            let d_start = a;
            let d_end = s.len() - a;
            let (dist, at_start) = if d_start <= d_end {
                (d_start, true)
            } else {
                (d_end, false)
            };
            let (disp_s, disp_e) = if side.is_vertical_edge() {
                (s.display.top(), s.display.bottom())
            } else {
                (s.display.left(), s.display.right())
            };
            let end_coord = if at_start { s.start } else { s.end };
            let end_is_corner = (end_coord - disp_s).abs() < ADJACENCY_EPS
                || (end_coord - disp_e).abs() < ADJACENCY_EPS;
            return Some(EdgeContact {
                t,
                to_segment_end: dist,
                end_is_corner,
            });
        }
        before += s.len();
    }
    None
}

pub(crate) fn entry_on(segs: &[EdgeSegment], side: Side, t: f64, inset: f64) -> Option<Point> {
    let total: f64 = segs.iter().map(EdgeSegment::len).sum();
    if total <= 0.0 {
        return None;
    }
    let target = t.clamp(0.0, 1.0) * total;
    let mut before = 0.0;
    for (i, s) in segs.iter().enumerate() {
        let last = i + 1 == segs.len();
        if target <= before + s.len() || last {
            let along = (s.start + (target - before)).clamp(s.start, s.end - 1.0);
            let inset = inset.min(match side {
                Side::Left | Side::Right => s.display.w - 1.0,
                Side::Top | Side::Bottom => s.display.h - 1.0,
            });
            return Some(match side {
                Side::Left => Point::new(s.fixed + inset, along),
                Side::Right => Point::new(s.fixed - 1.0 - inset, along),
                Side::Top => Point::new(along, s.fixed + inset),
                Side::Bottom => Point::new(along, s.fixed - 1.0 - inset),
            });
        }
        before += s.len();
    }
    None
}

/// `[start, end)` minus the union of `covered` intervals.
fn subtract_intervals(start: f64, end: f64, covered: &mut [(f64, f64)]) -> Vec<(f64, f64)> {
    covered.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = Vec::new();
    let mut cur = start;
    for &(s, e) in covered.iter() {
        if s > cur {
            out.push((cur, s.min(end)));
        }
        cur = cur.max(e);
        if cur >= end {
            break;
        }
    }
    if cur < end {
        out.push((cur, end));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disp(id: u32, x: f64, y: f64, w: f64, h: f64) -> Display {
        Display {
            id,
            rect: Rect::new(x, y, w, h),
            scale: 1.0,
            primary: id == 1,
            builtin: false,
            name: format!("D{id}"),
        }
    }

    #[test]
    fn single_display_has_full_edges() {
        let l = Layout::new(vec![disp(1, 0.0, 0.0, 1920.0, 1080.0)]);
        let r = l.exposed(Side::Right);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].start, r[0].end, r[0].fixed), (0.0, 1080.0, 1920.0));
        let c = l
            .edge_contact(Side::Right, Point::new(1919.0, 540.0), 1.0)
            .unwrap();
        assert!((c.t - 0.5).abs() < 1e-9);
        assert!(
            l.edge_contact(Side::Right, Point::new(1800.0, 540.0), 1.0)
                .is_none()
        );
        assert!(
            l.edge_contact(Side::Left, Point::new(0.0, 0.0), 1.0)
                .is_some()
        );
    }

    #[test]
    fn side_by_side_inner_edges_are_covered() {
        let l = Layout::new(vec![
            disp(1, 0.0, 0.0, 1920.0, 1080.0),
            disp(2, 1920.0, 0.0, 1920.0, 1080.0),
        ]);
        let right = l.exposed(Side::Right);
        assert_eq!(right.len(), 1);
        assert_eq!(right[0].fixed, 3840.0);
        let left = l.exposed(Side::Left);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].fixed, 0.0);
        // Top edges of both are exposed.
        assert_eq!(l.exposed(Side::Top).len(), 2);
    }

    #[test]
    fn offset_displays_expose_partial_edges() {
        // Second display is lower: the top part of display 1's right edge is exposed.
        let l = Layout::new(vec![
            disp(1, 0.0, 0.0, 1920.0, 1080.0),
            disp(2, 1920.0, 500.0, 1920.0, 1080.0),
        ]);
        let right = l.exposed(Side::Right);
        assert_eq!(right.len(), 2);
        assert_eq!(
            (right[0].fixed, right[0].start, right[0].end),
            (1920.0, 0.0, 500.0)
        );
        assert_eq!(
            (right[1].fixed, right[1].start, right[1].end),
            (3840.0, 500.0, 1580.0)
        );
    }

    #[test]
    fn entry_maps_fraction_back_to_point() {
        let l = Layout::new(vec![disp(1, 0.0, 0.0, 1512.0, 982.0)]);
        let p = l.entry_point(Side::Left, 0.5, 2.0).unwrap();
        assert_eq!(p, Point::new(2.0, 491.0));
        let p = l.entry_point(Side::Right, 1.0, 2.0).unwrap();
        assert_eq!(p, Point::new(1509.0, 981.0));
        let p = l.entry_point(Side::Top, 0.0, 0.0).unwrap();
        assert_eq!(p, Point::new(0.0, 0.0));
    }

    #[test]
    fn roundtrip_between_different_layouts() {
        let mac = Layout::new(vec![disp(1, 0.0, 0.0, 1920.0, 1080.0)]);
        let hp = Layout::new(vec![
            disp(1, 0.0, 0.0, 1536.0, 960.0),
            disp(2, -1920.0, 0.0, 1920.0, 1080.0),
        ]);
        let c = mac
            .edge_contact(Side::Right, Point::new(1919.0, 270.0), 1.0)
            .unwrap();
        assert!((c.t - 0.25).abs() < 1e-9);
        let p = hp.entry_point(Side::Left, c.t, 2.0).unwrap();
        assert_eq!(p, Point::new(-1918.0, 270.0));
    }

    #[test]
    fn rect_helpers() {
        let r = Rect::new(0.0, 0.0, 100.0, 50.0);
        assert!(r.contains(Point::new(99.0, 49.0)));
        assert!(!r.contains(Point::new(100.0, 10.0)));
        assert_eq!(r.clamp(Point::new(500.0, -3.0)), Point::new(99.0, 0.0));
        assert_eq!(r.distance_to(Point::new(102.0, 10.0)), 3.0);
    }
}
