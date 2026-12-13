//! Window-system independent application state: input handling, scene
//! composition and timers. `main.rs` only forwards events here.

use std::time::Duration;
use web_time::Instant;

use crate::art::{CardArt, FELT};
use crate::game::{Card, Game, Kind, Pile, Rng};
use crate::help;
use crate::layout::{Layout, Placed};
use crate::render::{diff_bbox, text_width, Damage, Img, Rect};
use crate::winanim::WinAnim;

pub enum Action {
    NewGame,
    Undo,
    /// Switch the game's option (draw 1/3, Spider suits); starts a new game.
    NextMode,
    AutoPlay,
    /// Cancel a drag; otherwise go to the menu, or back from it.
    Cancel,
    /// Pick the n-th game on the menu.
    Pick(usize),
    /// Show or hide how the game is played.
    Help,
    /// Scroll the rules by this many lines, or pages.
    ScrollLines(i32),
    ScrollPages(i32),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Button {
    Left,
    Right,
}

/// The buttons in the status bar.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Btn {
    New,
    Games,
    Help,
}

/// Where the rules panel was last drawn, for scrolling it.
struct HelpView {
    panel: Rect,
    /// The scrolling text area and the scrollbar beside it.
    body: Rect,
    track: Rect,
    thumb_h: i32,
    max_scroll: i32,
    line_h: i32,
}

/// A finger or mouse dragging the rules (or their scrollbar thumb).
struct HelpDrag {
    y0: i32,
    scroll0: i32,
    thumb: bool,
    moved: bool,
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
const GREY: u32 = 0xC0_C0_C0;

pub struct App {
    pub layout: Layout,
    scale: f64,
    art: CardArt,
    game: Game,
    rng: Rng,
    /// The option last used for each game, as in `Kind::ALL`.
    modes: [u8; 4],
    /// The game picker is showing.
    menu: bool,
    /// A game has been picked since start-up (so the menu can go back to it).
    picked: bool,
    /// Menu entries as last drawn, and the one held down.
    menu_btns: Vec<(Kind, Rect)>,
    menu_down: Option<usize>,
    /// Set when the player switches between the menu and a game, for the
    /// shell to update the address bar or settings.
    nav: Option<Option<Kind>>,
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
    /// The status-bar buttons, as last drawn.
    buttons: Vec<(Btn, Rect)>,
    /// A button held down (they act on release, like real buttons).
    btn_down: Option<Btn>,
    /// A message shown in the status bar until the next click.
    notice: Option<&'static str>,
    /// The rules of the game are showing over the table.
    help: bool,
    /// How far down the rules are scrolled, in pixels, when they don't fit.
    help_scroll: i32,
    help_view: Option<HelpView>,
    help_drag: Option<HelpDrag>,
    /// Only the rules panel needs redrawing (it was scrolled).
    help_dirty: bool,
}

impl App {
    /// Start on `kind`, or on the game menu.
    pub fn new(w: i32, h: i32, scale: f64, kind: Option<Kind>) -> Self {
        let k = kind.unwrap_or(Kind::Klondike);
        let layout = Layout::new(w, h, scale, k);
        let mut rng = Rng::from_time();
        let modes = Kind::ALL.map(|k| k.modes()[0]);
        let game = Game::new(k, k.modes()[0], &mut rng);
        App {
            art: CardArt::new(layout.cw, layout.ch),
            layout,
            scale,
            game,
            rng,
            modes,
            menu: kind.is_none(),
            picked: kind.is_some(),
            menu_btns: Vec::new(),
            menu_down: None,
            nav: None,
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
            buttons: Vec::new(),
            btn_down: None,
            notice: None,
            help: false,
            help_scroll: 0,
            help_view: None,
            help_drag: None,
            help_dirty: false,
        }
    }

    fn mode_of(&self, k: Kind) -> u8 {
        self.modes[Kind::ALL.iter().position(|&x| x == k).unwrap()]
    }

    /// The game on screen, or `None` for the menu.
    pub fn current(&self) -> Option<Kind> {
        (!self.menu).then_some(self.game.kind)
    }

    /// What the player switched to since the last call, if anything.
    pub fn take_nav(&mut self) -> Option<Option<Kind>> {
        self.nav.take()
    }

    pub fn title(&self) -> String {
        match self.current() {
            Some(k) => format!("{} Solitaire", k.name()),
            None => "Good Old Cards".into(),
        }
    }

    pub fn resize(&mut self, w: i32, h: i32, scale: f64) {
        let same_fs = Layout::new(w, h, scale, self.game.kind).fs == self.layout.fs;
        if w == self.layout.w && h == self.layout.h && same_fs {
            return;
        }
        self.scale = scale;
        self.set_layout(w, h);
        self.scene.resize(w, h);
        self.canvas.resize(w, h);
        self.drag = None;
        self.scene_dirty = true;
        self.damage = Damage::Full;
    }

