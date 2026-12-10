//! Klondike rules, scoring and undo. No I/O, no rendering.

use std::time::Instant;

/// Suits: 0 = clubs, 1 = diamonds, 2 = hearts, 3 = spades.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Card {
    pub suit: u8,
    pub rank: u8, // 1 (ace) ..= 13 (king)
    pub up: bool,
}

impl Card {
    pub fn red(&self) -> bool {
        self.suit == 1 || self.suit == 2
    }
    pub fn id(&self) -> usize {
        self.suit as usize * 13 + self.rank as usize - 1
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pile {
    Stock,
    Waste,
    Foundation(usize),
    Tableau(usize),
}

#[derive(Clone, Default)]
pub struct State {
    pub stock: Vec<Card>,
    pub waste: Vec<Card>,
    pub foundations: [Vec<Card>; 4],
    pub tableau: [Vec<Card>; 7],
    /// How many waste cards are fanned out (draw-three mode).
    pub waste_fan: usize,
    pub score: i32,
}

impl State {
    pub fn pile(&self, p: Pile) -> &Vec<Card> {
        match p {
            Pile::Stock => &self.stock,
            Pile::Waste => &self.waste,
            Pile::Foundation(i) => &self.foundations[i],
            Pile::Tableau(i) => &self.tableau[i],
        }
    }
    fn pile_mut(&mut self, p: Pile) -> &mut Vec<Card> {
        match p {
            Pile::Stock => &mut self.stock,
            Pile::Waste => &mut self.waste,
            Pile::Foundation(i) => &mut self.foundations[i],
            Pile::Tableau(i) => &mut self.tableau[i],
        }
    }
}

/// Small, fast xorshift64* generator; avoids pulling in a crate.
pub struct Rng(u64);

impl Rng {
    pub fn from_time() -> Self {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x1234_5678);
        Self::new(t)
    }
    pub fn new(seed: u64) -> Self {
        let mut r = Rng((seed ^ 0x9E37_79B9_7F4A_7C15) | 1);
        r.next();
        r
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() >> 40) as f32 / (1u64 << 24) as f32 * (hi - lo)
    }
}

const UNDO_LIMIT: usize = 1000;

pub struct Game {
    pub s: State,
    undo: Vec<State>,
    pub draw_three: bool,
    start: Option<Instant>,
    finished_secs: Option<u64>,
}

impl Game {
    pub fn new(draw_three: bool, rng: &mut Rng) -> Self {
        let mut deck: Vec<Card> = (0..4u8)
            .flat_map(|suit| (1..=13u8).map(move |rank| Card { suit, rank, up: false }))
            .collect();
        for i in (1..deck.len()).rev() {
            let j = rng.below(i as u64 + 1) as usize;
            deck.swap(i, j);
        }
        let mut s = State::default();
        for t in 0..7 {
            for k in 0..=t {
                let mut c = deck.pop().unwrap();
                c.up = k == t;
                s.tableau[t].push(c);
            }
        }
        s.stock = deck;
        Game { s, undo: Vec::new(), draw_three, start: None, finished_secs: None }
    }

    pub fn won(&self) -> bool {
        self.finished_secs.is_some()
    }

    pub fn running(&self) -> bool {
        self.start.is_some() && !self.won()
    }

    pub fn started_at(&self) -> Option<Instant> {
        self.start
    }

    pub fn elapsed(&self) -> u64 {
        self.finished_secs
            .unwrap_or_else(|| self.start.map(|s| s.elapsed().as_secs()).unwrap_or(0))
    }

    /// Standard scoring, with the classic -2 points per 10 seconds.
    pub fn score(&self) -> i32 {
        if self.won() {
            self.s.score
        } else {
            (self.s.score - 2 * (self.elapsed() / 10) as i32).max(0)
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() && !self.won()
    }

    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.s = self.undo.pop().unwrap();
        true
    }

    fn checkpoint(&mut self) {
        if self.start.is_none() {
            self.start = Some(Instant::now());
        }
        if self.undo.len() >= UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.undo.push(self.s.clone());
    }

    fn add_score(&mut self, d: i32) {
        self.s.score = (self.s.score + d).max(0);
    }

    pub fn can_drop(&self, cards: &[Card], to: Pile) -> bool {
        let Some(first) = cards.first() else { return false };
        match to {
            Pile::Foundation(i) => {
                if cards.len() != 1 {
                    return false;
                }
                match self.s.foundations[i].last() {
                    None => first.rank == 1,
                    Some(top) => top.suit == first.suit && first.rank == top.rank + 1,
                }
            }
            Pile::Tableau(i) => match self.s.tableau[i].last() {
                None => first.rank == 13,
                Some(top) => top.up && top.red() != first.red() && first.rank + 1 == top.rank,
            },
            _ => false,
        }
    }

    /// Can the cards from `idx` to the top of `from` be picked up?
    pub fn can_pick(&self, from: Pile, idx: usize) -> bool {
        let p = self.s.pile(from);
        if idx >= p.len() || !p[idx].up || self.won() {
            return false;
        }
        match from {
            Pile::Stock => false,
            Pile::Waste | Pile::Foundation(_) => idx + 1 == p.len(),
            Pile::Tableau(_) => true,
        }
    }

