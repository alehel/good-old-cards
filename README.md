# Good Old Cards

Classic Klondike solitaire as a small native Rust app for Windows, macOS and Linux:
green felt, a blue card back, a grey status bar, and the bouncing-cards cascade when you win.

## Why it's light

- One ~2.5 MB executable. Everything is drawn in code, so there are no image, font or sound files.
- It paints into a CPU framebuffer ([softbuffer]) inside a [winit] window. It doesn't use a GPU context, a web view or an async runtime.
- The app only runs when something happens. It sleeps between input events, wakes once a second to update the clock while a game is running, and runs at about 60 fps only during the win animation.
- Card faces are drawn once for each card size and cached. After that, each frame is just copying those images onto the screen.

[softbuffer]: https://crates.io/crates/softbuffer
[winit]: https://crates.io/crates/winit

## Build and run

Install Rust from https://rustup.rs, then:

```bash
cargo run --release
```

The binary is written to `target/release/`. On Linux you need an X11 or Wayland desktop. The usual libraries
(`libxkbcommon`, `libX11`/`libwayland`) are loaded at runtime and come with any desktop install.

## How to play

| Action | Input |
| --- | --- |
| Move cards | Drag and drop |
| Deal from the stock / recycle the waste | Click the stock |
| Send a card to the foundation | Double-click it |
| Move everything possible to the foundations | Right-click, or `A` |
| Undo | `Ctrl+Z` (`Cmd+Z` on macOS) or `Backspace` |
| New game | `F2` or `Ctrl+N` |
| Switch between draw-one and draw-three (starts a new game) | `F3` |

Scoring uses the standard rules:

| Move | Points |
| --- | --- |
| Waste → tableau | +5 |
| Card to the foundation | +10 |
| Turn over a tableau card | +5 |
| Foundation → tableau | −15 |
| Recycle the waste | −100 in draw-one, −20 in draw-three |
| Time | −2 every 10 seconds |
| Winning in 30 seconds or more | Bonus of 700000 / seconds |

## Code layout

| File | Contents |
| --- | --- |
| `src/game.rs` | Rules, scoring and undo. No rendering. |
| `src/app.rs` | Input handling, scene drawing and timers. Doesn't depend on the window system. |
| `src/art.rs` | Card faces, back and slots, drawn with anti-aliasing |
| `src/winanim.rs` | The win cascade |
| `src/layout.rs` | Positions that scale with the window size |
| `src/render.rs`, `src/font.rs` | A small software rasterizer and a 5×7 bitmap font |
| `src/main.rs` | Glue code for winit and softbuffer |

Run `cargo test` for the rule tests. With `SNAPSHOT_DIR=/some/dir cargo test`, the tests also save PPM
screenshots of the table, a drag in progress, the card sheet and the win animation.
