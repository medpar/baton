//! Screen-edge crossing detection.
//!
//! The detector is fed every pointer sample observed on the active computer.
//! It reports a [`Crossing`] when the pointer is pushed against an armed edge
//! and every gate passes: re-armed (the pointer moved away since the last
//! switch), outside the corner dead zone, no button held (no drag), modifier
//! held when required, cooldown elapsed and the configured delay reached.

use crate::geometry::{EdgeSegment, Layout, Point, Side, contact_on};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeParams {
    /// Distance from an edge that still counts as touching it.
    pub tolerance: f64,
    /// How long the pointer must be held against the edge (0 = immediately).
    pub delay_ms: u64,
    /// Approach speed (units/s) that switches immediately, ignoring the delay.
    /// 0 disables flick switching.
    pub flick_velocity: f64,
    /// Ignore contact this close to a display corner (hot corners, Start menu).
    pub corner_dead_zone: f64,
    /// After a switch the pointer must move this far from every armed edge
    /// before another switch can trigger.
    pub rearm_distance: f64,
    /// Minimum time between two switches.
    pub cooldown_ms: u64,
    /// Do not switch while a mouse button is held.
    pub block_while_dragging: bool,
}

impl Default for EdgeParams {
    fn default() -> Self {
        Self {
            tolerance: 1.0,
            delay_ms: 0,
            flick_velocity: 0.0,
            corner_dead_zone: 12.0,
            rearm_distance: 24.0,
            cooldown_ms: 350,
            block_while_dragging: true,
        }
    }
}

/// One pointer observation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeSample {
    pub pos: Point,
    /// Raw movement reported with the sample, when the platform provides it.
    /// Needed to see pushes against an edge where the cursor is clamped.
    pub delta: Option<(f64, f64)>,
    /// Monotonic milliseconds.
    pub t_ms: u64,
    pub buttons_down: bool,
    pub modifier_held: bool,
}

/// A detected crossing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub side: Side,
    /// Fraction along the exposed length of `side`.
    pub t: f64,
    pub pos: Point,
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    side: Side,
    since_ms: u64,
    outward_seen: bool,
    approach_velocity: f64,
}

#[derive(Clone, Debug)]
pub struct EdgeDetector {
    params: EdgeParams,
    require_modifier: bool,
    segments: [Vec<EdgeSegment>; 4],
    armed: [bool; 4],
    contact: Option<Contact>,
    rearmed: bool,
    last_trigger_ms: Option<u64>,
    prev: Option<(Point, u64)>,
}

impl EdgeDetector {
    /// Build a detector for `layout` with crossings enabled on `armed` sides.
    pub fn new(
        layout: &Layout,
        armed: &[Side],
        params: EdgeParams,
        require_modifier: bool,
    ) -> Self {
        let mut flags = [false; 4];
        for s in armed {
            flags[s.index()] = true;
        }
        Self {
            params,
            require_modifier,
            segments: [
                layout.exposed(Side::Left),
                layout.exposed(Side::Right),
                layout.exposed(Side::Top),
                layout.exposed(Side::Bottom),
            ],
            armed: flags,
            contact: None,
            rearmed: true,
            last_trigger_ms: None,
            prev: None,
        }
    }

    pub fn params(&self) -> &EdgeParams {
        &self.params
    }

    pub fn has_armed_sides(&self) -> bool {
        self.armed.iter().any(|a| *a)
    }

    /// Require the pointer to leave the edges before the next crossing.
    /// Called when this computer becomes active with the cursor placed next
    /// to the edge it arrived through.
    pub fn disarm_until_away(&mut self, now_ms: u64) {
        self.rearmed = false;
        self.contact = None;
        self.last_trigger_ms = Some(now_ms);
        self.prev = None;
    }

