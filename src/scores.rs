//! High scores and win statistics, one table per game and option (Klondike
//! draw-one and draw-three are scored separately, as are Spider's 1, 2 and
//! 4 suits). No rendering and no storage here: `platform` keeps the text
//! that `Table::to_text` writes.

use crate::game::Kind;

/// How many results each table keeps.
pub const KEEP: usize = 10;

/// A game together with its option: one high-score table each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Board {
    pub kind: Kind,
    pub mode: u8,
}

impl Board {
    /// Every table, in the order the high-score screen pages through them.
    pub fn all() -> Vec<Board> {
        Kind::ALL.iter().flat_map(|&kind| kind.modes().iter().map(move |&mode| Board { kind, mode })).collect()
    }

    /// The storage key, e.g. `scores-klondike-3`, `scores-freecell`.
    pub fn key(self) -> String {
        if self.kind.modes().len() > 1 {
            format!("scores-{}-{}", self.kind.slug(), self.mode)
        } else {
            format!("scores-{}", self.kind.slug())
        }
    }

    /// E.g. "Klondike - Draw 3", "FreeCell".
    pub fn name(self) -> String {
        match self.kind.mode_label(self.mode) {
            m if m.is_empty() => self.kind.name().to_string(),
            m => format!("{} - {m}", self.kind.name()),
        }
    }

    /// FreeCell counts moves, so fewer is better; the others count points.
    pub fn fewer_is_better(self) -> bool {
        !self.kind.has_score()
    }

    /// "5230" or "91 moves".
    pub fn result(self, value: u32) -> String {
        if self.fewer_is_better() { format!("{value} moves") } else { value.to_string() }
    }
}

/// One won game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    /// Points, or moves in FreeCell.
    pub value: u32,
    pub secs: u64,
    /// When it was won, in seconds since 1970 (UTC).
    pub when: u64,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Table {
    pub played: u32,
    pub won: u32,
    pub streak: u32,
    pub best_streak: u32,
    /// A game was started and has not been won yet. Starting another one
    /// means that one was given up, which ends the streak.
    pub open: bool,
    /// Best first.
    pub top: Vec<Entry>,
}

impl Table {
    /// The first move of a new game.
    pub fn record_start(&mut self) {
        if self.open {
            self.streak = 0;
        }
        self.open = true;
        self.played += 1;
    }

    /// A win. Returns its place in the table (0 = best), if it made it.
    pub fn record_win(&mut self, e: Entry, fewer_is_better: bool) -> Option<usize> {
        self.open = false;
        self.won += 1;
        self.streak += 1;
        self.best_streak = self.best_streak.max(self.streak);
        // Equal results keep their order: the older one stays ahead.
        let beats = |a: &Entry, b: &Entry| {
            let by_value = if fewer_is_better { a.value < b.value } else { a.value > b.value };
            by_value || (a.value == b.value && a.secs < b.secs)
        };
        let at = self.top.iter().position(|old| beats(&e, old)).unwrap_or(self.top.len());
        if at >= KEEP {
            return None;
        }
        self.top.insert(at, e);
        self.top.truncate(KEEP);
        Some(at)
    }

    pub fn to_text(&self) -> String {
        let mut s = format!(
            "v1\nplayed {} won {} streak {} best {} open {}\n",
            self.played, self.won, self.streak, self.best_streak, self.open as u8
        );
        for e in &self.top {
            s += &format!("{} {} {}\n", e.value, e.secs, e.when);
        }
        s
    }

    /// Reads what `to_text` wrote. Lines it can't make sense of are skipped,
    /// so a damaged table loses those lines rather than everything.
    pub fn from_text(text: &str) -> Table {
        let mut t = Table::default();
        let mut lines = text.lines().map(str::trim);
        if lines.next() != Some("v1") {
            return t;
        }
        for line in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.first() == Some(&"played") {
                for pair in words.chunks(2) {
                    let [k, v] = pair else { continue };
                    let Ok(v) = v.parse::<u32>() else { continue };
                    match *k {
                        "played" => t.played = v,
                        "won" => t.won = v,
                        "streak" => t.streak = v,
                        "best" => t.best_streak = v,
                        "open" => t.open = v != 0,
                        _ => {}
                    }
                }
            } else if let [v, s, w] = words[..]
                && let (Ok(value), Ok(secs), Ok(when)) = (v.parse(), s.parse(), w.parse())
            {
                t.top.push(Entry { value, secs, when });
            }
        }
        t.top.truncate(KEEP);
        t
    }
}

