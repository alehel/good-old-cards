//! Window-system independent application state: input handling, scene
//! composition and timers. `main.rs` only forwards events here.

use std::time::Duration;
use web_time::Instant;

use crate::art::{CardArt, FELT};
use crate::game::{Card, Game, Pile, Rng};
use crate::layout::{Layout, Placed};
use crate::render::{diff_bbox, text_width, Damage, Img, Rect};
use crate::winanim::WinAnim;

pub enum Action {
    NewGame,
    Undo,
    ToggleDraw,
    AutoPlay,
    Cancel,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Button {
    Left,
    Right,
}

struct Drag {
    from: Pile,
    idx: usize,
    cards: Vec<Card>,
    /// Grab offset inside the first card.
    gx: i32,
    gy: i32,
    x: i32,
    y: i32,
    press: (i32, i32),
    active: bool,
}

const DOUBLE_CLICK: Duration = Duration::from_millis(450);

pub struct App {
    pub layout: Layout,
    art: CardArt,
    game: Game,
    rng: Rng,
    /// Everything except the cards being dragged.
    scene: Img,
    /// What gets presented. Persistent so the win animation can leave trails.
    canvas: Img,
    placed: Vec<Placed>,
    drag: Option<Drag>,
    win: Option<WinAnim>,
    last_click: Option<(Instant, Pile, usize)>,
    scene_dirty: bool,
    status_dirty: bool,
    canvas_dirty: bool,
    /// Where the dragged cards were last drawn on the canvas.
    drag_drawn: Option<Rect>,
    /// Parts of the canvas changed since the last `frame()`.
    damage: Damage,
    /// The "New Game" button in the status bar, as last drawn.
    new_btn: Option<Rect>,
    /// The button is held down (it acts on release, like a real button).
    new_btn_down: bool,
}

impl App {
    pub fn new(w: i32, h: i32, scale: f64) -> Self {
        let layout = Layout::new(w, h, scale);
        let mut rng = Rng::from_time();
        // Draw three, like the classic default.
        let game = Game::new(true, &mut rng);
        App {
            art: CardArt::new(layout.cw, layout.ch),
            layout,
            game,
            rng,
            scene: Img::new(w, h, 0),
            canvas: Img::new(w, h, 0),
            placed: Vec::new(),
            drag: None,
            win: None,
            last_click: None,
            scene_dirty: true,
            status_dirty: true,
            canvas_dirty: true,
            drag_drawn: None,
            damage: Damage::Full,
            new_btn: None,
            new_btn_down: false,
        }
    }

    pub fn resize(&mut self, w: i32, h: i32, scale: f64) {
        if w == self.layout.w && h == self.layout.h && Layout::new(w, h, scale).fs == self.layout.fs {
            return;
        }
        self.layout = Layout::new(w, h, scale);
        if self.layout.cw != self.art.w || self.layout.ch != self.art.h {
            self.art = CardArt::new(self.layout.cw, self.layout.ch);
        }
        self.scene.resize(w, h);
        self.canvas.resize(w, h);
        self.drag = None;
        self.scene_dirty = true;
        self.damage = Damage::Full;
    }

    // ------------------------------------------------------------- input ---

    pub fn action(&mut self, a: Action) {
        match a {
            Action::NewGame => self.new_game(self.game.draw_three),
            Action::ToggleDraw => self.new_game(!self.game.draw_three),
            Action::Undo => {
                if self.drag.is_none() && self.game.undo() {
                    self.scene_dirty = true;
                }
            }
            Action::AutoPlay => self.auto_play(),
            Action::Cancel => {
                if self.drag.take().is_some_and(|d| d.active) {
                    self.scene_dirty = true;
                }
            }
        }
    }

    fn new_game(&mut self, draw_three: bool) {
        self.game = Game::new(draw_three, &mut self.rng);
        self.win = None;
        self.drag = None;
        self.last_click = None;
        self.new_btn_down = false;
        self.scene_dirty = true;
    }

    fn on_new_btn(&self, x: i32, y: i32) -> bool {
        // The whole height of the status bar counts, for fingers.
        self.new_btn.is_some_and(|r| x >= r.x && x < r.x + r.w && y >= self.layout.table_h && y < self.layout.h)
    }

    fn auto_play(&mut self) {
        if self.drag.is_none() && self.win.is_none() && self.game.auto_play() > 0 {
            self.after_move();
        }
    }

