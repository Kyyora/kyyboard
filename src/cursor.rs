//! Getting out of the way of the mouse pointer: the see-through circle, fading, and
//! moving to another spot. Only decides what should happen; `app` carries it out.

use crate::gfx::Rect;
use crate::settings::CursorEffect;
use std::time::{Duration, Instant};

/// How quickly the keyboard reacts, as the time constant of an exponential ease.
const EASE_SECS: f32 = 0.05;
/// How long the pointer has to be gone before things go back to normal.
const CALM: Duration = Duration::from_millis(450);

/// How see-through the circle is at a distance from its center (0) to its rim (1).
/// It falls off so gradually, and arrives at zero so flat, that no rim can be seen.
pub fn clearing(t: f32) -> f32 {
    const OPEN: f32 = 0.18;
    let x = ((t - OPEN) / (1.0 - OPEN)).clamp(0.0, 1.0);
    1.0 - x * x * x * (x * (x * 6.0 - 15.0) + 10.0)
}

fn distance(p: (f32, f32), r: Rect) -> f32 {
    let dx = (r.x - p.0).max(p.0 - r.right()).max(0.0);
    let dy = (r.y - p.1).max(p.1 - r.bottom()).max(0.0);
    dx.hypot(dy)
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// The best place to move to: the opposite edge of the screen, if that is really elsewhere.
pub fn other_spot(home: Rect, work: Rect, margin: f32) -> Option<(f32, f32)> {
    let (top, bottom) = (work.y + margin, work.bottom() - margin - home.h);
    let (left, right) = (work.x + margin, work.right() - margin - home.w);
    let y = if home.cy() > work.cy() { top } else { bottom };
    let x = if home.cx() > work.cx() { left } else { right };
    let fits = |(x, y): &(f32, f32)| *x >= work.x && *y >= work.y && !overlaps(Rect::new(*x, *y, home.w, home.h), home.inset(-margin));
    [(home.x, y), (x, home.y)].into_iter().find(fits)
}

pub struct Situation {
    pub effect: CursorEffect,
    /// `None` while the pointer is hidden, as it often is while typing or in games.
    pub pointer: Option<(f32, f32)>,
    /// Where the keyboard belongs, and where it is now.
    pub home: Rect,
    pub now: Rect,
    pub radius: f32,
    /// How much disappears, 0..1.
    pub clearness: f32,
    pub margin: f32,
}

pub struct Reaction {
    /// Multiplies the opacity of the whole keyboard.
    pub dim: f32,
    /// Strength of the see-through circle, 0..1.
    pub circle: f32,
    /// The pointer is at the circle's distance, or was a moment ago.
    pub near: bool,
    /// The keyboard should be at its other spot.
    pub away: bool,
    last: Option<Instant>,
    calm_since: Option<Instant>,
}

impl Default for Reaction {
    fn default() -> Self {
        Reaction { dim: 1.0, circle: 0.0, near: false, away: false, last: None, calm_since: None }
    }
}

impl Reaction {
    /// Advances to `now`. Returns whether something is still going on.
    pub fn step(&mut self, now: Instant, s: &Situation) -> bool {
        let dt = self.last.replace(now).map_or(0.015, |t| (now - t).as_secs_f32().min(0.05));
        let reach = match s.effect {
            CursorEffect::Circle => s.radius,
            _ => s.margin,
        };
        // Moved away, what matters is whether the pointer is still where the keyboard belongs.
        let place = if self.away { s.home } else { s.now };
        let close = s.effect != CursorEffect::Off && s.pointer.is_some_and(|p| distance(p, place) < reach);
        let followed = self.away && !close && s.pointer.is_some_and(|p| distance(p, s.now) < s.margin);
        if close {
            self.calm_since = None;
            self.near = true;
        } else if self.near && (followed || now - *self.calm_since.get_or_insert(now) >= CALM) {
            self.near = false;
        }

        let circle = if close && s.effect == CursorEffect::Circle { 1.0 } else { 0.0 };
        let dim = match s.effect {
            CursorEffect::Fade if close => 1.0 - s.clearness,
            // Fades out, changes place while invisible, and fades back in.
            CursorEffect::Move if self.near != self.away => 0.0,
            _ => 1.0,
        };
        let ease = 1.0 - (-dt / EASE_SECS).exp();
        let approach = |v: f32, to: f32| if (to - v).abs() < 0.02 { to } else { v + (to - v) * ease };
        self.circle = approach(self.circle, circle);
        self.dim = approach(self.dim, dim);
        if s.effect == CursorEffect::Move && self.dim == 0.0 {
            self.away = self.near;
        }
        self.near || self.away || self.circle != circle || self.dim != dim || self.dim == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Rect = Rect::new(500.0, 800.0, 900.0, 250.0);
    const SCREEN: Rect = Rect::new(0.0, 0.0, 1920.0, 1080.0);

    /// Runs the reaction for a while with the pointer in one place.
    fn run(r: &mut Reaction, t: &mut Instant, effect: CursorEffect, pointer: Option<(f32, f32)>, ms: u64) -> bool {
        let spot = other_spot(HOME, SCREEN, 24.0).unwrap();
        let mut busy = false;
        for _ in 0..ms / 15 {
            *t += Duration::from_millis(15);
            let now = if r.away { Rect::new(spot.0, spot.1, HOME.w, HOME.h) } else { HOME };
            busy = r.step(*t, &Situation { effect, pointer, home: HOME, now, radius: 170.0, clearness: 0.9, margin: 16.0 });
        }
        busy
    }

    #[test]
    fn the_circle_has_no_visible_rim() {
        assert_eq!(clearing(0.0), 1.0);
        assert_eq!(clearing(1.0), 0.0);
        let steps: Vec<f32> = (0..=100).map(|i| clearing(i as f32 / 100.0)).collect();
        for pair in steps.windows(2) {
            assert!((0.0..0.024).contains(&(pair[0] - pair[1])), "a visible step");
        }
        assert!(steps[95] < 0.01, "the rim must fade out completely");
    }

    #[test]
    fn fades_only_under_the_pointer() {
        let (mut r, mut t) = (Reaction::default(), Instant::now());
        assert!(!run(&mut r, &mut t, CursorEffect::Fade, Some((100.0, 100.0)), 300));
        assert_eq!(r.dim, 1.0);
        run(&mut r, &mut t, CursorEffect::Fade, Some((900.0, 900.0)), 600);
        assert!((r.dim - 0.1).abs() < 0.001);
        assert!(!run(&mut r, &mut t, CursorEffect::Fade, None, 1200), "a hidden pointer is not in the way");
        assert_eq!(r.dim, 1.0);
    }

    #[test]
    fn moves_away_and_comes_back() {
        let (mut r, mut t) = (Reaction::default(), Instant::now());
        run(&mut r, &mut t, CursorEffect::Move, Some((900.0, 900.0)), 900);
        assert!(r.away && r.dim == 1.0);
        run(&mut r, &mut t, CursorEffect::Move, Some((900.0, 900.0)), 5000);
        assert!(r.away, "stays away as long as the pointer is there");
        assert!(!run(&mut r, &mut t, CursorEffect::Move, Some((100.0, 500.0)), 2000));
        assert!(!r.away && r.dim == 1.0);
    }

    #[test]
    fn following_the_keyboard_sends_it_home() {
        let (mut r, mut t) = (Reaction::default(), Instant::now());
        run(&mut r, &mut t, CursorEffect::Move, Some((900.0, 900.0)), 900);
        run(&mut r, &mut t, CursorEffect::Move, Some((900.0, 100.0)), 350);
        assert!(!r.away);
    }

    #[test]
    fn a_keyboard_that_fills_the_screen_has_nowhere_to_go() {
        assert_eq!(other_spot(SCREEN.inset(60.0), SCREEN, 24.0), None);
        assert_eq!(other_spot(HOME, SCREEN, 24.0), Some((500.0, 24.0)));
    }
}
