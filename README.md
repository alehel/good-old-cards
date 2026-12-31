# Good Old Cards

Classic solitaire as a small native Rust app for Windows, macOS and Linux, plus a browser version for GitHub Pages:
green felt, a blue card back, a grey status bar, and the bouncing-cards cascade when you win.

Four games are included:

| Game | In short |
| --- | --- |
| **Klondike** | The classic. Build down in alternating colours, deal one or three cards from the stock. |
| **FreeCell** | Every card is dealt face up; four free cells hold one card each. Nearly every deal can be won. |
| **Spider** | Two decks, ten columns. Build King-to-Ace runs of one suit to clear them. Played with 1, 2 or 4 suits. |
| **Yukon** | Like Klondike without a stock: any face-up card can move, together with everything on top of it. |

On the first start a menu asks which game to play. Each game has a **Help** button (or `F1`) that explains its
rules, scoring and shortcuts. The **Games** button in the status bar (or `Esc`) brings it back;
picking the game you came from carries on with the same deal. On narrow screens such as phones, the
**Undo**, **New Game**, **Reset**, **Games** and **Help** buttons are folded into a **...** button that opens them as a menu.

![The game menu](screenshots/menu.png)

| FreeCell | Spider |
| --- | --- |
| ![FreeCell](screenshots/freecell.png) | ![Spider](screenshots/spider.png) |

## Why it's light

