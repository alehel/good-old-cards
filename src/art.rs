//! Procedurally drawn card sprites. Rendered once per card size and cached,
//! so drawing a frame is nothing but blits.

use crate::font;
use crate::game::Card;
use crate::render::Img;

pub const FELT: u32 = 0x00_80_00;
const FELT_DARK: u32 = 0x00_5A_00;
const RED: u32 = 0xD0_10_18;
const BLACK: u32 = 0x10_10_10;
const WHITE: u32 = 0xFF_FF_FF;

pub struct CardArt {
    pub w: i32,
    pub h: i32,
    faces: Vec<Img>,
    back: Img,
    pub slot: Img,
    pub stock_slot: Img,
}

impl CardArt {
    pub fn new(w: i32, h: i32) -> Self {
        let mut faces = Vec::with_capacity(52);
        for suit in 0..4u8 {
            for rank in 1..=13u8 {
                faces.push(face(w, h, suit, rank));
            }
        }
        CardArt { w, h, faces, back: back(w, h), slot: slot(w, h, false), stock_slot: slot(w, h, true) }
    }

    pub fn get(&self, c: Card) -> &Img {
        if c.up { &self.faces[c.id()] } else { &self.back }
    }
}

// ---------------------------------------------------------------- shapes ---

fn circle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> bool {
    (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r
}

fn tri(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let s = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1);
    let (d1, d2, d3) = (s(p, a, b), s(p, b, c), s(p, c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

fn rrect(x: f32, y: f32, rx: f32, ry: f32, rw: f32, rh: f32, r: f32) -> bool {
    if x < rx || y < ry || x > rx + rw || y > ry + rh {
        return false;
    }
    let qx = x.clamp(rx + r, rx + rw - r);
    let qy = y.clamp(ry + r, ry + rh - r);
    circle(x, y, qx, qy, r)
}

fn heart_raw(u: f32, v: f32) -> bool {
    circle(u, v, -0.5, -0.35, 0.5)
        || circle(u, v, 0.5, -0.35, 0.5)
        || tri((u, v), (-0.871, -0.015), (0.871, -0.015), (0.0, 0.95))
        || tri((u, v), (-0.5, -0.35), (0.5, -0.35), (0.0, 0.95))
}

/// Inside test for a suit symbol in unit space (`u`, `v` in -1..1, y down).
fn suit_in(suit: u8, u: f32, v: f32) -> bool {
    match suit {
        // Slim leaves and stem, so it isn't taken for a spade on small cards.
        0 => {
            circle(u, v, 0.0, -0.56, 0.35)
                || circle(u, v, -0.51, 0.16, 0.35)
                || circle(u, v, 0.51, 0.16, 0.35)
                || circle(u, v, 0.0, -0.04, 0.2)
                || tri((u, v), (0.0, -0.1), (-0.25, 0.97), (0.25, 0.97))
        }
        1 => u.abs() / 0.76 + v.abs() <= 1.0,
        2 => heart_raw(u, v + 0.05),
        _ => heart_raw(u * 1.15, -(v + 0.15) * 1.15) || tri((u, v), (0.0, 0.25), (-0.38, 0.97), (0.38, 0.97)),
    }
}

/// Fill a shape given in card space; with `rot` the whole thing is rotated
/// 180 degrees about the card centre (court-card style mirror image).
fn shape(img: &mut Img, b: (f32, f32, f32, f32), color: u32, rot: bool, f: impl Fn(f32, f32) -> bool) {
    let (wf, hf) = (img.w as f32, img.h as f32);
    if rot {
        img.fill_cov(wf - b.2, hf - b.3, wf - b.0, hf - b.1, color, |x, y| f(wf - x, hf - y));
    } else {
        img.fill_cov(b.0, b.1, b.2, b.3, color, f);
    }
}

fn suit_shape(img: &mut Img, suit: u8, cx: f32, cy: f32, size: f32, color: u32, rot: bool) {
    let r = size / 2.0;
    shape(img, (cx - r, cy - r, cx + r, cy + r), color, rot, |x, y| suit_in(suit, (x - cx) / r, (y - cy) / r));
}

fn glyph_shape(img: &mut Img, ch: char, x: f32, y: f32, gw: f32, gh: f32, color: u32, rot: bool) {
    let g = font::glyph(ch);
    shape(img, (x, y, x + gw, y + gh), color, rot, |px, py| {
        let gx = ((px - x) / gw * 5.0).floor();
        let gy = ((py - y) / gh * 7.0).floor();
        (0.0..5.0).contains(&gx) && (0.0..7.0).contains(&gy) && font::on(&g, gx as usize, gy as usize)
    });
}

/// Draw a rank label ("A", "10", "K"...) centred on `cx`.
fn label(img: &mut Img, rank: u8, cx: f32, y: f32, gh: f32, color: u32, rot: bool) {
    let text = match rank {
        1 => "A",
        10 => "10",
        11 => "J",
        12 => "Q",
        13 => "K",
        _ => "",
    };
    let digit = [char::from(b'0' + rank)];
    let chars: Vec<char> = if text.is_empty() { digit.to_vec() } else { text.chars().collect() };
    let gw = gh * 5.0 / 7.0;
    let (each, sp) = if chars.len() == 2 { (gw * 0.7, gw * 0.12) } else { (gw, 0.0) };
    let total = chars.len() as f32 * each + (chars.len() as f32 - 1.0) * sp;
    // Thicken strokes slightly by drawing twice with a small offset.
    for (i, &c) in chars.iter().enumerate() {
        let x = cx - total / 2.0 + i as f32 * (each + sp);
        glyph_shape(img, c, x, y, each, gh, color, rot);
        glyph_shape(img, c, x + each * 0.06, y, each, gh, color, rot);
    }
}

// ----------------------------------------------------------------- cards ---

fn blank(w: i32, h: i32) -> Img {
    let mut img = Img::new(w, h, 0);
    let (wf, hf) = (w as f32, h as f32);
    let r = wf * 0.08;
    let bw = (wf / 75.0).max(1.0);
    img.fill_cov(0.0, 0.0, wf, hf, BLACK, |x, y| rrect(x, y, 0.0, 0.0, wf, hf, r));
    img.fill_cov(0.0, 0.0, wf, hf, WHITE, |x, y| rrect(x, y, bw, bw, wf - 2.0 * bw, hf - 2.0 * bw, r - bw));
    img
}

fn face(w: i32, h: i32, suit: u8, rank: u8) -> Img {
    let mut img = blank(w, h);
    let (wf, hf) = (w as f32, h as f32);
    let color = if suit == 1 || suit == 2 { RED } else { BLACK };

    // Corner indices, top-left and (rotated) bottom-right.
    let gh = hf * 0.105;
    let cx = wf * 0.07 + gh * 5.0 / 14.0 + wf * 0.01;
    let iy = hf * 0.05;
    let ss = gh * 0.85;
    for rot in [false, true] {
        label(&mut img, rank, cx, iy, gh, color, rot);
        suit_shape(&mut img, suit, cx, iy + gh + ss * 0.7, ss, color, rot);
    }

    if rank > 10 {
        court(&mut img, suit, rank, color);
        return img;
    }

    let (l, c, r) = (0.34, 0.5, 0.66);
    let pips: &[(f32, f32)] = match rank {
        1 => &[(c, 0.5)],
        2 => &[(c, 0.2), (c, 0.8)],
        3 => &[(c, 0.2), (c, 0.5), (c, 0.8)],
        4 => &[(l, 0.2), (r, 0.2), (l, 0.8), (r, 0.8)],
        5 => &[(l, 0.2), (r, 0.2), (c, 0.5), (l, 0.8), (r, 0.8)],
        6 => &[(l, 0.2), (r, 0.2), (l, 0.5), (r, 0.5), (l, 0.8), (r, 0.8)],
        7 => &[(l, 0.2), (r, 0.2), (c, 0.35), (l, 0.5), (r, 0.5), (l, 0.8), (r, 0.8)],
        8 => &[(l, 0.2), (r, 0.2), (c, 0.35), (l, 0.5), (r, 0.5), (c, 0.65), (l, 0.8), (r, 0.8)],
        9 => &[(l, 0.2), (r, 0.2), (l, 0.4), (r, 0.4), (c, 0.5), (l, 0.6), (r, 0.6), (l, 0.8), (r, 0.8)],
        _ => &[(l, 0.2), (r, 0.2), (c, 0.3), (l, 0.4), (r, 0.4), (l, 0.6), (r, 0.6), (c, 0.7), (l, 0.8), (r, 0.8)],
    };
    let size = if rank == 1 { wf * 0.42 } else { wf * 0.19 };
    for &(px, py) in pips {
        if py > 0.5 {
            // Lower-half pips point the other way, like a real deck.
            suit_shape(&mut img, suit, wf * (1.0 - px), hf * (1.0 - py), size, color, true);
        } else {
            suit_shape(&mut img, suit, wf * px, hf * py, size, color, false);
        }
    }
    img
}

/// Jack, queen and king: a framed, double-ended panel with a large letter,
/// a suit emblem and a simple crown/coronet motif.
fn court(img: &mut Img, suit: u8, rank: u8, color: u32) {
    let (wf, hf) = (img.w as f32, img.h as f32);
    let (x0, y0, x1, y1) = (wf * 0.22, hf * 0.09, wf * 0.78, hf * 0.91);
    let bw = (wf / 40.0).max(1.0);
    let frame = 0x20_40_A0;
    img.fill_cov(x0, y0, x1, y1, frame, |x, y| x >= x0 && x <= x1 && y >= y0 && y <= y1);
    img.fill_cov(x0, y0, x1, y1, 0xFF_F2_C8, |x, y| x >= x0 + bw && x <= x1 - bw && y >= y0 + bw && y <= y1 - bw);
    let mid = hf * 0.5;
    img.fill_cov(x0, mid - bw * 0.5, x1, mid + bw * 0.5, frame, |_, _| true);

    let cx = wf * 0.5;
    let accent = if color == RED { 0x20_40_A0 } else { RED };
    for rot in [false, true] {
        // Crown band (wider and with more points for higher ranks).
        let points = (rank - 9) as usize; // J: 2, Q: 3, K: 4
        let crown_w = (x1 - x0) * (0.35 + 0.08 * points as f32);
        let (cx0, cy1) = (cx - crown_w / 2.0, y0 + (mid - y0) * 0.30);
        let crown_h = (mid - y0) * 0.17;
        let base_h = crown_h * 0.35;
        shape(img, (cx0, cy1 - crown_h, cx0 + crown_w, cy1), 0xE0_A8_10, rot, |x, y| {
            if y >= cy1 - base_h {
                return true;
            }
            let seg = crown_w / points as f32;
            let k = ((x - cx0) / seg).floor().clamp(0.0, points as f32 - 1.0);
            let sx = cx0 + k * seg;
            tri((x, y), (sx, cy1 - base_h), (sx + seg, cy1 - base_h), (sx + seg / 2.0, cy1 - crown_h))
        });
        // Jewel on the band.
        let jr = base_h * 0.32;
        shape(img, (cx - jr, cy1 - base_h / 2.0 - jr, cx + jr, cy1 - base_h / 2.0 + jr), accent, rot, |x, y| {
            circle(x, y, cx, cy1 - base_h / 2.0, jr)
        });
        // Big letter and suit emblem.
        let gh = (mid - y0) * 0.36;
        let ly = cy1 + (mid - y0) * 0.06;
        let letter_gw = gh * 5.0 / 7.0;
        let lx = cx - letter_gw * 0.95;
        label(img, rank, lx + letter_gw / 2.0, ly, gh, color, rot);
        suit_shape(img, suit, cx + letter_gw * 0.6, ly + gh * 0.5, letter_gw * 1.05, color, rot);
    }
}

fn back(w: i32, h: i32) -> Img {
    let mut img = blank(w, h);
    let (wf, hf) = (w as f32, h as f32);
    let m = (wf * 0.085).max(3.0).round() as i32;
    let cell = (wf / 6.5).max(6.0);
    let (cx, cy) = (wf / 2.0, hf / 2.0);
    let line = (cell * 0.07).max(1.0);
    for y in m..h - m {
        for x in m..w - m {
            let (u, v) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let (a, b) = ((u + v) / cell, (u - v) / cell);
            let (fa, fb) = (a - a.floor(), b - b.floor());
            let on_line = fa * cell < line || fb * cell < line;
            let checker = (a.floor() as i64 + b.floor() as i64) & 1 == 0;
            // Small dot in the middle of every other diamond.
            let dot = checker && (fa - 0.5).abs() + (fb - 0.5).abs() < 0.22;
            let c = if on_line {
                0x9C_B8_F0
            } else if dot {
                0xE8_EE_FF
            } else if checker {
                0x1A_3C_9C
            } else {
                0x24_50_B8
            };
            let edge = x == m || y == m || x == w - m - 1 || y == h - m - 1;
            img.px[(y * w + x) as usize] = 0xFF00_0000 | if edge { 0x10_20_60 } else { c };
        }
    }
    img
}

fn slot(w: i32, h: i32, stock: bool) -> Img {
    let mut img = Img::new(w, h, 0);
    let (wf, hf) = (w as f32, h as f32);
    let r = wf * 0.08;
    let bw = (wf / 50.0).max(1.0);
    img.fill_cov(0.0, 0.0, wf, hf, FELT_DARK, |x, y| rrect(x, y, 0.0, 0.0, wf, hf, r));
    img.fill_cov(0.0, 0.0, wf, hf, FELT, |x, y| rrect(x, y, bw, bw, wf - 2.0 * bw, hf - 2.0 * bw, r - bw));
    if stock {
        // The classic "click here to redeal" ring.
        let (cx, cy, ro) = (wf / 2.0, hf / 2.0, wf * 0.28);
        let ri = ro - (wf * 0.07).max(2.0);
        img.fill_cov(cx - ro, cy - ro, cx + ro, cy + ro, 0x30_C0_30, |x, y| {
            circle(x, y, cx, cy, ro) && !circle(x, y, cx, cy, ri)
        });
    }
    img
}
