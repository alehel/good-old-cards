//! The bouncing-cards victory cascade. Cards leave the foundations one by
//! one, fall under gravity, bounce on the bottom edge and leave a trail,
//! because the screen is never cleared while the animation runs.

use std::time::Duration;
use web_time::Instant;

use crate::art::CardArt;
use crate::game::{Card, Game, Pile, Rng};
use crate::layout::Layout;
use crate::render::{Img, Rect};

/// Physics steps per second; one card stamp is drawn per step.
const STEP_HZ: f64 = 200.0;
pub const FRAME: Duration = Duration::from_millis(16);

struct Bouncer {
    card: Card,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
}

pub struct WinAnim {
    next_f: usize,
    cur: Option<Bouncer>,
    last: Instant,
    pub next_tick: Instant,
    pub done: bool,
}

impl WinAnim {
    pub fn new(now: Instant, foundations: usize) -> Self {
        WinAnim { next_f: foundations.saturating_sub(1), cur: None, last: now, next_tick: now + FRAME, done: false }
    }

    /// Advance to `now`, stamping cards onto `canvas`. Returns the area that
    /// was drawn on, if any.
    pub fn tick(&mut self, now: Instant, g: &mut Game, l: &Layout, art: &CardArt, canvas: &mut Img, rng: &mut Rng) -> Option<Rect> {
        self.next_tick = now + FRAME;
        if self.done {
            return None;
        }
        let due = (now.saturating_duration_since(self.last).as_secs_f64() * STEP_HZ) as u32;
        if due == 0 {
            return None;
        }
        let mut drawn: Option<Rect> = None;
        let steps = due.min(40);
        self.last = if steps < due { now } else { self.last + Duration::from_secs_f64(due as f64 / STEP_HZ) };

        let s = l.cw as f32 / 71.0; // scale relative to the classic card width
        let floor = (l.table_h - l.ch) as f32;
        for _ in 0..steps {
            if self.cur.is_none() && !self.launch(g, l, art, canvas, rng, s) {
                self.done = true;
                break;
            }
            let b = self.cur.as_mut().unwrap();
            b.x += b.vx;
            b.vy += 0.06 * s;
            b.y += b.vy;
            if b.y > floor {
                b.y = floor;
                b.vy = -b.vy * 0.78;
            }
            let r = Rect { x: b.x.round() as i32, y: b.y.round() as i32, w: l.cw, h: l.ch };
            canvas.blit(art.get(b.card), r.x, r.y, l.table_h);
            // The stamp also covers the foundation slot redrawn at launch.
            drawn = Some(drawn.map_or(r, |d| d.union(r)));
            if b.x + (l.cw as f32) < 0.0 || b.x > l.w as f32 {
                self.cur = None;
            }
        }
        drawn
    }

    fn launch(&mut self, g: &mut Game, l: &Layout, art: &CardArt, canvas: &mut Img, rng: &mut Rng, s: f32) -> bool {
        let n = g.s.foundations.len();
        for k in 0..n {
            let f = (self.next_f + n - k) % n;
            let Some(card) = g.s.foundations[f].pop() else { continue };
            // Kings leave right to left, then queens, and so on.
            self.next_f = (f + n - 1) % n;
            let (x, y) = l.slot(Pile::Foundation(f));
            canvas.blit(&art.slot, x, y, l.table_h);
            if let Some(&under) = g.s.foundations[f].last() {
                canvas.blit(art.get(under), x, y, l.table_h);
            }
            let dir = if rng.below(2) == 0 { -1.0 } else { 1.0 };
            self.cur = Some(Bouncer {
                card,
                x: x as f32,
                y: y as f32,
                vx: dir * rng.range(1.8, 4.6) * s,
                vy: -rng.range(0.0, 5.0) * s,
            });
            return true;
        }
        false
    }
}