- One ~2.5 MB executable. Everything is drawn in code, so there are no image, font or sound files.
- It paints into a CPU framebuffer ([softbuffer]) inside a [winit] window. It doesn't use a GPU context, a web view or an async runtime.
- The app only runs when something happens. It sleeps between input events, wakes once a second to update the clock while a game is running, and runs at about 60 fps only while cards move by themselves (Klondike's automatic finish and the win animation).
- Card faces are drawn once for each card size and cached. After that, each frame is just copying those images onto the screen.
- Only the parts of the screen that change are redrawn and sent to the window. Dragging a card updates about two card-sized rectangles per frame, not the whole window. This matters most in the browser, where every pixel sent to the canvas has to be converted.

[softbuffer]: https://crates.io/crates/softbuffer
[winit]: https://crates.io/crates/winit

## Build and run

Install Rust from https://rustup.rs, then:

```bash
cargo run --release
```

The binary is written to `target/release/`. On Linux you need an X11 or Wayland desktop. The usual libraries
(`libxkbcommon`, `libX11`/`libwayland`) are loaded at runtime and come with any desktop install.

The desktop app remembers the last game you played (in `last-game` under the usual settings folder) and starts
straight into it, so the menu only shows on the first start. To pick a game from the command line, pass its name,
as in `good-old-cards spider`; `good-old-cards menu` opens the menu.

## Web version

The same code compiles to WebAssembly. The browser build is a static site of about 0.6 MB: `index.html` pages, a small JS loader and the `.wasm` file. It works with a mouse or a touch screen.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock>
./web/build.sh                # writes dist/
python3 -m http.server -d dist
```

Each game has its own address, so it can be bookmarked or linked to:

| Address | Shows |
| --- | --- |
| `/` | The game menu |
| `/klondike/` | Klondike |
| `/freecell/` | FreeCell |
| `/spider/` | Spider |
| `/yukon/` | Yukon |

`build.sh` writes a small `index.html` into each of those folders; all of them load the same JS and `.wasm`, and
the game reads the address to decide what to show. Switching games from the menu updates the address, and the
browser's back and forward buttons move between the menu and the games.

### Deploying to GitHub Pages

`.github/workflows/pages.yml` builds the site on every push and publishes it from `main`. To turn it on, go to the repository's **Settings → Pages** and set **Source** to **GitHub Actions**. The menu will then be at `https://<user>.github.io/good-old-cards/`, and Spider, for example, at
`https://<user>.github.io/good-old-cards/spider/`.

On touch screens, tap a game on the menu, drag cards with one finger, tap the stock to deal, double-tap a card to send it to the foundation, and tap **...** in the status bar for a menu with **Undo**, **New Game**, **Reset**, **Games** and **Help**.

## How to play

| Action | Input |
| --- | --- |
| Pick a game on the menu | Click it, or press `1`–`4` |
| Back to the menu | The **Games** button in the status bar, or `Esc` |
| How to play the current game | The **Help** button in the status bar, or `F1`. Click anywhere to close it. |
| Scroll the rules, in a window too small for them | Mouse wheel, drag the text or the scrollbar, arrow keys, `Page Up`/`Page Down`/`Space`, `Home`/`End` |
| Move cards | Drag and drop |
| Deal from the stock / recycle the waste | Click the stock |
| Send a card to the foundation | Double-click it |
| Move everything possible to the foundations | Right-click, or `A` |
| Undo | The **Undo** button in the status bar, `Ctrl+Z` (`Cmd+Z` on macOS) or `Backspace` |
| Start the same deal over | The **Reset** button in the status bar, or `R`. The score, moves and clock start over too. |
| New game | The **New Game** button in the status bar, `F2` or `Ctrl+N` |
| Klondike: switch between draw-three (the default) and draw-one (starts a new game) | `F3` |
| Spider: switch between 1 suit (the default), 2 and 4 suits (starts a new game) | `F3` |
| Answer the warning before a game in progress is lost | Click a button, or press `Enter` to go ahead and `Esc` to cancel |
| High scores | The **High scores** button on the menu or the win banner, or `H` |
| High scores: the previous or next game's table | **Prev** / **Next**, or `←` / `→` |

**New Game**, **Reset** and `F3` ask first if you have started the game and not won it yet.

Some moves depend on the game:

- **Klondike**: once the stock and waste are empty and the cards left can all go to the foundations, they fly there
  by themselves. The clock stops meanwhile. Undo stops them and takes back your last move; right-click or `A` skips
  to the end.
- **FreeCell**: double-clicking a card that can't go to a foundation puts it in a free cell. Several cards can be
  moved at once if there are enough free cells and empty columns to move them one by one. Cards that no other card
  could still need go to the foundations by themselves.
- **Spider**: a run of one suit moves together, and any card can go on a card one higher. A finished King-to-Ace run
  leaves the table. Clicking the stock deals a card onto every column, which is only allowed when no column is
  empty. Double-clicking a card moves its run to the best column.
- **Yukon**: any face-up card can be dragged, with the cards on top of it, onto a card of the other colour one
  higher. Empty columns take kings.

Klondike and Yukon scoring uses the standard rules:

| Move | Points |
| --- | --- |
| Waste → tableau | +5 |
| Card to the foundation | +10 |
| Turn over a tableau card | +5 |
| Foundation → tableau | −15 |
| Recycle the waste | −100 in draw-one, −20 in draw-three |
| Time | −2 every 10 seconds |
| Winning in 30 seconds or more | Bonus of 700000 / seconds |

Spider starts at 500 points, loses one per move or deal, and gains 100 for each finished run. FreeCell counts moves
instead of points.

### High scores

Each game keeps its ten best wins, with the time and date (UTC), plus how many games were played and won and the
current and longest winning streaks. Klondike draw-one and draw-three have separate tables, as do Spider's 1, 2 and 4
suits. FreeCell ranks by fewest moves; the others by score. Equal results go to the faster game.

A game counts as played from its first move. Starting another game without winning it ends the streak. Resetting a game
and playing it again still counts as the same game.

The menu shows each game's best result and win count, and the win banner says where a new result landed. **Reset**
on the high-score screen clears one table, after asking you to confirm.

The browser version keeps the tables in the site's local storage (keys starting with `good-old-cards:`), so they
stay with that browser on that device. The desktop app keeps them as `scores-*` files next to `last-game`.

## Code layout

| File | Contents |
| --- | --- |
| `src/game.rs` | Rules, scoring and undo for every game. No rendering. |
| `src/app.rs` | The menu, input handling, scene drawing and timers. Doesn't depend on the window system. |
| `src/help.rs` | The rules text shown by the Help button |
| `src/platform.rs` | Which game to start: the page address on the web, the settings file or command line on the desktop. Where high scores are stored. |
| `src/scores.rs` | High-score tables and statistics: ranking, streaks and the text format they are saved in |
| `src/art.rs` | Card faces, back and slots, drawn with anti-aliasing |
| `src/finish.rs` | Klondike's automatic finish: the last cards flying to the foundations |
| `src/winanim.rs` | The win cascade |
| `src/layout.rs` | Positions that scale with the window size |
| `src/render.rs`, `src/font.rs` | A small software rasterizer and a 5×7 bitmap font |
| `src/main.rs` | Glue code for winit and softbuffer |

Run `cargo test` for the rule tests. With `SNAPSHOT_DIR=/some/dir cargo test`, the tests also save PPM
screenshots of the menu, each game's table, a drag in progress, the card sheet and the win animation.
