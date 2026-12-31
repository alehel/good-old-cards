//! Window-system independent application state: input handling, scene
//! composition and timers. `main.rs` only forwards events here.

use std::time::Duration;
use web_time::Instant;

use crate::art::{CardArt, FELT};
use crate::finish::Finish;
use crate::game::{Card, Game, Kind, Pile, Rng};
use crate::help;
use crate::layout::{Layout, Placed};
use crate::platform;
use crate::render::{diff_bbox, text_width, Damage, Img, Rect};
use crate::scores::{self, Board, Entry, Table};
use crate::winanim::WinAnim;

pub enum Action {
    NewGame,
    /// Start the current deal over.
    Reset,
    Undo,
    /// Switch the game's option (draw 1/3, Spider suits); starts a new game.
    NextMode,
    AutoPlay,
    /// Cancel a drag; otherwise go to the menu, or back from it.
    Cancel,
    /// Say yes to the warning that is showing.
    Confirm,
    /// Pick the n-th game on the menu.
    Pick(usize),
    /// Open or close the high-score screen.
    Scores,
    /// The high-score screen: the previous or next game's table.
    Prev,
    Next,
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

/// The "..." button in the status bar, and the items of the pop-up menu
/// it opens.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Btn {
    More,
    Help,
    Games,
    New,
    Reset,
    Undo,
}

/// The pop-up menu's items, top to bottom: Undo, used most, sits nearest
/// the "..." button.
const POPUP: [(Btn, &str, &str); 5] = [
    (Btn::Help, "Help", "F1"),
    (Btn::Games, "Games", "Esc"),
    (Btn::Reset, "Reset", "R"),
    (Btn::New, "New Game", "F2"),
    (Btn::Undo, "Undo", "Ctrl+Z"),
];

/// What the player is being warned about: each of these throws away the game
/// in progress, or a high-score table.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    New,
    Reset,
    NextMode,
    /// Clear the table on the high-score screen.
    ClearScores,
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