    fn after_move(&mut self) {
        self.scene_dirty = true;
        if self.game.won() && self.win.is_none() {
            self.win = Some(WinAnim::new(Instant::now()));
        }
    }

    pub fn mouse_down(&mut self, x: i32, y: i32, b: Button) {
        if self.win.is_some() {
            self.new_game(self.game.draw_three);
            return;
        }
        if b == Button::Left && self.drag.is_none() && self.on_new_btn(x, y) {
            self.new_btn_down = true;
            self.status_dirty = true;
            return;
        }
        if b == Button::Right {
            self.auto_play();
            return;
        }
        if self.scene_dirty {
            self.layout.place(&self.game, &mut self.placed);
        }
        let hit = self.layout.hit_card(&self.placed, x, y);
        if let Some(p) = hit
            && self.game.can_pick(p.pile, p.idx) {
                self.drag = Some(Drag {
                    from: p.pile,
                    idx: p.idx,
                    cards: self.game.s.pile(p.pile)[p.idx..].to_vec(),
                    gx: x - p.x,
                    gy: y - p.y,
                    x,
                    y,
                    press: (x, y),
                    active: false,
                });
                return;
            }
        // Plain clicks: the stock, or a face-down card left on a column.
        match hit.map(|p| p.pile).or_else(|| self.layout.hit_slot(x, y)) {
            Some(Pile::Stock) => {
                if self.game.draw() {
                    self.after_move();
                }
            }
            Some(Pile::Tableau(t))
                if hit.is_some_and(|p| p.idx + 1 == self.game.s.tableau[t].len()) && self.game.flip(t) => {
                    self.after_move();
                }
            _ => {}
        }
    }

    /// Returns true if a redraw is needed.
    pub fn mouse_move(&mut self, x: i32, y: i32) -> bool {
        let Some(d) = self.drag.as_mut() else { return false };
        d.x = x;
        d.y = y;
        if !d.active && ((x - d.press.0).abs() > 3 || (y - d.press.1).abs() > 3) {
            d.active = true;
            self.scene_dirty = true;
        }
        d.active
    }

    pub fn mouse_up(&mut self, x: i32, y: i32, b: Button) {
        if b != Button::Left {
            return;
        }
        if self.new_btn_down {
            self.new_btn_down = false;
            self.status_dirty = true;
            if self.on_new_btn(x, y) {
                self.new_game(self.game.draw_three);
            }
            return;
        }
        let Some(d) = self.drag.take() else { return };
        if d.active {
            self.scene_dirty = true;
            if let Some(to) = self.drop_target(&d, x, y)
                && self.game.move_cards(d.from, d.idx, to) {
                    self.after_move();
                }
            self.last_click = None;
            return;
        }
        // A click on a face-up card: double-click sends it home.
        let now = Instant::now();
        let double = self
            .last_click
            .is_some_and(|(t, p, i)| p == d.from && i == d.idx && now.duration_since(t) < DOUBLE_CLICK);
        if double {
            self.last_click = None;
            if d.idx + 1 == self.game.s.pile(d.from).len() && self.game.to_foundation(d.from) {
                self.after_move();
            }
        } else {
            self.last_click = Some((now, d.from, d.idx));
        }
    }

    /// The valid pile that the dragged cards overlap the most.
    fn drop_target(&self, d: &Drag, x: i32, y: i32) -> Option<Pile> {
        let l = &self.layout;
        let (dx, dy) = (x - d.gx, y - d.gy);
        let piles = (0..7).map(Pile::Tableau).chain((0..4).map(Pile::Foundation));
        piles
            .filter(|&p| p != d.from && self.game.can_drop(&d.cards, p))
            .filter_map(|p| {
                let (px, mut py) = l.slot(p);
                if let Some(top) = self.placed.iter().rev().find(|c| c.pile == p) {
                    py = top.y;
                }
                let ox = (dx + l.cw).min(px + l.cw) - dx.max(px);
                let oy = (dy + l.ch).min(py + l.ch) - dy.max(py);
                (ox > 0 && oy > 0).then_some((ox * oy, p))
            })
            .max_by_key(|&(area, _)| area)
            .map(|(_, p)| p)
    }

    // ------------------------------------------------------------ timers ---

    /// When the event loop should wake us next, if ever.
    pub fn next_wakeup(&self) -> Option<Instant> {
        if let Some(w) = &self.win {
            return (!w.done).then_some(w.next_tick);
        }
        let start = self.game.started_at().filter(|_| self.game.running())?;
        Some(start + Duration::from_secs(self.game.elapsed() + 1))
    }

