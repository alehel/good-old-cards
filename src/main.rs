#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Good Old Cards: classic Klondike solitaire.
//!
//! The window is driven by winit and painted with softbuffer (a plain CPU
//! framebuffer), so there is no GPU context, no async runtime and no busy
//! loop: the process sleeps until there is input, a once-a-second clock tick
//! while a game is in progress, or the victory animation is playing.

mod app;
mod art;
mod font;
mod game;
mod layout;
mod render;
mod winanim;

use std::num::NonZeroU32;
use std::rc::Rc;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use app::{Action, App, Button};

type Surface = softbuffer::Surface<Rc<Window>, Rc<Window>>;

#[derive(Default)]
struct Shell {
    window: Option<Rc<Window>>,
    surface: Option<Surface>,
    app: Option<App>,
    mods: ModifiersState,
    cursor: (i32, i32),
}

impl Shell {
    fn redraw(&self) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    fn present(&mut self) {
        let (Some(surface), Some(app)) = (self.surface.as_mut(), self.app.as_mut()) else { return };
        let frame = app.frame();
        let (Some(w), Some(h)) = (NonZeroU32::new(frame.w as u32), NonZeroU32::new(frame.h as u32)) else { return };
        if surface.resize(w, h).is_err() {
            return;
        }
        if let Ok(mut buf) = surface.buffer_mut()
            && buf.len() == frame.px.len() {
                buf.copy_from_slice(&frame.px);
                let _ = buf.present();
            }
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Solitaire")
            .with_inner_size(LogicalSize::new(820.0, 640.0))
            .with_min_inner_size(LogicalSize::new(400.0, 320.0));
        let window = Rc::new(el.create_window(attrs).expect("failed to create window"));
        let context = softbuffer::Context::new(window.clone()).expect("failed to create display context");
        self.surface = Some(softbuffer::Surface::new(&context, window.clone()).expect("failed to create surface"));
        let size = window.inner_size();
        self.app = Some(App::new(size.width as i32, size.height as i32, window.scale_factor()));
        self.window = Some(window);
    }

    fn new_events(&mut self, _el: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } = cause
            && let Some(app) = self.app.as_mut()
                && app.on_timer(std::time::Instant::now()) {
                    self.redraw();
                }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(app) = self.app.as_mut() else { return };
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::RedrawRequested => self.present(),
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
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => {
                let cmd = self.mods.control_key() || self.mods.super_key();
                let action = match event.logical_key.as_ref() {
                    Key::Named(NamedKey::F2) => Action::NewGame,
                    Key::Named(NamedKey::F3) => Action::ToggleDraw,
                    Key::Named(NamedKey::Escape) => Action::Cancel,
                    Key::Named(NamedKey::Backspace) => Action::Undo,
                    Key::Character(c) if cmd && c.eq_ignore_ascii_case("z") => Action::Undo,
                    Key::Character(c) if cmd && c.eq_ignore_ascii_case("n") => Action::NewGame,
                    Key::Character(c) if c.eq_ignore_ascii_case("a") => Action::AutoPlay,
                    _ => return,
                };
                app.action(action);
                self.redraw();
            }
            _ => {}
        }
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
    let mut shell = Shell::default();
    event_loop.run_app(&mut shell).expect("event loop error");
}