/// Seconds since 1970, now.
pub fn now() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// "3:04", or "1:02:03" past an hour.
pub fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// "13 Dec 2026" (UTC).
pub fn date(when: u64) -> String {
    // Days to a civil date, from Howard Hinnant's `civil_from_days`.
    let z = (when / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    const NAMES: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{day:02} {} {year}", NAMES[month as usize - 1])
}

/// 1 -> "1st", 12 -> "12th", 22 -> "22nd".
pub fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(value: u32, secs: u64) -> Entry {
        Entry { value, secs, when: 0 }
    }

    #[test]
    fn boards() {
        let names: Vec<String> = Board::all().into_iter().map(|b| b.name()).collect();
        assert_eq!(
            names,
            ["Klondike - Draw 3", "Klondike - Draw 1", "FreeCell", "Spider - 1 Suit", "Spider - 2 Suits", "Spider - 4 Suits", "Yukon"]
        );
        let keys: Vec<String> = Board::all().into_iter().map(|b| b.key()).collect();
        assert_eq!(keys[0], "scores-klondike-3");
        assert_eq!(keys[2], "scores-freecell");
        assert_eq!(keys[5], "scores-spider-4");
        assert_eq!(Board { kind: Kind::FreeCell, mode: 0 }.result(91), "91 moves");
        assert_eq!(Board { kind: Kind::Yukon, mode: 0 }.result(2915), "2915");
    }

    #[test]
    fn ranking() {
        let mut t = Table::default();
        assert_eq!(t.record_win(e(100, 50), false), Some(0));
        assert_eq!(t.record_win(e(300, 50), false), Some(0));
        assert_eq!(t.record_win(e(200, 50), false), Some(1));
        // A tie goes to the faster game, then to the older one.
        assert_eq!(t.record_win(e(200, 40), false), Some(1));
        assert_eq!(t.record_win(e(200, 50), false), Some(3));
        let values: Vec<(u32, u64)> = t.top.iter().map(|e| (e.value, e.secs)).collect();
        assert_eq!(values, [(300, 50), (200, 40), (200, 50), (200, 50), (100, 50)]);

        // Only the best ten stay.
        for v in 0..10 {
            t.record_win(e(1000 + v, 10), false);
        }
        assert_eq!(t.top.len(), KEEP);
        assert_eq!(t.top[0].value, 1009);
        assert_eq!(t.record_win(e(1, 1), false), None);
        assert_eq!(t.won, 16);

        // FreeCell: fewer moves are better.
        let mut f = Table::default();
        f.record_win(e(120, 10), true);
        assert_eq!(f.record_win(e(90, 99), true), Some(0));
    }

    #[test]
    fn streaks() {
        let mut t = Table::default();
        for _ in 0..3 {
            t.record_start();
            t.record_win(e(1, 1), false);
        }
        assert_eq!((t.played, t.won, t.streak, t.best_streak), (3, 3, 3, 3));
        // Starting a game and then another one ends the streak.
        t.record_start();
        assert_eq!(t.streak, 3);
        t.record_start();
        assert_eq!(t.streak, 0);
        t.record_win(e(1, 1), false);
        assert_eq!((t.played, t.won, t.streak, t.best_streak), (5, 4, 1, 3));
    }

    #[test]
    fn text_round_trip() {
        let mut t = Table::default();
        t.record_start();
        t.record_win(Entry { value: 5230, secs: 184, when: 1_765_612_800 }, false);
        t.record_start();
        let text = t.to_text();
        assert_eq!(text, "v1\nplayed 2 won 1 streak 1 best 1 open 1\n5230 184 1765612800\n");
        assert_eq!(Table::from_text(&text), t);

        // Damaged lines are skipped; unknown versions read as empty.
        let t = Table::from_text("v1\nplayed 4 won x streak 1\n10 20 30\ngarbage\n5 6\n");
        assert_eq!((t.played, t.won, t.streak), (4, 0, 1));
        assert_eq!(t.top, [Entry { value: 10, secs: 20, when: 30 }]);
        assert_eq!(Table::from_text("v9\nplayed 4"), Table::default());
        assert_eq!(Table::from_text(""), Table::default());
    }

    #[test]
    fn formatting() {
        assert_eq!(clock(184), "3:04");
        assert_eq!(clock(59), "0:59");
        assert_eq!(clock(3723), "1:02:03");
        assert_eq!(date(0), "01 Jan 1970");
        assert_eq!(date(1_765_584_000), "13 Dec 2025");
        assert_eq!(date(951_782_400), "29 Feb 2000");
        let ords: Vec<String> = [1, 2, 3, 4, 10, 11, 12, 13, 21, 22, 101, 111].map(ordinal).to_vec();
        assert_eq!(ords, ["1st", "2nd", "3rd", "4th", "10th", "11th", "12th", "13th", "21st", "22nd", "101st", "111th"]);
    }
}