    fn set_layout(&mut self, w: i32, h: i32) {
        self.layout = Layout::new(w, h, self.scale, self.game.kind);
        if self.layout.cw != self.art.w || self.layout.ch != self.art.h {
            self.art = CardArt::new(self.layout.cw, self.layout.ch);
        }
    }

    /// Switch to a game or the menu without reporting it back (for the
    /// browser's back and forward buttons).
    pub fn show(&mut self, kind: Option<Kind>) {
        self.drag = None;
        self.win = None;
        self.menu_down = None;
        self.btn_down = None;
        self.notice = None;
        self.close_help();
        match kind {
            None => self.menu = true,
            Some(k) => {
                self.menu = false;
                self.picked = true;
                // Coming back to the game in progress carries on with it.
                if k != self.game.kind || self.game.won() {
                    self.game = Game::new(k, self.mode_of(k), &mut self.rng);
                    self.last_click = None;
                }
                let (w, h) = (self.layout.w, self.layout.h);
                self.set_layout(w, h);
            }
        }
        self.scene_dirty = true;
        self.damage = Damage::Full;
    }

    fn navigate(&mut self, kind: Option<Kind>) {
        self.show(kind);
        self.nav = Some(kind);
    }

    // ------------------------------------------------------------- input ---

    pub fn action(&mut self, a: Action) {
        if self.menu {
            match a {
                Action::Pick(i) if i < Kind::ALL.len() => self.navigate(Some(Kind::ALL[i])),
                Action::Cancel if self.picked => self.navigate(Some(self.game.kind)),
                _ => {}
            }
            return;
        }
        if self.help {
            match a {
                Action::ScrollLines(n) => {
                    let line = self.help_view.as_ref().map_or(0, |v| v.line_h);
                    self.scroll_by(n * line);
                    return;
                }
                Action::ScrollPages(n) => {
                    let page = self.help_view.as_ref().map_or(0, |v| v.body.h - v.line_h);
                    self.scroll_by(n.saturating_mul(page));
                    return;
                }
                Action::Pick(_) => {}
                // Any other key that does something closes the rules first.
                _ => self.close_help(),
            }
            if matches!(a, Action::Help | Action::Cancel) {
                return;
            }
        }
        match a {
            Action::Help => {
                if self.drag.is_none() && self.win.is_none() {
                    self.help = true;
                    self.help_scroll = 0;
                    self.scene_dirty = true;
                }
            }
            Action::ScrollLines(_) | Action::ScrollPages(_) => {}
            Action::NewGame => self.new_game(),
            Action::NextMode => {
                let k = self.game.kind;
                let modes = k.modes();
                let next = modes[(modes.iter().position(|&m| m == self.game.mode).unwrap_or(0) + 1) % modes.len()];
                self.modes[Kind::ALL.iter().position(|&x| x == k).unwrap()] = next;
                self.new_game();
            }
            Action::Undo => {
                if self.drag.is_none() && self.game.undo() {
                    self.scene_dirty = true;
                }
            }
            Action::AutoPlay => self.auto_play(),
            Action::Cancel => {
                match self.drag.take() {
                    Some(d) if d.active => self.scene_dirty = true,
                    Some(_) => {}
                    None => self.navigate(None),
                }
            }
            Action::Pick(_) => {}
        }
    }

    fn close_help(&mut self) {
        self.help = false;
        self.help_drag = None;
        self.help_view = None;
        self.scene_dirty = true;
    }

    /// Scroll the rules, if they are showing and don't fit. Returns true if
    /// a redraw is needed.
    pub fn scroll_by(&mut self, dy: i32) -> bool {
        let Some(v) = self.help_view.as_ref().filter(|v| self.help && v.max_scroll > 0) else { return false };
        let to = self.help_scroll.saturating_add(dy).clamp(0, v.max_scroll);
        if to == self.help_scroll {
            return false;
        }
        self.help_scroll = to;
        self.help_dirty = true;
        true
    }

    fn new_game(&mut self) {
        let k = self.game.kind;
        self.game = Game::new(k, self.mode_of(k), &mut self.rng);
        self.win = None;
        self.drag = None;
        self.last_click = None;
        self.btn_down = None;
        self.notice = None;
        self.close_help();
        self.scene_dirty = true;
    }

    fn btn_at(&self, x: i32, y: i32) -> Option<Btn> {
        // The whole height of the status bar counts, for fingers.
        if y < self.layout.table_h || y >= self.layout.h {
            return None;
        }
        self.buttons.iter().find(|(_, r)| x >= r.x && x < r.x + r.w).map(|&(b, _)| b)
    }