    pub fn move_cards(&mut self, from: Pile, idx: usize, to: Pile) -> bool {
        if from == to || !self.can_pick(from, idx) {
            return false;
        }
        let cards: Vec<Card> = self.s.pile(from)[idx..].to_vec();
        if !self.can_drop(&cards, to) {
            return false;
        }
        self.checkpoint();
        self.s.pile_mut(from).truncate(idx);
        self.s.pile_mut(to).extend_from_slice(&cards);

        let d = match (from, to) {
            (Pile::Waste, Pile::Tableau(_)) => 5,
            (Pile::Waste, Pile::Foundation(_)) => 10,
            (Pile::Tableau(_), Pile::Foundation(_)) => 10,
            (Pile::Foundation(_), Pile::Tableau(_)) => -15,
            _ => 0,
        };
        self.add_score(d);

        if from == Pile::Waste {
            self.s.waste_fan = self.s.waste_fan.saturating_sub(1).max(1);
        }
        if let Pile::Tableau(t) = from
            && let Some(top) = self.s.tableau[t].last_mut()
                && !top.up {
                    top.up = true;
                    self.add_score(5);
                }
        self.check_win();
        true
    }

    /// Click on the stock: deal one/three cards, or recycle the waste.
    pub fn draw(&mut self) -> bool {
        if self.won() || (self.s.stock.is_empty() && self.s.waste.is_empty()) {
            return false;
        }
        self.checkpoint();
        if self.s.stock.is_empty() {
            while let Some(mut c) = self.s.waste.pop() {
                c.up = false;
                self.s.stock.push(c);
            }
            self.s.waste_fan = 0;
            self.add_score(if self.draw_three { -20 } else { -100 });
        } else {
            let n = if self.draw_three { 3 } else { 1 };
            let mut drawn = 0;
            for _ in 0..n {
                if let Some(mut c) = self.s.stock.pop() {
                    c.up = true;
                    self.s.waste.push(c);
                    drawn += 1;
                }
            }
            self.s.waste_fan = drawn;
        }
        true
    }

    /// Flip a face-down card left on top of a tableau pile.
    pub fn flip(&mut self, t: usize) -> bool {
        match self.s.tableau[t].last() {
            Some(c) if !c.up => {
                self.checkpoint();
                self.s.tableau[t].last_mut().unwrap().up = true;
                self.add_score(5);
                true
            }
            _ => false,
        }
    }

    /// Send the top card of `from` to a foundation if it fits.
    pub fn to_foundation(&mut self, from: Pile) -> bool {
        let p = self.s.pile(from);
        let Some(&c) = p.last() else { return false };
        if !c.up || matches!(from, Pile::Foundation(_) | Pile::Stock) {
            return false;
        }
        let idx = p.len() - 1;
        (0..4).any(|f| self.can_drop(&[c], Pile::Foundation(f)) && self.move_cards(from, idx, Pile::Foundation(f)))
    }

    /// Move everything that can go to the foundations (classic right-click).
    pub fn auto_play(&mut self) -> usize {
        let mut n = 0;
        loop {
            let mut moved = false;
            for p in std::iter::once(Pile::Waste).chain((0..7).map(Pile::Tableau)) {
                if self.to_foundation(p) {
                    moved = true;
                    n += 1;
                }
            }
            if !moved {
                return n;
            }
        }
    }

    fn check_win(&mut self) {
        if self.finished_secs.is_none() && self.s.foundations.iter().all(|f| f.len() == 13) {
            let secs = self.elapsed();
            let penalty = 2 * (secs / 10) as i32;
            let bonus = if secs >= 30 { (700_000 / secs) as i32 } else { 0 };
            self.s.score = (self.s.score - penalty).max(0) + bonus;
            self.finished_secs = Some(secs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deal_is_valid() {
        let g = Game::new(false, &mut Rng::new(42));
        assert_eq!(g.s.stock.len(), 24);
        for t in 0..7 {
            assert_eq!(g.s.tableau[t].len(), t + 1);
            assert!(g.s.tableau[t].last().unwrap().up);
        }
        let mut ids: Vec<usize> = g.s.stock.iter().chain(g.s.tableau.iter().flatten()).map(|c| c.id()).collect();
        ids.sort();
        assert_eq!(ids, (0..52).collect::<Vec<_>>());
    }

    #[test]
    fn draw_and_recycle() {
        let mut g = Game::new(true, &mut Rng::new(1));
        for _ in 0..8 {
            assert!(g.draw());
        }
        assert!(g.s.stock.is_empty());
        assert_eq!(g.s.waste.len(), 24);
        assert!(g.draw());
        assert_eq!(g.s.stock.len(), 24);
        assert!(g.s.stock.iter().all(|c| !c.up));
        assert!(g.undo());
        assert_eq!(g.s.waste.len(), 24);
    }

    #[test]
    fn rules() {
        let mut g = Game::new(false, &mut Rng::new(7));
        g.s.tableau[0] = vec![Card { suit: 0, rank: 8, up: true }];
        g.s.tableau[1] = vec![Card { suit: 2, rank: 7, up: true }];
        g.s.tableau[2] = vec![Card { suit: 3, rank: 7, up: true }];
        assert!(!g.move_cards(Pile::Tableau(2), 0, Pile::Tableau(0)));
        assert!(g.move_cards(Pile::Tableau(1), 0, Pile::Tableau(0)));
        assert!(g.s.tableau[1].is_empty());
        g.s.tableau[3] = vec![Card { suit: 1, rank: 1, up: true }];
        assert!(g.to_foundation(Pile::Tableau(3)));
        assert_eq!(g.s.foundations[0].len(), 1);
    }

    #[test]
    fn winning_scores_and_freezes() {
        let mut g = Game::new(false, &mut Rng::new(3));
        g.s = State::default();
        for s in 0..4u8 {
            for r in 1..=13u8 {
                g.s.tableau[s as usize].insert(0, Card { suit: s, rank: r, up: true });
            }
        }
        assert_eq!(g.auto_play(), 52);
        assert!(g.won());
        assert!(!g.can_undo());
    }
}