    /// Called when a wakeup is due. Returns true if a redraw is needed.
    pub fn on_timer(&mut self, now: Instant) -> bool {
        if let Some(w) = self.win.as_mut() {
            if self.canvas_dirty || self.scene_dirty {
                return true;
            }
            let drew = w.tick(now, &mut self.game, &self.layout, &self.art, &mut self.canvas, &mut self.rng);
            let done = w.done;
            if let Some(r) = drew {
                self.damage.add(r);
            }
            if done {
                self.draw_banner();
                return true;
            }
            return drew.is_some();
        }
        if self.game.running() {
            self.status_dirty = true;
            return true;
        }
        false
    }

    // ------------------------------------------------------------ render ---

    /// Compose the frame to present, and report which parts of it changed.
    pub fn frame(&mut self) -> (&Img, Damage) {
        if self.scene_dirty {
            self.render_scene();
            self.scene_dirty = false;
            self.status_dirty = false;
            self.canvas_dirty = true;
        } else if self.status_dirty && self.win.is_none() {
            self.render_status();
            self.status_dirty = false;
            let l = &self.layout;
            let r = Rect { x: 0, y: l.table_h, w: l.w, h: l.status_h };
            self.canvas.copy_rect(&self.scene, r);
            self.damage.add(r);
        }
        if self.canvas_dirty {
            // Only send what actually changed: a move touches a column or
            // two, not the whole table.
            if self.damage != Damage::Full {
                if let Some(r) = diff_bbox(&self.canvas, &self.scene) {
                    self.canvas.copy_rect(&self.scene, r);
                    self.damage.add(r);
                }
            } else {
                self.canvas.copy_from(&self.scene);
            }
            self.canvas_dirty = false;
            self.drag_drawn = None;
            if self.win.as_ref().is_some_and(|w| w.done) {
                self.draw_banner();
            }
        }
        // While the win animation runs the canvas accumulates its trails.
        if self.win.is_none() {
            // Move the dragged cards: restore what was under them, then draw
            // them at the new spot. Only those two rectangles change.
            if let Some(old) = self.drag_drawn.take() {
                self.canvas.copy_rect(&self.scene, old);
                self.damage.add(old);
            }
            if let Some(d) = self.drag.as_ref().filter(|d| d.active) {
                let (fx, fy) = (d.x - d.gx, d.y - d.gy);
                let fan = self.layout.fan_up;
                for (i, &c) in d.cards.iter().enumerate() {
                    self.canvas.blit(self.art.get(c), fx, fy + i as i32 * fan, self.layout.h);
                }
                let r = Rect { x: fx, y: fy, w: self.layout.cw, h: self.layout.ch + (d.cards.len() as i32 - 1) * fan };
                self.drag_drawn = Some(r);
                self.damage.add(r);
            }
        }
        (&self.canvas, std::mem::take(&mut self.damage))
    }

    fn render_scene(&mut self) {
        let l = &self.layout;
        self.scene.fill_rect(0, 0, l.w, l.table_h, FELT);
        for p in [Pile::Waste].into_iter().chain((0..4).map(Pile::Foundation)).chain((0..7).map(Pile::Tableau)) {
            let (x, y) = l.slot(p);
            self.scene.blit(&self.art.slot, x, y, l.table_h);
        }
        let (sx, sy) = l.slot(Pile::Stock);
        self.scene.blit(&self.art.stock_slot, sx, sy, l.table_h);

        l.place(&self.game, &mut self.placed);
        let skip = self.drag.as_ref().filter(|d| d.active).map(|d| (d.from, d.idx));
        for p in &self.placed {
            if skip.is_some_and(|(pile, idx)| p.pile == pile && p.idx >= idx) {
                continue;
            }
            // Only the top few cards of a squared-up pile can be seen.
            let len = self.game.s.pile(p.pile).len();
            if matches!(p.pile, Pile::Stock | Pile::Foundation(_) | Pile::Waste) && p.idx + 4 < len {
                continue;
            }
            self.scene.blit(self.art.get(p.card), p.x, p.y, l.table_h);
        }
        self.render_status();
    }

