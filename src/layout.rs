//! Where everything goes on screen, derived from the window size and the
//! game being played.

use crate::game::{Card, Game, Kind, Pile};

pub struct Layout {
    pub kind: Kind,
    pub w: i32,
    pub h: i32,
    pub table_h: i32,
    pub status_h: i32,
    /// Integer scale of the status-bar font.
    pub fs: i32,
    pub cw: i32,
    pub ch: i32,
    pub gap: i32,
    pub x0: i32,
    pub top_y: i32,
    pub tab_y: i32,
    pub fan_down: i32,
    pub fan_up: i32,
    pub waste_dx: i32,
}

#[derive(Clone, Copy)]
pub struct Placed {
    pub pile: Pile,
    pub idx: usize,
    pub x: i32,
    pub y: i32,
    pub card: Card,
}

impl Layout {
    pub fn new(w: i32, h: i32, scale: f64, kind: Kind) -> Self {
        // Status-bar font: follows the display scale, but never gets tiny on
        // large windows or on browsers that report a misleading pixel ratio.
        let fs = ((scale * 2.0).round() as i32).max(w.min(h) / 400).max(1);
        // Tall enough for a bevelled button around one line of text.
        let status_h = 13 * fs;
        let table_h = (h - status_h).max(1);
        // The columns plus one more gap of cw/7 than there are columns fill
        // the width.
        let cols = kind.tableaus() as i32;
        let by_width = 7 * w / (8 * cols + 1);
        let by_height = (table_h as f32 * 0.27 / 1.4) as i32;
        let cw = by_width.min(by_height).max(24);
        let ch = (cw as f32 * 1.4).round() as i32;
        let gap = (cw / 7).max(3);
        let x0 = ((w - (cols * cw + (cols - 1) * gap)) / 2).max(0);
        let top_y = gap;
        // Long Spider and Yukon columns need tighter face-up fans.
        let deep = if kind == Kind::Klondike { 12 } else { 16 };
        Layout {
            kind,
            w,
            h,
            table_h,
            status_h,
            fs,
            cw,
            ch,
            gap,
            x0,
            top_y,
            tab_y: top_y + ch + gap,
            fan_down: (ch / 14).max(2),
            // Taller-than-wide screens (phones) get a more generous fan.
            fan_up: ((ch as f32 / 4.6) as i32).max(((table_h - top_y - 2 * ch - gap) / deep).min(ch / 3)),
            waste_dx: cw / 5,
        }
    }

    pub fn col_x(&self, i: usize) -> i32 {
        self.x0 + i as i32 * (self.cw + self.gap)
    }

    pub fn slot(&self, p: Pile) -> (i32, i32) {
        let top = |c: usize| (self.col_x(c), self.top_y);
        match (self.kind, p) {
            (_, Pile::Tableau(i)) => (self.col_x(i), self.tab_y),
            (Kind::Spider, Pile::Stock) => top(9),
            (_, Pile::Stock) => top(0),
            (_, Pile::Waste) => top(1),
            (_, Pile::Cell(i)) => top(i),
            (Kind::Spider, Pile::Foundation(i)) => top(i),
            (Kind::FreeCell, Pile::Foundation(i)) => top(4 + i),
            (_, Pile::Foundation(i)) => top(3 + i),
        }
    }

    /// Fan offsets for a tableau pile, squeezed so tall piles stay on screen.
    pub fn fan(&self, pile: &[Card]) -> (i32, i32) {
        let downs = pile.iter().filter(|c| !c.up).count() as i32;
        let ups = pile.len() as i32 - downs;
        let need = downs * self.fan_down + (ups - 1).max(0) * self.fan_up;
        let avail = (self.table_h - self.tab_y - self.ch - self.gap / 2).max(0);
        if need <= avail {
            (self.fan_down, self.fan_up)
        } else {
            let f = avail as f32 / need as f32;
            (((self.fan_down as f32 * f) as i32).max(1), ((self.fan_up as f32 * f) as i32).max(2))
        }
    }

    /// Position of every card, in back-to-front drawing order.
    pub fn place(&self, g: &Game, out: &mut Vec<Placed>) {
        out.clear();
        let s = &g.s;
        for p in g.kind.piles() {
            let (x, y) = self.slot(p);
            let pile = s.pile(p);
            let n = pile.len();
            match p {
                Pile::Waste => {
                    let vis = if g.draw_three() { s.waste_fan.clamp(1, 3).min(n) } else { n.min(1) };
                    for (i, &card) in pile.iter().enumerate() {
                        let k = i.saturating_sub(n - vis) as i32;
                        out.push(Placed { pile: p, idx: i, x: x + k * self.waste_dx, y, card });
                    }
                }
                // Spider's stock shows one stack per deal still to come.
                Pile::Stock if g.kind == Kind::Spider => {
                    let deals = n.div_ceil(10) as i32;
                    for (i, &card) in pile.iter().enumerate() {
                        let k = deals - 1 - (i / 10) as i32;
                        out.push(Placed { pile: p, idx: i, x: x - k * self.waste_dx, y, card });
                    }
                }
                Pile::Tableau(_) => {
                    let (fd, fu) = self.fan(pile);
                    let mut ty = y;
                    for (i, &card) in pile.iter().enumerate() {
                        out.push(Placed { pile: p, idx: i, x, y: ty, card });
                        ty += if card.up { fu } else { fd };
                    }
                }
                _ => {
                    for (i, &card) in pile.iter().enumerate() {
                        out.push(Placed { pile: p, idx: i, x, y, card });
                    }
                }
            }
        }
    }

    /// Is a card hidden under the rest of a squared-up pile?
    pub fn covered(&self, p: &Placed, len: usize) -> bool {
        match p.pile {
            Pile::Stock if self.kind == Kind::Spider => !(p.idx + 1).is_multiple_of(10) && p.idx + 1 != len,
            Pile::Stock | Pile::Foundation(_) | Pile::Waste | Pile::Cell(_) => p.idx + 4 < len,
            Pile::Tableau(_) => false,
        }
    }

    pub fn hit_card(&self, placed: &[Placed], x: i32, y: i32) -> Option<Placed> {
        placed.iter().rev().copied().find(|p| self.inside(p.x, p.y, x, y))
    }

    pub fn hit_slot(&self, x: i32, y: i32) -> Option<Pile> {
        self.kind.piles().into_iter().find(|&p| {
            let (px, py) = self.slot(p);
            self.inside(px, py, x, y)
        })
    }

    fn inside(&self, cx: i32, cy: i32, x: i32, y: i32) -> bool {
        x >= cx && x < cx + self.cw && y >= cy && y < cy + self.ch
    }
}