    fn distance_to_armed(&self, p: Point) -> f64 {
        let mut best = f64::INFINITY;
        for side in Side::ALL {
            if !self.armed[side.index()] {
                continue;
            }
            for s in &self.segments[side.index()] {
                let (perp, along) = if side.is_vertical_edge() {
                    (p.x, p.y)
                } else {
                    (p.y, p.x)
                };
                let edge = match side {
                    Side::Left | Side::Top => s.fixed,
                    Side::Right | Side::Bottom => s.fixed - 1.0,
                };
                let dp = (perp - edge).abs();
                let da = if along < s.start {
                    s.start - along
                } else if along > s.end {
                    along - s.end
                } else {
                    0.0
                };
                best = best.min((dp * dp + da * da).sqrt());
            }
        }
        best
    }

    /// Feed one sample. Returns a crossing when the pointer should move to the
    /// computer on that side.
    pub fn feed(&mut self, s: EdgeSample) -> Option<Crossing> {
        let prev = self.prev.replace((s.pos, s.t_ms));
        if !self.has_armed_sides() {
            return None;
        }

        let mut hit = None;
        for side in Side::ALL {
            if !self.armed[side.index()] {
                continue;
            }
            if let Some(c) = contact_on(
                &self.segments[side.index()],
                side,
                s.pos,
                self.params.tolerance,
            ) {
                hit = Some((side, c));
                break;
            }
        }

        let Some((side, contact)) = hit else {
            self.contact = None;
            if !self.rearmed && self.distance_to_armed(s.pos) >= self.params.rearm_distance {
                self.rearmed = true;
            }
            return None;
        };

        let approach = prev
            .map(|(pp, pt)| {
                let dt = (s.t_ms.saturating_sub(pt)).max(1) as f64 / 1000.0;
                side.outward(s.pos.x - pp.x, s.pos.y - pp.y) / dt
            })
            .unwrap_or(0.0);
        let push = s.delta.map(|(dx, dy)| side.outward(dx, dy)).unwrap_or(0.0);

        let same_contact = matches!(self.contact, Some(c) if c.side == side);
        if !same_contact {
            self.contact = Some(Contact {
                side,
                since_ms: s.t_ms,
                outward_seen: false,
                approach_velocity: approach.max(0.0),
            });
        }
        let c = self.contact.as_mut().expect("contact set above");
        if push > 0.0 || approach > 0.0 {
            c.outward_seen = true;
        }
        let c = *c;

        if !self.rearmed {
            return None;
        }
        if contact.end_is_corner && contact.to_segment_end < self.params.corner_dead_zone {
            return None;
        }
        if s.buttons_down && self.params.block_while_dragging {
            return None;
        }
        if self.require_modifier && !s.modifier_held {
            return None;
        }
        if let Some(last) = self.last_trigger_ms {
            if s.t_ms.saturating_sub(last) < self.params.cooldown_ms {
                return None;
            }
        }
        if !c.outward_seen {
            return None;
        }
        let held = s.t_ms.saturating_sub(c.since_ms);
        let flick =
            self.params.flick_velocity > 0.0 && c.approach_velocity >= self.params.flick_velocity;
        if held >= self.params.delay_ms || flick {
            self.rearmed = false;
            self.last_trigger_ms = Some(s.t_ms);
            self.contact = None;
            return Some(Crossing {
                side,
                t: contact.t,
                pos: s.pos,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Display, Rect};

    fn layout() -> Layout {
        Layout::new(vec![Display {
            id: 1,
            rect: Rect::new(0.0, 0.0, 1920.0, 1080.0),
            scale: 1.0,
            primary: true,
            builtin: false,
            name: "Dell".into(),
        }])
    }

    fn sample(x: f64, y: f64, t: u64) -> EdgeSample {
        EdgeSample {
            pos: Point::new(x, y),
            delta: None,
            t_ms: t,
            buttons_down: false,
            modifier_held: false,
        }
    }

    #[test]
    fn immediate_switch_on_outward_contact() {
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], EdgeParams::default(), false);
        assert!(d.feed(sample(1900.0, 500.0, 1000)).is_none());
        let c = d.feed(sample(1919.0, 540.0, 1010)).expect("crossing");
        assert_eq!(c.side, Side::Right);
        assert!((c.t - 0.5).abs() < 1e-9);
    }

    #[test]
    fn unarmed_side_never_triggers() {
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], EdgeParams::default(), false);
        assert!(d.feed(sample(20.0, 500.0, 1000)).is_none());
        assert!(d.feed(sample(0.0, 500.0, 1010)).is_none());
    }

    #[test]
    fn rearm_requires_moving_away() {
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], EdgeParams::default(), false);
        d.feed(sample(1900.0, 500.0, 0));
        assert!(d.feed(sample(1919.0, 500.0, 1000)).is_some());
        // Still at the edge, pushing: no second trigger.
        let mut s = sample(1919.0, 500.0, 3000);
        s.delta = Some((5.0, 0.0));
        assert!(d.feed(s).is_none());
        // Move away a little (not enough) and back.
        d.feed(sample(1910.0, 500.0, 3100));
        let mut s = sample(1919.0, 500.0, 3200);
        s.delta = Some((5.0, 0.0));
        assert!(d.feed(s).is_none());
        // Move far away, then return.
        d.feed(sample(1800.0, 500.0, 3300));
        assert!(d.feed(sample(1919.0, 500.0, 3400)).is_some());
    }

    #[test]
    fn delay_requires_holding() {
        let p = EdgeParams {
            delay_ms: 200,
            ..EdgeParams::default()
        };
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], p, false);
        d.feed(sample(1900.0, 500.0, 0));
        assert!(d.feed(sample(1919.0, 500.0, 10)).is_none());
        let mut s = sample(1919.0, 500.0, 100);
        s.delta = Some((3.0, 0.0));
        assert!(d.feed(s).is_none());
        let mut s = sample(1919.0, 500.0, 215);
        s.delta = Some((3.0, 0.0));
        assert!(d.feed(s).is_some());
    }

    #[test]
    fn flick_bypasses_delay() {
        let p = EdgeParams {
            delay_ms: 500,
            flick_velocity: 2000.0,
            ..EdgeParams::default()
        };
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], p, false);
        d.feed(sample(1800.0, 500.0, 0));
        // 119 px in 20 ms = 5950 px/s
        assert!(d.feed(sample(1919.0, 500.0, 20)).is_some());
    }

    #[test]
    fn modifier_gate() {
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], EdgeParams::default(), true);
        d.feed(sample(1900.0, 500.0, 0));
        assert!(d.feed(sample(1919.0, 500.0, 10)).is_none());
        let mut s = sample(1919.0, 500.0, 20);
        s.delta = Some((4.0, 0.0));
        s.modifier_held = true;
        assert!(d.feed(s).is_some());
    }

    #[test]
    fn drag_and_corner_gates() {
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], EdgeParams::default(), false);
        d.feed(sample(1900.0, 500.0, 0));
        let mut s = sample(1919.0, 500.0, 10);
        s.buttons_down = true;
        assert!(d.feed(s).is_none());
        // Corner dead zone (top-right corner).
        d.feed(sample(1900.0, 3.0, 400));
        assert!(d.feed(sample(1919.0, 3.0, 410)).is_none());
    }

    #[test]
    fn pushing_while_clamped_counts_as_outward() {
        let mut d = EdgeDetector::new(&layout(), &[Side::Right], EdgeParams::default(), false);
        // First sample already at the edge (no approach velocity), no delta.
        assert!(d.feed(sample(1919.0, 500.0, 0)).is_none());
        let mut s = sample(1919.0, 500.0, 400);
        s.delta = Some((2.0, 0.0));
        assert!(d.feed(s).is_some());
    }

    #[test]
    fn cooldown_after_disarm() {
        let mut d = EdgeDetector::new(
            &layout(),
            &[Side::Left, Side::Right],
            EdgeParams::default(),
            false,
        );
        d.disarm_until_away(1000);
        // Arrived next to the left edge: pushing does nothing until rearmed.
        let mut s = sample(2.0, 500.0, 1100);
        s.delta = Some((-5.0, 0.0));
        assert!(d.feed(s).is_none());
        d.feed(sample(300.0, 500.0, 1200));
        let mut s = sample(0.0, 500.0, 1500);
        s.delta = Some((-5.0, 0.0));
        assert!(d.feed(s).is_some());
    }
}