    fn menu_at(&self, x: i32, y: i32) -> Option<usize> {
        self.menu_btns.iter().position(|(_, r)| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
    }

    fn auto_play(&mut self) {
        if self.drag.is_none() && self.win.is_none() && self.game.auto_play() > 0 {
            self.after_move();
        }
    }

    fn after_move(&mut self) {
        self.scene_dirty = true;
        if self.game.won() && self.win.is_none() {
            self.win = Some(WinAnim::new(Instant::now(), self.game.s.foundations.len()));
        }
    }

    pub fn mouse_down(&mut self, x: i32, y: i32, b: Button) {
        if self.menu {
            if b == Button::Left {
                self.menu_down = self.menu_at(x, y);
                self.scene_dirty |= self.menu_down.is_some();
            }
            return;
        }
        if self.notice.take().is_some() {
            self.status_dirty = true;
        }
        // A click anywhere, the Help button included, closes the rules. When
        // they scroll, the panel can be dragged instead, and a click on it
        // closes it when the button comes up without having moved.
        if self.help {
            let inside = |r: Rect| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
            if let Some(v) = self.help_view.as_ref().filter(|v| v.max_scroll > 0 && inside(v.panel)) {
                // The scrollbar's hit area is wider than it looks, for fingers.
                let grab = Rect { x: v.track.x - 2 * v.track.w, w: 4 * v.track.w, ..v.track };
                let thumb = inside(grab);
                if thumb {
                    // Jump so the thumb is centred under the pointer.
                    let room = (v.track.h - v.thumb_h).max(1);
                    let at = y - v.track.y - v.thumb_h / 2;
                    let to = (at as i64 * v.max_scroll as i64 / room as i64) as i32;
                    self.scroll_by(to - self.help_scroll);
                }
                self.help_drag = Some(HelpDrag { y0: y, scroll0: self.help_scroll, thumb, moved: thumb });
                return;
            }
            self.close_help();
            return;
        }
        if self.win.is_some() {
            if self.btn_at(x, y) == Some(Btn::Games) {
                self.btn_down = Some(Btn::Games);
                self.status_dirty = true;
            } else {
                self.new_game();
            }
            return;
        }
        if b == Button::Left && self.drag.is_none()
            && let Some(btn) = self.btn_at(x, y)
        {
            self.btn_down = Some(btn);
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
                } else if let Some(why) = self.game.draw_blocked() {
                    self.notice = Some(why);
                    self.status_dirty = true;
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
        if let Some(d) = self.help_drag.as_mut() {
            let dy = y - d.y0;
            d.moved |= dy.abs() > 3;
            let Some(v) = &self.help_view else { return false };
            let to = if d.thumb {
                // The thumb follows the pointer along the track.
                let room = (v.track.h - v.thumb_h).max(1);
                d.scroll0 + (dy as i64 * v.max_scroll as i64 / room as i64) as i32
            } else if d.moved {
                // The text follows the finger.
                d.scroll0 - dy
            } else {
                return false;
            };
            let by = to - self.help_scroll;
            return self.scroll_by(by);
        }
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
        if self.menu {
            if let Some(i) = self.menu_down.take() {
                self.scene_dirty = true;
                if self.menu_at(x, y) == Some(i) {
                    let k = self.menu_btns[i].0;
                    self.navigate(Some(k));
                }
            }
            return;
        }
        if let Some(d) = self.help_drag.take() {
            if !d.moved {
                self.close_help();
            }
            return;
        }
        if let Some(btn) = self.btn_down.take() {
            self.status_dirty = true;
            if self.btn_at(x, y) == Some(btn) {
                match btn {
                    Btn::New => self.new_game(),
                    Btn::Games => self.navigate(None),
                    Btn::Help => self.action(Action::Help),
                }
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
        // A click on a face-up card: double-click sends it home (or to the
        // best place the game knows).
        let now = Instant::now();
        let double = self
            .last_click
            .is_some_and(|(t, p, i)| p == d.from && i == d.idx && now.duration_since(t) < DOUBLE_CLICK);
        if double {
            self.last_click = None;
            if self.game.quick_move(d.from, d.idx) {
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
        self.game
            .kind
            .piles()
            .into_iter()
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
        if self.menu {
            return None;
        }
        if let Some(w) = &self.win {
            return (!w.done).then_some(w.next_tick);
        }
        let start = self.game.started_at().filter(|_| self.game.running())?;
        Some(start + Duration::from_secs(self.game.elapsed() + 1))
    }

    /// Called when a wakeup is due. Returns true if a redraw is needed.
    pub fn on_timer(&mut self, now: Instant) -> bool {
        if self.menu {
            return false;
        }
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
            if self.menu {
                self.render_menu();
            } else {
                self.render_scene();
            }
            self.scene_dirty = false;
            self.status_dirty = false;
            self.canvas_dirty = true;
        } else if self.status_dirty && !self.menu {
            self.render_status();
            self.status_dirty = false;
            let l = &self.layout;
            let r = Rect { x: 0, y: l.table_h, w: l.w, h: l.status_h };
            self.canvas.copy_rect(&self.scene, r);
            self.damage.add(r);
        }
        // Scrolling the rules repaints just their panel, which covers
        // exactly the same area as before.
        if std::mem::take(&mut self.help_dirty) && self.help && !self.menu {
            self.render_help();
            self.canvas_dirty = true;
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
        for p in self.game.kind.piles() {
            let (x, y) = l.slot(p);
            let art = if p == Pile::Stock { &self.art.stock_slot } else { &self.art.slot };
            self.scene.blit(art, x, y, l.table_h);
        }

        l.place(&self.game, &mut self.placed);
        let skip = self.drag.as_ref().filter(|d| d.active).map(|d| (d.from, d.idx));
        for p in &self.placed {
            if skip.is_some_and(|(pile, idx)| p.pile == pile && p.idx >= idx) {
                continue;
            }
            // Only the top few cards of a squared-up pile can be seen.
            if l.covered(p, self.game.s.pile(p.pile).len()) {
                continue;
            }
            self.scene.blit(self.art.get(p.card), p.x, p.y, l.table_h);
        }
        if self.help {
            self.render_help();
        }
        self.render_status();
    }

    /// The rules of the current game, in a panel over the table. When they
    /// don't fit even at the smallest text size, the middle of the panel
    /// scrolls and gets a scrollbar.
    fn render_help(&mut self) {
        let l = &self.layout;
        let (w, h) = (l.w, l.table_h);
        let rules = help::rules(self.game.kind);
        let title = format!("How to play {}", self.game.kind.name());
        // Title and footer, around the text.
        let chrome = |s: i32| 8 * s + 14 * s + 6 * s + 4 * s + 7 * s + 8 * s;
        // Lines of text at scale `s`, wrapped to the panel, and their height.
        let wrap = |s: i32, narrower: usize| {
            // A margin of a few text units on each side, and at most 70
            // characters a line so wide windows stay readable.
            let chars = (((w - 24 * s) / (6 * s)).clamp(10, 70) as usize).saturating_sub(narrower).max(10);
            let mut lines: Vec<(bool, String)> = Vec::new();
            for (head, body) in rules {
                lines.push((true, head.to_string()));
                lines.extend(help::wrap(body, chars).into_iter().map(|t| (false, t)));
            }
            let height = lines.len() as i32 * 9 * s + rules.len() as i32 * 4 * s;
            (chars, lines, height)
        };
        let avail = h - 2 * l.gap;
        let mut s = l.fs.max(1);
        while s > 1 && chrome(s) + wrap(s, 0).2 > avail {
            s -= 1;
        }
        let scrolls = chrome(s) + wrap(s, 0).2 > avail;
        // Leave room for the scrollbar when there is one.
        let (chars, lines, content_h) = wrap(s, if scrolls { 2 } else { 0 });
        let view_h = if scrolls { (avail - chrome(s)).max(9 * s) } else { content_h };
        let ph = chrome(s) + view_h;
        // The scrollbar stays wide enough to see and grab at small sizes.
        let bar_w = (6 * s).max(10);
        let pw = (chars as i32 * 6 * s + 16 * s + if scrolls { bar_w + 4 * s } else { 0 }).min(w - 2 * s);
        let max_scroll = (content_h - view_h).max(0);
        self.help_scroll = self.help_scroll.clamp(0, max_scroll);
        let scroll = self.help_scroll;

        // The title is twice the size of the text, if that fits.
        let ts = if text_width(&title, 2 * s) + 16 * s <= pw { 2 * s } else { s };
        let (px, py) = ((w - pw) / 2, ((h - ph) / 2).max(s));
        self.scene.fill_rect(px + s, py + s, pw, ph, 0x00_00_00);
        Self::bevel(&mut self.scene, Rect { x: px, y: py, w: pw, h: ph }, s, false);
        self.scene.text(px + 8 * s, py + 8 * s + 7 * (2 * s - ts) / 2, ts, 0, &title);

        let body = Rect { x: px + 8 * s, y: py + 28 * s, w: pw - 16 * s, h: view_h };
        let clip = (body.y, body.y + body.h);
        let mut y = body.y - scroll;
        for (head, t) in &lines {
            if *head {
                y += 4 * s;
            }
            let color = if *head { 0x00_00_80 } else { 0 };
            self.scene.text_clip(body.x, y, s, color, t, clip);
            y += 9 * s;
        }

        // A sunken track with a raised thumb, sized to how much shows.
        let track = Rect { x: px + pw - 4 * s - bar_w, y: body.y, w: bar_w, h: view_h };
        let thumb_h = if content_h > 0 { (view_h as i64 * view_h as i64 / content_h as i64) as i32 } else { view_h };
        let thumb_h = thumb_h.clamp(8 * s, view_h);
        if scrolls {
            let t = track;
            // A dithered track, like the classic scrollbars.
            for yy in t.y..t.y + t.h {
                for xx in t.x..t.x + t.w {
                    let c = if (xx + yy) % 2 == 0 { 0xFF_FF_FF } else { GREY };
                    self.scene.fill_rect(xx, yy, 1, 1, c);
                }
            }
            let ty = t.y + ((t.h - thumb_h) as i64 * scroll as i64 / max_scroll.max(1) as i64) as i32;
            let r = Rect { x: t.x + s, y: ty + s, w: t.w - 2 * s, h: thumb_h - 2 * s };
            Self::bevel(&mut self.scene, r, s, false);
        }

        let footer = if scrolls { "Drag or scroll to read, click to close" } else { "Click anywhere or press F1 to close" };
        let footer = if text_width(footer, s) + 16 * s <= pw { footer } else { "Tap anywhere to close" };
        let fw = text_width(footer, s);
        self.scene.text(px + (pw - fw) / 2, body.y + view_h + 4 * s, s, 0x40_40_40, footer);
        self.help_view = Some(HelpView {
            panel: Rect { x: px, y: py, w: pw, h: ph },
            body,
            track,
            thumb_h,
            max_scroll,
            line_h: 9 * s,
        });
    }

    /// A bevelled grey button, pressed in when `down`.
    fn bevel(img: &mut Img, r: Rect, b: i32, down: bool) {
        let (hi, lo) = if down { (0x80_80_80, 0xFF_FF_FF) } else { (0xFF_FF_FF, 0x80_80_80) };
        img.fill_rect(r.x - b, r.y - b, r.w + 2 * b, r.h + 2 * b, 0x00_00_00);
        img.fill_rect(r.x, r.y, r.w, r.h, GREY);
        img.fill_rect(r.x, r.y, r.w, b, hi);
        img.fill_rect(r.x, r.y, b, r.h, hi);
        img.fill_rect(r.x, r.y + r.h - b, r.w, b, lo);
        img.fill_rect(r.x + r.w - b, r.y, b, r.h, lo);
    }

    fn render_status(&mut self) {
        let l = &self.layout;
        let (y0, fs) = (l.table_h, l.fs);
        self.scene.fill_rect(0, y0, l.w, l.status_h, GREY);
        self.scene.fill_rect(0, y0, l.w, fs.max(1), 0xFF_FF_FF);
        let ty = y0 + 2 * fs + (l.status_h - 2 * fs - 7 * fs) / 2;
        let g = &self.game;
        let (score, time) = (g.score(), g.elapsed());
        let (word, n) = if g.kind.has_score() { ("Score", score) } else { ("Moves", g.s.moves as i32) };
        let full = match self.notice {
            Some(n) => n.to_string(),
            None if g.won() => format!("You win!  {word}: {n}  Time: {time}"),
            None => format!("{word}: {n}   Time: {time}"),
        };
        let short = format!("{word}:{n} Time:{time}");
        let tiny = format!("{n}  {time}s");
        let pad = 4 * fs;
        let btn_w = |label: &str| text_width(label, fs) + 8 * fs;
        // The buttons always show; the text shrinks to make room for them.
        let fits = |left: &str, new: &str, help: &str| {
            pad + text_width(left, fs) + 4 * fs + btn_w(new) + btn_w("Games") + btn_w(help) + 6 * fs <= l.w - pad
        };
        let (left, label, help) = [
            (&full, "New Game", "Help"),
            (&full, "New", "Help"),
            (&short, "New", "Help"),
            (&short, "New", "?"),
            (&tiny, "New", "?"),
        ]
        .into_iter()
        .find(|(t, b, h)| fits(t, b, h))
        .unwrap_or((&tiny, "New", "?"));
        self.scene.text(pad, ty, fs, 0, left);

        // Bevelled buttons at the right end of the bar.
        let (by, bh) = (y0 + 2 * fs, l.status_h - 3 * fs);
        let mut right_x = l.w - pad;
        self.buttons.clear();
        for (btn, text) in [(Btn::New, label), (Btn::Games, "Games"), (Btn::Help, help)] {
            let bw = btn_w(text);
            let bx = right_x - bw;
            let down = self.btn_down == Some(btn) || (btn == Btn::Help && self.help);
            let r = Rect { x: bx, y: by, w: bw, h: bh };
            Self::bevel(&mut self.scene, r, fs, down);
            let shift = if down { fs } else { 0 };
            self.scene.text(bx + 4 * fs + shift, ty + shift, fs, 0, text);
            self.buttons.push((btn, Rect { x: bx - fs, y: by - fs, w: bw + 2 * fs, h: bh + 2 * fs }));
            right_x = bx - 3 * fs;
        }

        let k = g.kind;
        let hint = match k {
            Kind::Klondike => "  |  F1 Help  F2 New  F3 Draw 1/3",
            Kind::Spider => "  |  F1 Help  F2 New  F3 Suits",
            _ => "F1 Help  F2 New  Ctrl+Z Undo",
        };
        let right = format!("{}{hint}", k.mode_label(g.mode));
        let rw = text_width(&right, fs);
        let rx = right_x - 3 * fs - rw;
        if pad + text_width(left, fs) + 8 * fs <= rx {
            self.scene.text(rx, ty, fs, 0x30_30_30, &right);
        }
    }

    /// The game picker: a title, a fan of aces and a button per game.
    fn render_menu(&mut self) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.scene.fill_rect(0, 0, w, h, FELT);
        let title = "Good Old Cards";
        let hint = if self.picked { "Click a game, press 1-4, or Esc to go back" } else { "Click a game or press 1-4" };
        let names = Kind::ALL.map(|k| format!("{}  {}", Kind::ALL.iter().position(|&x| x == k).unwrap() + 1, k.name()));
        // Pick the biggest text unit `u` that fits the window.
        let content_w = |u: i32| {
            let name = names.iter().map(|n| text_width(n, 2 * u)).max().unwrap_or(0);
            let blurb = Kind::ALL.iter().map(|k| text_width(k.blurb(), u)).max().unwrap_or(0);
            name.max(blurb) + 12 * u
        };
        let bh = |u: i32| 34 * u;
        let gap = |u: i32| 5 * u;
        let height = |u: i32| 21 * u + 10 * u + 4 * bh(u) + 3 * gap(u) + 10 * u + 7 * u;
        let mut u = self.layout.fs.max(1);
        while u > 1 && (content_w(u) + 8 * u > w || height(u) + 8 * u > h || text_width(title, 3 * u) + 4 * u > w) {
            u -= 1;
        }
        // Four aces fanned under the title, when there is room.
        let (cw, ch) = (self.art.w, self.art.h);
        let cards_h = if height(u) + ch + 18 * u <= h && 4 * cw <= w { ch + 10 * u } else { 0 };
        let mut y = ((h - height(u) - cards_h) / 2).max(u);

        let tw = text_width(title, 3 * u);
        self.scene.text((w - tw) / 2 + u, y + u, 3 * u, 0x00_30_00, title);
        self.scene.text((w - tw) / 2, y, 3 * u, 0xFF_FF_FF, title);
        y += 21 * u + 10 * u;

        if cards_h > 0 {
            let step = cw * 2 / 5;
            let x0 = (w - (cw + 3 * step)) / 2;
            for (i, suit) in [3u8, 2, 0, 1].into_iter().enumerate() {
                let c = Card { suit, rank: 1, up: true };
                self.scene.blit(self.art.get(c), x0 + i as i32 * step, y, h);
            }
            y += cards_h;
        }

        let bw = (content_w(u) * 5 / 4).min(w - 8 * u).max(content_w(u));
        let bx = (w - bw) / 2;
        self.menu_btns.clear();
        for (i, k) in Kind::ALL.into_iter().enumerate() {
            let r = Rect { x: bx, y, w: bw, h: bh(u) };
            let down = self.menu_down == Some(i);
            Self::bevel(&mut self.scene, r, u, down);
            let s = if down { u } else { 0 };
            self.scene.text(bx + 6 * u + s, y + 5 * u + s, 2 * u, 0, &names[i]);
            self.scene.text(bx + 6 * u + s, y + 23 * u + s, u, 0x30_30_30, k.blurb());
            self.menu_btns.push((k, Rect { x: r.x - u, y: r.y - u, w: r.w + 2 * u, h: r.h + 2 * u }));
            y += bh(u) + gap(u);
        }
        y += 10 * u - gap(u);
        let hw = text_width(hint, u);
        if hw <= w {
            self.scene.text((w - hw) / 2, y, u, 0xFF_FF_FF, hint);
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
        c.fill_rect(bx, by, bw, bh, GREY);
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
        let mut app = App::new(1000, 760, 1.0, Some(Kind::Klondike));
        app.game = Game::new(Kind::Klondike, 3, &mut Rng::new(5));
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
        let mut g = Game::new(Kind::Klondike, 1, &mut Rng::new(9));
        g.s = crate::game::State::empty(Kind::Klondike);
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

    fn button(app: &App, b: Btn) -> (i32, i32) {
        let r = app.buttons.iter().find(|(x, _)| *x == b).expect("button drawn").1;
        (r.x + r.w / 2, r.y + r.h / 2)
    }

    fn click(app: &mut App, (x, y): (i32, i32)) {
        app.mouse_down(x, y, Button::Left);
        app.mouse_up(x, y, Button::Left);
    }

    #[test]
    fn new_game_button() {
        for (w, h, scale) in [(1000, 760, 1.0), (1080, 2200, 3.0), (400, 320, 1.0)] {
            let mut app = App::new(w, h, scale, Some(Kind::Klondike));
            app.frame();
            for (_, r) in &app.buttons {
                assert!(r.x >= 0 && r.x + r.w <= w, "{w}x{h}: {r:?}");
            }
            // Right to left: New Game, Games, Help.
            for pair in app.buttons.windows(2) {
                assert!(pair[1].1.x + pair[1].1.w <= pair[0].1.x, "buttons overlap at {w}x{h}");
            }
            assert_eq!(app.buttons.len(), 3);
            app.game.draw();
            let before = app.game.s.stock.len();
            let (x, y) = button(&app, Btn::New);
            // Pressing only sinks the button; letting go elsewhere does nothing.
            app.mouse_down(x, y, Button::Left);
            assert_eq!(app.btn_down, Some(Btn::New));
            save(app.frame().0, "button_down");
            app.mouse_up(x, 10, Button::Left);
            assert_eq!(app.game.s.stock.len(), before);
            // A full click deals again.
            click(&mut app, (x, y));
            assert!(app.game.s.waste.is_empty() && app.game.s.stock.len() == 24);
            save(app.frame().0, &format!("button_{w}x{h}"));
        }
    }

    #[test]
    fn menu_picks_and_resumes_games() {
        for (w, h, scale) in [(820, 640, 1.0), (1080, 2200, 3.0), (400, 320, 1.0)] {
            let mut app = App::new(w, h, scale, None);
            assert_eq!(app.current(), None);
            save(app.frame().0, &format!("menu_{w}x{h}"));
            assert_eq!(app.menu_btns.len(), Kind::ALL.len());
            for (_, r) in &app.menu_btns {
                assert!(r.x >= 0 && r.x + r.w <= w && r.y >= 0 && r.y + r.h <= h, "{w}x{h}: {r:?}");
            }
            // Esc does nothing before a game was picked.
            app.action(Action::Cancel);
            assert_eq!(app.current(), None);
            let r = app.menu_btns[2].1;
            click(&mut app, (r.x + r.w / 2, r.y + r.h / 2));
            assert_eq!(app.current(), Some(Kind::Spider));
            assert_eq!(app.take_nav(), Some(Some(Kind::Spider)));
            assert_eq!(app.take_nav(), None);
            app.frame();
            // Leave for the menu and come back: the same deal carries on.
            app.game.draw();
            let stock = app.game.s.stock.len();
            let games = button(&app, Btn::Games);
            click(&mut app, games);
            assert_eq!(app.take_nav(), Some(None));
            app.frame();
            app.action(Action::Cancel);
            assert_eq!(app.current(), Some(Kind::Spider));
            assert_eq!(app.game.s.stock.len(), stock);
            // Picking another game deals it.
            app.action(Action::Cancel);
            app.action(Action::Pick(1));
            assert_eq!(app.current(), Some(Kind::FreeCell));
            assert_eq!(app.title(), "FreeCell Solitaire");
        }
    }

    #[test]
    fn every_game_renders_and_switches_mode() {
        for kind in Kind::ALL {
            for (w, h, scale) in [(1000, 760, 1.0), (1080, 2200, 3.0)] {
                let mut app = App::new(w, h, scale, Some(kind));
                app.game = Game::new(kind, app.game.mode, &mut Rng::new(4));
                app.scene_dirty = true;
                app.frame();
                // Every card lands inside the window.
                app.layout.place(&app.game, &mut app.placed);
                for p in &app.placed {
                    assert!(p.x >= 0 && p.x + app.layout.cw <= w, "{kind:?} {w}x{h}");
                    assert!(p.y >= 0 && p.y + app.layout.ch <= app.layout.table_h, "{kind:?} {w}x{h}");
                }
                save(app.frame().0, &format!("{}_{w}x{h}", kind.slug()));
            }
            let mut app = App::new(1000, 760, 1.0, Some(kind));
            let first = app.game.mode;
            app.action(Action::NextMode);
            assert_eq!(app.game.mode != first, kind.modes().len() > 1, "{kind:?}");
        }
    }

    #[test]
    fn help_opens_and_closes() {
        for kind in Kind::ALL {
            for (w, h, scale) in [(1000, 760, 1.0), (1080, 2200, 3.0), (400, 320, 1.0)] {
                let mut app = App::new(w, h, scale, Some(kind));
                app.frame();
                let before: Vec<usize> = app.game.s.tableau.iter().map(|t| t.len()).collect();
                // The Help button opens the rules...
                let help = button(&app, Btn::Help);
                click(&mut app, help);
                assert!(app.help, "{kind:?}");
                let (table_h, tab_y) = (app.layout.table_h, app.layout.tab_y);
                let (img, _) = app.frame();
                // ...drawn over the table only, never the status bar.
                let bar = (table_h * w) as usize;
                assert!(img.px[bar..].iter().all(|&p| p != 0x00_00_80), "{kind:?} {w}x{h}");
                save(app.frame().0, &format!("help_{}_{w}x{h}", kind.slug()));
                // A click on the table closes them without touching the cards.
                click(&mut app, (w / 2, tab_y + 5));
                assert!(!app.help);
                let after: Vec<usize> = app.game.s.tableau.iter().map(|t| t.len()).collect();
                assert_eq!(before, after);
                // F1 toggles, and Esc closes without leaving the game.
                app.action(Action::Help);
                assert!(app.help);
                app.action(Action::Help);
                assert!(!app.help);
                app.action(Action::Help);
                app.action(Action::Cancel);
                assert!(!app.help && app.current() == Some(kind));
                // Clicking Help again while open just closes the panel.
                click(&mut app, help);
                assert!(app.help);
                click(&mut app, help);
                assert!(!app.help);
            }
        }
    }

    #[test]
    fn help_scrolls_when_it_does_not_fit() {
        // Roomy windows never scroll.
        for (w, h, scale) in [(400, 320, 1.0), (1000, 760, 1.0), (1080, 2200, 3.0)] {
            for kind in Kind::ALL {
                let mut app = App::new(w, h, scale, Some(kind));
                app.action(Action::Help);
                app.frame();
                assert_eq!(app.help_view.as_ref().unwrap().max_scroll, 0, "{kind:?} {w}x{h}");
            }
        }
        // A short browser window does.
        let (w, h) = (520, 230);
        let mut app = App::new(w, h, 1.0, Some(Kind::Klondike));
        app.action(Action::Help);
        app.frame();
        let v = app.help_view.as_ref().unwrap();
        let (max, panel, track, body) = (v.max_scroll, v.panel, v.track, v.body);
        assert!(max > 0);
        assert!(panel.y >= 0 && panel.y + panel.h <= app.layout.table_h, "{panel:?}");
        app.scene_dirty = true;
        let (img, _) = app.frame();
        // Nothing of the text spills out of its window.
        let heading = 0x00_00_80;
        let rows = |img: &Img, y0: i32, y1: i32| (y0..y1).any(|y| img.px[(y * w) as usize..((y + 1) * w) as usize].contains(&heading));
        assert!(!rows(img, panel.y, body.y));
        save(app.frame().0, "help_scroll_top");

        // Wheel and keys.
        assert!(!app.scroll_by(-10), "already at the top");
        assert!(app.scroll_by(15));
        assert_eq!(app.help_scroll, 15);
        let line_h = app.help_view.as_ref().unwrap().line_h;
        app.action(Action::ScrollLines(1));
        assert_eq!(app.help_scroll, 15 + line_h);
        app.action(Action::ScrollPages(1000));
        assert_eq!(app.help_scroll, max);
        assert!(app.help, "scrolling keeps the rules open");
        // Only the panel is repainted.
        let (img, dmg) = app.frame();
        let Damage::Rects(r) = dmg else { panic!("{dmg:?}") };
        assert!(r.iter().all(|r| r.y >= panel.y && r.y + r.h <= panel.y + panel.h + 1), "{r:?}");
        assert!(!rows(img, body.y + body.h, panel.y + panel.h));
        save(app.frame().0, "help_scroll_end");
        app.action(Action::ScrollPages(-1000));
        assert_eq!(app.help_scroll, 0);

        // Dragging the thumb to the bottom scrolls to the end.
        let tx = track.x + track.w / 2;
        app.mouse_down(tx, track.y + 2, Button::Left);
        app.mouse_move(tx, track.y + track.h + 50);
        app.mouse_up(tx, track.y + track.h + 50, Button::Left);
        assert_eq!(app.help_scroll, max);
        assert!(app.help);
        // Dragging the text pulls it along with the finger.
        let (cx, cy) = (panel.x + panel.w / 3, body.y + body.h / 2);
        app.mouse_down(cx, cy, Button::Left);
        app.mouse_move(cx, cy + 20);
        app.mouse_up(cx, cy + 20, Button::Left);
        assert_eq!(app.help_scroll, max - 20);
        assert!(app.help);
        // A plain click still closes it, inside the panel or out.
        click(&mut app, (cx, cy));
        assert!(!app.help);
        app.action(Action::Help);
        app.frame();
        assert_eq!(app.help_scroll, 0, "opens at the top again");
        click(&mut app, (2, 2));
        assert!(!app.help);
        // Scroll keys do nothing to a game without the rules up.
        let before = app.game.s.stock.len();
        app.action(Action::ScrollPages(1));
        assert_eq!(app.game.s.stock.len(), before);
        assert!(!app.scroll_by(10));
    }

    #[test]
    fn spider_double_click_and_blocked_deal() {
        let mut app = App::new(1000, 760, 1.0, Some(Kind::Spider));
        app.game.s.tableau[3].clear();
        app.scene_dirty = true;
        app.frame();
        let (sx, sy) = app.layout.slot(Pile::Stock);
        click(&mut app, (sx + 5, sy + 5));
        assert!(app.notice.is_some());
        assert_eq!(app.game.s.stock.len(), 50);
        save(app.frame().0, "spider_notice");
        // Double-clicking a card moves it into the empty column at worst.
        app.layout.place(&app.game, &mut app.placed);
        let p = *app.placed.iter().rev().find(|p| p.pile == Pile::Tableau(0)).unwrap();
        click(&mut app, (p.x + 5, p.y + 5));
        click(&mut app, (p.x + 5, p.y + 5));
        assert_eq!(app.game.s.moves, 1);
    }
}
