//! Minimal software rasterizer: an ARGB/RGB pixel buffer with the handful of
//! operations the game needs. Everything is CPU-side and allocation-free in
//! the hot paths.

use crate::font;

#[derive(Clone)]
pub struct Img {
    pub w: i32,
    pub h: i32,
    /// 0xAARRGGBB for sprites, 0x00RRGGBB for the screen canvas.
    pub px: Vec<u32>,
}

impl Img {
    pub fn new(w: i32, h: i32, fill: u32) -> Self {
        let (w, h) = (w.max(0), h.max(0));
        Img { w, h, px: vec![fill; (w * h) as usize] }
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        let (w, h) = (w.max(0), h.max(0));
        self.w = w;
        self.h = h;
        self.px.clear();
        self.px.resize((w * h) as usize, 0);
    }

    pub fn copy_from(&mut self, o: &Img) {
        if self.w != o.w || self.h != o.h {
            self.resize(o.w, o.h);
        }
        self.px.copy_from_slice(&o.px);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + w).min(self.w), (y + h).min(self.h));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let r = (yy * self.w) as usize;
            self.px[r + x0 as usize..r + x1 as usize].fill(c);
        }
    }

    /// Alpha-blit a sprite onto an opaque canvas, clipped to rows `< clip_h`.
    pub fn blit(&mut self, src: &Img, x: i32, y: i32, clip_h: i32) {
        let (x0, y0) = (x.max(0), y.max(0));
        let x1 = (x + src.w).min(self.w);
        let y1 = (y + src.h).min(self.h).min(clip_h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let n = (x1 - x0) as usize;
        for yy in y0..y1 {
            let so = ((yy - y) * src.w + (x0 - x)) as usize;
            let dof = (yy * self.w + x0) as usize;
            let s = &src.px[so..so + n];
            let d = &mut self.px[dof..dof + n];
            for (dp, &sp) in d.iter_mut().zip(s) {
                let a = sp >> 24;
                if a == 255 {
                    *dp = sp & 0xFF_FFFF;
                } else if a != 0 {
                    *dp = mix(*dp, sp, a);
                }
            }
        }
    }

    /// Blend `color` with coverage `a` (0..1) over the ARGB pixel at `i`.
    fn blend(&mut self, i: usize, c: u32, a: f32) {
        let d = self.px[i];
        let da = (d >> 24) as f32 / 255.0;
        let oa = a + da * (1.0 - a);
        if oa <= 0.0 {
            return;
        }
        let ch = |sh: u32| -> u32 {
            let s = ((c >> sh) & 255) as f32;
            let dd = ((d >> sh) & 255) as f32;
            (((s * a + dd * da * (1.0 - a)) / oa) + 0.5) as u32
        };
        self.px[i] = (((oa * 255.0) + 0.5) as u32) << 24 | ch(16) << 16 | ch(8) << 8 | ch(0);
    }

    /// Anti-aliased fill of an arbitrary shape given by an inside test in
    /// pixel coordinates. Used only when building cached sprites.
    pub fn fill_cov(&mut self, bx0: f32, by0: f32, bx1: f32, by1: f32, color: u32, f: impl Fn(f32, f32) -> bool) {
        let x0 = (bx0.floor() as i32).max(0);
        let y0 = (by0.floor() as i32).max(0);
        let x1 = (bx1.ceil() as i32).min(self.w);
        let y1 = (by1.ceil() as i32).min(self.h);
        const S: [f32; 4] = [0.125, 0.375, 0.625, 0.875];
        for py in y0..y1 {
            for px in x0..x1 {
                let (fx, fy) = (px as f32, py as f32);
                let c0 = f(fx + 0.125, fy + 0.125);
                let uniform = c0 == f(fx + 0.875, fy + 0.125)
                    && c0 == f(fx + 0.125, fy + 0.875)
                    && c0 == f(fx + 0.875, fy + 0.875)
                    && c0 == f(fx + 0.5, fy + 0.5);
                let cov = if uniform {
                    if c0 { 1.0 } else { 0.0 }
                } else {
                    let mut n = 0;
                    for sy in S {
                        for sx in S {
                            n += f(fx + sx, fy + sy) as u32;
                        }
                    }
                    n as f32 / 16.0
                };
                if cov > 0.0 {
                    self.blend((py * self.w + px) as usize, color, cov);
                }
            }
        }
    }

    /// Pixel-exact text at an integer scale (for the status bar / banners).
    pub fn text(&mut self, x: i32, y: i32, s: i32, color: u32, txt: &str) {
        for (i, ch) in txt.chars().enumerate() {
            let g = font::glyph(ch);
            let ox = x + i as i32 * 6 * s;
            for gy in 0..7 {
                for gx in 0..5 {
                    if font::on(&g, gx, gy) {
                        self.fill_rect(ox + gx as i32 * s, y + gy as i32 * s, s, s, color);
                    }
                }
            }
        }
    }

    /// Like `text`, but only draws the rows from `y0` up to (not including) `y1`.
    pub fn text_clip(&mut self, x: i32, y: i32, s: i32, color: u32, txt: &str, (y0, y1): (i32, i32)) {
        if y + 7 * s <= y0 || y >= y1 {
            return;
        }
        for (i, ch) in txt.chars().enumerate() {
            let g = font::glyph(ch);
            let ox = x + i as i32 * 6 * s;
            for gy in 0..7 {
                let (top, bottom) = ((y + gy as i32 * s).max(y0), (y + (gy as i32 + 1) * s).min(y1));
                if top >= bottom {
                    continue;
                }
                for gx in 0..5 {
                    if font::on(&g, gx, gy) {
                        self.fill_rect(ox + gx as i32 * s, top, s, bottom - top, color);
                    }
                }
            }
        }
    }
}

