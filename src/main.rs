#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Good Old Cards: classic solitaire games (Klondike, FreeCell, Spider and
//! Yukon) behind a small game menu.
//!
//! The window is driven by winit and painted with softbuffer (a plain CPU
//! framebuffer), so there is no GPU context, no async runtime and no busy
//! loop: the process sleeps until there is input, a once-a-second clock tick
//! while a game is in progress, or the victory animation is playing.

mod app;
mod art;
mod finish;
mod font;
mod game;
mod help;
mod layout;
mod platform;
mod render;
mod scores;
mod winanim;

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::rc::Rc;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use app::{Action, App, Button};
use render::{Damage, Rect};

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

#[derive(Default)]
struct Shell {
    window: Option<Rc<Window>>,
    surface: Option<Surface>,
    app: Option<App>,
    mods: ModifiersState,
    cursor: (i32, i32),
    touch: Option<u64>,
    /// Damage of recently presented frames, newest first (`None` = full).
    history: VecDeque<Option<Vec<Rect>>>,
}

impl Shell {
    fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Follow the player between the menu and the games: keep the address
    /// bar (web) or the settings file (desktop) and the title in step.
    fn sync(&mut self) {
        let Some(app) = self.app.as_mut() else { return };
        if let Some(kind) = app.take_nav() {
            platform::remember(kind);
            if let Some(w) = &self.window {
                platform::set_title(w, &app.title());
            }
            self.redraw();
        }
    }

    /// Copy the frame into the window, sending only what changed when the
    /// platform lets us. Dragging a card then costs about two card-sized
    /// rectangles per frame instead of the whole window.
    fn present(&mut self) {
        let (Some(surface), Some(app)) = (self.surface.as_mut(), self.app.as_mut()) else { return };
        let (frame, damage) = app.frame();
        let (Some(w), Some(h)) = (NonZeroU32::new(frame.w as u32), NonZeroU32::new(frame.h as u32)) else { return };
        let damage = match damage {
            Damage::Rects(v) => Some(v.into_iter().filter_map(|r| r.clip(frame.w, frame.h)).collect::<Vec<_>>()),
            // Browsers keep the canvas contents, so a redraw with no changes
            // has nothing to send. Desktop redraws may be the system asking
            // for a repaint (e.g. after the window was uncovered).
            Damage::None if cfg!(target_arch = "wasm32") => return,
            Damage::None | Damage::Full => None,
        };
        if surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = surface.buffer_mut() else { return };
        if buf.len() != frame.px.len() {
            return;
        }
        // A buffer that is `age` frames old misses the changes of the last
        // `age` frames, so all of those regions have to be copied.
        let age = buf.age() as usize;
        let mut rects = damage.clone();
        if age == 0 || age > self.history.len() + 1 {
            rects = None;
        } else {
            for past in self.history.iter().take(age - 1) {
                match (&mut rects, past) {
                    (Some(r), Some(p)) => r.extend_from_slice(p),
                    _ => rects = None,
                }
            }
        }
        self.history.push_front(damage);
        self.history.truncate(3);

        match rects {
            None => {
                buf.copy_from_slice(&frame.px);
                let _ = buf.present();
            }
            Some(rects) if rects.is_empty() => {}
            Some(rects) => {
                let width = frame.w as usize;
                let mut sb = Vec::with_capacity(rects.len());
                for r in rects {
                    for y in r.y..r.y + r.h {
                        let a = y as usize * width + r.x as usize;
                        buf[a..a + r.w as usize].copy_from_slice(&frame.px[a..a + r.w as usize]);
                    }
                    sb.push(softbuffer::Rect {
                        x: r.x as u32,
                        y: r.y as u32,
                        width: NonZeroU32::new(r.w as u32).unwrap(),
                        height: NonZeroU32::new(r.h as u32).unwrap(),
                    });
                }
                let _ = buf.present_with_damage(&sb);
            }
        }
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let start = platform::start_game();
        let attrs = Window::default_attributes();
        #[cfg(not(target_arch = "wasm32"))]
        let attrs = attrs
            .with_inner_size(winit::dpi::LogicalSize::new(820.0, 640.0))
            .with_min_inner_size(winit::dpi::LogicalSize::new(400.0, 320.0));
        // In the browser the canvas is appended to <body> and sized by CSS;
        // winit reports its size through Resized events.
        #[cfg(target_arch = "wasm32")]
        let attrs = {
            use winit::platform::web::WindowAttributesExtWebSys;
            attrs.with_append(true)
        };
        let window = Rc::new(el.create_window(attrs).expect("failed to create window"));
        let context = softbuffer::Context::new(window.clone()).expect("failed to create display context");
        self.surface = Some(softbuffer::Surface::new(&context, window.clone()).expect("failed to create surface"));
        let size = window.inner_size();
        let app = App::new(size.width as i32, size.height as i32, window.scale_factor(), start);
        platform::set_title(&window, &app.title());
        platform::watch_history(window.clone());
        self.app = Some(app);
        self.window = Some(window);
    }