    fn render_status(&mut self) {
        let l = &self.layout;
        let (y0, fs) = (l.table_h, l.fs);
        self.scene.fill_rect(0, y0, l.w, l.status_h, 0xC0_C0_C0);
        self.scene.fill_rect(0, y0, l.w, fs.max(1), 0xFF_FF_FF);
        let ty = y0 + 2 * fs + (l.status_h - 2 * fs - 7 * fs) / 2;
        let (score, time) = (self.game.score(), self.game.elapsed());
        let full = if self.game.won() {
            format!("You win!  Score: {score}  Time: {time}")
        } else {
            format!("Score: {score}   Time: {time}")
        };
        let short = format!("Score:{score} Time:{time}");
        let pad = 4 * fs;
        let btn_w = |label: &str| text_width(label, fs) + 8 * fs;
        // The button always shows; the text shrinks to make room for it.
        let fits = |left: &str, label: &str| pad + text_width(left, fs) + 4 * fs + btn_w(label) <= l.w - pad;
        let (left, label) = [(&full, "New Game"), (&full, "New"), (&short, "New")]
            .into_iter()
            .find(|(t, b)| fits(t, b))
            .unwrap_or((&short, "New"));
        self.scene.text(pad, ty, fs, 0, left);

        // A bevelled button at the right end of the bar.
        let (bw, by, bh) = (btn_w(label), y0 + 2 * fs, l.status_h - 3 * fs);
        let bx = l.w - pad - bw;
        let down = self.new_btn_down;
        let (hi, lo) = if down { (0x80_80_80, 0xFF_FF_FF) } else { (0xFF_FF_FF, 0x80_80_80) };
        self.scene.fill_rect(bx - fs, by - fs, bw + 2 * fs, bh + 2 * fs, 0x00_00_00);
        self.scene.fill_rect(bx, by, bw, bh, 0xC0_C0_C0);
        self.scene.fill_rect(bx, by, bw, fs, hi);
        self.scene.fill_rect(bx, by, fs, bh, hi);
        self.scene.fill_rect(bx, by + bh - fs, bw, fs, lo);
        self.scene.fill_rect(bx + bw - fs, by, fs, bh, lo);
        let shift = if down { fs } else { 0 };
        self.scene.text(bx + 4 * fs + shift, ty + shift, fs, 0, label);
        self.new_btn = Some(Rect { x: bx - fs, y: by - fs, w: bw + 2 * fs, h: bh + 2 * fs });

        let mode = if self.game.draw_three { "Draw 3" } else { "Draw 1" };
        let right = format!("{mode}  |  F2 New  F3 Draw 1/3  Ctrl+Z Undo");
        let rw = text_width(&right, fs);
        let rx = bx - fs - 4 * fs - rw;
        if pad + text_width(left, fs) + 8 * fs <= rx {
            self.scene.text(rx, ty, fs, 0x30_30_30, &right);
        }
    }