pub fn text_width(txt: &str, s: i32) -> i32 {
    let n = txt.chars().count() as i32;
    if n == 0 { 0 } else { n * 6 * s - s }
}

#[inline]
fn mix(d: u32, s: u32, a: u32) -> u32 {
    let ia = 255 - a;
    let c = |sh: u32| ((((s >> sh) & 255) * a + ((d >> sh) & 255) * ia) / 255) << sh;
    c(16) | c(8) | c(0)
}

/// A screen rectangle, used to track which parts of the frame changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn union(self, o: Rect) -> Rect {
        let (x0, y0) = (self.x.min(o.x), self.y.min(o.y));
        let (x1, y1) = ((self.x + self.w).max(o.x + o.w), (self.y + self.h).max(o.y + o.h));
        Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }

    /// Clip to a `w` x `h` image; `None` if nothing is left.
    pub fn clip(self, w: i32, h: i32) -> Option<Rect> {
        let (x0, y0) = (self.x.max(0), self.y.max(0));
        let (x1, y1) = ((self.x + self.w).min(w), (self.y + self.h).min(h));
        (x1 > x0 && y1 > y0).then_some(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
    }
}

/// What changed in the frame since it was last presented.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Damage {
    #[default]
    None,
    Rects(Vec<Rect>),
    Full,
}

impl Damage {
    pub fn add(&mut self, r: Rect) {
        match self {
            Damage::Full => {}
            Damage::None => *self = Damage::Rects(vec![r]),
            Damage::Rects(v) => v.push(r),
        }
    }
}

impl Img {
    /// Copy the pixels of `r` from `src` (same size as `self`).
    pub fn copy_rect(&mut self, src: &Img, r: Rect) {
        let Some(r) = r.clip(self.w.min(src.w), self.h.min(src.h)) else { return };
        for y in r.y..r.y + r.h {
            let a = (y * self.w + r.x) as usize;
            let b = (y * src.w + r.x) as usize;
            self.px[a..a + r.w as usize].copy_from_slice(&src.px[b..b + r.w as usize]);
        }
    }
}

/// Bounding box of the pixels that differ between two same-sized images.
pub fn diff_bbox(a: &Img, b: &Img) -> Option<Rect> {
    if a.w != b.w || a.h != b.h {
        return Some(Rect { x: 0, y: 0, w: a.w.max(b.w), h: a.h.max(b.h) });
    }
    let w = a.w as usize;
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for (y, (ra, rb)) in a.px.chunks_exact(w).zip(b.px.chunks_exact(w)).enumerate() {
        if ra == rb {
            continue;
        }
        let first = ra.iter().zip(rb).position(|(p, q)| p != q).unwrap();
        let last = w - 1 - ra.iter().rev().zip(rb.iter().rev()).position(|(p, q)| p != q).unwrap();
        x0 = x0.min(first);
        x1 = x1.max(last + 1);
        y0 = y0.min(y);
        y1 = y + 1;
    }
    (y0 != usize::MAX).then(|| Rect { x: x0 as i32, y: y0 as i32, w: (x1 - x0) as i32, h: (y1 - y0) as i32 })
}
