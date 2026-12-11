//! Where everything goes on screen, derived from the window size.

use crate::game::{Card, Game, Pile};

pub struct Layout {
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
    pub fn new(w: i32, h: i32, scale: f64) -> Self {
        // Status-bar font: follows the display scale, but never gets tiny on
        // large windows or on browsers that report a misleading pixel ratio.
        let fs = ((scale * 2.0).round() as i32).max(w.min(h) / 400).max(1);
        // Tall enough for a bevelled button around one line of text.
        let status_h = 13 * fs;
        let table_h = (h - status_h).max(1);
        // Seven columns plus eight gaps of cw/7 fill the width.
        let by_width = 7 * w / 57;
        let by_height = (table_h as f32 * 0.27 / 1.4) as i32;
        let cw = by_width.min(by_height).max(24);
        let ch = (cw as f32 * 1.4).round() as i32;
        let gap = (cw / 7).max(3);
        let x0 = ((w - (7 * cw + 6 * gap)) / 2).max(0);
        let top_y = gap;
        Layout {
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
            fan_up: ((ch as f32 / 4.6) as i32).max(((table_h - top_y - 2 * ch - gap) / 12).min(ch / 3)),
            waste_dx: cw / 5,
        }
    }

    pub fn col_x(&self, i: usize) -> i32 {
        self.x0 + i as i32 * (self.cw + self.gap)
    }

    pub fn slot(&self, p: Pile) -> (i32, i32) {
        match p {
            Pile::Stock => (self.col_x(0), self.top_y),
            Pile::Waste => (self.col_x(1), self.top_y),
            Pile::Foundation(i) => (self.col_x(3 + i), self.top_y),
            Pile::Tableau(i) => (self.col_x(i), self.tab_y),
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
        let (sx, sy) = self.slot(Pile::Stock);
        for (i, &card) in s.stock.iter().enumerate() {
            out.push(Placed { pile: Pile::Stock, idx: i, x: sx, y: sy, card });
        }
        let (wx, wy) = self.slot(Pile::Waste);
        let n = s.waste.len();
        let vis = if g.draw_three { s.waste_fan.clamp(1, 3).min(n) } else { n.min(1) };
        for (i, &card) in s.waste.iter().enumerate() {
            let k = i.saturating_sub(n - vis) as i32;
            out.push(Placed { pile: Pile::Waste, idx: i, x: wx + k * self.waste_dx, y: wy, card });
        }
        for f in 0..4 {
            let (fx, fy) = self.slot(Pile::Foundation(f));
            for (i, &card) in s.foundations[f].iter().enumerate() {
                out.push(Placed { pile: Pile::Foundation(f), idx: i, x: fx, y: fy, card });
            }
        }
        for t in 0..7 {
            let (tx, mut ty) = self.slot(Pile::Tableau(t));
            let (fd, fu) = self.fan(&s.tableau[t]);
            for (i, &card) in s.tableau[t].iter().enumerate() {
                out.push(Placed { pile: Pile::Tableau(t), idx: i, x: tx, y: ty, card });
                ty += if card.up { fu } else { fd };
            }
        }
    }

    pub fn hit_card(&self, placed: &[Placed], x: i32, y: i32) -> Option<Placed> {
        placed.iter().rev().copied().find(|p| self.inside(p.x, p.y, x, y))
    }

    pub fn hit_slot(&self, x: i32, y: i32) -> Option<Pile> {
        let piles = [Pile::Stock, Pile::Waste]
            .into_iter()
            .chain((0..4).map(Pile::Foundation))
            .chain((0..7).map(Pile::Tableau));
        piles.into_iter().find(|&p| {
            let (px, py) = self.slot(p);
            self.inside(px, py, x, y)
        })
    }

    fn inside(&self, cx: i32, cy: i32, x: i32, y: i32) -> bool {
        x >= cx && x < cx + self.cw && y >= cy && y < cy + self.ch
    }
}