    fn draw_banner(&mut self) {
        let l = &self.layout;
        let s = (l.fs * 3 / 2).max(1);
        let lines = ["Congratulations, you win!", "", "Click or press F2 to deal again."];
        let tw = lines.iter().map(|t| text_width(t, s)).max().unwrap_or(0);
        let (bw, bh) = (tw + 16 * s, lines.len() as i32 * 10 * s + 10 * s);
        let (bx, by) = ((l.w - bw) / 2, (l.table_h - bh) / 2);
        self.damage.add(Rect { x: bx, y: by, w: bw + s, h: bh + s });
        let c = &mut self.canvas;
        c.fill_rect(bx + s, by + s, bw, bh, 0x00_00_00);
        c.fill_rect(bx, by, bw, bh, 0xC0_C0_C0);
        c.fill_rect(bx, by, bw, s, 0xFF_FF_FF);
        c.fill_rect(bx, by, s, bh, 0xFF_FF_FF);
        c.fill_rect(bx, by + bh - s, bw, s, 0x80_80_80);
        c.fill_rect(bx + bw - s, by, s, bh, 0x80_80_80);
        for (i, t) in lines.iter().enumerate() {
            let x = bx + (bw - text_width(t, s)) / 2;
            c.text(x, by + 8 * s + i as i32 * 10 * s, s, 0, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn save(img: &Img, name: &str) {
        let Ok(dir) = std::env::var("SNAPSHOT_DIR") else { return };
        let mut f = std::fs::File::create(format!("{dir}/{name}.ppm")).unwrap();
        write!(f, "P6\n{} {}\n255\n", img.w, img.h).unwrap();
        let bytes: Vec<u8> = img.px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
        f.write_all(&bytes).unwrap();
    }

    #[test]
    fn renders_table_drag_and_win() {
        let mut app = App::new(1000, 760, 1.0);
        app.game = Game::new(true, &mut Rng::new(5));
        for _ in 0..2 {
            app.game.draw();
        }
        app.scene_dirty = true;
        save(app.frame().0, "table");

        // Drag the top card of the last column.
        let (x, y) = {
            app.layout.place(&app.game, &mut app.placed);
            let p = app.placed.iter().rev().find(|p| p.pile == Pile::Tableau(6)).unwrap();
            (p.x + 10, p.y + 10)
        };
        app.mouse_down(x, y, Button::Left);
        assert!(app.mouse_move(x - 150, y + 120));
        // Starting a drag only repaints the area around the lifted cards...
        let (_, dmg) = app.frame();
        let Damage::Rects(r) = dmg else { panic!("drag start repainted everything: {dmg:?}") };
        assert!(r.iter().all(|r| r.w <= 2 * app.layout.cw + 160 && r.h < app.layout.h / 2), "{r:?}");
        // ...and moving it only the old and new card positions.
        app.mouse_move(x - 140, y + 130);
        let (img, dmg) = app.frame();
        let Damage::Rects(r) = dmg else { panic!("drag move repainted everything: {dmg:?}") };
        assert_eq!(r.len(), 2);
        // The incremental canvas must match a from-scratch composition.
        let incremental = img.px.clone();
        app.damage = Damage::Full;
        app.canvas_dirty = true;
        assert!(app.frame().0.px == incremental, "incremental drag frame differs from a full redraw");
        save(app.frame().0, "drag");
        app.action(Action::Cancel);

        // Every face, for checking the artwork.
        let mut sheet = Img::new(13 * (app.art.w + 4), 4 * (app.art.h + 4) + app.art.h + 4, 0x00_80_00);
        for s in 0..4u8 {
            for r in 1..=13u8 {
                let c = Card { suit: s, rank: r, up: true };
                sheet.blit(app.art.get(c), (r as i32 - 1) * (app.art.w + 4), s as i32 * (app.art.h + 4), sheet.h);
            }
        }
        sheet.blit(app.art.get(Card { suit: 0, rank: 1, up: false }), 0, 4 * (app.art.h + 4), sheet.h);
        sheet.blit(&app.art.stock_slot, app.art.w + 4, 4 * (app.art.h + 4), sheet.h);
        save(&sheet, "cards");

        // Win and run the cascade for a while.
        let mut g = Game::new(false, &mut Rng::new(9));
        g.s = Default::default();
        for s in 0..4u8 {
            for r in (1..=13u8).rev() {
                g.s.tableau[s as usize].push(Card { suit: s, rank: r, up: true });
            }
        }
        app.game = g;
        app.auto_play();
        assert!(app.win.is_some());
        app.frame();
        let mut t = Instant::now();
        for _ in 0..800 {
            t += Duration::from_millis(16);
            app.on_timer(t);
        }
        save(app.frame().0, "win");
        for _ in 0..20000 {
            t += Duration::from_millis(16);
            app.on_timer(t);
        }
        assert!(app.win.as_ref().unwrap().done);
        save(app.frame().0, "win_done");
        app.mouse_down(10, 10, Button::Left);
        assert!(app.win.is_none() && !app.game.won());
    }

    #[test]
    fn new_game_button() {
        for (w, h, scale) in [(1000, 760, 1.0), (1080, 2200, 3.0), (400, 320, 1.0)] {
            let mut app = App::new(w, h, scale);
            app.frame();
            let r = app.new_btn.expect("button drawn");
            assert!(r.x >= 0 && r.x + r.w <= w, "{w}x{h}: {r:?}");
            app.game.draw();
            let before = app.game.s.stock.len();
            let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
            // Pressing only sinks the button; letting go elsewhere does nothing.
            app.mouse_down(x, y, Button::Left);
            assert!(app.new_btn_down);
            save(app.frame().0, "button_down");
            app.mouse_up(x, 10, Button::Left);
            assert_eq!(app.game.s.stock.len(), before);
            // A full click deals again.
            app.mouse_down(x, y, Button::Left);
            app.mouse_up(x, y, Button::Left);
            assert!(app.game.s.waste.is_empty() && app.game.s.stock.len() == 24);
            save(app.frame().0, &format!("button_{w}x{h}"));
        }
    }
}
