//! The automatic finish: once a Klondike game can only be won, the cards left
//! on the table fly to the foundations by themselves, one after another.
//!
//! A card belongs to its foundation as soon as it takes off; until it lands it
//! is drawn at its place in the air instead.

use std::time::Duration;
use web_time::Instant;

use crate::game::{Card, Game, Pile};
use crate::layout::{Layout, Placed};

const FRAME: Duration = Duration::from_millis(16);
/// Lets the player see their own move land first.
const LEAD_IN: Duration = Duration::from_millis(250);
/// Time between take-offs, and how long each card is in the air.
const GAP: Duration = Duration::from_millis(80);
const FLIGHT: Duration = Duration::from_millis(280);
/// The longest step between two ticks, so that nothing is skipped after the
/// animation was held up (by the menu, or a slow frame).
const MAX_STEP: Duration = Duration::from_millis(50);

struct Flight {
    card: Card,
    foundation: usize,
    from: (i32, i32),
    age: Duration,
}

pub struct Finish {
    /// In take-off order, which is also the order they land in.
    flights: Vec<Flight>,
    launch_in: Duration,
    last: Instant,
    pub next_tick: Instant,
}

impl Finish {
    pub fn new(now: Instant) -> Self {
        Finish { flights: Vec::new(), launch_in: LEAD_IN, last: now, next_tick: now + FRAME }
    }

    /// Advance to `now`. Returns true if a card took off or landed, which
    /// changes the table under the flying cards.
    pub fn tick(&mut self, now: Instant, g: &mut Game, l: &Layout) -> bool {
        self.next_tick = now + FRAME;
        let dt = now.saturating_duration_since(self.last).min(MAX_STEP);
        self.last = now;
        let before = self.flights.len();
        for f in &mut self.flights {
            f.age += dt;
        }
        self.flights.retain(|f| f.age < FLIGHT);
        let mut changed = self.flights.len() != before;

        self.launch_in = self.launch_in.saturating_sub(dt);
        if self.launch_in.is_zero() {
            let mut placed: Vec<Placed> = Vec::new();
            l.place(g, &mut placed);
            if let Some((from, foundation)) = g.finish_step() {
                let p = placed.iter().rfind(|p| p.pile == from).expect("the card was on the table");
                self.flights.push(Flight { card: p.card, foundation, from: (p.x, p.y), age: Duration::ZERO });
                self.launch_in = GAP;
                changed = true;
            }
        }
        changed
    }

    /// Every card is home.
    pub fn done(&self, g: &Game) -> bool {
        g.won() && self.flights.is_empty()
    }

    /// How many cards are still on their way to foundation `f`.
    pub fn in_air(&self, f: usize) -> usize {
        self.flights.iter().filter(|x| x.foundation == f).count()
    }

    /// Put the cards in the air down at once (their paths no longer fit the
    /// window).
    pub fn land(&mut self) {
        self.flights.clear();
    }

    /// The flying cards and where they are now, bottom one first.
    pub fn cards<'a>(&'a self, l: &'a Layout) -> impl Iterator<Item = (Card, i32, i32)> + 'a {
        self.flights.iter().map(|f| {
            let t = f.age.as_secs_f32() / FLIGHT.as_secs_f32();
            // Speed up, then slow down into place.
            let t = t * t * (3.0 - 2.0 * t);
            let to = l.slot(Pile::Foundation(f.foundation));
            let at = |a: i32, b: i32| a + ((b - a) as f32 * t).round() as i32;
            (f.card, at(f.from.0, to.0), at(f.from.1, to.1))
        })
    }
}