/// The buttons on the high-score screen.
#[derive(Clone, Copy, PartialEq, Debug)]
enum ScoreBtn {
    Prev,
    Next,
    Reset,
    Close,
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
/// Highlights: a new high score, and its row in the table.
const NAVY: u32 = 0x00_00_80;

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
    /// The remaining cards are flying home by themselves.
    finish: Option<Finish>,
    last_click: Option<(Instant, Pile, usize)>,
    scene_dirty: bool,
    status_dirty: bool,
    canvas_dirty: bool,
    /// Where dragged or flying cards were last drawn on the canvas.
    moving_drawn: Vec<Rect>,
    /// Parts of the canvas changed since the last `frame()`.
    damage: Damage,
    /// The status-bar buttons, as last drawn.
    buttons: Vec<(Btn, Rect)>,
    /// The pop-up menu of the "..." button is open.
    popup: bool,
    /// Its panel and items, as last drawn.
    popup_panel: Option<Rect>,
    popup_btns: Vec<(Btn, Rect)>,
    /// A button or pop-up item held down (they act on release, like real
    /// buttons).
    btn_down: Option<Btn>,
    /// The warning showing over the table, its panel and its buttons (true =
    /// go ahead) as last drawn, and the button held down.
    ask: Option<Ask>,
    ask_panel: Option<Rect>,
    ask_btns: Vec<(bool, Rect)>,
    ask_down: Option<bool>,
    /// A message shown in the status bar until the next click.
    notice: Option<&'static str>,
    /// Every high-score table, and each one as last read from storage.
    boards: Vec<Board>,
    tables: Vec<Table>,
    /// The high-score screen is showing `boards[i]`.
    scores_view: Option<usize>,
    /// Its buttons as last drawn, and the one held down.
    score_btns: Vec<(ScoreBtn, Rect)>,
    score_down: Option<ScoreBtn>,
    /// The menu's and the win banner's High scores buttons, as last drawn.
    menu_scores: Option<Rect>,
    banner_btn: Option<Rect>,
    /// The game on the table has been counted as played.
    counted: bool,
    /// The game on the table was won: its table and the place it took there.
    last_win: Option<(Board, Option<usize>)>,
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
            finish: None,
            last_click: None,
            scene_dirty: true,
            status_dirty: true,
            canvas_dirty: true,
            moving_drawn: Vec::new(),
            damage: Damage::Full,
            buttons: Vec::new(),
            popup: false,
            popup_panel: None,
            popup_btns: Vec::new(),
            btn_down: None,
            ask: None,
            ask_panel: None,
            ask_btns: Vec::new(),
            ask_down: None,
            notice: None,
            boards: Board::all(),
            tables: Board::all().into_iter().map(load_table).collect(),
            scores_view: None,
            score_btns: Vec::new(),
            score_down: None,
            menu_scores: None,
            banner_btn: None,
            counted: false,
            last_win: None,
            help: false,
            help_scroll: 0,
            help_view: None,
            help_drag: None,
            help_dirty: false,
        }
    }

    // -------------------------------------------------------- high scores ---

    /// The table the game on the table counts towards.
    fn board(&self) -> Board {
        Board { kind: self.game.kind, mode: self.game.mode }
    }

    fn board_index(&self, b: Board) -> usize {
        self.boards.iter().position(|&x| x == b).unwrap_or(0)
    }

    /// Read every table again (another browser tab may have played).
    fn reload_tables(&mut self) {
        self.tables = self.boards.iter().map(|&b| load_table(b)).collect();
    }

    /// Change a table and save it. It is read first, so that wins from
    /// another tab are kept.
    fn update_table<R>(&mut self, b: Board, f: impl FnOnce(&mut Table) -> R) -> R {
        let mut t = load_table(b);
        let r = f(&mut t);
        platform::save(&b.key(), &t.to_text());
        let i = self.board_index(b);
        self.tables[i] = t;
        r
    }

    fn open_scores(&mut self, b: Board) {
        self.reload_tables();
        self.close_help();
        self.close_popup();
        self.scores_view = Some(self.board_index(b));
        self.score_down = None;
        self.drag = None;
        self.menu_down = None;
        self.btn_down = None;
        self.scene_dirty = true;
        self.damage = Damage::Full;
    }

    fn close_scores(&mut self) {
        self.scores_view = None;
        self.score_down = None;
        self.scene_dirty = true;
        self.damage = Damage::Full;
    }

    fn page_scores(&mut self, step: isize) {
        if let Some(i) = self.scores_view {
            let n = self.boards.len() as isize;
            self.scores_view = Some((i as isize + step).rem_euclid(n) as usize);
            self.scene_dirty = true;
        }
    }

    fn reset_scores(&mut self) {
        let Some(i) = self.scores_view else { return };
        let b = self.boards[i];
        self.update_table(b, |t| *t = Table::default());
        if let Some((lb, rank)) = &mut self.last_win
            && *lb == b
        {
            *rank = None;
        }
        self.scene_dirty = true;
    }

    /// Count the game as played on its first move, and record a win.
    fn record_progress(&mut self) {
        let b = self.board();
        if !self.counted && self.game.started_at().is_some() {
            self.counted = true;
            self.update_table(b, Table::record_start);
        }
        if self.game.won() && self.last_win.is_none() {
            let g = &self.game;
            let value = if b.fewer_is_better() { g.s.moves } else { g.score().max(0) as u32 };
            let e = Entry { value, secs: g.elapsed(), when: scores::now() };
            let rank = self.update_table(b, |t| t.record_win(e, b.fewer_is_better()));
            self.last_win = Some((b, rank));
        }
    }

    /// The won game made it to the top of its table.
    fn new_best(&self) -> bool {
        self.game.won() && matches!(self.last_win, Some((_, Some(0))))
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
        if let Some(f) = self.finish.as_mut() {
            f.land();
        }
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
        // A finish waits behind the menu, but leaving for another game (or
        // coming back with only the last cards still in the air) ends it.
        if kind.is_some_and(|k| k != self.game.kind || self.game.won()) {
            self.complete_finish();
        }
        self.drag = None;
        self.win = None;
        self.menu_down = None;
        self.btn_down = None;
        self.notice = None;
        self.scores_view = None;
        self.close_ask();
        self.close_help();
        self.close_popup();
        match kind {
            None => {
                self.menu = true;
                self.reload_tables();
            }
            Some(k) => {
                self.menu = false;
                self.picked = true;
                // Coming back to the game in progress carries on with it.
                if k != self.game.kind || self.game.won() {
                    self.game = Game::new(k, self.mode_of(k), &mut self.rng);
                    self.last_click = None;
                    self.counted = false;
                    self.last_win = None;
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
        // Any key that does something closes the pop-up menu first.
        self.close_popup();
        if self.ask.is_some() {
            // The warning wants an answer before anything else.
            match a {
                Action::Confirm => self.answer(true),
                Action::Cancel => self.answer(false),
                _ => {}
            }
            return;
        }
        if self.scores_view.is_some() {
            match a {
                Action::Scores | Action::Cancel => self.close_scores(),
                Action::Prev => self.page_scores(-1),
                Action::Next => self.page_scores(1),
                _ => {}
            }
            return;
        }
        if let Action::Scores = a {
            // The table of the game just won, or of the game being played
            // (with the option picked last, on the menu).
            let k = self.game.kind;
            let b = if self.menu { Board { kind: k, mode: self.mode_of(k) } } else { self.board() };
            self.open_scores(b);
            return;
        }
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
                Action::Pick(_) | Action::Confirm => {}
                // Any other key that does something closes the rules first.
                _ => self.close_help(),
            }
            if matches!(a, Action::Help | Action::Cancel) {
                return;
            }
        }
        match a {
            Action::Help => {
                if self.drag.is_none() && self.item_enabled(Btn::Help) {
                    self.help = true;
                    self.help_scroll = 0;
                    self.scene_dirty = true;
                }
            }
            Action::ScrollLines(_) | Action::ScrollPages(_) => {}
            Action::NewGame => self.request(Ask::New),
            Action::Reset => self.request(Ask::Reset),
            Action::NextMode => self.request(Ask::NextMode),
            Action::Undo => {
                if self.drag.is_none() && self.game.undo() {
                    // Also stops a finish, taking back the move before it.
                    self.finish = None;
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
            Action::Confirm | Action::Pick(_) | Action::Scores | Action::Prev | Action::Next => {}
        }
    }

    /// The option after the one being played.
    fn next_mode(&self) -> u8 {
        let modes = self.game.kind.modes();
        modes[(modes.iter().position(|&m| m == self.game.mode).unwrap_or(0) + 1) % modes.len()]
    }

    /// Do something that throws away the game on the table, warning first if
    /// it has been started and not won yet. A game that is finishing itself
    /// counts as won, so only starting it over would lose anything.
    fn request(&mut self, what: Ask) {
        if !self.game.running() || (self.finish.is_some() && what != Ask::Reset) {
            self.carry_out(what);
            return;
        }
        self.open_ask(what);
    }

    fn open_ask(&mut self, what: Ask) {
        self.ask = Some(what);
        self.ask_panel = None;
        self.ask_btns.clear();
        self.ask_down = None;
        self.drag = None;
        self.last_click = None;
        self.scene_dirty = true;
    }

    fn answer(&mut self, yes: bool) {
        if let Some(what) = self.ask
            && yes
        {
            self.carry_out(what);
        }
        self.close_ask();
    }

    fn carry_out(&mut self, what: Ask) {
        match what {
            Ask::New => self.new_game(),
            Ask::Reset => self.reset_game(),
            Ask::NextMode => {
                let next = self.next_mode();
                self.modes[Kind::ALL.iter().position(|&x| x == self.game.kind).unwrap()] = next;
                self.new_game();
            }
            Ask::ClearScores => self.reset_scores(),
        }
    }

    fn close_ask(&mut self) {
        if self.ask.take().is_some() {
            self.ask_panel = None;
            self.ask_btns.clear();
            self.ask_down = None;
            self.scene_dirty = true;
        }
    }

    fn ask_btn_at(&self, x: i32, y: i32) -> Option<bool> {
        self.ask_btns.iter().find(|(_, r)| r.contains(x, y)).map(|&(b, _)| b)
    }

    fn close_popup(&mut self) {
        if self.popup {
            self.popup = false;
            self.popup_panel = None;
            self.popup_btns.clear();
            if matches!(self.btn_down, Some(b) if b != Btn::More) {
                self.btn_down = None;
            }
            self.scene_dirty = true;
        }
    }

    /// Can this button or pop-up item be used right now? Undo, Reset and
    /// Help wait while the cards are bouncing, and Help while they fly home.
    fn item_enabled(&self, b: Btn) -> bool {
        match b {
            Btn::Undo => self.win.is_none() && self.game.can_undo(),
            Btn::Reset => self.win.is_none() && self.game.can_reset(),
            Btn::Help => self.win.is_none() && self.finish.is_none(),
            _ => true,
        }
    }

    fn popup_at(&self, x: i32, y: i32) -> Option<Btn> {
        self.popup_btns.iter().find(|(_, r)| r.contains(x, y)).map(|&(b, _)| b)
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
        self.complete_finish();
        let k = self.game.kind;
        self.game = Game::new(k, self.mode_of(k), &mut self.rng);
        self.win = None;
        self.drag = None;
        self.last_click = None;
        self.btn_down = None;
        self.notice = None;
        self.banner_btn = None;
        self.counted = false;
        self.last_win = None;
        self.close_help();
        self.close_popup();
        self.scene_dirty = true;
    }

    /// Start the current deal over. It still counts as the same game in the
    /// statistics, so `counted` stays as it is.
    fn reset_game(&mut self) {
        if self.game.reset() {
            self.finish = None;
            self.drag = None;
            self.last_click = None;
            self.notice = None;
            self.scene_dirty = true;
        }
    }

    fn btn_at(&self, x: i32, y: i32) -> Option<Btn> {
        // The whole height of the status bar counts, for fingers.
        if y < self.layout.table_h || y >= self.layout.h {
            return None;
        }
        self.buttons.iter().find(|(_, r)| x >= r.x && x < r.x + r.w).map(|&(b, _)| b)
    }

    /// The menu entry at a point; `Kind::ALL.len()` is the High scores button.
    fn menu_at(&self, x: i32, y: i32) -> Option<usize> {
        self.menu_btns
            .iter()
            .position(|(_, r)| r.contains(x, y))
            .or_else(|| self.menu_scores.filter(|r| r.contains(x, y)).map(|_| Kind::ALL.len()))
    }

    fn score_btn_at(&self, x: i32, y: i32) -> Option<ScoreBtn> {
        self.score_btns.iter().find(|(_, r)| r.contains(x, y)).map(|&(b, _)| b)
    }

    /// The flying cards hold still behind the pop-up menu and the warning.
    fn finish_paused(&self) -> bool {
        self.popup || self.ask.is_some()
    }

    /// Skip the rest of a finish: every card is home, and the win counts.
    fn complete_finish(&mut self) {
        if self.finish.take().is_some() {
            while self.game.finish_step().is_some() {}
            self.after_move();
        }
    }

    fn auto_play(&mut self) {
        self.complete_finish();
        if self.drag.is_none() && self.win.is_none() && self.game.auto_play() > 0 {
            self.after_move();
        }
    }

    fn after_move(&mut self) {
        self.scene_dirty = true;
        self.record_progress();
        if self.game.won() && self.win.is_none() {
            self.win = Some(WinAnim::new(Instant::now(), self.game.s.foundations.len()));
        } else if self.game.can_finish() {
            self.game.stop_clock();
            self.finish = Some(Finish::new(Instant::now()));
        }
    }

    pub fn mouse_down(&mut self, x: i32, y: i32, b: Button) {
        // While a warning shows, only its buttons work; a click outside it
        // cancels.
        if self.ask.is_some() {
            if b == Button::Left {
                self.ask_down = self.ask_btn_at(x, y);
                self.scene_dirty |= self.ask_down.is_some();
                if self.ask_panel.is_some_and(|r| !r.contains(x, y)) {
                    self.close_ask();
                }
            }
            return;
        }
        if self.scores_view.is_some() {
            if b == Button::Left {
                self.score_down = self.score_btn_at(x, y);
                self.scene_dirty |= self.score_down.is_some();
            }
            return;
        }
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
        // While the pop-up menu is open, a click picks an item, or closes it
        // (the "..." button included) without touching the cards.
        if self.popup {
            if b == Button::Left {
                if let Some(item) = self.popup_at(x, y) {
                    if self.item_enabled(item) {
                        self.btn_down = Some(item);
                        self.scene_dirty = true;
                    }
                    return;
                }
                if self.btn_at(x, y) == Some(Btn::More) {
                    self.btn_down = Some(Btn::More);
                    self.status_dirty = true;
                    return;
                }
                if self.popup_panel.is_some_and(|r| r.contains(x, y)) {
                    return;
                }
            }
            self.close_popup();
            return;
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
            // The "..." button still opens the pop-up menu.
            if b != Button::Left || self.btn_at(x, y) != Some(Btn::More) {
                return;
            }
        }
        if self.win.is_some() {
            let banner = self.win.as_ref().is_some_and(|w| w.done) && self.banner_btn.is_some_and(|r| r.contains(x, y));
            if banner {
                let b = self.last_win.map_or(self.board(), |(b, _)| b);
                self.open_scores(b);
            } else if let Some(btn) = self.btn_at(x, y).filter(|&b| matches!(b, Btn::More | Btn::Games)) {
                self.btn_down = Some(btn);
                self.status_dirty = true;
            } else {
                self.new_game();
            }
            return;
        }
        if b == Button::Left && self.drag.is_none()
            && let Some(btn) = self.btn_at(x, y)
        {
            if self.item_enabled(btn) {
                self.btn_down = Some(btn);
                self.status_dirty = true;
            }
            return;
        }
        if b == Button::Right {
            self.auto_play();
            return;
        }
        // The cards can't be touched while they fly home.
        if self.finish.is_some() {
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
        if self.ask.is_some() {
            if let Some(btn) = self.ask_down.take() {
                self.scene_dirty = true;
                if self.ask_btn_at(x, y) == Some(btn) {
                    self.answer(btn);
                }
            }
            return;
        }
        if self.scores_view.is_some() {
            if let Some(btn) = self.score_down.take() {
                self.scene_dirty = true;
                if self.score_btn_at(x, y) == Some(btn) {
                    match btn {
                        ScoreBtn::Prev => self.page_scores(-1),
                        ScoreBtn::Next => self.page_scores(1),
                        ScoreBtn::Close => self.close_scores(),
                        ScoreBtn::Reset => self.open_ask(Ask::ClearScores),
                    }
                }
            }
            return;
        }
        if self.menu {
            if let Some(i) = self.menu_down.take() {
                self.scene_dirty = true;
                if self.menu_at(x, y) == Some(i) {
                    if i == Kind::ALL.len() {
                        self.action(Action::Scores);
                    } else {
                        let k = self.menu_btns[i].0;
                        self.navigate(Some(k));
                    }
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
            if btn == Btn::More {
                self.status_dirty = true;
                if self.btn_at(x, y) == Some(Btn::More) {
                    if self.popup {
                        self.close_popup();
                    } else {
                        self.popup = true;
                        self.scene_dirty = true;
                    }
                }
                return;
            }
            // An item of the "..." menu, or a button in a wide status bar.
            let hit = if self.popup {
                self.scene_dirty = true;
                self.popup_at(x, y)
            } else {
                self.status_dirty = true;
                self.btn_at(x, y)
            };
            if hit == Some(btn) {
                self.close_popup();
                match btn {
                    Btn::Undo => self.action(Action::Undo),
                    Btn::New => self.action(Action::NewGame),
                    Btn::Reset => self.action(Action::Reset),
                    Btn::Games => self.navigate(None),
                    Btn::Help => self.action(Action::Help),
                    Btn::More => {}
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
        if self.menu || self.scores_view.is_some() {
            return None;
        }
        if let Some(w) = &self.win {
            // The cards hold still while the pop-up menu is open over them.
            return (!w.done && !self.popup).then_some(w.next_tick);
        }
        if let Some(f) = &self.finish {
            return (!self.finish_paused()).then_some(f.next_tick);
        }
        let start = self.game.started_at().filter(|_| self.game.running())?;
        Some(start + Duration::from_secs(self.game.elapsed() + 1))
    }

    /// Called when a wakeup is due. Returns true if a redraw is needed.
    pub fn on_timer(&mut self, now: Instant) -> bool {
        if self.menu || self.scores_view.is_some() {
            return false;
        }
        if let Some(w) = self.win.as_mut() {
            if self.popup {
                return false;
            }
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
        let paused = self.finish_paused();
        if let Some(f) = self.finish.as_mut() {
            if paused {
                return false;
            }
            self.scene_dirty |= f.tick(now, &mut self.game, &self.layout);
            if f.done(&self.game) {
                self.complete_finish();
            }
            return true;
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
            if self.scores_view.is_some() {
                self.render_scores();
                if self.ask.is_some() {
                    self.render_ask();
                }
            } else if self.menu {
                self.render_menu();
            } else {
                self.render_scene();
            }
            self.scene_dirty = false;
            self.status_dirty = false;
            self.canvas_dirty = true;
        } else if self.status_dirty && !self.menu && self.scores_view.is_none() {
            self.render_status();
            self.status_dirty = false;
            let l = &self.layout;
            let r = Rect { x: 0, y: l.table_h, w: l.w, h: l.status_h };
            self.canvas.copy_rect(&self.scene, r);
            self.damage.add(r);
        }
        // Scrolling the rules repaints just their panel, which covers
        // exactly the same area as before.
        if std::mem::take(&mut self.help_dirty) && self.help && !self.menu && self.scores_view.is_none() {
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
            self.moving_drawn.clear();
            if self.win.as_ref().is_some_and(|w| w.done) && self.scores_view.is_none() {
                self.draw_banner();
            }
        }
        // While the win animation runs the canvas accumulates its trails.
        if self.win.is_none() {
            // Move the dragged or flying cards: restore what was under them,
            // then draw them at the new spot. Only those rectangles change.
            for old in self.moving_drawn.drain(..) {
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
                self.moving_drawn.push(r);
                self.damage.add(r);
            }
            // While they hold still they are part of the scene instead.
            if let Some(f) = self.finish.as_ref().filter(|_| !self.finish_paused() && !self.menu && self.scores_view.is_none()) {
                for (c, x, y) in f.cards(&self.layout) {
                    self.canvas.blit(self.art.get(c), x, y, self.layout.table_h);
                    let r = Rect { x, y, w: self.layout.cw, h: self.layout.ch };
                    self.moving_drawn.push(r);
                    self.damage.add(r);
                }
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
            // Cards still on their way to a foundation are drawn in the air.
            let mut len = self.game.s.pile(p.pile).len();
            if let (Some(f), Pile::Foundation(i)) = (&self.finish, p.pile) {
                len -= f.in_air(i);
                if p.idx >= len {
                    continue;
                }
            }
            // Only the top few cards of a squared-up pile can be seen.
            if l.covered(p, len) {
                continue;
            }
            self.scene.blit(self.art.get(p.card), p.x, p.y, l.table_h);
        }
        if let Some(f) = self.finish.as_ref().filter(|_| self.finish_paused()) {
            for (c, x, y) in f.cards(l) {
                self.scene.blit(self.art.get(c), x, y, l.table_h);
            }
        }
        if self.help {
            self.render_help();
        }
        self.render_status();
        if self.popup {
            self.render_popup();
        }
        if self.ask.is_some() {
            self.render_ask();
        }
    }

    /// The warning before a game in progress or a high-score table is thrown
    /// away: a grey panel in the middle of the window with a button to go
    /// ahead and one to cancel.
    fn render_ask(&mut self) {
        let Some(ask) = self.ask else { return };
        let k = self.game.kind;
        let mut warning = "The current game will be lost.".to_string();
        let (title, yes) = match ask {
            Ask::ClearScores => {
                let b = self.boards[self.scores_view.unwrap_or(0)];
                warning = format!("You will lose all {} results.", b.name());
                ("Reset high scores?".to_string(), "Reset")
            }
            Ask::Reset => {
                warning = "You will lose all your progress.".to_string();
                ("Reset this game?".to_string(), "Reset")
            }
            Ask::NextMode if k.modes().len() > 1 => {
                (format!("Switch to {}?", k.mode_label(self.next_mode())), "Switch")
            }
            _ => ("Start a new game?".to_string(), "New Game"),
        };
        let (w, h) = (self.layout.w, self.layout.table_h);
        // Sizes are in text units `u`; the title is twice as big.
        let btn_w = |u: i32| text_width(yes, u).max(text_width("Cancel", u)) + 16 * u;
        let panel_w = |u: i32| {
            text_width(&title, 2 * u).max(text_width(&warning, u)).max(2 * btn_w(u) + 8 * u) + 20 * u
        };
        let panel_h = |u: i32| 10 * u + 14 * u + 8 * u + 7 * u + 12 * u + 17 * u + 9 * u;
        let mut u = (self.layout.fs * 3 / 2).max(1);
        while u > 1 && (panel_w(u) + 6 * u > w || panel_h(u) + 6 * u > h) {
            u -= 1;
        }
        let (pw, ph) = (panel_w(u), panel_h(u));
        let (px, py) = ((w - pw) / 2, ((h - ph) / 2).max(u));
        let img = &mut self.scene;
        img.fill_rect(px + u, py + u, pw, ph, 0x00_00_00);
        Self::bevel(img, Rect { x: px, y: py, w: pw, h: ph }, u, false);
        self.ask_panel = Some(Rect { x: px - u, y: py - u, w: pw + 2 * u, h: ph + 2 * u });
        img.text(px + (pw - text_width(&title, 2 * u)) / 2, py + 10 * u, 2 * u, 0, &title);
        img.text(px + (pw - text_width(&warning, u)) / 2, py + 32 * u, u, 0, &warning);
        self.ask_btns.clear();
        let bw = btn_w(u);
        let mut x = px + (pw - 2 * bw - 8 * u) / 2;
        for (btn, label) in [(true, yes), (false, "Cancel")] {
            let r = Rect { x, y: py + 51 * u, w: bw, h: 17 * u };
            let down = self.ask_down == Some(btn);
            Self::bevel(img, r, u, down);
            let s = if down { u } else { 0 };
            img.text(x + (bw - text_width(label, u)) / 2 + s, r.y + 5 * u + s, u, 0, label);
            self.ask_btns.push((btn, Rect { x: r.x - u, y: r.y - u, w: r.w + 2 * u, h: r.h + 2 * u }));
            x += bw + 8 * u;
        }
    }

    /// The "..." button's menu: a raised panel of buttons standing on the
    /// status bar at the right, over the table. Wide windows also show each
    /// item's shortcut.
    fn render_popup(&mut self) {
        let l = &self.layout;
        let fs = l.fs;
        let label_w = POPUP.iter().map(|(_, t, _)| text_width(t, fs)).max().unwrap_or(0);
        let key_w = POPUP.iter().map(|(_, _, k)| text_width(k, fs)).max().unwrap_or(0);
        let with_keys = label_w + 8 * fs + key_w + 8 * fs;
        let keys = with_keys + 6 * fs <= l.w / 2;
        let iw = if keys { with_keys } else { label_w + 8 * fs };
        // As wide as the "..." button at least, and as tall as it.
        let more = self.buttons.iter().find(|(b, _)| *b == Btn::More).map(|&(_, r)| r);
        let iw = iw.max(more.map_or(0, |r| r.w - 2 * fs));
        let ih = l.status_h - 3 * fs;
        let (pad, step) = (3 * fs, ih + 3 * fs);
        let n = POPUP.len() as i32;
        let pw = iw + 2 * pad;
        let ph = n * step - 3 * fs + 2 * pad;
        let right = more.map_or(l.w - 3 * fs, |r| r.x + r.w);
        let px = (right - fs - pw).max(fs);
        let py = (l.table_h - 2 * fs - ph).max(fs);
        self.scene.fill_rect(px + fs, py + fs, pw, ph, 0x00_00_00);
        let panel = Rect { x: px, y: py, w: pw, h: ph };
        Self::bevel(&mut self.scene, panel, fs, false);
        self.popup_panel = Some(Rect { x: px - fs, y: py - fs, w: pw + 2 * fs, h: ph + 2 * fs });
        self.popup_btns.clear();
        for (i, (btn, label, key)) in POPUP.into_iter().enumerate() {
            let r = Rect { x: px + pad, y: py + pad + i as i32 * step, w: iw, h: ih };
            let on = self.item_enabled(btn);
            let down = self.btn_down == Some(btn);
            Self::bevel(&mut self.scene, r, fs, down);
            let s = if down { fs } else { 0 };
            let (tx, ty) = (r.x + 4 * fs + s, r.y + 2 * fs + s);
            let kx = r.x + r.w - 4 * fs - text_width(key, fs) + s;
            if on {
                self.scene.text(tx, ty, fs, 0, label);
                if keys {
                    self.scene.text(kx, ty, fs, 0x40_40_40, key);
                }
            } else {
                // Greyed out and etched, like a disabled menu item.
                for (dx, c) in [(fs, 0xFF_FF_FF), (0, 0x80_80_80)] {
                    self.scene.text(tx + dx, ty + dx, fs, c, label);
                    if keys {
                        self.scene.text(kx + dx, ty + dx, fs, c, key);
                    }
                }
            }
            self.popup_btns.push((btn, Rect { x: r.x - fs, y: r.y - fs, w: r.w + 2 * fs, h: r.h + 2 * fs }));
        }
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
            None if self.new_best() => format!("You win!  {word}: {n}  Time: {time}   New high score!"),
            None if g.won() => format!("You win!  {word}: {n}  Time: {time}"),
            None => format!("{word}: {n}   Time: {time}"),
        };
        let short = if self.new_best() { format!("New best! {n}") } else { format!("{word}:{n} Time:{time}") };
        let tiny = format!("{n}  {time}s");
        let tinier = n.to_string();
        let pad = 4 * fs;
        // Right to left: New Game, Reset, Games, Help and Undo. Where they don't
        // all fit (phones), a single "..." button opens them as a menu.
        let btn_w = |label: &str| text_width(label, fs) + 8 * fs;
        let more_w = text_width("...", fs) + 16 * fs;
        let fits = |left: &str, btns: &[(Btn, &str)]| {
            let bw: i32 = btns.iter().map(|&(b, t)| if b == Btn::More { more_w } else { btn_w(t) } + 3 * fs).sum();
            pad + text_width(left, fs) + 4 * fs + bw - 2 * fs <= l.w - pad
        };
        let wide = |new| {
            [(Btn::New, new), (Btn::Reset, "Reset"), (Btn::Games, "Games"), (Btn::Help, "Help"), (Btn::Undo, "Undo")]
        };
        let (long, brief) = (wide("New Game"), wide("New"));
        let compact = [(Btn::More, "...")];
        let (left, btns): (&String, &[(Btn, &str)]) = [
            (&full, &long[..]),
            (&full, &brief[..]),
            (&short, &brief[..]),
            (&full, &compact[..]),
            (&short, &compact[..]),
            (&tiny, &compact[..]),
        ]
        .into_iter()
        .find(|(t, b)| fits(t, b))
        // Big scores on narrow phones (a Klondike win scores 520) leave no
        // room for the time without running under the "..." button.
        .unwrap_or((&tinier, &compact[..]));
        self.scene.text(pad, ty, fs, 0, left);

        // Bevelled buttons at the right end of the bar.
        let (by, bh) = (y0 + 2 * fs, l.status_h - 3 * fs);
        let mut right_x = l.w - pad;
        self.buttons.clear();
        for &(btn, text) in btns {
            let bw = if btn == Btn::More { more_w } else { btn_w(text) };
            let bx = right_x - bw;
            let down = self.btn_down == Some(btn)
                || (btn == Btn::Help && self.help)
                || (btn == Btn::More && self.popup);
            Self::bevel(&mut self.scene, Rect { x: bx, y: by, w: bw, h: bh }, fs, down);
            let shift = if down { fs } else { 0 };
            let tx = bx + (bw - text_width(text, fs)) / 2 + shift;
            // The dots sit on the baseline; lift them to the middle.
            let ty = if btn == Btn::More { ty - 2 * fs } else { ty };
            if self.item_enabled(btn) {
                self.scene.text(tx, ty + shift, fs, 0, text);
            } else {
                self.scene.text(tx + fs, ty + fs, fs, 0xFF_FF_FF, text);
                self.scene.text(tx, ty, fs, 0x80_80_80, text);
            }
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
        let scores_label = "High scores";
        // Title, buttons, hint, and the High scores button under the hint.
        let height = |u: i32| 21 * u + 10 * u + 4 * bh(u) + 3 * gap(u) + 10 * u + 7 * u + 7 * u + 14 * u;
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
            // The best result and wins in the top right corner, where the
            // game's name leaves room for them.
            let b = Board { kind: k, mode: self.mode_of(k) };
            let t = &self.tables[self.board_index(b)];
            let room = bw - 12 * u - text_width(&names[i], 2 * u) - 6 * u;
            let best = t.top.first().map(|e| format!("Best {}", b.result(e.value)));
            let won = (t.played > 0).then(|| {
                let won = format!("Won {} of {}", t.won, t.played);
                match k.mode_label(b.mode) {
                    m if m.is_empty() => vec![won],
                    m => vec![format!("{m}: {}", won.to_lowercase()), won],
                }
            });
            let right = bx + bw - 6 * u + s;
            if let Some(t) = best.filter(|t| text_width(t, u) <= room) {
                self.scene.text(right - text_width(&t, u), y + 5 * u + s, u, 0, &t);
            }
            if let Some(t) = won.into_iter().flatten().find(|t| text_width(t, u) <= room) {
                self.scene.text(right - text_width(&t, u), y + 14 * u + s, u, 0x30_30_30, &t);
            }
            self.menu_btns.push((k, Rect { x: r.x - u, y: r.y - u, w: r.w + 2 * u, h: r.h + 2 * u }));
            y += bh(u) + gap(u);
        }
        y += 10 * u - gap(u);
        let hw = text_width(hint, u);
        if hw <= w {
            self.scene.text((w - hw) / 2, y, u, 0xFF_FF_FF, hint);
        }
        y += 7 * u + 7 * u;
        let sw = text_width(scores_label, u) + 8 * u;
        let r = Rect { x: (w - sw) / 2, y, w: sw, h: 13 * u };
        let down = self.menu_down == Some(Kind::ALL.len());
        Self::bevel(&mut self.scene, r, u, down);
        let s = if down { u } else { 0 };
        self.scene.text(r.x + 4 * u + s, r.y + 3 * u + s, u, 0, scores_label);
        self.menu_scores = Some(Rect { x: r.x - u, y: r.y - u, w: r.w + 2 * u, h: r.h + 2 * u });
    }

    /// Where the win banner goes and its text size: as big as 1.5 times the
    /// status bar text, but small enough to fit on the table (phones in
    /// portrait are narrow).
    fn banner_rect<S: AsRef<str>>(l: &Layout, lines: &[S]) -> (Rect, i32) {
        let size = |s: i32| {
            let tw = lines.iter().map(|t| text_width(t.as_ref(), s)).max().unwrap_or(0);
            (tw + 16 * s, lines.len() as i32 * 10 * s + 10 * s)
        };
        let mut s = (l.fs * 3 / 2).max(1);
        while s > 1 && {
            let (bw, bh) = size(s);
            bw + s > l.w - 2 * l.fs || bh + s > l.table_h - 2 * l.fs
        } {
            s -= 1;
        }
        let (bw, bh) = size(s);
        (Rect { x: (l.w - bw) / 2, y: (l.table_h - bh) / 2, w: bw, h: bh }, s)
    }

    /// The win banner's lines and their colours. The last two lines are left
    /// empty for the High scores button.
    fn banner_lines(&self) -> Vec<(String, u32)> {
        let mut v = vec![("Congratulations, you win!".to_string(), 0), (String::new(), 0)];
        if let Some((b, rank)) = self.last_win {
            match rank {
                Some(0) => v.push(("New high score!".into(), NAVY)),
                Some(r) => v.push((format!("{} on the high-score list.", scores::ordinal(r + 1)), NAVY)),
                None => {}
            }
            let t = &self.tables[self.board_index(b)];
            v.push((format!("Won {} of {}   Streak {}", t.won, t.played, t.streak), 0));
            v.push((String::new(), 0));
        }
        v.push(("Click or press F2 to deal again.".into(), 0));
        if self.last_win.is_some() {
            v.extend([(String::new(), 0), (String::new(), 0)]);
        }
        v
    }

    fn draw_banner(&mut self) {
        let l = &self.layout;
        let lines = self.banner_lines();
        let texts: Vec<&str> = lines.iter().map(|(t, _)| t.as_str()).collect();
        let (Rect { x: bx, y: by, w: bw, h: bh }, s) = Self::banner_rect(l, &texts);
        self.damage.add(Rect { x: bx, y: by, w: bw + s, h: bh + s });
        let c = &mut self.canvas;
        c.fill_rect(bx + s, by + s, bw, bh, 0x00_00_00);
        c.fill_rect(bx, by, bw, bh, GREY);
        c.fill_rect(bx, by, bw, s, 0xFF_FF_FF);
        c.fill_rect(bx, by, s, bh, 0xFF_FF_FF);
        c.fill_rect(bx, by + bh - s, bw, s, 0x80_80_80);
        c.fill_rect(bx + bw - s, by, s, bh, 0x80_80_80);
        for (i, (t, col)) in lines.iter().enumerate() {
            let x = bx + (bw - text_width(t, s)) / 2;
            c.text(x, by + 8 * s + i as i32 * 10 * s, s, *col, t);
        }
        self.banner_btn = None;
        if self.last_win.is_some() {
            let label = "High scores";
            let w = text_width(label, s) + 8 * s;
            let r = Rect { x: bx + (bw - w) / 2, y: by + 8 * s + (lines.len() as i32 - 2) * 10 * s + s, w, h: 13 * s };
            Self::bevel(c, r, s, false);
            c.text(r.x + 4 * s, r.y + 3 * s, s, 0, label);
            self.banner_btn = Some(Rect { x: r.x - s, y: r.y - s, w: r.w + 2 * s, h: r.h + 2 * s });
        }
    }

    /// The high-score screen: a game picker, the table, the statistics and
    /// a Reset and a Close button, in a grey window on the felt.
    fn render_scores(&mut self) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.scene.fill_rect(0, 0, w, h, FELT);
        let Some(i) = self.scores_view else { return };
        let b = self.boards[i];
        let t = self.tables[i].clone();
        let fresh = match self.last_win {
            Some((lb, Some(r))) if lb == b && self.game.won() => Some(r),
            _ => None,
        };

        // Sizes are in text units `u`; columns are in characters (6u).
        const COLS: [i32; 4] = [1, 6, 14, 22];
        const CHARS: i32 = 38;
        let rows = scores::KEEP as i32 + 1;
        let table_w = |u: i32| CHARS * 6 * u + 4 * u;
        let panel_w = |u: i32| table_w(u) + 12 * u;
        let stats = [
            format!("Played {}   Won {}   Streak {}   Longest streak {}", t.played, t.won, t.streak, t.best_streak),
            format!("Played {}   Won {}", t.played, t.won),
            format!("Streak {}   Longest {}", t.streak, t.best_streak),
        ];
        let stat_lines = |u: i32| if text_width(&stats[0], u) <= table_w(u) { 1 } else { 2 };
        let panel_h = |u: i32| 6 * u + 13 * u + 8 * u + (rows * 12 * u + 4 * u) + 8 * u + stat_lines(u) * 11 * u + 6 * u + 13 * u + 7 * u;
        let total = |u: i32| 21 * u + 9 * u + panel_h(u) + 9 * u + 7 * u;
        let mut u = self.layout.fs.max(1);
        while u > 1 && (panel_w(u) + 4 * u > w || total(u) + 2 * u > h) {
            u -= 1;
        }

        let mut y = ((h - total(u)) / 2).max(0);
        let title = "High Scores";
        let tw = text_width(title, 3 * u);
        self.scene.text((w - tw) / 2 + u, y + u, 3 * u, 0x00_30_00, title);
        self.scene.text((w - tw) / 2, y, 3 * u, 0xFF_FF_FF, title);
        y += 21 * u + 9 * u;

        let (pw, ph) = (panel_w(u), panel_h(u));
        let px = (w - pw) / 2;
        let img = &mut self.scene;
        img.fill_rect(px + u, y + u, pw, ph, 0);
        Self::bevel(img, Rect { x: px, y, w: pw, h: ph }, u, false);
        let mut iy = y + 6 * u;
        self.score_btns.clear();
        let down = self.score_down;
        let mut button = |img: &mut Img, btn: ScoreBtn, x: i32, y: i32, label: &str| {
            let r = Rect { x, y, w: text_width(label, u) + 8 * u, h: 13 * u };
            let d = down == Some(btn);
            Self::bevel(img, r, u, d);
            let s = if d { u } else { 0 };
            img.text(x + 4 * u + s, y + 3 * u + s, u, 0, label);
            self.score_btns.push((btn, Rect { x: r.x - u, y: r.y - u, w: r.w + 2 * u, h: r.h + 2 * u }));
            r.w
        };
        let sunken = |img: &mut Img, r: Rect| {
            img.fill_rect(r.x, r.y, r.w, r.h, 0xFF_FF_FF);
            img.fill_rect(r.x, r.y, r.w, u, 0x80_80_80);
            img.fill_rect(r.x, r.y, u, r.h, 0x80_80_80);
        };

        // Prev [ Klondike - Draw 3 ] Next
        let tx = px + 6 * u;
        let tww = table_w(u);
        let prev_w = button(img, ScoreBtn::Prev, tx, iy, "Prev");
        let next_w = text_width("Next", u) + 8 * u;
        button(img, ScoreBtn::Next, tx + tww - next_w, iy, "Next");
        let field = Rect { x: tx + prev_w + 4 * u, y: iy, w: tww - prev_w - next_w - 8 * u, h: 13 * u };
        sunken(img, field);
        let name = b.name();
        img.text(field.x + (field.w - text_width(&name, u)) / 2, iy + 3 * u, u, 0, &name);
        iy += 13 * u + 8 * u;

        // The table: a header row, then one row per result.
        let th = rows * 12 * u + 4 * u;
        sunken(img, Rect { x: tx, y: iy, w: tww, h: th });
        img.fill_rect(tx + u, iy + u, tww - u, 12 * u, GREY);
        img.fill_rect(tx + u, iy + 13 * u, tww - u, u, 0x80_80_80);
        let col = |c: usize| tx + 2 * u + COLS[c] * 6 * u;
        let value_hdr = if b.fewer_is_better() { "Moves" } else { "Score" };
        for (c, label) in ["No.", value_hdr, "Time", "Date"].into_iter().enumerate() {
            img.text(col(c), iy + 3 * u, u, 0, label);
        }
        let mut ry = iy + 12 * u + 5 * u;
        if t.top.is_empty() {
            let msg = "No wins yet.";
            img.text(tx + (tww - text_width(msg, u)) / 2, iy + th / 2, u, 0x30_30_30, msg);
        }
        for (r, e) in t.top.iter().enumerate() {
            let fg = if fresh == Some(r) { 0xFF_FF_FF } else { 0 };
            if fresh == Some(r) {
                img.fill_rect(tx + 2 * u, ry - 2 * u, tww - 4 * u, 11 * u, NAVY);
                img.text(tx + tww - 4 * u - text_width("New", u), ry, u, 0xFF_FF_00, "New");
            }
            let cells = [format!("{:>2}.", r + 1), e.value.to_string(), scores::clock(e.secs), scores::date(e.when)];
            for (c, text) in cells.iter().enumerate() {
                img.text(col(c), ry, u, fg, text);
            }
            ry += 12 * u;
        }
        iy += th + 8 * u;

        let lines: &[String] = if stat_lines(u) == 1 { &stats[..1] } else { &stats[1..] };
        for line in lines {
            img.text(px + (pw - text_width(line, u)) / 2, iy, u, 0, line);
            iy += 11 * u;
        }
        iy += 6 * u;

        // Reset and Close sit at opposite edges, so neither is hit by mistake.
        let close_w = text_width("Close", u) + 8 * u;
        button(img, ScoreBtn::Reset, tx, iy, "Reset");
        button(img, ScoreBtn::Close, tx + tww - close_w, iy, "Close");

        let hint = "Left/Right change game   Esc back";
        let hw = text_width(hint, u);
        if hw <= w {
            img.text((w - hw) / 2, y + ph + 9 * u, u, 0xFF_FF_FF, hint);
        }
    }
}

fn load_table(b: Board) -> Table {
    platform::load(&b.key()).map(|t| Table::from_text(&t)).unwrap_or_default()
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

    #[test]
    fn win_banner_fits_the_table() {
        let lines = ["Congratulations, you win!", "", "Click or press F2 to deal again."];
        for (w, h, scale) in [(820, 640, 1.0), (1080, 2200, 3.0), (400, 320, 1.0), (2560, 1440, 2.0)] {
            let l = Layout::new(w, h, scale, Kind::Klondike);
            let (r, s) = App::banner_rect(&l, &lines);
            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w + s <= w && r.y + r.h + s <= l.table_h, "{w}x{h}: {r:?}");
        }
        let mut app = App::new(1080, 2200, 3.0, Some(Kind::Klondike));
        win_klondike(&mut app, 3);
        let (r, s) = App::banner_rect(&app.layout, &app.banner_lines().iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>());
        assert!(r.x >= 0 && r.x + r.w + s <= 1080 && r.y + r.h + s <= app.layout.table_h);
        // Big windows keep the big text.
        let l = Layout::new(820, 640, 1.0, Kind::Klondike);
        assert_eq!(App::banner_rect(&l, &lines).1, (l.fs * 3 / 2).max(1));
    }

    /// Put a Klondike game one auto-play away from winning, and win it.
    fn win_klondike(app: &mut App, mode: u8) {
        let mut g = Game::new(Kind::Klondike, mode, &mut Rng::new(9));
        g.s = crate::game::State::empty(Kind::Klondike);
        for s in 0..4u8 {
            for r in (1..=13u8).rev() {
                g.s.tableau[s as usize].push(Card { suit: s, rank: r, up: true });
            }
        }
        app.game = g;
        app.counted = false;
        app.last_win = None;
        app.auto_play();
        assert!(app.game.won());
    }

    fn finish_win_animation(app: &mut App) {
        // The animation waits for a pending redraw before it moves on.
        app.frame();
        let mut t = Instant::now();
        for _ in 0..100_000 {
            if app.win.as_ref().unwrap().done {
                break;
            }
            t += Duration::from_millis(16);
            if app.on_timer(t) && (app.scene_dirty || app.canvas_dirty) {
                app.frame();
            }
        }
        assert!(app.win.as_ref().unwrap().done);
        app.frame();
    }

    #[test]
    fn wins_are_recorded_and_kept() {
        let mut app = App::new(820, 640, 1.0, Some(Kind::Klondike));
        let draw3 = Board { kind: Kind::Klondike, mode: 3 };
        win_klondike(&mut app, 3);
        assert_eq!(app.last_win, Some((draw3, Some(0))));
        let t = &app.tables[app.board_index(draw3)];
        assert_eq!((t.played, t.won, t.streak, t.top.len()), (1, 1, 1, 1));
        assert_eq!(t.top[0].value, app.game.score() as u32);
        // It was saved, and a fresh start reads it back.
        assert!(crate::platform::load("scores-klondike-3").unwrap().contains("won 1"));
        assert_eq!(App::new(820, 640, 1.0, None).tables[0], app.tables[0]);
        // Draw one is a separate table.
        assert_eq!(app.tables[app.board_index(Board { kind: Kind::Klondike, mode: 1 })], Table::default());

        // The banner says so and has a High scores button.
        let lines = app.banner_lines();
        assert!(lines.iter().any(|(t, _)| t == "New high score!"));
        assert!(lines.iter().any(|(t, _)| t == "Won 1 of 1   Streak 1"));
        finish_win_animation(&mut app);
        save(app.frame().0, "win_high_score");
        let r = app.banner_btn.expect("banner button");
        click(&mut app, (r.x + r.w / 2, r.y + r.h / 2));
        assert_eq!(app.scores_view, Some(app.board_index(draw3)));
        assert!(app.win.is_some(), "the won game stays behind the high-score screen");
        save(app.frame().0, "scores_after_win");
        app.action(Action::Cancel);
        assert_eq!(app.scores_view, None);
        app.frame();
        assert!(app.banner_btn.is_some());

        // A second win ranks below the first only if it scored less.
        app.action(Action::NewGame);
        assert_eq!(app.last_win, None);
        win_klondike(&mut app, 3);
        let t = &app.tables[app.board_index(draw3)];
        assert_eq!((t.played, t.won, t.streak, t.top.len()), (2, 2, 2, 2));

        // A started game that is given up ends the streak once the next
        // one starts.
        for _ in 0..2 {
            app.action(Action::NewGame);
            app.action(Action::Confirm);
            assert!(app.game.draw());
            app.after_move();
        }
        let t = &app.tables[app.board_index(draw3)];
        assert_eq!((t.played, t.won, t.streak, t.best_streak), (4, 2, 0, 2));
        // Moving again in the same game doesn't count it twice.
        app.game.draw();
        app.after_move();
        assert_eq!(app.tables[app.board_index(draw3)].played, 4);
    }

    #[test]
    fn high_score_screen() {
        for (w, h, scale) in [(820, 640, 1.0), (1080, 2200, 3.0), (400, 320, 1.0), (2560, 1440, 2.0)] {
            let mut app = App::new(w, h, scale, None);
            app.frame();
            let r = app.menu_scores.expect("menu has a High scores button");
            assert!(r.x >= 0 && r.x + r.w <= w && r.y >= 0 && r.y + r.h <= h, "{w}x{h}: {r:?}");
            assert!(app.menu_btns.iter().all(|(_, b)| b.y + b.h <= r.y), "{w}x{h}: overlaps the games");
            click(&mut app, (r.x + r.w / 2, r.y + r.h / 2));
            assert_eq!(app.scores_view, Some(0));
            app.frame();
            for (b, r) in &app.score_btns {
                assert!(r.x >= 0 && r.x + r.w <= w && r.y >= 0 && r.y + r.h <= h, "{w}x{h}: {b:?} {r:?}");
            }
            save(app.frame().0, &format!("scores_empty_{w}x{h}"));
            // Reset and Close are far apart, and the warning fits the window
            // with its buttons clear of the Reset button that opened it.
            let btn = |app: &App, b| app.score_btns.iter().find(|(x, _)| *x == b).unwrap().1;
            let (reset, close) = (btn(&app, ScoreBtn::Reset), btn(&app, ScoreBtn::Close));
            assert!(close.x - (reset.x + reset.w) > 2 * reset.w, "{w}x{h}: {reset:?} {close:?}");
            let at = (reset.x + reset.w / 2, reset.y + reset.h / 2);
            click(&mut app, at);
            save(app.frame().0, &format!("scores_ask_{w}x{h}"));
            let p = app.ask_panel.expect("Reset warns first");
            assert!(p.x >= 0 && p.x + p.w <= w && p.y >= 0 && p.y + p.h <= h, "{w}x{h}: {p:?}");
            assert_eq!(app.ask_btn_at(at.0, at.1), None);
            app.action(Action::Cancel);
            app.action(Action::Cancel);
            assert!(app.scores_view.is_none() && app.current().is_none());
        }

        let mut app = App::new(820, 640, 1.0, Some(Kind::Klondike));
        win_klondike(&mut app, 3);
        app.action(Action::NewGame);
        // H in a game opens the table of the game being played.
        app.action(Action::Scores);
        assert_eq!(app.scores_view, Some(0));
        // Paging wraps around both ways.
        app.action(Action::Prev);
        assert_eq!(app.boards[app.scores_view.unwrap()].kind, Kind::Yukon);
        app.action(Action::Next);
        app.action(Action::Next);
        assert_eq!(app.boards[app.scores_view.unwrap()].name(), "Klondike - Draw 1");
        app.action(Action::Prev);
        // Other keys do nothing here, and the clock doesn't tick.
        app.action(Action::NewGame);
        assert_eq!(app.scores_view, Some(0));
        assert!(app.next_wakeup().is_none());
        app.frame();

        // Reset asks first.
        let press = |app: &mut App, b: ScoreBtn| {
            let r = app.score_btns.iter().find(|(x, _)| *x == b).unwrap().1;
            click(app, (r.x + r.w / 2, r.y + r.h / 2));
            app.frame();
        };
        let answer = |app: &mut App, yes: bool| {
            let r = app.ask_btns.iter().find(|(x, _)| *x == yes).unwrap().1;
            click(app, (r.x + r.w / 2, r.y + r.h / 2));
            app.frame();
        };
        press(&mut app, ScoreBtn::Reset);
        assert_eq!(app.ask, Some(Ask::ClearScores));
        // The screen behind the warning can't be used.
        app.action(Action::Next);
        assert_eq!((app.scores_view, app.ask), (Some(0), Some(Ask::ClearScores)));
        // Cancel, Esc, or pressing Reset again (outside the warning) keep it.
        answer(&mut app, false);
        assert_eq!((app.ask, app.scores_view), (None, Some(0)));
        press(&mut app, ScoreBtn::Reset);
        app.action(Action::Cancel);
        assert_eq!((app.ask, app.scores_view), (None, Some(0)));
        press(&mut app, ScoreBtn::Reset);
        press(&mut app, ScoreBtn::Reset);
        assert_eq!(app.ask, None);
        assert_eq!(app.tables[0].won, 1);
        press(&mut app, ScoreBtn::Reset);
        answer(&mut app, true);
        assert_eq!((app.ask, app.scores_view), (None, Some(0)));
        assert_eq!(app.tables[0], Table::default());
        assert_eq!(crate::platform::load("scores-klondike-3").map(|t| Table::from_text(&t)), Some(Table::default()));
        press(&mut app, ScoreBtn::Close);
        assert_eq!(app.scores_view, None);
        assert_eq!(app.current(), Some(Kind::Klondike));
    }

    #[test]
    fn high_scores_and_help_take_turns() {
        let mut app = App::new(1000, 760, 1.0, Some(Kind::Spider));
        app.action(Action::Help);
        assert!(app.help);
        // H opens the high scores over the rules, which close.
        app.action(Action::Scores);
        assert!(!app.help && app.scores_view.is_some());
        // F1 and the scroll keys do nothing on the high-score screen.
        app.action(Action::Help);
        app.action(Action::ScrollPages(1));
        assert!(!app.help && app.scores_view.is_some());
        app.frame();
        app.action(Action::Cancel);
        assert!(app.scores_view.is_none() && app.current() == Some(Kind::Spider));
        app.frame();
        assert_eq!(app.buttons.len(), 5);
    }

    #[test]
    fn menu_shows_best_results() {
        let mut app = App::new(820, 640, 1.0, Some(Kind::Klondike));
        win_klondike(&mut app, 3);
        app.action(Action::Cancel);
        let with = app.frame().0.px.clone();
        save(app.frame().0, "menu_with_scores");
        crate::platform::save("scores-klondike-3", "");
        app.show(None);
        assert_eq!(app.tables[0], Table::default());
        assert!(app.frame().0.px != with, "the best result is drawn on the menu");
    }

    /// A Klondike game whose last waste card is about to be played, by
    /// double-clicking it. Returns the app after that move.
    fn finishing(w: i32, h: i32, scale: f64) -> App {
        let mut app = App::new(w, h, scale, Some(Kind::Klondike));
        let up = |suit, rank| Card { suit, rank, up: true };
        let mut s = crate::game::State::empty(Kind::Klondike);
        for t in 0..4u8 {
            s.foundations[t as usize] = (1..=6).map(|r| up(t, r)).collect();
            // Alternating colours: clubs with hearts, spades with diamonds.
            s.tableau[t as usize] = (8..=13).rev().map(|r| up(if r % 2 == 0 { t } else { (t + 2) % 4 }, r)).collect();
        }
        s.tableau[4] = vec![up(0, 7)];
        s.tableau[5] = vec![up(1, 7)];
        s.tableau[6] = vec![up(2, 7)];
        s.waste = vec![up(3, 7)];
        app.game.s = s;
        app.scene_dirty = true;
        app.frame();
        let (x, y) = app.layout.slot(Pile::Waste);
        assert!(app.finish.is_none());
        click(&mut app, (x + 5, y + 5));
        click(&mut app, (x + 5, y + 5));
        assert!(app.finish.is_some() && !app.game.won());
        app
    }

    #[test]
    fn klondike_finishes_by_itself() {
        let mut app = finishing(1000, 760, 1.0);
        let secs = app.game.elapsed();
        app.frame();
        let mut t = Instant::now();
        let mut most = 0;
        let mut frames = 0;
        while app.finish.is_some() {
            assert!(app.next_wakeup().is_some());
            t += Duration::from_millis(16);
            assert!(app.on_timer(t));
            let flying = app.finish.as_ref().map_or(0, |f| f.cards(&app.layout).count());
            most = most.max(flying);
            let shown = app.frame().0.px.clone();
            save(&app.canvas, &format!("finish_{frames:03}"));
            // The incremental canvas matches a from-scratch composition.
            if frames % 10 == 0 && app.win.is_none() {
                app.scene_dirty = true;
                app.damage = Damage::Full;
                assert!(app.frame().0.px == shown, "frame {frames} differs from a full redraw");
            }
            // Clicks on the table change nothing.
            if app.finish.is_some() {
                let at = (app.layout.col_x(1) + 5, app.layout.tab_y + 5);
                click(&mut app, at);
                assert!(app.drag.is_none());
            }
            frames += 1;
            assert!(frames < 1000);
        }
        assert!(most > 1, "cards overlap in the air");
        assert!(app.game.won() && app.win.is_some());
        assert_eq!(app.game.elapsed(), secs);
        assert_eq!(app.last_win.unwrap().0, app.board());
    }

    #[test]
    fn finish_can_be_undone_skipped_and_paused() {
        let run = |app: &mut App, n: u32| {
            let t = Instant::now();
            for i in 1..=n {
                app.on_timer(t + Duration::from_millis(16) * i);
                app.frame();
            }
        };
        // Undo stops it and takes back the move that started it.
        let mut app = finishing(1000, 760, 1.0);
        run(&mut app, 40);
        assert!(app.game.s.foundations[0].len() > 6);
        app.action(Action::Undo);
        assert!(app.finish.is_none());
        assert_eq!(app.game.s.waste.len(), 1);
        assert!(app.game.s.foundations.iter().all(|f| f.len() == 6));

        // Auto-play skips to the end.
        let mut app = finishing(1000, 760, 1.0);
        run(&mut app, 40);
        app.action(Action::AutoPlay);
        assert!(app.finish.is_none() && app.win.is_some() && app.game.won());

        // Leaving for a new game still counts the win.
        let mut app = finishing(1000, 760, 1.0);
        let wins = load_table(app.board()).won;
        run(&mut app, 40);
        app.action(Action::NewGame);
        assert!(app.finish.is_none() && app.win.is_none() && !app.game.won());
        assert_eq!(load_table(app.board()).won, wins + 1);

        // Reset warns, holding the cards still; saying yes deals again.
        let mut app = finishing(1000, 760, 1.0);
        run(&mut app, 40);
        app.action(Action::Reset);
        assert_eq!((app.ask, app.next_wakeup()), (Some(Ask::Reset), None));
        let before = app.game.s.foundations.clone();
        run(&mut app, 40);
        save(app.frame().0, "finish_ask");
        app.action(Action::Cancel);
        assert!(app.finish.is_some() && app.game.s.foundations == before);
        app.action(Action::Reset);
        app.action(Action::Confirm);
        assert!(app.finish.is_none() && !app.game.running() && app.game.elapsed() == 0);
        assert_eq!(app.game.s.stock.len(), 24);

        // The game menu and the "..." menu hold it, and it carries on after.
        let mut app = finishing(1080, 2200, 3.0);
        run(&mut app, 40);
        let before = app.game.s.foundations.clone();
        app.action(Action::Cancel);
        assert_eq!(app.next_wakeup(), None);
        run(&mut app, 40);
        app.action(Action::Cancel);
        app.frame();
        let more = button(&app, Btn::More);
        click(&mut app, more);
        assert!(app.popup);
        assert_eq!(app.next_wakeup(), None);
        run(&mut app, 40);
        assert_eq!(app.game.s.foundations, before);
        assert!(!app.item_enabled(Btn::Help));
        save(app.frame().0, "finish_popup");
        click(&mut app, more);
        // A new window size lands the cards in the air.
        app.resize(1000, 760, 1.0);
        run(&mut app, 400);
        assert!(app.finish.is_none() && app.win.is_some());
    }

    fn button(app: &App, b: Btn) -> (i32, i32) {
        let r = app.buttons.iter().find(|(x, _)| *x == b).expect("button drawn").1;
        (r.x + r.w / 2, r.y + r.h / 2)
    }

    /// A button in the status bar, or else an item of the "..." menu,
    /// opening it.
    fn item(app: &mut App, b: Btn) -> (i32, i32) {
        app.frame();
        if !app.popup && app.buttons.iter().any(|(x, _)| *x == b) {
            return button(app, b);
        }
        if !app.popup {
            let more = button(app, Btn::More);
            click(app, more);
            app.frame();
        }
        assert!(app.popup);
        let r = app.popup_btns.iter().find(|(x, _)| *x == b).expect("item drawn").1;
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
            for pair in app.buttons.windows(2) {
                assert!(pair[1].1.x + pair[1].1.w <= pair[0].1.x, "buttons overlap at {w}x{h}");
            }
            // Narrow windows (phones) get one "..." button; wider ones all five.
            let phone = w < 500 * app.layout.fs;
            assert_eq!(app.buttons.len(), if phone { 1 } else { 5 }, "{w}x{h}");
            app.game.draw();
            let before = app.game.s.stock.len();
            let (x, y) = item(&mut app, Btn::New);
            assert_eq!(app.popup, phone);
            if phone {
                // The "..." button opens a menu over the table, inside the window.
                save(app.frame().0, &format!("popup_{w}x{h}"));
                let panel = app.popup_panel.unwrap();
                assert!(panel.x >= 0 && panel.x + panel.w <= w && panel.y >= 0, "{w}x{h}: {panel:?}");
                assert!(panel.y + panel.h <= app.layout.table_h + app.layout.fs, "{w}x{h}: {panel:?}");
                assert_eq!(app.popup_btns.len(), 5);
                for pair in app.popup_btns.windows(2) {
                    assert!(pair[0].1.y + pair[0].1.h <= pair[1].1.y, "items overlap at {w}x{h}");
                }
            }
            // Pressing only sinks the item; letting go elsewhere does nothing.
            app.mouse_down(x, y, Button::Left);
            assert_eq!(app.btn_down, Some(Btn::New));
            save(app.frame().0, "button_down");
            app.mouse_up(x, 10, Button::Left);
            assert_eq!(app.game.s.stock.len(), before);
            assert_eq!(app.popup, phone);
            // A full click closes the menu and warns; saying yes deals again.
            click(&mut app, (x, y));
            assert!(!app.popup);
            assert_eq!((app.ask, app.game.s.stock.len()), (Some(Ask::New), before));
            save(app.frame().0, &format!("ask_{w}x{h}"));
            answer(&mut app, true);
            assert!(app.game.s.waste.is_empty() && app.game.s.stock.len() == 24);
            assert!(!app.popup);
            save(app.frame().0, &format!("button_{w}x{h}"));
        }
    }

    /// Click a button of the warning.
    fn answer(app: &mut App, yes: bool) {
        app.frame();
        let r = app.ask_btns.iter().find(|(b, _)| *b == yes).expect("warning drawn").1;
        click(app, (r.x + r.w / 2, r.y + r.h / 2));
        assert_eq!(app.ask, None);
    }

    #[test]
    fn warns_before_losing_a_game() {
        for (w, h, scale) in [(1000, 760, 1.0), (1080, 2200, 3.0), (400, 320, 1.0), (320, 480, 1.0)] {
            for (key, ask) in [(0, Ask::New), (1, Ask::Reset), (2, Ask::NextMode)] {
                let press = |app: &mut App| {
                    app.action(match key {
                        0 => Action::NewGame,
                        1 => Action::Reset,
                        _ => Action::NextMode,
                    })
                };
                let mut app = App::new(w, h, scale, Some(Kind::Klondike));
                // Nothing to lose before the first move.
                press(&mut app);
                assert_eq!(app.ask, None);
                app.game.draw();
                let mode = app.game.mode;
                let kept = |app: &App| app.ask.is_none() && !app.game.s.waste.is_empty() && app.game.mode == mode;

                press(&mut app);
                assert_eq!(app.ask, Some(ask));
                save(app.frame().0, &format!("ask_{ask:?}_{w}x{h}"));
                let p = app.ask_panel.unwrap();
                assert!(p.x >= 0 && p.x + p.w <= w && p.y >= 0 && p.y + p.h <= app.layout.table_h, "{w}x{h}: {p:?}");
                // Other keys, and clicks on the panel itself, do nothing.
                for a in [Action::NewGame, Action::Undo, Action::Help, Action::Scores, Action::Pick(1)] {
                    app.action(a);
                }
                click(&mut app, (p.x + 3, p.y + 3));
                assert_eq!(app.ask, Some(ask));
                // Cancel, Esc and a click outside all keep the game.
                answer(&mut app, false);
                assert!(kept(&app));
                press(&mut app);
                app.action(Action::Cancel);
                assert!(kept(&app) && app.current().is_some());
                press(&mut app);
                app.frame();
                click(&mut app, (1, 1));
                assert!(kept(&app));
                // Going ahead doesn't.
                press(&mut app);
                answer(&mut app, true);
                assert!(!app.game.running() && app.game.s.waste.is_empty());
                assert_eq!(app.game.mode != mode, ask == Ask::NextMode);
            }
        }
    }

    #[test]
    fn reset_button() {
        for (w, h, scale) in [(1000, 760, 1.0), (1080, 2200, 3.0)] {
            let mut app = App::new(w, h, scale, Some(Kind::Klondike));
            // Nothing to reset before the first move.
            let reset = item(&mut app, Btn::Reset);
            assert!(!app.item_enabled(Btn::Reset));
            click(&mut app, reset);
            app.close_popup();
            let deal = app.game.s.tableau.clone();
            let stock = app.game.s.stock.clone();
            app.game.draw();
            app.after_move();
            let board = app.board_index(app.board());
            let played = app.tables[board].played;
            let reset = item(&mut app, Btn::Reset);
            click(&mut app, reset);
            assert!(!app.popup);
            answer(&mut app, true);
            assert!(app.game.s.tableau == deal && app.game.s.stock == stock && app.game.s.waste.is_empty());
            // The key does the same, and it all counts as one game.
            app.game.draw();
            app.after_move();
            app.action(Action::Reset);
            app.action(Action::Confirm);
            assert!(app.game.s.stock == stock && !app.game.running());
            assert_eq!(app.tables[board].played, played);
            // A won game can't be reset.
            win_klondike(&mut app, 3);
            app.action(Action::Reset);
            assert!(app.game.won());
        }
    }

    #[test]
    fn popup_undoes_and_closes() {
        let mut app = App::new(1080, 2200, 3.0, Some(Kind::Klondike));
        app.frame();
        // Nothing to undo yet: the item is greyed out and does nothing.
        let undo = item(&mut app, Btn::Undo);
        assert!(!app.item_enabled(Btn::Undo));
        click(&mut app, undo);
        assert!(app.popup);
        // A click on the table closes the menu without touching the cards.
        let stock = app.game.s.stock.len();
        let stock_at = (app.layout.slot(Pile::Stock).0 + 5, app.layout.top_y + 5);
        click(&mut app, stock_at);
        assert!(!app.popup);
        assert_eq!(app.game.s.stock.len(), stock);
        // The "..." button toggles it.
        app.frame();
        let more = button(&app, Btn::More);
        click(&mut app, more);
        assert!(app.popup);
        click(&mut app, more);
        assert!(!app.popup);
        // Undo takes back the last move.
        app.game.draw();
        let undo = item(&mut app, Btn::Undo);
        click(&mut app, undo);
        assert!(!app.popup);
        assert_eq!(app.game.s.stock.len(), stock);
        // Keys close it too.
        item(&mut app, Btn::Undo);
        app.action(Action::AutoPlay);
        assert!(!app.popup);
        // While the rules show, "..." closes them and opens the menu.
        app.action(Action::Help);
        app.frame();
        click(&mut app, more);
        assert!(!app.help && app.popup);
        let help = item(&mut app, Btn::Help);
        click(&mut app, help);
        assert!(app.help && !app.popup);
    }

    #[test]
    fn popup_pauses_the_win_animation() {
        let mut app = App::new(1080, 2200, 3.0, Some(Kind::Klondike));
        win_klondike(&mut app, 3);
        assert!(app.win.is_some());
        app.frame();
        let more = button(&app, Btn::More);
        click(&mut app, more);
        assert!(app.popup && app.win.is_some());
        assert_eq!(app.next_wakeup(), None);
        assert!(!app.item_enabled(Btn::Undo) && !app.item_enabled(Btn::Help));
        let new = item(&mut app, Btn::New);
        click(&mut app, new);
        assert!(app.win.is_none() && !app.game.won());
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
            let games = item(&mut app, Btn::Games);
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
                // The Help item opens the rules...
                let help = item(&mut app, Btn::Help);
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
                // Clicking Help (or "...") again while open closes the panel.
                let help = item(&mut app, Btn::Help);
                click(&mut app, help);
                assert!(app.help);
                let again = if app.buttons.iter().any(|(b, _)| *b == Btn::Help) { Btn::Help } else { Btn::More };
                let at = button(&app, again);
                click(&mut app, at);
                assert!(!app.help);
                assert_eq!(app.popup, again == Btn::More);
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
