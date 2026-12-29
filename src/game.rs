//! Rules, scoring and undo for every game. No I/O, no rendering.
//!
//! All the games share one table model (stock, waste, free cells,
//! foundations and tableau columns) and differ only in how many of each there
//! are and in which moves are allowed, so one `Game` type with a `Kind` covers
//! them all.

use web_time::Instant;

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

/// The games on offer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Klondike,
    FreeCell,
    Spider,
    Yukon,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Klondike, Kind::FreeCell, Kind::Spider, Kind::Yukon];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Klondike => "Klondike",
            Kind::FreeCell => "FreeCell",
            Kind::Spider => "Spider",
            Kind::Yukon => "Yukon",
        }
    }

    /// Used in URLs and the settings file.
    pub fn slug(self) -> &'static str {
        match self {
            Kind::Klondike => "klondike",
            Kind::FreeCell => "freecell",
            Kind::Spider => "spider",
            Kind::Yukon => "yukon",
        }
    }

    pub fn from_slug(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.slug().eq_ignore_ascii_case(s.trim()))
    }

    /// One line for the menu.
    pub fn blurb(self) -> &'static str {
        match self {
            Kind::Klondike => "The classic. Deal from the stock.",
            Kind::FreeCell => "Four free cells, every card dealt up.",
            Kind::Spider => "Two decks. Build runs of one suit.",
            Kind::Yukon => "Move any face-up stack. No stock.",
        }
    }

    /// The game's option, first one is the default: cards drawn per deal in
    /// Klondike, number of suits in Spider.
    pub fn modes(self) -> &'static [u8] {
        match self {
            Kind::Klondike => &[3, 1],
            Kind::Spider => &[1, 2, 4],
            _ => &[0],
        }
    }

    pub fn mode_label(self, mode: u8) -> String {
        match self {
            Kind::Klondike => format!("Draw {mode}"),
            Kind::Spider if mode == 1 => "1 Suit".into(),
            Kind::Spider => format!("{mode} Suits"),
            _ => String::new(),
        }
    }

    pub fn tableaus(self) -> usize {
        match self {
            Kind::Klondike | Kind::Yukon => 7,
            Kind::FreeCell => 8,
            Kind::Spider => 10,
        }
    }

    pub fn foundations(self) -> usize {
        if self == Kind::Spider { 8 } else { 4 }
    }

    pub fn cells(self) -> usize {
        if self == Kind::FreeCell { 4 } else { 0 }
    }

    pub fn has_stock(self) -> bool {
        matches!(self, Kind::Klondike | Kind::Spider)
    }

    pub fn has_score(self) -> bool {
        self != Kind::FreeCell
    }

    /// Every pile of the game, in drawing order.
    pub fn piles(self) -> Vec<Pile> {
        let mut v = Vec::new();
        if self.has_stock() {
            v.push(Pile::Stock);
        }
        if self == Kind::Klondike {
            v.push(Pile::Waste);
        }
        v.extend((0..self.cells()).map(Pile::Cell));
        v.extend((0..self.foundations()).map(Pile::Foundation));
        v.extend((0..self.tableaus()).map(Pile::Tableau));
        v
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pile {
    Stock,
    Waste,
    Cell(usize),
    Foundation(usize),
    Tableau(usize),
}

#[derive(Clone, Default)]
pub struct State {
    pub stock: Vec<Card>,
    pub waste: Vec<Card>,
    pub cells: Vec<Vec<Card>>,
    pub foundations: Vec<Vec<Card>>,
    pub tableau: Vec<Vec<Card>>,
    /// How many waste cards are fanned out (draw-three mode).
    pub waste_fan: usize,
    pub score: i32,
    pub moves: u32,
}

impl State {
    /// An empty table with the right number of piles for `kind`.
    pub fn empty(kind: Kind) -> Self {
        State {
            cells: vec![Vec::new(); kind.cells()],
            foundations: vec![Vec::new(); kind.foundations()],
            tableau: vec![Vec::new(); kind.tableaus()],
            ..Default::default()
        }
    }

    pub fn pile(&self, p: Pile) -> &Vec<Card> {
        match p {
            Pile::Stock => &self.stock,
            Pile::Waste => &self.waste,
            Pile::Cell(i) => &self.cells[i],
            Pile::Foundation(i) => &self.foundations[i],
            Pile::Tableau(i) => &self.tableau[i],
        }
    }
    fn pile_mut(&mut self, p: Pile) -> &mut Vec<Card> {
        match p {
            Pile::Stock => &mut self.stock,
            Pile::Waste => &mut self.waste,
            Pile::Cell(i) => &mut self.cells[i],
            Pile::Foundation(i) => &mut self.foundations[i],
            Pile::Tableau(i) => &mut self.tableau[i],
        }
    }
}

/// Small, fast xorshift64* generator; avoids pulling in a crate.
pub struct Rng(u64);

impl Rng {
    pub fn from_time() -> Self {
        let t = web_time::SystemTime::now()
            .duration_since(web_time::UNIX_EPOCH)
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

/// Descending by one, alternating colours (Klondike, FreeCell, Yukon).
fn alternating(lower: &Card, upper: &Card) -> bool {
    lower.up && lower.red() != upper.red() && upper.rank + 1 == lower.rank
}

/// Descending by one in the same suit (Spider runs).
fn same_suit(lower: &Card, upper: &Card) -> bool {
    lower.up && lower.suit == upper.suit && upper.rank + 1 == lower.rank
}

pub struct Game {
    pub kind: Kind,
    /// See `Kind::modes`.
    pub mode: u8,
    pub s: State,
    /// The table as it was dealt, for `reset`.
    deal: State,
    undo: Vec<State>,
    start: Option<Instant>,
    finished_secs: Option<u64>,
    /// The clock stopped here because the game is finishing itself.
    stopped_secs: Option<u64>,
}

impl Game {
    pub fn new(kind: Kind, mode: u8, rng: &mut Rng) -> Self {
        let mode = if kind.modes().contains(&mode) { mode } else { kind.modes()[0] };
        let mut deck: Vec<Card> = if kind == Kind::Spider {
            // Eight runs of thirteen, from the chosen number of suits.
            let suits: &[u8] = match mode {
                1 => &[3],
                2 => &[3, 2],
                _ => &[0, 1, 2, 3],
            };
            (0..8)
                .flat_map(|k| (1..=13u8).map(move |rank| Card { suit: suits[k % suits.len()], rank, up: false }))
                .collect()
        } else {
            (0..4u8).flat_map(|suit| (1..=13u8).map(move |rank| Card { suit, rank, up: false })).collect()
        };
        for i in (1..deck.len()).rev() {
            let j = rng.below(i as u64 + 1) as usize;
            deck.swap(i, j);
        }
        let mut s = State::empty(kind);
        match kind {
            Kind::Klondike => {
                for t in 0..7 {
                    for k in 0..=t {
                        let mut c = deck.pop().unwrap();
                        c.up = k == t;
                        s.tableau[t].push(c);
                    }
                }
                s.stock = deck;
            }
            Kind::FreeCell => {
                for (i, mut c) in deck.into_iter().enumerate() {
                    c.up = true;
                    s.tableau[i % 8].push(c);
                }
            }
            Kind::Yukon => {
                // One card in the first column; i face down and five face up
                // in column i.
                for t in 0..7 {
                    let n = if t == 0 { 1 } else { t + 5 };
                    for k in 0..n {
                        let mut c = deck.pop().unwrap();
                        c.up = k >= t;
                        s.tableau[t].push(c);
                    }
                }
            }
            Kind::Spider => {
                for t in 0..10 {
                    let n = if t < 4 { 6 } else { 5 };
                    for k in 0..n {
                        let mut c = deck.pop().unwrap();
                        c.up = k + 1 == n;
                        s.tableau[t].push(c);
                    }
                }
                s.stock = deck;
                s.score = 500;
            }
        }
        Game { kind, mode, deal: s.clone(), s, undo: Vec::new(), start: None, finished_secs: None, stopped_secs: None }
    }

    pub fn draw_three(&self) -> bool {
        self.kind == Kind::Klondike && self.mode == 3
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
            .or(self.stopped_secs)
            .unwrap_or_else(|| self.start.map(|s| s.elapsed().as_secs()).unwrap_or(0))
    }

    /// Klondike and Yukon use standard scoring with the classic -2 points per
    /// 10 seconds; Spider starts at 500, loses one per move and gains 100 per
    /// finished run.
    pub fn score(&self) -> i32 {
        if self.won() || !self.timed_score() {
            self.s.score
        } else {
            (self.s.score - 2 * (self.elapsed() / 10) as i32).max(0)
        }
    }

    fn timed_score(&self) -> bool {
        matches!(self.kind, Kind::Klondike | Kind::Yukon)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() && !self.won()
    }

    pub fn undo(&mut self) -> bool {
        if !self.can_undo() {
            return false;
        }
        self.s = self.undo.pop().unwrap();
        self.stopped_secs = None;
        true
    }

    /// Has the game been started, and not been won yet?
    pub fn can_reset(&self) -> bool {
        self.running()
    }

    /// Put the cards back as they were dealt, with the score, moves and
    /// clock starting over.
    pub fn reset(&mut self) -> bool {
        if !self.can_reset() {
            return false;
        }
        self.s = self.deal.clone();
        self.undo.clear();
        self.start = None;
        self.stopped_secs = None;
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

    /// FreeCell: how many cards can move at once, as if moved one at a time
    /// through the free cells and empty columns.
    pub fn max_move(&self, to_empty_column: bool) -> usize {
        if self.kind != Kind::FreeCell {
            return usize::MAX;
        }
        let cells = self.s.cells.iter().filter(|c| c.is_empty()).count();
        let cols = self.s.tableau.iter().filter(|c| c.is_empty()).count() - to_empty_column as usize;
        (cells + 1) << cols
    }

    pub fn can_drop(&self, cards: &[Card], to: Pile) -> bool {
        let Some(first) = cards.first() else { return false };
        match to {
            Pile::Foundation(i) => {
                if cards.len() != 1 || self.kind == Kind::Spider {
                    return false;
                }
                match self.s.foundations[i].last() {
                    None => first.rank == 1,
                    Some(top) => top.suit == first.suit && first.rank == top.rank + 1,
                }
            }
            Pile::Cell(i) => cards.len() == 1 && self.s.cells[i].is_empty(),
            Pile::Tableau(i) => {
                let top = self.s.tableau[i].last();
                if cards.len() > self.max_move(top.is_none()) {
                    return false;
                }
                match (self.kind, top) {
                    (Kind::Klondike | Kind::Yukon, None) => first.rank == 13,
                    (Kind::FreeCell | Kind::Spider, None) => true,
                    (Kind::Spider, Some(top)) => top.up && first.rank + 1 == top.rank,
                    (_, Some(top)) => alternating(top, first),
                }
            }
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
            Pile::Foundation(_) if matches!(self.kind, Kind::FreeCell | Kind::Spider) => false,
            Pile::Waste | Pile::Foundation(_) | Pile::Cell(_) => idx + 1 == p.len(),
            Pile::Tableau(_) => match self.kind {
                // Face-up Klondike cards are always in sequence, and Yukon
                // lets any face-up card move with whatever is on top of it.
                Kind::Klondike | Kind::Yukon => true,
                Kind::FreeCell => p[idx..].windows(2).all(|w| alternating(&w[0], &w[1])),
                Kind::Spider => p[idx..].windows(2).all(|w| same_suit(&w[0], &w[1])),
            },
        }
    }

    pub fn move_cards(&mut self, from: Pile, idx: usize, to: Pile) -> bool {
        if from == to || !self.can_pick(from, idx) {
            return false;
        }
        if !self.can_drop(&self.s.pile(from)[idx..], to) {
            return false;
        }
        self.checkpoint();
        self.apply_move(from, idx, to);
        match self.kind {
            Kind::Spider => {
                self.add_score(-1);
                if let Pile::Tableau(t) = to {
                    self.collect_run(t);
                }
            }
            Kind::FreeCell => self.auto_safe(),
            _ => {}
        }
        self.check_win();
        true
    }

    /// Move cards without any checks or undo point.
    fn apply_move(&mut self, from: Pile, idx: usize, to: Pile) {
        let cards: Vec<Card> = self.s.pile_mut(from).drain(idx..).collect();
        self.s.pile_mut(to).extend_from_slice(&cards);
        self.s.moves += 1;

        if self.timed_score() {
            let d = match (from, to) {
                (Pile::Waste, Pile::Tableau(_)) => 5,
                (Pile::Waste, Pile::Foundation(_)) => 10,
                (Pile::Tableau(_), Pile::Foundation(_)) => 10,
                (Pile::Foundation(_), Pile::Tableau(_)) => -15,
                _ => 0,
            };
            self.add_score(d);
        }
        if from == Pile::Waste {
            self.s.waste_fan = self.s.waste_fan.saturating_sub(1).max(1);
        }
        if let Pile::Tableau(t) = from {
            self.turn_up(t);
        }
    }

    /// Turn over a face-down card uncovered on a column.
    fn turn_up(&mut self, t: usize) {
        if let Some(top) = self.s.tableau[t].last_mut()
            && !top.up
        {
            top.up = true;
            if self.timed_score() {
                self.add_score(5);
            }
        }
    }

    /// Spider: a finished King-to-Ace run of one suit leaves the table.
    fn collect_run(&mut self, t: usize) {
        let col = &self.s.tableau[t];
        let n = col.len();
        if n < 13 || col[n - 13].rank != 13 || !self.can_pick(Pile::Tableau(t), n - 13) {
            return;
        }
        let Some(f) = self.s.foundations.iter().position(|f| f.is_empty()) else { return };
        let mut run: Vec<Card> = self.s.tableau[t].drain(n - 13..).collect();
        // Stored ace first, like the other games' foundations.
        run.reverse();
        self.s.foundations[f] = run;
        self.add_score(100);
        self.turn_up(t);
    }

    /// FreeCell: send cards home that no other card could still need.
    fn auto_safe(&mut self) {
        let home = |s: &State, suit: u8| s.foundations.iter().find(|f| f.first().is_some_and(|c| c.suit == suit)).map_or(0, |f| f.len() as u8);
        loop {
            let mut moved = false;
            let piles: Vec<Pile> = (0..4).map(Pile::Cell).chain((0..8).map(Pile::Tableau)).collect();
            for p in piles {
                let Some(&c) = self.s.pile(p).last() else { continue };
                let safe = c.rank <= 2
                    || (0..4u8).filter(|&s| Card { suit: s, rank: 1, up: true }.red() != c.red()).all(|s| home(&self.s, s) + 1 >= c.rank);
                if !safe {
                    continue;
                }
                if let Some(f) = (0..4).find(|&f| self.can_drop(&[c], Pile::Foundation(f))) {
                    let idx = self.s.pile(p).len() - 1;
                    self.apply_move(p, idx, Pile::Foundation(f));
                    moved = true;
                }
            }
            if !moved {
                return;
            }
        }
    }

    /// Click on the stock. Klondike deals one/three cards or recycles the
    /// waste; Spider deals a card onto every column, if none is empty.
    pub fn draw(&mut self) -> bool {
        if self.won() {
            return false;
        }
        match self.kind {
            Kind::Klondike => {
                if self.s.stock.is_empty() && self.s.waste.is_empty() {
                    return false;
                }
                self.checkpoint();
                if self.s.stock.is_empty() {
                    while let Some(mut c) = self.s.waste.pop() {
                        c.up = false;
                        self.s.stock.push(c);
                    }
                    self.s.waste_fan = 0;
                    self.add_score(if self.draw_three() { -20 } else { -100 });
                } else {
                    let n = if self.draw_three() { 3 } else { 1 };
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
            Kind::Spider => {
                if self.s.stock.is_empty() || self.s.tableau.iter().any(|t| t.is_empty()) {
                    return false;
                }
                self.checkpoint();
                for t in 0..10 {
                    if let Some(mut c) = self.s.stock.pop() {
                        c.up = true;
                        self.s.tableau[t].push(c);
                    }
                }
                self.s.moves += 1;
                self.add_score(-1);
                for t in 0..10 {
                    self.collect_run(t);
                }
                self.check_win();
                true
            }
            _ => false,
        }
    }

    /// Why the stock can't be dealt right now, if that needs explaining.
    pub fn draw_blocked(&self) -> Option<&'static str> {
        (self.kind == Kind::Spider && !self.s.stock.is_empty() && self.s.tableau.iter().any(|t| t.is_empty()))
            .then_some("Fill every column before dealing")
    }

    /// Flip a face-down card left on top of a tableau pile.
    pub fn flip(&mut self, t: usize) -> bool {
        match self.s.tableau[t].last() {
            Some(c) if !c.up => {
                self.checkpoint();
                self.turn_up(t);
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
        (0..self.s.foundations.len())
            .any(|f| self.can_drop(&[c], Pile::Foundation(f)) && self.move_cards(from, idx, Pile::Foundation(f)))
    }

    /// Double-click: send a card home, or somewhere sensible. FreeCell puts
    /// a card that can't go home into a free cell; Spider moves the run to
    /// the best column (same suit first, then any card, then an empty one).
    pub fn quick_move(&mut self, from: Pile, idx: usize) -> bool {
        let len = self.s.pile(from).len();
        if idx + 1 == len && self.to_foundation(from) {
            return true;
        }
        match self.kind {
            Kind::FreeCell if idx + 1 == len && matches!(from, Pile::Tableau(_)) => {
                (0..4).any(|c| self.s.cells[c].is_empty() && self.move_cards(from, idx, Pile::Cell(c)))
            }
            Kind::Spider if self.can_pick(from, idx) => {
                let card = self.s.pile(from)[idx];
                let fits = |g: &Game, t: usize| Pile::Tableau(t) != from && g.can_drop(&[card], Pile::Tableau(t));
                let best = (0..10)
                    .filter(|&t| fits(self, t))
                    .max_by_key(|&t| match self.s.tableau[t].last() {
                        Some(top) if top.suit == card.suit => 2,
                        Some(_) => 1,
                        None => 0,
                    });
                best.is_some_and(|t| self.move_cards(from, idx, Pile::Tableau(t)))
            }
            _ => false,
        }
    }

    /// Move everything that can go to the foundations (classic right-click).
    pub fn auto_play(&mut self) -> usize {
        if self.kind == Kind::Spider {
            return 0;
        }
        let piles: Vec<Pile> = std::iter::once(Pile::Waste)
            .filter(|_| self.kind == Kind::Klondike)
            .chain((0..self.kind.cells()).map(Pile::Cell))
            .chain((0..self.kind.tableaus()).map(Pile::Tableau))
            .collect();
        let mut n = 0;
        loop {
            let mut moved = false;
            for &p in &piles {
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

    /// Klondike: the stock and waste are used up, and the cards on the table
    /// can all go to the foundations without any other move. That is always
    /// so once every card is face up.
    pub fn can_finish(&self) -> bool {
        if self.kind != Kind::Klondike || self.won() || !self.s.stock.is_empty() || !self.s.waste.is_empty() {
            return false;
        }
        // A card going home never keeps another from doing so, so the order
        // doesn't matter: if this gets stuck, every order does.
        let mut home = [0u8; 4];
        for f in &self.s.foundations {
            if let Some(c) = f.last() {
                home[c.suit as usize] = c.rank;
            }
        }
        let mut left: Vec<&[Card]> = self.s.tableau.iter().map(|t| t.as_slice()).collect();
        loop {
            let mut moved = false;
            for t in &mut left {
                while let Some((c, rest)) = t.split_last()
                    && home[c.suit as usize] + 1 == c.rank
                {
                    home[c.suit as usize] = c.rank;
                    *t = rest;
                    moved = true;
                }
            }
            if !moved {
                return left.iter().all(|t| t.is_empty());
            }
        }
    }

    /// Stop the clock, so that watching the cards go home costs no points.
    pub fn stop_clock(&mut self) {
        self.stopped_secs = Some(self.elapsed());
    }

    /// Send the lowest card that fits to a foundation, and tell which column
    /// it left and which foundation it went to. There is no undo point: Undo
    /// takes back the move that started the finish.
    pub fn finish_step(&mut self) -> Option<(Pile, usize)> {
        let (_, t, f) = (0..self.s.tableau.len())
            .filter_map(|t| {
                let c = *self.s.tableau[t].last()?;
                let f = (0..self.s.foundations.len()).find(|&f| c.up && self.can_drop(&[c], Pile::Foundation(f)))?;
                Some((c.rank, t, f))
            })
            .min()?;
        let from = Pile::Tableau(t);
        self.apply_move(from, self.s.tableau[t].len() - 1, Pile::Foundation(f));
        self.check_win();
        Some((from, f))
    }

    fn check_win(&mut self) {
        if self.finished_secs.is_none() && self.s.foundations.iter().all(|f| f.len() == 13) {
            let secs = self.elapsed();
            if self.timed_score() {
                let penalty = 2 * (secs / 10) as i32;
                let bonus = if secs >= 30 { (700_000 / secs) as i32 } else { 0 };
                self.s.score = (self.s.score - penalty).max(0) + bonus;
            }
            self.finished_secs = Some(secs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up(suit: u8, rank: u8) -> Card {
        Card { suit, rank, up: true }
    }

    fn all_cards(g: &Game) -> Vec<Card> {
        let s = &g.s;
        s.stock
            .iter()
            .chain(&s.waste)
            .chain(s.cells.iter().flatten())
            .chain(s.foundations.iter().flatten())
            .chain(s.tableau.iter().flatten())
            .copied()
            .collect()
    }

    #[test]
    fn deal_is_valid() {
        let g = Game::new(Kind::Klondike, 1, &mut Rng::new(42));
        assert_eq!(g.s.stock.len(), 24);
        for t in 0..7 {
            assert_eq!(g.s.tableau[t].len(), t + 1);
            assert!(g.s.tableau[t].last().unwrap().up);
        }
        let mut ids: Vec<usize> = all_cards(&g).iter().map(|c| c.id()).collect();
        ids.sort();
        assert_eq!(ids, (0..52).collect::<Vec<_>>());
    }

    #[test]
    fn every_game_deals_a_full_deck() {
        for kind in Kind::ALL {
            for &mode in kind.modes() {
                let g = Game::new(kind, mode, &mut Rng::new(11));
                let cards = all_cards(&g);
                let n = if kind == Kind::Spider { 104 } else { 52 };
                assert_eq!(cards.len(), n, "{kind:?}");
                assert!(g.s.tableau.iter().all(|t| t.last().unwrap().up), "{kind:?}");
                let suits = cards.iter().map(|c| c.suit).fold(0u8, |m, s| m | 1 << s).count_ones();
                assert_eq!(suits, if kind == Kind::Spider { mode as u32 } else { 4 }, "{kind:?} {mode}");
                assert_eq!(Kind::from_slug(kind.slug()), Some(kind));
            }
        }
        let y = Game::new(Kind::Yukon, 0, &mut Rng::new(1));
        assert_eq!(y.s.tableau.iter().map(|t| t.len()).collect::<Vec<_>>(), [1, 6, 7, 8, 9, 10, 11]);
        assert_eq!(y.s.tableau[3].iter().filter(|c| !c.up).count(), 3);
    }

    #[test]
    fn draw_and_recycle() {
        let mut g = Game::new(Kind::Klondike, 3, &mut Rng::new(1));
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
    fn reset_restores_the_deal() {
        for kind in Kind::ALL {
            let mut g = Game::new(kind, kind.modes()[0], &mut Rng::new(5));
            let (cards, score) = (all_cards(&g), g.score());
            assert!(!g.reset(), "{kind:?}: nothing to reset yet");
            // Any legal move will do.
            let moved = g.draw()
                || kind.piles().into_iter().any(|from| {
                    (0..g.s.pile(from).len()).any(|i| kind.piles().into_iter().any(|to| g.move_cards(from, i, to)))
                });
            assert!(moved && all_cards(&g) != cards, "{kind:?}");
            assert!(g.reset());
            assert_eq!(all_cards(&g), cards, "{kind:?}");
            assert_eq!((g.score(), g.s.moves, g.elapsed()), (score, 0, 0));
            assert!(!g.running() && !g.can_undo() && !g.can_reset());
        }
    }

    #[test]
    fn rules() {
        let mut g = Game::new(Kind::Klondike, 1, &mut Rng::new(7));
        g.s.tableau[0] = vec![up(0, 8)];
        g.s.tableau[1] = vec![up(2, 7)];
        g.s.tableau[2] = vec![up(3, 7)];
        assert!(!g.move_cards(Pile::Tableau(2), 0, Pile::Tableau(0)));
        assert!(g.move_cards(Pile::Tableau(1), 0, Pile::Tableau(0)));
        assert!(g.s.tableau[1].is_empty());
        g.s.tableau[3] = vec![up(1, 1)];
        assert!(g.to_foundation(Pile::Tableau(3)));
        assert_eq!(g.s.foundations[0].len(), 1);
    }

    #[test]
    fn yukon_moves_unordered_stacks() {
        let mut g = Game::new(Kind::Yukon, 0, &mut Rng::new(7));
        g.s = State::empty(Kind::Yukon);
        g.s.tableau[0] = vec![up(0, 9)];
        g.s.tableau[1] = vec![up(1, 8), up(0, 3), up(2, 12)];
        assert!(g.move_cards(Pile::Tableau(1), 0, Pile::Tableau(0)));
        assert_eq!(g.s.tableau[0].len(), 4);
        // Empty columns only take kings.
        g.s.tableau[2] = vec![up(2, 5)];
        assert!(!g.move_cards(Pile::Tableau(2), 0, Pile::Tableau(1)));
    }

    #[test]
    fn freecell_cells_and_supermoves() {
        let mut g = Game::new(Kind::FreeCell, 0, &mut Rng::new(7));
        g.s = State::empty(Kind::FreeCell);
        g.s.foundations[0] = vec![up(0, 1), up(0, 2), up(0, 3), up(0, 4)];
        g.s.foundations[1] = vec![up(1, 1), up(1, 2), up(1, 3), up(1, 4)];
        g.s.tableau[0] = vec![up(3, 13), up(2, 10)];
        g.s.tableau[1] = vec![up(3, 11), up(1, 10), up(3, 9), up(1, 8), up(3, 7), up(1, 6)];
        for t in 2..8 {
            g.s.tableau[t] = vec![up(2, 13)];
        }
        // A run can't be picked up unless it is in sequence.
        assert!(!g.can_pick(Pile::Tableau(0), 0));
        assert!(g.can_pick(Pile::Tableau(1), 1));
        assert!(!g.move_cards(Pile::Tableau(1), 1, Pile::Tableau(0)));
        // Four free cells and no empty column: up to five cards at once.
        assert_eq!(g.max_move(false), 5);
        g.s.cells[3] = vec![up(0, 13)];
        assert_eq!(g.max_move(false), 4);
        assert!(g.move_cards(Pile::Tableau(1), 2, Pile::Tableau(0)));
        g.s.cells[3].clear();
        assert_eq!(g.s.tableau[0].len(), 6);
        // Double-click parks a card in a free cell...
        assert!(g.quick_move(Pile::Tableau(0), 5));
        assert_eq!(g.s.cells[0], vec![up(1, 6)]);
        // ...and an ace goes home, pulling safe cards after it.
        g.s.tableau[2].push(up(2, 1));
        g.s.cells[1] = vec![up(2, 2)];
        assert!(g.quick_move(Pile::Tableau(2), 1));
        assert_eq!(g.s.foundations[2].len(), 2);
        assert!(g.s.cells[1].is_empty());
    }

    #[test]
    fn spider_runs_and_deals() {
        let mut g = Game::new(Kind::Spider, 4, &mut Rng::new(7));
        assert_eq!(g.s.stock.len(), 50);
        assert!(g.draw());
        assert_eq!(g.s.stock.len(), 40);
        assert_eq!(g.score(), 499);

        g.s = State::empty(Kind::Spider);
        g.s.score = 500;
        g.s.stock = vec![Card { suit: 3, rank: 5, up: false }; 10];
        g.s.tableau[0] = vec![Card { suit: 1, rank: 4, up: false }];
        g.s.tableau[0].extend((2..=13).rev().map(|r| up(3, r)));
        g.s.tableau[1] = vec![up(2, 9), up(3, 1)];
        // Mixed suits can't be picked up together.
        assert!(!g.can_pick(Pile::Tableau(1), 0));
        // Any suit may land on a card one higher.
        assert!(g.can_drop(&[up(1, 1)], Pile::Tableau(0)));
        // Can't deal with an empty column.
        assert!(g.draw_blocked().is_some());
        assert!(!g.draw());
        for t in 2..10 {
            g.s.tableau[t] = vec![up(0, 13)];
        }
        assert!(g.move_cards(Pile::Tableau(1), 1, Pile::Tableau(0)));
        // The finished run left, and the card under it turned up.
        assert_eq!(g.s.foundations[0].len(), 13);
        assert_eq!(g.s.foundations[0].last().unwrap().rank, 13);
        assert_eq!(g.s.tableau[0], vec![up(1, 4)]);
        assert_eq!(g.score(), 500 - 1 + 100);
        assert!(g.undo());
        assert!(g.s.foundations[0].is_empty());
    }

    #[test]
    fn klondike_finishes_once_nothing_is_left_to_deal() {
        let mut g = Game::new(Kind::Klondike, 1, &mut Rng::new(3));
        assert!(!g.can_finish());
        let down = |suit, rank| Card { suit, rank, up: false };
        g.s = State::empty(Kind::Klondike);
        for s in 0..4u8 {
            g.s.foundations[s as usize] = (1..=11).map(|r| up(s, r)).collect();
        }
        g.s.tableau[0] = vec![up(0, 13), up(1, 12)];
        g.s.tableau[1] = vec![down(1, 13), up(0, 12)];
        g.s.tableau[2] = vec![up(2, 13), up(3, 12)];
        g.s.tableau[3] = vec![up(3, 13)];
        // Not while there is a card to deal or to play from the waste.
        g.s.stock = vec![down(2, 12)];
        assert!(!g.can_finish());
        g.s.waste = vec![up(2, 12)];
        g.s.stock.clear();
        assert!(!g.can_finish());
        // The last waste card is played: the rest can go home, the face-down
        // king included.
        assert!(g.move_cards(Pile::Waste, 0, Pile::Tableau(3)));
        assert!(g.can_finish());
        g.stop_clock();
        let mut ranks = Vec::new();
        while let Some((_, f)) = g.finish_step() {
            ranks.push(g.s.foundations[f].last().unwrap().rank);
        }
        assert_eq!(ranks, [12, 12, 12, 12, 13, 13, 13, 13]);
        assert!(g.won() && !g.can_finish());
        // 5 from the waste, 8 cards home and one turned over.
        assert_eq!(g.score(), 5 + 80 + 5);

        // A card buried under one that needs it first: no finish.
        g = Game::new(Kind::Klondike, 1, &mut Rng::new(3));
        g.s = State::empty(Kind::Klondike);
        g.s.tableau[0] = vec![down(0, 1), up(0, 2)];
        assert!(!g.can_finish());
    }

    #[test]
    fn winning_scores_and_freezes() {
        let mut g = Game::new(Kind::Klondike, 1, &mut Rng::new(3));
        g.s = State::empty(Kind::Klondike);
        for s in 0..4u8 {
            for r in 1..=13u8 {
                g.s.tableau[s as usize].insert(0, up(s, r));
            }
        }
        assert_eq!(g.auto_play(), 52);
        assert!(g.won());
        assert!(!g.can_undo());
        assert!(!g.reset());
    }
}