    fn new_events(&mut self, _el: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause
            && let Some(app) = self.app.as_mut()
                && app.on_timer(web_time::Instant::now()) {
                    self.redraw();
                }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(app) = self.app.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => {
                // The browser's back or forward button.
                if let Some(kind) = platform::history_changed() {
                    app.show(kind);
                    if let Some(w) = &self.window {
                        platform::set_title(w, &app.title());
                    }
                }
                self.present();
            }
            WindowEvent::Resized(size) => {
                let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
                app.resize(size.width as i32, size.height as i32, scale);
                self.redraw();
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let (w, h) = (app.layout.w, app.layout.h);
                app.resize(w, h, scale_factor);
                self.redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::MouseWheel { delta, .. } => {
                let redraw = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => {
                        app.action(Action::ScrollLines((-lines * 3.0).round() as i32));
                        true
                    }
                    MouseScrollDelta::PixelDelta(p) => app.scroll_by(-p.y.round() as i32),
                };
                if redraw {
                    self.redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as i32, position.y as i32);
                if app.mouse_move(self.cursor.0, self.cursor.1) {
                    self.redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => Button::Left,
                    MouseButton::Right => Button::Right,
                    _ => return,
                };
                let (x, y) = self.cursor;
                match state {
                    ElementState::Pressed => app.mouse_down(x, y, b),
                    ElementState::Released => app.mouse_up(x, y, b),
                }
                self.redraw();
            }
            // Touch screens (phones, tablets, touch laptops): the first finger
            // acts as the left mouse button.
            WindowEvent::Touch(t) => {
                let pos = (t.location.x as i32, t.location.y as i32);
                match t.phase {
                    TouchPhase::Started if self.touch.is_none() => {
                        self.touch = Some(t.id);
                        self.cursor = pos;
                        app.mouse_down(pos.0, pos.1, Button::Left);
                    }
                    TouchPhase::Moved if self.touch == Some(t.id) => {
                        self.cursor = pos;
                        app.mouse_move(pos.0, pos.1);
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled if self.touch == Some(t.id) => {
                        self.touch = None;
                        app.mouse_up(pos.0, pos.1, Button::Left);
                    }
                    _ => return,
                }
                self.redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => {
                let cmd = self.mods.control_key() || self.mods.super_key();
                let action = match event.logical_key.as_ref() {
                    Key::Named(NamedKey::F1) => Action::Help,
                    // These only scroll the rules, when they are showing.
                    Key::Named(NamedKey::ArrowUp) => Action::ScrollLines(-1),
                    Key::Named(NamedKey::ArrowDown) => Action::ScrollLines(1),
                    Key::Named(NamedKey::PageUp) => Action::ScrollPages(-1),
                    Key::Named(NamedKey::PageDown | NamedKey::Space) => Action::ScrollPages(1),
                    Key::Named(NamedKey::Home) => Action::ScrollPages(-1000),
                    Key::Named(NamedKey::End) => Action::ScrollPages(1000),
                    Key::Named(NamedKey::F2) => Action::NewGame,
                    Key::Named(NamedKey::F3) => Action::NextMode,
                    Key::Named(NamedKey::Escape) => Action::Cancel,
                    Key::Named(NamedKey::Enter) => Action::Confirm,
                    Key::Named(NamedKey::Backspace) => Action::Undo,
                    Key::Named(NamedKey::ArrowLeft) => Action::Prev,
                    Key::Named(NamedKey::ArrowRight) => Action::Next,
                    Key::Character(c) if cmd && c.eq_ignore_ascii_case("z") => Action::Undo,
                    Key::Character(c) if cmd && c.eq_ignore_ascii_case("n") => Action::NewGame,
                    Key::Character(c) if c.eq_ignore_ascii_case("a") => Action::AutoPlay,
                    Key::Character(c) if !cmd && c.eq_ignore_ascii_case("r") => Action::Reset,
                    Key::Character(c) if c.eq_ignore_ascii_case("h") => Action::Scores,
                    Key::Character(c) if matches!(c, "1" | "2" | "3" | "4") => {
                        Action::Pick(c.parse::<usize>().unwrap() - 1)
                    }
                    _ => return,
                };
                app.action(action);
                self.redraw();
            }
            _ => {}
        }
        self.sync();
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let wake = self.app.as_ref().and_then(|a| a.next_wakeup());
        el.set_control_flow(match wake {
            Some(t) => ControlFlow::WaitUntil(t),
            None => ControlFlow::Wait,
        });
    }
}

fn main() {
    let event_loop = EventLoop::new().expect("failed to start event loop");
    #[cfg(not(target_arch = "wasm32"))]
    event_loop.run_app(&mut Shell::default()).expect("event loop error");
    // The browser owns the main loop; hand the app over and return.
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        event_loop.spawn_app(Shell::default());
    }
}
