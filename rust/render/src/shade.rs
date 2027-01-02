use crate::passes::{self, U8_NORM, par_strips, par_strips_with, par_workers, strip_rows};
use std::{array::from_fn, f32::consts::TAU, ops::Range};

pub type Color = [f32; 4];
pub type Arguments = [Color; 8];

fn number(value: f32, fallback: f32) -> f32 {
    if value != 0. { value } else { fallback }
}

fn positive(value: f32, fallback: f32) -> f32 {
    if value > 0. { value } else { fallback }
}

fn premultiplied([r, g, b, a]: Color, fallback: Color) -> Color {
    if a > 0. { [r * a, g * a, b * a, a] } else { fallback }
}

const WHITE: Color = [1.; 4];
const CLEAR: Color = [0.; 4];
const U8_INV255: [f32; 256] = {
    let mut t = [0.0f32; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = i as f32 * (1.0_f32 / 255.0_f32);
        i += 1;
    }
    t
};
const GRAY: [f32; 3] = [0.2126, 0.7152, 0.0722];
const RINGS: usize = 3;
const RAYS: usize = 12;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Builtin {
    Grayscale,
    Tint,
    Shimmer,
    Noise,
    Wave,
    Ripple,
    Pixellate,
    Mosaic,
    Glow,
    Identity,
    Scatter,
}

impl Builtin {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "grayscale" => Self::Grayscale,
            "tint" => Self::Tint,
            "shimmer" => Self::Shimmer,
            "noise" => Self::Noise,
            "wave" => Self::Wave,
            "ripple" => Self::Ripple,
            "pixellate" => Self::Pixellate,
            "mosaic" => Self::Mosaic,
            "glow" => Self::Glow,
            "identity" => Self::Identity,
            "scatter" => Self::Scatter,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Grayscale => "grayscale",
            Self::Tint => "tint",
            Self::Shimmer => "shimmer",
            Self::Noise => "noise",
            Self::Wave => "wave",
            Self::Ripple => "ripple",
            Self::Pixellate => "pixellate",
            Self::Mosaic => "mosaic",
            Self::Glow => "glow",
            Self::Identity => "identity",
            Self::Scatter => "scatter",
        }
    }

    pub fn code(self) -> u32 {
        match self {
            Self::Grayscale => 0,
            Self::Tint => 1,
            Self::Shimmer => 2,
            Self::Noise => 3,
            Self::Wave => 4,
            Self::Ripple => 5,
            Self::Pixellate => 6,
            Self::Mosaic => 7,
            Self::Glow => 8,
            Self::Identity => 10,
            Self::Scatter => 11,
        }
    }
}

pub struct BuiltinShade<'a> {
    pub kind: Builtin,
    pub time: f32,
    pub size: [f32; 2],
    pub arguments: Arguments,
    pub starts: &'a [f32],
    pub columns: usize,
    pub passes: &'a [f32],
}

pub struct Content<'a> {
    pub pixels: &'a [[u8; 4]],
    pub columns: usize,
    pub rows: usize,
    pub origin: [f32; 2],
    pub density: [f32; 2],
}

fn floor(v: f32) -> f32 {
    let whole = v as i32 as f32;
    if whole > v { whole - 1. } else { whole }
}

fn length([x, y]: [f32; 2]) -> f32 {
    (x * x + y * y).sqrt()
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn scatter_hash(n: u32) -> f32 {
    let n = (n << 13) ^ n;
    let n = n.wrapping_mul(n.wrapping_mul(n).wrapping_mul(15731).wrapping_add(789_221)).wrapping_add(1_376_312_589);
    (n & 0x7fff_ffff) as f32 / 0x7fff_ffff as f32
}

fn scatter_noise(x: f32, salt: u32) -> f32 {
    let cell = floor(x);
    let f = x - cell;
    let i = (cell as i32).wrapping_add(4096) as u32;
    let (a, b) = (scatter_hash(i.wrapping_mul(7).wrapping_add(salt)), scatter_hash(i.wrapping_add(1).wrapping_mul(7).wrapping_add(salt)));
    a + (b - a) * (f * f * (3. - 2. * f))
}

struct Piece {
    center: [f32; 2],
    scale: f32,
    alpha: f32,
    glow: f32,
}

struct Scatter {
    grid: [u32; 2],
    grid_f: [f32; 2],
    block: f32,
    salt: u32,
    time: f32,
    arguments: Arguments,
    direction: [f32; 2],
    abs_dir: [f32; 2],
    dir_norm: f32,
    age_denom: f32,
    max_life: f32,
    radial: bool,
    far: f32,
}

impl Scatter {
    fn new(shade: &BuiltinShade<'_>, grid: [u32; 2], block: f32, salt: u32) -> Self {
        let mut a = shade.arguments;
        for v in &mut a[1][..3] {
            *v = v.max(0.);
        }
        a[3][1] = a[3][1].clamp(0., 1.);
        a[4][2] = a[4][2].clamp(0., 2.);
        a[4][3] = a[4][3].max(0.);
        let low = positive(a[5][0], 0.5);
        a[5] = [low, a[5][1].max(low), a[5][2].clamp(0., 0.99), a[5][3].max(0.)];
        a[6] = [positive(a[6][0], 1.), positive(a[6][1], 1.), a[6][2], positive(a[6][3], 1.)];
        a[7][1] = a[7][1].max(0.001);
        let [x, y, ..] = a[2];
        let given = length([x, y]);
        let direction = if given > 0. { [x / given, y / given] } else { [1., 0.] };
        let abs_dir = [direction[0].abs(), direction[1].abs()];
        let dir_norm = 0.5 * (abs_dir[0] + abs_dir[1]);
        let age_denom = 0.64 + a[1][1] + a[1][2];
        let max_life = (a[5][0] + (a[5][1] - a[5][0])).max(a[7][1] * (0.7 + 0.6));
        let radial = a[2][2] > 0.;
        let [w, h] = shade.size;
        let far = length([x.abs().max((x - w).abs()), y.abs().max((y - h).abs())]).max(1.);
        Self {
            grid,
            grid_f: [grid[0] as f32, grid[1] as f32],
            block,
            salt,
            time: shade.time,
            arguments: a,
            direction,
            abs_dir,
            dir_norm,
            age_denom,
            max_life,
            radial,
            far,
        }
    }

    #[cfg(test)]
    fn piece(&self, index: u32, origin: [f32; 2]) -> Option<Piece> {
        self.piece_at(index % self.grid[0], index / self.grid[0], index, origin)
    }

    fn piece_at(&self, column: u32, row: u32, index: u32, origin: [f32; 2]) -> Option<Piece> {
        let a = &self.arguments;
        let cell = [column as f32, row as f32];
        let key = index.wrapping_mul(8).wrapping_add(self.salt);
        let r = |i| scatter_hash(key.wrapping_add(i));
        let [sweep, ragged, jitter, sway] = a[1];
        let [kick, floor_share, ..] = a[3];
        let [_, _, spread, drag] = a[4];
        let [low, high, fade_from, ramp] = a[5];
        let [scale_from, scale_to, glow_amount, glow_until] = a[6];
        let mut center = [origin[0] + 0.5 * self.block, origin[1] + 0.5 * self.block];
        let still = || Some(Piece { center, scale: 1., alpha: 1., glow: 0. });
        let age_at = |front: f32, noise: f32, delay: f32| {
            let moment = ((0.64 * front + ragged * noise + jitter * delay) / self.age_denom).clamp(0., 1.);
            self.time - sweep * moment
        };
        let settled = |front| {
            if age_at(front, -0.001, 0.) <= 0. {
                return Some(still());
            }
            let latest = age_at(front, 1.001, 1.);
            (latest >= ramp && latest - ramp * 0.5 >= self.max_life).then_some(None)
        };
        let (front, wave, wind, bias) = if self.radial {
            let middle = [a[2][0], a[2][1]];
            let rel = [(cell[0] + 0.5) * self.block - middle[0], (cell[1] + 0.5) * self.block - middle[1]];
            let distance = length(rel);
            let front = distance / self.far;
            if let Some(piece) = settled(front) {
                return piece;
            }
            let outward = if distance > 0.001 { [rel[0] / distance, rel[1] / distance] } else { [0., 1.] };
            let turn = rel[1].atan2(rel[0]) / TAU + 0.5;
            let wave = scatter_noise(turn * 11., self.salt.wrapping_add(41)) * 0.6 + scatter_noise(turn * 37. + front * 4., self.salt.wrapping_add(53)) * 0.4 - 0.5;
            (front, wave, [outward[0] * a[4][0], outward[1] * a[4][0]], [outward[0] * a[3][2], outward[1] * a[3][2]])
        } else {
            let direction = self.direction;
            let n = [(cell[0] + 0.5) / self.grid_f[0], (cell[1] + 0.5) / self.grid_f[1]];
            let front = (((n[0] - 0.5) * direction[0] + (n[1] - 0.5) * direction[1]) / self.dir_norm + 1.) * 0.5;
            if let Some(piece) = settled(front) {
                return piece;
            }
            let (across, along) = (1. - front, n[0] * self.abs_dir[1] + n[1] * self.abs_dir[0]);
            let wave = scatter_noise((along + across * 0.35) * 5., self.salt.wrapping_add(11)) * 0.65 + scatter_noise(along * 19. - across * 3., self.salt.wrapping_add(29)) * 0.35 - 0.5;
            (front, wave, [a[4][0], a[4][1]], [a[3][2], a[3][3]])
        };
        let age = age_at(front, wave + 0.5, r(0));
        let own = if age <= 0. { 0. } else if ramp > 0. && age < ramp { age * age / (2. * ramp) } else { age - ramp * 0.5 };
        if own <= 0. {
            return still();
        }
        let life = r(1);
        if r(6) >= 1. - a[7][0] {
            let progress = own / (a[7][1] * (0.7 + 0.6 * life));
            if progress >= 1. {
                return None;
            }
            let pull = length(wind);
            if pull > 0. {
                center[0] += wind[0] / pull * 4. * progress * progress;
                center[1] += wind[1] / pull * 4. * progress * progress;
            }
            return Some(Piece { center, scale: 1. - progress * progress, alpha: 1. - progress, glow: (1. - progress) * glow_amount * 0.55 });
        }
        let progress = own / (low + (high - low) * life);
        if progress >= 1. {
            return None;
        }
        let push = if kick == 0. {
            [0., 0.]
        } else {
            let (sin, cos) = (r(2) * TAU).sin_cos();
            let strength = kick * (floor_share + (1. - floor_share) * r(3));
            [cos * strength + bias[0] * kick, sin * strength + bias[1] * kick]
        };
        let wscale = 1. - spread * 0.5 + spread * r(4);
        let pull = [wind[0] * wscale, wind[1] * wscale];
        let swing_amp = sway * progress * progress;
        let swing = if swing_amp == 0. && own.is_finite() {
            [0., 0.]
        } else {
            [(own * 5.3 + r(5) * TAU).sin() * swing_amp, (own * 4.1 + life * TAU).cos() * swing_amp]
        };
        if drag > 0.0001 {
            let decay = (1. - (-drag * own).exp()) / drag;
            let t0 = pull[0] / drag;
            let t1 = pull[1] / drag;
            center[0] += swing[0] + (t0 * own + (push[0] - t0) * decay);
            center[1] += swing[1] + (t1 * own + (push[1] - t1) * decay);
        } else {
            center[0] += swing[0] + (push[0] * own + 0.5 * pull[0] * own * own);
            center[1] += swing[1] + (push[1] * own + 0.5 * pull[1] * own * own);
        }
        let scale = scale_from + (scale_to - scale_from) * smoothstep(0., 1., progress);
        Some(Piece { center, scale, alpha: 1. - smoothstep(fade_from, 1., progress), glow: (1. - smoothstep(0., glow_until, progress)) * glow_amount })
    }
}

#[cfg(test)]
fn lit([r, g, b, a]: Color, change: impl Fn(usize) -> f32) -> Color {
    let channels = [r, g, b];
    let [r, g, b] = from_fn(|i| (channels[i] + change(i)).max(0.).min(a));
    [r, g, b, a]
}

#[derive(Clone, Copy)]
struct ScatterRow<'a> {
    first: &'a [[u8; 4]],
    second: &'a [[u8; 4]],
    columns: usize,
    above: f32,
    below: f32,
}

impl ScatterRow<'_> {
    #[inline(always)]
    fn is_empty(&self) -> bool {
        self.first.is_empty() && self.second.is_empty()
    }

    #[inline(always)]
    fn covered(&self, x: f32) -> bool {
        if !(x > -1. && x < self.columns as f32) {
            return false;
        }
        let left = (x + 1.) as i32 - 1;
        let right = x - left as f32;
        if right >= 0. && right < 1. && self.above > 0. && self.below >= 0.
            && self.first.get(left as usize).is_some_and(|p| p[3] != 0)
        {
            return true;
        }
        self.sample_alpha(x, left, right) > 0.
    }

    #[inline(always)]
    fn sample_alpha(&self, x: f32, left: i32, right: f32) -> f32 {
        if right == 0. && self.below == 0. {
            return self.first.get(left as usize).map_or(0., |p| f32::from(p[3]) * self.above);
        }
        let mut a = 0.0_f32;
        if self.first.len() == self.columns && self.second.len() == self.columns && left >= 0 && left + 1 < self.columns as i32 {
            let li = left as usize;
            let p00 = self.first[li][3];
            let p10 = self.first[li + 1][3];
            let p01 = self.second[li][3];
            let p11 = self.second[li + 1][3];
            let ir = 1. - right;
            a += f32::from(p00) * (ir * self.above);
            a += f32::from(p10) * (right * self.above);
            a += f32::from(p01) * (ir * self.below);
            a += f32::from(p11) * (right * self.below);
            return a;
        }
        let _ = x;
        let ir = 1. - right;
        if let Some(p) = self.first.get(left as usize) {
            a += f32::from(p[3]) * (ir * self.above);
        }
        if let Some(p) = self.first.get((left + 1) as usize) {
            a += f32::from(p[3]) * (right * self.above);
        }
        if let Some(p) = self.second.get(left as usize) {
            a += f32::from(p[3]) * (ir * self.below);
        }
        if let Some(p) = self.second.get((left + 1) as usize) {
            a += f32::from(p[3]) * (right * self.below);
        }
        a
    }

    #[inline(always)]
    fn alpha_at(&self, x: f32) -> f32 {
        if !(x > -1. && x < self.columns as f32) {
            return 0.;
        }
        let left = (x + 1.) as i32 - 1;
        let right = x - left as f32;
        self.sample_alpha(x, left, right)
    }

    #[inline(always)]
    fn sample_rgba(&self, x: f32) -> Color {
        if !(x > -1. && x < self.columns as f32) {
            return CLEAR;
        }
        let left = (x + 1.) as i32 - 1;
        let right = x - left as f32;
        if right == 0. && self.below == 0. {
            return self.first.get(left as usize).map_or(CLEAR, |p| [
                f32::from(p[0]) * self.above,
                f32::from(p[1]) * self.above,
                f32::from(p[2]) * self.above,
                f32::from(p[3]) * self.above,
            ]);
        }
        if left >= 0
            && left + 1 < self.columns as i32
            && self.first.len() == self.columns
            && self.second.len() == self.columns
        {
            let li = left as usize;
            let ir = 1. - right;
            let w00 = ir * self.above;
            let w10 = right * self.above;
            let w01 = ir * self.below;
            let w11 = right * self.below;
            let p00 = self.first[li];
            let p10 = self.first[li + 1];
            let p01 = self.second[li];
            let p11 = self.second[li + 1];
            return [
                (((f32::from(p00[0]) * w00) + f32::from(p10[0]) * w10) + f32::from(p01[0]) * w01) + f32::from(p11[0]) * w11,
                (((f32::from(p00[1]) * w00) + f32::from(p10[1]) * w10) + f32::from(p01[1]) * w01) + f32::from(p11[1]) * w11,
                (((f32::from(p00[2]) * w00) + f32::from(p10[2]) * w10) + f32::from(p01[2]) * w01) + f32::from(p11[2]) * w11,
                (((f32::from(p00[3]) * w00) + f32::from(p10[3]) * w10) + f32::from(p01[3]) * w01) + f32::from(p11[3]) * w11,
            ];
        }
        self.sample_rgba_edge(left, right)
    }

    #[cold]
    #[inline(never)]
    fn sample_rgba_edge(&self, left: i32, right: f32) -> Color {
        let mut color = CLEAR;
        for (row, weight) in [(self.first, self.above), (self.second, self.below)] {
            for (column, share) in [(left, (1. - right) * weight), (left + 1, right * weight)] {
                if let Some(pixel) = row.get(column as usize) {
                    color[0] += f32::from(pixel[0]) * share;
                    color[1] += f32::from(pixel[1]) * share;
                    color[2] += f32::from(pixel[2]) * share;
                    color[3] += f32::from(pixel[3]) * share;
                }
            }
        }
        color
    }
}

impl Content<'_> {
    fn scatter_row(&self, y: f32) -> Option<ScatterRow<'_>> {
        if !(y > -1. && y < self.rows as f32) {
            return None;
        }
        let top = (y + 1.) as i32 - 1;
        let bottom = y - top as f32;
        let row = |i: i32| {
            if i < 0 || i as usize >= self.rows {
                return &self.pixels[..0];
            }
            let start = i as usize * self.columns;
            &self.pixels[start..start + self.columns]
        };
        Some(ScatterRow { first: row(top), second: row(top + 1), columns: self.columns, above: (1. - bottom) / 255., below: bottom / 255. })
    }


    fn texel(&self, x: i32, y: i32) -> Color {
        let inside = x >= 0 && y >= 0 && (x as usize) < self.columns;
        let pixel = if inside { self.pixels.get(y as usize * self.columns + x as usize) } else { None };
        pixel.map_or(CLEAR, |pixel| pixel.map(f32::from))
    }

    #[inline(always)]
    pub fn pixel(&self, x: usize, y: usize) -> Color {
        if x < self.columns && y < self.rows {
            let [r, g, b, a] = self.pixels[y * self.columns + x];
            [U8_NORM[usize::from(r)], U8_NORM[usize::from(g)], U8_NORM[usize::from(b)], U8_NORM[usize::from(a)]]
        } else {
            CLEAR
        }
    }

    #[inline(always)]
    pub fn sample(&self, position: [f32; 2]) -> Color {
        let x = position[0] * self.density[0] + self.origin[0] - 0.5;
        let y = position[1] * self.density[1] + self.origin[1] - 0.5;
        if !(x > -1. && y > -1. && x < self.columns as f32 && y < self.rows as f32) {
            return CLEAR;
        }
        let left = (x + 1.) as i32 - 1;
        let top = (y + 1.) as i32 - 1;
        let right = x - left as f32;
        let bottom = y - top as f32;
        let above = (1. - bottom) / 255.;
        let below = bottom / 255.;
        let w00 = (1. - right) * above;
        let w10 = right * above;
        let w01 = (1. - right) * below;
        let w11 = right * below;
        if left >= 0 && left + 1 < self.columns as i32 && top >= 0 && top + 1 < self.rows as i32 {
            let r0 = top as usize * self.columns + left as usize;
            let r1 = r0 + self.columns;
            let p00 = self.pixels[r0];
            let p10 = self.pixels[r0 + 1];
            let p01 = self.pixels[r1];
            let p11 = self.pixels[r1 + 1];
            return [
                (((f32::from(p00[0]) * w00) + f32::from(p10[0]) * w10) + f32::from(p01[0]) * w01) + f32::from(p11[0]) * w11,
                (((f32::from(p00[1]) * w00) + f32::from(p10[1]) * w10) + f32::from(p01[1]) * w01) + f32::from(p11[1]) * w11,
                (((f32::from(p00[2]) * w00) + f32::from(p10[2]) * w10) + f32::from(p01[2]) * w01) + f32::from(p11[2]) * w11,
                (((f32::from(p00[3]) * w00) + f32::from(p10[3]) * w10) + f32::from(p01[3]) * w01) + f32::from(p11[3]) * w11,
            ];
        }
        let mut color = CLEAR;
        for (pixel, share) in [
            (self.texel(left, top), w00),
            (self.texel(left + 1, top), w10),
            (self.texel(left, top + 1), w01),
            (self.texel(left + 1, top + 1), w11),
        ] {
            for (sum, v) in color.iter_mut().zip(pixel) {
                *sum += v * share;
            }
        }
        color
    }

    fn covered(&self) -> [Range<i32>; 2] {
        let [mut left, mut top, mut right, mut bottom] = [i32::MAX, i32::MAX, 0, 0];
        for (y, row) in self.pixels.chunks_exact(self.columns).enumerate() {
            let shown = |pixel: &[u8; 4]| pixel[3] > 0;
            if let Some(first) = row.iter().position(shown) {
                let last = row.iter().rposition(shown).unwrap_or(first);
                (left, right) = (left.min(first as i32), right.max(last as i32 + 1));
                (top, bottom) = (top.min(y as i32), y as i32 + 1);
            }
        }
        [left..right, top..bottom]
    }

    fn each(&self, color: impl Fn([f32; 2], Color) -> Color) -> Vec<u8> {
        self.map_pixels(|position, pixel| {
            let c = [
                U8_NORM[usize::from(pixel[0])],
                U8_NORM[usize::from(pixel[1])],
                U8_NORM[usize::from(pixel[2])],
                U8_NORM[usize::from(pixel[3])],
            ];
            color(position, c).map(|v| (v * 255. + 0.5) as u8)
        })
    }

    fn map_pixels(&self, color: impl Fn([f32; 2], [u8; 4]) -> [u8; 4]) -> Vec<u8> {
        let point = |index: usize, axis: usize| (index as f32 + 0.5 - self.origin[axis]) / self.density[axis];
        let mut out = vec![0; self.pixels.len() * 4];
        let rows = out.as_chunks_mut::<4>().0.chunks_exact_mut(self.columns);
        for (y, (out, row)) in rows.zip(self.pixels.chunks_exact(self.columns)).enumerate() {
            let py = point(y, 1);
            for (x, (out, pixel)) in out.iter_mut().zip(row).enumerate() {
                let [r, g, b, a] = color([point(x, 0), py], *pixel);
                *out = [r.min(a), g.min(a), b.min(a), a];
            }
        }
        out
    }
}

impl BuiltinShade<'_> {
    fn number(&self, index: usize, fallback: f32) -> f32 {
        number(self.arguments[index][0], fallback)
    }

    fn tick(&self) -> f32 {
        (self.time * 24.).floor()
    }

    pub fn draw_base(&self, content: &Content<'_>) -> Option<Vec<u8>> {
        let usable = content.columns > 0 && content.pixels.len() == content.columns * content.rows;
        if !usable || !content.density.iter().chain(&self.size).all(|v| v.is_finite() && *v > 0.) || !content.origin.iter().all(|v| v.is_finite()) {
            return None;
        }
        Some(match self.kind {
            Builtin::Grayscale => self.grayscale(content),
            Builtin::Tint => self.tint(content),
            Builtin::Shimmer => self.shimmer(content),
            Builtin::Noise => self.noise(content),
            Builtin::Wave if content.pixels.len() == 1 => self.wave_pixel(content),
            Builtin::Wave if content.rows >= 2 => self.wave_columns(content),
            Builtin::Wave => {
                let (height, length, speed) = (self.number(0, 4.), self.number(1, 40.), self.number(2, 2.));
                content.each(|[x, y], _| content.sample([x, y + (x / length * TAU + self.time * speed).sin() * height]))
            }
            Builtin::Ripple => self.ripple(content),
            Builtin::Pixellate if content.pixels.len() == 1 => {
                let cell = self.number(0, 6.);
                let position = from_fn(|axis| (0.5 - content.origin[axis]) / content.density[axis]);
                let [r, g, b, a] = content.sample(position.map(|v| (floor(v / cell) + 0.5) * cell)).map(|v| (v * 255. + 0.5) as u8);
                vec![r.min(a), g.min(a), b.min(a), a]
            }
            Builtin::Pixellate => {
                let cell = self.number(0, 6.);
                if cell.is_finite() && cell > 0. {
                    Self::pixellate_blocks(content, cell)
                } else {
                    content.each(|position, _| content.sample(position.map(|v| (floor(v / cell) + 0.5) * cell)))
                }
            }
            Builtin::Mosaic => self.mosaic(content),
            Builtin::Glow => self.glow(content),
            Builtin::Identity => content.pixels.as_flattened().to_vec(),
            Builtin::Scatter => self.scatter(content),
        })
    }

    pub fn draw(&self, content: &Content<'_>) -> Option<Vec<u8>> {
        let shaded = self.draw_base(content)?;
        let passes = passes::read(self.passes);
        if passes.is_empty() {
            return Some(shaded);
        }
        Some(passes::draw(shaded.as_chunks().0, content.columns, content.origin, content.density, self.size, &passes))
    }

    fn grayscale(&self, content: &Content<'_>) -> Vec<u8> {
        const PART: f32 = 1.0 / 255.0;
        const COARSE: f32 = f32::from_bits(PART.to_bits() & !0xff);
        const FINE: f32 = (1.0 / 255.0 - COARSE as f64) as f32;
        const SHIFT: u32 = 22;
        const SCALE: f64 = (1u32 << SHIFT) as f64;
        const HALF: i32 = 1 << (SHIFT - 1);
        const MASK: u32 = (1 << SHIFT) - 1;
        const GUARD: u32 = 1024;
        const GUARD_LO: u32 = (HALF as u32) - GUARD;
        const GUARD_SPAN: u32 = GUARD * 2 + 1;
        let norm = |v: u8| {
            let f = f32::from(v);
            f * COARSE + f * FINE
        };
        let amount = self.arguments[0][0].clamp(0., 1.);
        let exact = |rb: u8, gb: u8, bb: u8, ab: u8| {
            let r = norm(rb);
            let g = norm(gb);
            let b = norm(bb);
            let gray = r * GRAY[0] + g * GRAY[1] + b * GRAY[2];
            let or = ((r + (gray - r) * amount) * 255. + 0.5) as u8;
            let og = ((g + (gray - g) * amount) * 255. + 0.5) as u8;
            let ob = ((b + (gray - b) * amount) * 255. + 0.5) as u8;
            [or.min(ab), og.min(ab), ob.min(ab), ab]
        };
        let mut out = vec![0u8; content.pixels.len() * 4];
        let dst = out.as_chunks_mut::<4>().0;
        let n_workers = par_workers(content.pixels.len().saturating_mul(4), content.rows, 500_000, 350_000).min(6);
        let band = strip_rows(content.rows, n_workers);
        let cols = content.columns;
        if amount == 0. {
            par_strips(
                dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)),
                n_workers,
                |(out_chunk, src_chunk)| {
                    for (pixel, &[rb, gb, bb, ab]) in out_chunk.iter_mut().zip(src_chunk) {
                        *pixel = [rb.min(ab), gb.min(ab), bb.min(ab), ab];
                    }
                },
            );
            return out;
        }
        if amount.is_nan() {
            par_strips(
                dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)),
                n_workers,
                |(out_chunk, src_chunk)| {
                    for (pixel, &[_, _, _, ab]) in out_chunk.iter_mut().zip(src_chunk) {
                        *pixel = [0, 0, 0, ab];
                    }
                },
            );
            return out;
        }
        let tables = (content.pixels.len() >= 1024).then(|| {
            let a64 = f64::from(amount);
            let build = |w: f32| -> [i32; 256] {
                let factor = f64::from(w) * a64 * SCALE;
                from_fn(|i| (i as f64 * factor).round() as i32)
            };
            ([build(GRAY[0]), build(GRAY[1]), build(GRAY[2])], ((1.0 - a64) * SCALE).round() as i32)
        });
        let Some(([r_tab, g_tab, b_tab], keep_i)) = tables else {
            par_strips(
                dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)),
                n_workers,
                |(out_chunk, src_chunk)| {
                    for (pixel, &[rb, gb, bb, ab]) in out_chunk.iter_mut().zip(src_chunk) {
                        *pixel = exact(rb, gb, bb, ab);
                    }
                },
            );
            return out;
        };
        if amount == 1. {
            let full_slice = |out_slice: &mut [[u8; 4]], src_slice: &[[u8; 4]]| {
                for (pixel, &[rb, gb, bb, ab]) in out_slice.iter_mut().zip(src_slice) {
                    let ga = r_tab[usize::from(rb)] + g_tab[usize::from(gb)] + b_tab[usize::from(bb)];
                    if (ga as u32 & MASK).wrapping_sub(GUARD_LO) >= GUARD_SPAN {
                        let c = (((ga + HALF) >> SHIFT) as u8).min(ab);
                        *pixel = [c, c, c, ab];
                    } else {
                        *pixel = exact(rb, gb, bb, ab);
                    }
                }
            };
            par_strips(
                dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)),
                n_workers,
                |(out_chunk, src_chunk)| {
                    let (out_blocks, out_rest) = out_chunk.as_chunks_mut::<16>();
                    let (src_blocks, src_rest) = src_chunk.as_chunks::<16>();
                    for (out_block, src_block) in out_blocks.iter_mut().zip(src_blocks) {
                        let a0 = src_block[0][3];
                        if a0 == 0 && src_block.iter().all(|p| p[3] == 0) {
                            continue;
                        }
                        if a0 == 255 && src_block.iter().all(|p| p[3] == 255) {
                            for (pixel, &[rb, gb, bb, _]) in out_block.iter_mut().zip(src_block) {
                                let ga = r_tab[usize::from(rb)] + g_tab[usize::from(gb)] + b_tab[usize::from(bb)];
                                if (ga as u32 & MASK).wrapping_sub(GUARD_LO) >= GUARD_SPAN {
                                    let c = ((ga + HALF) >> SHIFT) as u8;
                                    *pixel = [c, c, c, 255];
                                } else {
                                    *pixel = exact(rb, gb, bb, 255);
                                }
                            }
                        } else {
                            full_slice(out_block, src_block);
                        }
                    }
                    if !src_rest.is_empty() {
                        full_slice(out_rest, src_rest);
                    }
                },
            );
            return out;
        }
        let mixed_slice = |out_slice: &mut [[u8; 4]], src_slice: &[[u8; 4]]| {
            for (pixel, &[rb, gb, bb, ab]) in out_slice.iter_mut().zip(src_slice) {
                let ga = r_tab[usize::from(rb)] + g_tab[usize::from(gb)] + b_tab[usize::from(bb)];
                let vr = i32::from(rb) * keep_i + ga;
                let vg = i32::from(gb) * keep_i + ga;
                let vb = i32::from(bb) * keep_i + ga;
                let bad = ((vr as u32 & MASK).wrapping_sub(GUARD_LO) < GUARD_SPAN)
                    | ((vg as u32 & MASK).wrapping_sub(GUARD_LO) < GUARD_SPAN)
                    | ((vb as u32 & MASK).wrapping_sub(GUARD_LO) < GUARD_SPAN);
                if !bad {
                    let or = ((vr + HALF) >> SHIFT) as u8;
                    let og = ((vg + HALF) >> SHIFT) as u8;
                    let ob = ((vb + HALF) >> SHIFT) as u8;
                    *pixel = [or.min(ab), og.min(ab), ob.min(ab), ab];
                } else {
                    *pixel = exact(rb, gb, bb, ab);
                }
            }
        };
        par_strips(
            dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)),
            n_workers,
            |(out_chunk, src_chunk)| {
                let (out_blocks, out_rest) = out_chunk.as_chunks_mut::<16>();
                let (src_blocks, src_rest) = src_chunk.as_chunks::<16>();
                for (out_block, src_block) in out_blocks.iter_mut().zip(src_blocks) {
                    let a0 = src_block[0][3];
                    if a0 == 0 && src_block.iter().all(|p| p[3] == 0) {
                        continue;
                    }
                    if a0 == 255 && src_block.iter().all(|p| p[3] == 255) {
                        for (pixel, &[rb, gb, bb, _]) in out_block.iter_mut().zip(src_block) {
                            let ga = r_tab[usize::from(rb)] + g_tab[usize::from(gb)] + b_tab[usize::from(bb)];
                            let vr = i32::from(rb) * keep_i + ga;
                            let vg = i32::from(gb) * keep_i + ga;
                            let vb = i32::from(bb) * keep_i + ga;
                            let bad = ((vr as u32 & MASK).wrapping_sub(GUARD_LO) < GUARD_SPAN)
                                | ((vg as u32 & MASK).wrapping_sub(GUARD_LO) < GUARD_SPAN)
                                | ((vb as u32 & MASK).wrapping_sub(GUARD_LO) < GUARD_SPAN);
                            if !bad {
                                *pixel = [
                                    ((vr + HALF) >> SHIFT) as u8,
                                    ((vg + HALF) >> SHIFT) as u8,
                                    ((vb + HALF) >> SHIFT) as u8,
                                    255,
                                ];
                            } else {
                                *pixel = exact(rb, gb, bb, 255);
                            }
                        }
                    } else {
                        mixed_slice(out_block, src_block);
                    }
                }
                if !src_rest.is_empty() {
                    mixed_slice(out_rest, src_rest);
                }
            },
        );
        out
    }

    fn tint(&self, content: &Content<'_>) -> Vec<u8> {
        const PART: f32 = 1.0 / 255.0;
        const COARSE: f32 = f32::from_bits(PART.to_bits() & !0xff);
        const FINE: f32 = (1.0 / 255.0 - COARSE as f64) as f32;
        let norm = |v: u8| {
            let f = f32::from(v);
            f * COARSE + f * FINE
        };
        let ([tr, tg, tb, _], amount) = (premultiplied(self.arguments[0], CLEAR), self.number(1, 1.).clamp(0., 1.));
        let mut out = vec![0u8; content.pixels.len() * 4];
        let dst = out.as_chunks_mut::<4>().0;
        let opaque_lut = (content.pixels.len() >= 1024).then(|| -> [[u8; 256]; 3] {
            let build = |t: f32| -> [u8; 256] {
                let ta = t * U8_NORM[255];
                from_fn(|i| {
                    let c = U8_NORM[i];
                    ((c + (ta - c) * amount) * 255. + 0.5) as u8
                })
            };
            [build(tr), build(tg), build(tb)]
        });
        let tint_slice = |out_slice: &mut [[u8; 4]], src_slice: &[[u8; 4]]| {
            for (pixel, &[rb, gb, bb, ab]) in out_slice.iter_mut().zip(src_slice) {
                let r = norm(rb);
                let g = norm(gb);
                let b = norm(bb);
                let a = norm(ab);
                let or = ((r + (tr * a - r) * amount) * 255. + 0.5) as u8;
                let og = ((g + (tg * a - g) * amount) * 255. + 0.5) as u8;
                let ob = ((b + (tb * a - b) * amount) * 255. + 0.5) as u8;
                *pixel = [or.min(ab), og.min(ab), ob.min(ab), ab];
            }
        };
        let n_workers = par_workers(content.pixels.len().saturating_mul(4), content.rows, 500_000, 350_000).min(6);
        let band = strip_rows(content.rows, n_workers);
        let cols = content.columns;
        par_strips(
            dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)),
            n_workers,
            |(out_chunk, src_chunk)| {
                let Some(ref luts) = opaque_lut else {
                    tint_slice(out_chunk, src_chunk);
                    return;
                };
                let (out_blocks, out_rest) = out_chunk.as_chunks_mut::<16>();
                let (src_blocks, src_rest) = src_chunk.as_chunks::<16>();
                for (out_block, src_block) in out_blocks.iter_mut().zip(src_blocks) {
                    let a0 = src_block[0][3];
                    if a0 == 255 && src_block.iter().all(|p| p[3] == 255) {
                        for (pixel, &[rb, gb, bb, _]) in out_block.iter_mut().zip(src_block) {
                            *pixel = [
                                luts[0][usize::from(rb)],
                                luts[1][usize::from(gb)],
                                luts[2][usize::from(bb)],
                                255,
                            ];
                        }
                    } else if a0 == 0 && src_block.iter().all(|p| p[3] == 0) {
                        continue;
                    } else {
                        tint_slice(out_block, src_block);
                    }
                }
                if !src_rest.is_empty() {
                    tint_slice(out_rest, src_rest);
                }
            },
        );
        out
    }

    fn noise(&self, content: &Content<'_>) -> Vec<u8> {
        let (amount, tick) = (self.number(0, 0.08).clamp(0., 1.), self.tick());
        let cols = content.columns;
        let rows = content.rows;
        let ox = content.origin[0];
        let oy = content.origin[1];
        let dx = content.density[0];
        let dy = content.density[1];
        let safe_skip = amount.is_finite()
            && tick.is_finite()
            && ((0.5 - ox) / dx * dx).is_finite()
            && ((cols as f32 - 0.5 - ox) / dx * dx).is_finite();
        let mut out = vec![0u8; content.pixels.len() * 4];
        let dst = out.as_chunks_mut::<4>().0;
        let n_workers = par_workers(content.pixels.len().saturating_mul(16), rows, 262_144, 400_000).min(10);
        let band = strip_rows(rows, n_workers);
        par_strips(
            dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)).enumerate(),
            n_workers,
            |(bi, (out_chunk, src_chunk))| {
                let y0 = bi * band;
                for (ly, (out_row, src_row)) in out_chunk
                    .chunks_exact_mut(cols)
                    .zip(src_chunk.chunks_exact(cols))
                    .enumerate()
                {
                    let py = ((y0 + ly) as f32 + 0.5 - oy) / dy;
                    let yf = floor(py * dy) + tick;
                    let y_term = yf * 78.233;
                    let row_safe = safe_skip && y_term.is_finite();
                    for (x, (pixel, &[rb, gb, bb, ab])) in out_row.iter_mut().zip(src_row).enumerate() {
                        if ab == 0 && row_safe {
                            *pixel = [0, 0, 0, 0];
                            continue;
                        }
                        let px = (x as f32 + 0.5 - ox) / dx;
                        let xf = floor(px * dx) + tick;
                        let v = (xf * 12.9898 + y_term).sin() * 43_758.547;
                        let rnd = v - floor(v);
                        let a = U8_NORM[usize::from(ab)];
                        let grain = (rnd - 0.5) * amount * a;
                        let or = ((U8_NORM[usize::from(rb)] + grain).max(0.).min(a) * 255. + 0.5) as u8;
                        let og = ((U8_NORM[usize::from(gb)] + grain).max(0.).min(a) * 255. + 0.5) as u8;
                        let ob = ((U8_NORM[usize::from(bb)] + grain).max(0.).min(a) * 255. + 0.5) as u8;
                        let oa = (a * 255. + 0.5) as u8;
                        *pixel = [or.min(oa), og.min(oa), ob.min(oa), oa];
                    }
                }
            },
        );
        out
    }

    fn wave_pixel(&self, content: &Content<'_>) -> Vec<u8> {
        let (height, length, speed) = (self.number(0, 4.), self.number(1, 40.), self.number(2, 2.));
        let [x, y] = from_fn(|axis| (0.5 - content.origin[axis]) / content.density[axis]);
        let y = y + (x / length * TAU + self.time * speed).sin() * height;
        let [r, g, b, a] = content.sample([x, y]).map(|v| (v * 255. + 0.5) as u8);
        vec![r.min(a), g.min(a), b.min(a), a]
    }

    fn wave_columns(&self, content: &Content<'_>) -> Vec<u8> {
        let (height, length, speed) = (self.number(0, 4.), self.number(1, 40.), self.number(2, 2.));
        let cols = content.columns;
        let rows = content.rows;
        let cols_f = cols as f32;
        let rows_f = rows as f32;
        let ox = content.origin[0];
        let oy = content.origin[1];
        let dx = content.density[0];
        let dy_scale = content.density[1];
        let cols_i = cols as i32;
        let rows_i = rows as i32;
        let src_pixels = content.pixels;

        let col_info = |x: usize| {
            let px = (x as f32 + 0.5 - ox) / dx;
            let shift = (px / length * TAU + self.time * speed).sin() * height;
            let sx = px * dx + ox - 0.5;
            if sx > -1. && sx < cols_f {
                let left = (sx + 1.) as i32 - 1;
                let right = sx - left as f32;
                (shift, left, 1. - right, right, true)
            } else {
                (shift, 0, 0., 0., false)
            }
        };
        let mut local = [(0.0f32, 0i32, 0.0f32, 0.0f32, false); 64];
        let heap;
        let columns = if cols <= local.len() {
            let columns = &mut local[..cols];
            for (x, value) in columns.iter_mut().enumerate() {
                *value = col_info(x);
            }
            &*columns
        } else {
            heap = (0..cols).map(col_info).collect::<Vec<_>>();
            &heap
        };

        let sample_exact = |y: usize, &(shift, left, wl, wr, sx_ok): &(f32, i32, f32, f32, bool)| -> [u8; 4] {
            if !sx_ok {
                return [0, 0, 0, 0];
            }
            let py = (y as f32 + 0.5 - oy) / dy_scale;
            let sy = (py + shift) * dy_scale + oy - 0.5;
            if !(sy > -1. && sy < rows_f) {
                return [0, 0, 0, 0];
            }
            let top = (sy + 1.) as i32 - 1;
            let bottom = sy - top as f32;
            let above = (1. - bottom) / 255.;
            let below = bottom / 255.;
            let w00 = wl * above;
            let w10 = wr * above;
            let w01 = wl * below;
            let w11 = wr * below;
            let c = if left >= 0 && left + 1 < cols_i && top >= 0 && top + 1 < rows_i {
                let r0 = top as usize * cols + left as usize;
                let r1 = r0 + cols;
                let p00 = src_pixels[r0];
                let p10 = src_pixels[r0 + 1];
                let p01 = src_pixels[r1];
                let p11 = src_pixels[r1 + 1];
                [
                    (((f32::from(p00[0]) * w00) + f32::from(p10[0]) * w10) + f32::from(p01[0]) * w01) + f32::from(p11[0]) * w11,
                    (((f32::from(p00[1]) * w00) + f32::from(p10[1]) * w10) + f32::from(p01[1]) * w01) + f32::from(p11[1]) * w11,
                    (((f32::from(p00[2]) * w00) + f32::from(p10[2]) * w10) + f32::from(p01[2]) * w01) + f32::from(p11[2]) * w11,
                    (((f32::from(p00[3]) * w00) + f32::from(p10[3]) * w10) + f32::from(p01[3]) * w01) + f32::from(p11[3]) * w11,
                ]
            } else {
                let mut color = CLEAR;
                for (p, share) in [
                    (content.texel(left, top), w00),
                    (content.texel(left + 1, top), w10),
                    (content.texel(left, top + 1), w01),
                    (content.texel(left + 1, top + 1), w11),
                ] {
                    for (sum, v) in color.iter_mut().zip(p) {
                        *sum += v * share;
                    }
                }
                color
            };
            let [r, g, b, a] = c.map(|v| (v * 255. + 0.5) as u8);
            [r.min(a), g.min(a), b.min(a), a]
        };

        const Q_SHIFT: u32 = 22;
        const Q_ONE: u32 = 1 << Q_SHIFT;
        const Q_HALF: u32 = 1 << (Q_SHIFT - 1);
        const Q_MASK: u32 = Q_ONE - 1;
        const Q_SCALE_F: f64 = Q_ONE as f64;
        const STRIP_H: usize = 8;

        let unit_params = ox.is_finite()
            && oy.is_finite()
            && dx.is_finite()
            && dy_scale.is_finite()
            && dx > 0.
            && dy_scale > 0.
            && height.is_finite()
            && length.is_finite()
            && speed.is_finite()
            && self.time.is_finite()
            && rows_f < 8_388_608.0
            && cols_f < 8_388_608.0;

        let mut fast_cols: Vec<(i32, i32, u32, u32)> = Vec::new();
        let mut bad_cols: Vec<usize> = Vec::new();
        let mut min_drow = 0i32;
        let mut max_drow = 0i32;
        let mut q_margin = 0u32;
        let mut use_q22 = false;

        if unit_params && rows >= STRIP_H {
            let pow2_dy = oy == 0.0
                && (dy_scale.to_bits() & 0x007f_ffff) == 0
                && (1e-30..=1e30).contains(&dy_scale);
            let max_y = rows as f64;
            let oy_abs = f64::from(oy.abs());
            let dy64 = f64::from(dy_scale);
            let shift_max = f64::from(height.abs());
            let f32_u = f64::from(f32::EPSILON) * 0.5;
            let sub_eps = 1e-30;
            let (m3, e3) = if pow2_dy && max_y + 0.5 < 8_388_608.0 {
                ((max_y + 0.5) / dy64, 0.0)
            } else {
                let m2 = max_y + 0.5 + oy_abs;
                let e2 = f32_u * (max_y + 0.5) + f32_u * m2 + sub_eps;
                let m3 = (m2 + e2) / dy64;
                (m3, e2 / dy64 + f32_u * m3 + sub_eps)
            };
            let m4 = m3 + e3 + shift_max;
            let e4 = e3 + f32_u * m4 + sub_eps;
            let m5 = (m4 + e4) * dy64;
            let e5 = if pow2_dy {
                e4 * dy64 + sub_eps
            } else {
                e4 * dy64 + f32_u * m5 + sub_eps
            };
            let m6 = m5 + e5 + oy_abs;
            let e6 = if oy == 0.0 { e5 } else { e5 + f32_u * m6 + sub_eps };
            let m7 = m6 + e6 + 0.5;
            let e7 = e6 + f32_u * m7 + sub_eps;
            let err_sy = e7 + f32_u * (m7 + e7 + 1.0) + 1e-12 * m7;
            let err_q_f = ((err_sy + (1.0 / Q_SCALE_F) + 4.0 * f32_u) * Q_SCALE_F).ceil();
            let q_margin_f = 2048.0 + 255.0 * err_q_f;
            if m7 < 8_388_608.0
                && shift_max < 8_388_608.0
                && err_sy < 0.25
                && q_margin_f < (1u32 << 20) as f64
            {
                q_margin = q_margin_f as u32;
                fast_cols.reserve(cols);
                let mut ok = true;
                let max_bad = cols / 4;
                for (x, &(shift, left, wl, wr, sx_ok)) in columns.iter().enumerate() {
                    let shift_px = f64::from(shift) * dy64;
                    let floor_s = shift_px.floor();
                    let frac = shift_px - floor_s;
                    if sx_ok
                        && wl == 1.0
                        && wr == 0.0
                        && left >= 0
                        && left < cols_i
                        && shift.is_finite()
                        && floor_s.abs() < 8_388_608.0
                        && frac > err_sy
                        && frac < 1.0 - err_sy
                    {
                        let d = floor_s as i32;
                        min_drow = min_drow.min(d);
                        max_drow = max_drow.max(d);
                        let w1 = (frac * Q_SCALE_F) as u32;
                        fast_cols.push((left, d, Q_ONE - w1, w1));
                    } else {
                        if bad_cols.len() >= max_bad {
                            ok = false;
                            break;
                        }
                        bad_cols.push(x);
                        fast_cols.push((0, 0, 0, 0));
                    }
                }
                if ok {
                    use_q22 = true;
                }
            }
        }

        let mut out = vec![0u8; content.pixels.len() * 4];
        let dst = out.as_chunks_mut::<4>().0;
        let n_workers = par_workers(content.pixels.len().saturating_mul(20), rows, 262_144, 450_000).min(10);
        let band = strip_rows(rows, n_workers);
        let safe_y0 = (-min_drow).max(0) as usize;
        let safe_y1 = ((rows_i - 1 - max_drow).max(0) as usize).min(rows);
        let q_ma = Q_HALF + q_margin;
        let q_lim = q_margin.saturating_mul(2);

        let q22_strip = |strip: &mut [[u8; 4]], y: usize, h: usize| {
            for (x, &(left, d, w0, w1)) in fast_cols.iter().enumerate() {
                let mut idx = (y as i32 + d) as usize * cols + left as usize;
                let mut prev = src_pixels[idx];
                let mut out_idx = x;
                for k in 0..h {
                    idx += cols;
                    let next = src_pixels[idx];
                    let s0 = u32::from(prev[0]) * w0 + u32::from(next[0]) * w1;
                    let s1 = u32::from(prev[1]) * w0 + u32::from(next[1]) * w1;
                    let s2 = u32::from(prev[2]) * w0 + u32::from(next[2]) * w1;
                    let s3 = u32::from(prev[3]) * w0 + u32::from(next[3]) * w1;
                    let bad = ((s0.wrapping_add(q_ma) & Q_MASK) < q_lim)
                        | ((s1.wrapping_add(q_ma) & Q_MASK) < q_lim)
                        | ((s2.wrapping_add(q_ma) & Q_MASK) < q_lim)
                        | ((s3.wrapping_add(q_ma) & Q_MASK) < q_lim);
                    strip[out_idx] = if !bad {
                        let r = ((s0 + Q_HALF) >> Q_SHIFT) as u8;
                        let g = ((s1 + Q_HALF) >> Q_SHIFT) as u8;
                        let b = ((s2 + Q_HALF) >> Q_SHIFT) as u8;
                        let a = ((s3 + Q_HALF) >> Q_SHIFT) as u8;
                        [r.min(a), g.min(a), b.min(a), a]
                    } else {
                        sample_exact(y + k, &columns[x])
                    };
                    out_idx += cols;
                    prev = next;
                }
            }
            if !bad_cols.is_empty() {
                for &bx in &bad_cols {
                    let info = &columns[bx];
                    for k in 0..h {
                        strip[k * cols + bx] = sample_exact(y + k, info);
                    }
                }
            }
        };

        par_strips(
            dst.chunks_mut(band * cols).enumerate(),
            n_workers,
            |(bi, out_chunk)| {
                let y0 = bi * band;
                let chunk_rows = out_chunk.len() / cols;
                let mut ly = 0usize;
                while ly < chunk_rows {
                    let y = y0 + ly;
                    if use_q22 && y >= safe_y0 && y < safe_y1 {
                        let rem = (chunk_rows - ly).min(safe_y1 - y);
                        let h = rem.min(STRIP_H);
                        q22_strip(&mut out_chunk[ly * cols..(ly + h) * cols], y, h);
                        ly += h;
                        continue;
                    }
                    let row = &mut out_chunk[ly * cols..(ly + 1) * cols];
                    for (pixel, info) in row.iter_mut().zip(columns) {
                        *pixel = sample_exact(y, info);
                    }
                    ly += 1;
                }
            },
        );
        out
    }

    #[inline(never)]
    fn pixellate_blocks(content: &Content<'_>, cell: f32) -> Vec<u8> {
        #[derive(Clone, Copy)]
        enum Axis {
            Clear,
            Inside { idx: usize, inv: f32, frac: f32 },
            Edge,
        }
        #[derive(Clone, Copy)]
        struct Span {
            len: usize,
            pos: f32,
            axis: Axis,
        }
        let cols = content.columns;
        let rows = content.rows;
        let cols_f = cols as f32;
        let rows_f = rows as f32;
        let [ox, oy] = content.origin;
        let [dx, dy] = content.density;
        let build_spans = |count: usize, origin: f32, density: f32, limit: f32| -> (Vec<Span>, bool) {
            let mut spans: Vec<Span> = Vec::with_capacity(count.min(256));
            let mut any_visible = false;
            let mut prev_bits = 0u32;
            let mut i = 0usize;
            while i < count {
                let pos = (floor(((i as f32 + 0.5 - origin) / density) / cell) + 0.5) * cell;
                let bits = pos.to_bits();
                if i > 0 && bits == prev_bits {
                    spans.last_mut().unwrap().len += 1;
                } else {
                    let s = pos * density + origin - 0.5;
                    let axis = if !(s > -1. && s < limit) {
                        Axis::Clear
                    } else {
                        any_visible = true;
                        let idx = (s + 1.) as i32 - 1;
                        if idx >= 0 && (idx as usize) + 1 < count {
                            let frac = s - idx as f32;
                            Axis::Inside { idx: idx as usize, inv: 1. - frac, frac }
                        } else {
                            Axis::Edge
                        }
                    };
                    spans.push(Span { len: 1, pos, axis });
                    prev_bits = bits;
                }
                i += 1;
            }
            (spans, any_visible)
        };
        let mut out = vec![0u8; content.pixels.len() * 4];
        let (x_spans, any_x) = build_spans(cols, ox, dx, cols_f);
        if !any_x {
            return out;
        }
        let (y_spans, any_y) = build_spans(rows, oy, dy, rows_f);
        if !any_y {
            return out;
        }
        let sample_at = |x: f32, y: f32| -> [u8; 4] {
            let [r, g, b, a] = content.sample([x, y]).map(|v| (v * 255. + 0.5) as u8);
            [r.min(a), g.min(a), b.min(a), a]
        };
        let src = content.pixels;
        let render_y_span = |strip: &mut [[u8; 4]], ys: Span| {
            match ys.axis {
                Axis::Clear => {}
                Axis::Inside { idx: top, inv: inv_y, frac: frac_y } => {
                    let above = inv_y / 255.;
                    let below = frac_y / 255.;
                    let r0_base = top * cols;
                    let r1_base = r0_base + cols;
                    let exact_y = frac_y == 0.;
                    let mut tail = &mut strip[..cols];
                    let put = |seg: &mut [[u8; 4]], px: [u8; 4]| match seg {
                        [a] => *a = px,
                        [a, b] => {
                            *a = px;
                            *b = px;
                        }
                        _ => seg.fill(px),
                    };
                    if exact_y {
                        for &xs in &x_spans {
                            let (seg, rest) = tail.split_at_mut(xs.len);
                            tail = rest;
                            let px = match xs.axis {
                                Axis::Clear => continue,
                                Axis::Edge => sample_at(xs.pos, ys.pos),
                                Axis::Inside { idx: left, inv: inv_x, frac: frac_x } => {
                                    let p00 = src[r0_base + left];
                                    if frac_x == 0. {
                                        let a = p00[3];
                                        [p00[0].min(a), p00[1].min(a), p00[2].min(a), a]
                                    } else {
                                        let p10 = src[r0_base + left + 1];
                                        if (p00[3] | p10[3]) == 0 {
                                            continue;
                                        }
                                        let w00 = inv_x * above;
                                        let w10 = frac_x * above;
                                        let oa = (((f32::from(p00[3]) * w00) + f32::from(p10[3]) * w10) * 255. + 0.5) as u8;
                                        if oa == 0 {
                                            continue;
                                        }
                                        let or = (((f32::from(p00[0]) * w00) + f32::from(p10[0]) * w10) * 255. + 0.5) as u8;
                                        let og = (((f32::from(p00[1]) * w00) + f32::from(p10[1]) * w10) * 255. + 0.5) as u8;
                                        let ob = (((f32::from(p00[2]) * w00) + f32::from(p10[2]) * w10) * 255. + 0.5) as u8;
                                        [or.min(oa), og.min(oa), ob.min(oa), oa]
                                    }
                                }
                            };
                            put(seg, px);
                        }
                    } else {
                        for &xs in &x_spans {
                            let (seg, rest) = tail.split_at_mut(xs.len);
                            tail = rest;
                            let px = match xs.axis {
                                Axis::Clear => continue,
                                Axis::Edge => sample_at(xs.pos, ys.pos),
                                Axis::Inside { idx: left, inv: inv_x, frac: frac_x } => {
                                    let p00 = src[r0_base + left];
                                    let p10 = src[r0_base + left + 1];
                                    let p01 = src[r1_base + left];
                                    let p11 = src[r1_base + left + 1];
                                    if (p00[3] | p10[3] | p01[3] | p11[3]) == 0 {
                                        continue;
                                    }
                                    let w00 = inv_x * above;
                                    let w10 = frac_x * above;
                                    let w01 = inv_x * below;
                                    let w11 = frac_x * below;
                                    let oa = (((((f32::from(p00[3]) * w00) + f32::from(p10[3]) * w10) + f32::from(p01[3]) * w01) + f32::from(p11[3]) * w11) * 255. + 0.5) as u8;
                                    if oa == 0 {
                                        continue;
                                    }
                                    let or = (((((f32::from(p00[0]) * w00) + f32::from(p10[0]) * w10) + f32::from(p01[0]) * w01) + f32::from(p11[0]) * w11) * 255. + 0.5) as u8;
                                    let og = (((((f32::from(p00[1]) * w00) + f32::from(p10[1]) * w10) + f32::from(p01[1]) * w01) + f32::from(p11[1]) * w11) * 255. + 0.5) as u8;
                                    let ob = (((((f32::from(p00[2]) * w00) + f32::from(p10[2]) * w10) + f32::from(p01[2]) * w01) + f32::from(p11[2]) * w11) * 255. + 0.5) as u8;
                                    [or.min(oa), og.min(oa), ob.min(oa), oa]
                                }
                            };
                            put(seg, px);
                        }
                    }
                    for r in 1..ys.len {
                        strip.copy_within(0..cols, r * cols);
                    }
                }
                Axis::Edge => {
                    let mut tail = &mut strip[..cols];
                    for &xs in &x_spans {
                        let (seg, rest) = tail.split_at_mut(xs.len);
                        tail = rest;
                        if matches!(xs.axis, Axis::Clear) {
                            continue;
                        }
                        seg.fill(sample_at(xs.pos, ys.pos));
                    }
                    for r in 1..ys.len {
                        strip.copy_within(0..cols, r * cols);
                    }
                }
            }
        };
        let work = content
            .pixels
            .len()
            .saturating_mul(4)
            .saturating_add(x_spans.len().saturating_mul(y_spans.len()).saturating_mul(48));
        let n_workers = par_workers(work, y_spans.len(), 262_144, 750_000).min(10);
        let pixels = out.as_chunks_mut::<4>().0;
        if n_workers < 2 {
            let mut rem = pixels;
            for &ys in &y_spans {
                let (strip, rest) = rem.split_at_mut(ys.len * cols);
                render_y_span(strip, ys);
                rem = rest;
            }
            return out;
        }
        let target_rows = strip_rows(rows, n_workers);
        let mut bands = Vec::with_capacity(y_spans.len());
        let mut rem = pixels;
        let mut start = 0usize;
        while start < y_spans.len() {
            let mut end = start;
            let mut band_rows = 0usize;
            while end < y_spans.len() && (band_rows == 0 || band_rows + y_spans[end].len <= target_rows) {
                band_rows += y_spans[end].len;
                end += 1;
            }
            let (band, rest) = rem.split_at_mut(band_rows * cols);
            bands.push((&y_spans[start..end], band));
            rem = rest;
            start = end;
        }
        par_strips(bands.into_iter(), n_workers, |(band_spans, band)| {
            let mut local = band;
            for &ys in band_spans {
                let (strip, rest) = local.split_at_mut(ys.len * cols);
                render_y_span(strip, ys);
                local = rest;
            }
        });
        out
    }

    fn shimmer(&self, content: &Content<'_>) -> Vec<u8> {
        const SLANT: f32 = 0.3;
        const STEP: usize = 16;
        const M: usize = 4096;
        const M_F64: f64 = M as f64;
        const INV_M: f64 = 1.0 / M_F64;
        let (light, width, period) = (premultiplied(self.arguments[0], WHITE), self.number(1, 0.35), self.number(2, 1.6));
        let span = (self.size[0] + self.size[1] * SLANT).max(1.);
        let turn = self.time / period;
        let band = (turn - turn.floor()) * (1. + 2. * width) - width;
        let bounded = width > 0. && light[..3].iter().all(|v| v.is_finite());
        let cols = content.columns;
        let rows_count = content.rows;
        let ox = content.origin[0];
        let oy = content.origin[1];
        let dx = content.density[0];
        let dy = content.density[1];
        let non_neg_light = light[0] >= 0. && light[1] >= 0. && light[2] >= 0.;
        let light_max = light[0].abs().max(light[1].abs()).max(light[2].abs());
        let affine_ok = bounded
            && width.is_finite()
            && band.is_finite()
            && span.is_finite()
            && dx.is_finite()
            && (1e-12..=1e12).contains(&dx)
            && dy.is_finite()
            && dy != 0.0
            && light_max <= 16.0
            && (dx * span * width).is_normal();
        let dx_d = f64::from(dx);
        let dy_d = f64::from(dy);
        let ox_d = f64::from(ox);
        let oy_d = f64::from(oy);
        let span_d = f64::from(span);
        let width_d = f64::from(width);
        let band_d = f64::from(band);
        let slope_d = 1.0 / (dx_d * span_d * width_d);
        let slope_f = slope_d as f32;
        let slope_m = (slope_d * M_F64) as f32;
        let l_255_d = [
            f64::from(light[0]) * 255.0 * 0.6,
            f64::from(light[1]) * 255.0 * 0.6,
            f64::from(light[2]) * 255.0 * 0.6,
        ];
        let max_x = cols as f64;
        let y_sl_max = ((rows_count as f64 + 0.5 + oy_d.abs()) / dy_d.abs()) * f64::from(SLANT) * (1.0 + 1e-6);
        let row_u_err = |y_sl_abs: f64, intercept_d: f64| -> f64 {
            let e_x = (max_x + 0.5) * 1.192_092_9e-7;
            let x_mag = max_x + 0.5 + ox_d.abs();
            let e_sub = e_x + x_mag * 5.960_464_5e-8;
            let xp_mag = x_mag / dx_d;
            let e_xp = e_sub / dx_d + xp_mag * 5.960_464_5e-8;
            let sum_mag = xp_mag + y_sl_abs;
            let e_sum = e_xp + sum_mag * 5.960_464_5e-8;
            let q_mag = sum_mag / span_d;
            let e_q = e_sum / span_d + q_mag * 5.960_464_5e-8;
            let off_mag = q_mag + band_d.abs();
            let e_off = e_q + off_mag * 5.960_464_5e-8;
            let e_u_orig = e_off / width_d + off_mag / width_d * 5.960_464_5e-8;
            let s_f = f64::from(slope_f);
            let i_mag = intercept_d.abs();
            let e_u_aff = (s_f - slope_d).abs() * max_x
                + i_mag * 5.960_464_5e-8
                + f64::from(f32::MIN_POSITIVE)
                + (s_f.abs() * max_x + i_mag) * 1.192_092_9e-7;
            e_u_orig + e_u_aff
        };
        let intercept_mag_max = (((0.5 + ox_d.abs()) / dx_d + y_sl_max) / span_d + band_d.abs()) / width_d;
        let t_margin = {
            let e_orig = row_u_err(y_sl_max, intercept_mag_max);
            let e_m_slope = (f64::from(slope_m) - slope_d * M_F64).abs() * max_x;
            let u_m_mag = f64::from(slope_m).abs() * max_x + intercept_mag_max * M_F64;
            let e_m_round = u_m_mag * 1.192_092_9e-7;
            e_orig + (e_m_slope + e_m_round) * INV_M + 1e-6
        };
        let lut_ok = affine_ok
            && non_neg_light
            && content.pixels.len() >= 4096
            && slope_f >= 1e-30
            && slope_f.is_finite()
            && slope_m >= 1e-30
            && slope_m.is_finite()
            && y_sl_max.is_finite()
            && y_sl_max >= 0.0
            && t_margin.is_finite()
            && t_margin >= 0.0
            && t_margin < 0.01;
        let lut = lut_ok.then(|| {
            let mut table = Box::new([[0u8; 4]; M + 1]);
            let err_c = [
                f64::from(light[0]) * 2.5e-4 + 0.002,
                f64::from(light[1]) * 2.5e-4 + 0.002,
                f64::from(light[2]) * 2.5e-4 + 0.002,
            ];
            let entry = |t_lo: f64, t_hi: f64| -> [u8; 4] {
                let s_hi = 1.0 - t_lo * t_lo * (3.0 - 2.0 * t_lo);
                let s_lo = 1.0 - t_hi * t_hi * (3.0 - 2.0 * t_hi);
                let lo0 = (s_lo * l_255_d[0] + 0.5 - err_c[0]).clamp(0.5, 255.5) as u8;
                let hi0 = (s_hi * l_255_d[0] + 0.5 + err_c[0]).clamp(0.5, 255.5) as u8;
                let lo1 = (s_lo * l_255_d[1] + 0.5 - err_c[1]).clamp(0.5, 255.5) as u8;
                let hi1 = (s_hi * l_255_d[1] + 0.5 + err_c[1]).clamp(0.5, 255.5) as u8;
                let lo2 = (s_lo * l_255_d[2] + 0.5 - err_c[2]).clamp(0.5, 255.5) as u8;
                let hi2 = (s_hi * l_255_d[2] + 0.5 + err_c[2]).clamp(0.5, 255.5) as u8;
                if lo0 == hi0 && lo1 == hi1 && lo2 == hi2 {
                    [lo0, lo1, lo2, 0]
                } else {
                    [lo0, lo1, lo2, 1]
                }
            };
            for (k, slot) in table.iter_mut().take(M).enumerate() {
                let t_lo = (k as f64 * INV_M - t_margin).clamp(0.0, 1.0);
                let t_hi = ((k + 1) as f64 * INV_M + t_margin).clamp(0.0, 1.0);
                *slot = entry(t_lo, t_hi);
            }
            table[M] = entry((1.0 - t_margin).clamp(0.0, 1.0), 1.0);
            table
        });
        let mut out = vec![0; content.pixels.len() * 4];
        let dst = out.as_chunks_mut::<4>().0;
        let n_workers = par_workers(content.pixels.len().saturating_mul(4), rows_count, 500_000, 260_000).min(4);
        let strip = strip_rows(rows_count, n_workers);
        let lut_ref = lut.as_deref();
        par_strips(
            dst.chunks_mut(strip * cols).zip(content.pixels.chunks(strip * cols)).enumerate(),
            n_workers,
            |(bi, (out_chunk, src_chunk))| {
                let y0 = bi * strip;
                for (ly, (row, source)) in out_chunk
                    .chunks_exact_mut(cols)
                    .zip(src_chunk.chunks_exact(cols))
                    .enumerate()
                {
                    let y = ((y0 + ly) as f32 + 0.5 - oy) / dy;
                    let y_sl = y * SLANT;
                    let offset = |x: usize| {
                        let x = (x as f32 + 0.5 - ox) / dx;
                        (x + y_sl) / span - band
                    };
                    let exact = |x: usize, [rb, gb, bb, ab]: [u8; 4]| {
                        let far = (offset(x).abs() / width).clamp(0., 1.);
                        let r = U8_NORM[usize::from(rb)];
                        let g = U8_NORM[usize::from(gb)];
                        let b = U8_NORM[usize::from(bb)];
                        let a = U8_NORM[usize::from(ab)];
                        let share = (1. - far * far * (3. - 2. * far)) * 0.6 * a;
                        let or = ((r + light[0] * share).max(0.).min(a) * 255. + 0.5) as u8;
                        let og = ((g + light[1] * share).max(0.).min(a) * 255. + 0.5) as u8;
                        let ob = ((b + light[2] * share).max(0.).min(a) * 255. + 0.5) as u8;
                        let oa = (a * 255. + 0.5) as u8;
                        [or.min(oa), og.min(oa), ob.min(oa), oa]
                    };
                    let intercept_d = (((0.5 - ox_d) / dx_d + f64::from(y_sl)) / span_d - band_d) / width_d;
                    let intercept_f = intercept_d as f32;
                    let use_affine = affine_ok && slope_f >= 1e-30 && slope_f.is_finite() && intercept_f.is_finite() && y_sl.is_finite();
                    let (start, end, u_err) = if use_affine {
                        let err = row_u_err(f64::from(y_sl).abs(), intercept_d);
                        let s_est = ((-1.0 - err - intercept_d) / slope_d).floor();
                        let e_est = ((1.0 + err - intercept_d) / slope_d).ceil() + 1.0;
                        let mut st = if s_est.is_finite() { s_est.clamp(0., max_x) as usize } else { 0 };
                        let mut en = if e_est.is_finite() { e_est.clamp(0., max_x) as usize } else { cols };
                        while st > 0 && !(offset(st - 1) <= -width) {
                            st -= 1;
                        }
                        while en < cols && !(offset(en) >= width) {
                            en += 1;
                        }
                        if st > en {
                            st = en;
                        }
                        (st, en, err)
                    } else {
                        let (mut st, mut en) = (0, cols);
                        if bounded {
                            while st + STEP <= en && offset(st + STEP - 1) <= -width {
                                st += STEP;
                            }
                            while en >= st + STEP && offset(en - STEP) >= width {
                                en -= STEP;
                            }
                        }
                        (st, en, f64::INFINITY)
                    };
                    for range in [0..start, end..cols] {
                        let (out_blocks, out_rest) = row[range.clone()].as_chunks_mut::<16>();
                        let (src_blocks, src_rest) = source[range].as_chunks::<16>();
                        for (ob, sb) in out_blocks.iter_mut().zip(src_blocks) {
                            let a0 = sb[0][3];
                            if a0 == 0 && sb.iter().all(|p| p[3] == 0) {
                                continue;
                            }
                            if a0 == 255 && sb.iter().all(|p| p[3] == 255) {
                                ob.copy_from_slice(sb);
                            } else {
                                for (pixel, &[r, g, b, a]) in ob.iter_mut().zip(sb) {
                                    *pixel = [r.min(a), g.min(a), b.min(a), a];
                                }
                            }
                        }
                        for (pixel, &[r, g, b, a]) in out_rest.iter_mut().zip(src_rest) {
                            *pixel = [r.min(a), g.min(a), b.min(a), a];
                        }
                    }
                    if start == end {
                        continue;
                    }
                    if !(use_affine && u_err >= 0.0 && u_err < 0.05) {
                        for (x, (pixel, &src)) in row[start..end].iter_mut().zip(&source[start..end]).enumerate() {
                            *pixel = exact(start + x, src);
                        }
                        continue;
                    }
                    let err_scale = (229.5 * u_err + 2.5e-4) as f32;
                    let u0_m = (intercept_d * M_F64) as f32;
                    let q22_ok = non_neg_light && light_max <= 2.0;
                    const Q_SHIFT: u32 = 22;
                    const Q_SCALE: f64 = (1u32 << Q_SHIFT) as f64;
                    const Q_HALF: u32 = 1 << (Q_SHIFT - 1);
                    const Q_MASK: u32 = (1 << Q_SHIFT) - 1;
                    const Q_L: f64 = 8192.0;
                    const Q_S: f64 = 512.0;
                    const Q_S_F: f32 = Q_S as f32;
                    let l_q = [
                        (f64::from(light[0]) * 0.6 * Q_L).round() as u32,
                        (f64::from(light[1]) * 0.6 * Q_L).round() as u32,
                        (f64::from(light[2]) * 0.6 * Q_L).round() as u32,
                    ];
                    let q_guard = |c: usize| -> u32 {
                        let lc = f64::from(light[c]);
                        let e_l = (f64::from(l_q[c]) / Q_L - lc * 0.6).abs() * 255.0;
                        let e_s = lc * 0.6 / Q_S;
                        let e_u = lc * f64::from(err_scale);
                        ((e_l + e_s + e_u + 0.002) * Q_SCALE).ceil().min(f64::from(Q_HALF)) as u32
                    };
                    let gr = q_guard(0);
                    let gg = q_guard(1);
                    let gb = q_guard(2);
                    let q_ok = q22_ok && gr < Q_HALF / 2 && gg < Q_HALF / 2 && gb < Q_HALF / 2;
                    let (gr_lo, gr_span) = (Q_HALF - gr, gr * 2 + 1);
                    let (gg_lo, gg_span) = (Q_HALF - gg, gg * 2 + 1);
                    let (gb_lo, gb_span) = (Q_HALF - gb, gb * 2 + 1);
                    let mixed_slice = |x_base: usize, ob: &mut [[u8; 4]], sb: &[[u8; 4]]| {
                        if !q_ok {
                            for (i, (pixel, &src)) in ob.iter_mut().zip(sb).enumerate() {
                                *pixel = exact(x_base + i, src);
                            }
                            return;
                        }
                        let mut bad = 0u32;
                        for (i, (pixel, &[rb, gb_p, bb, ab])) in ob.iter_mut().zip(sb).enumerate() {
                            let u = (x_base + i) as f32 * slope_f + intercept_f;
                            let far = u.abs().min(1.);
                            let sa = ((1. - far * far * (3. - 2. * far)) * (f32::from(ab) * Q_S_F)) as u32;
                            let vr = (u32::from(rb) << Q_SHIFT) + sa * l_q[0];
                            let vg = (u32::from(gb_p) << Q_SHIFT) + sa * l_q[1];
                            let vb = (u32::from(bb) << Q_SHIFT) + sa * l_q[2];
                            let m_q = u32::from(ab) << Q_SHIFT;
                            let bad_px = (((vr & Q_MASK).wrapping_sub(gr_lo) < gr_span) & (vr < m_q))
                                | (((vg & Q_MASK).wrapping_sub(gg_lo) < gg_span) & (vg < m_q))
                                | (((vb & Q_MASK).wrapping_sub(gb_lo) < gb_span) & (vb < m_q));
                            bad |= u32::from(bad_px) << i;
                            *pixel = [
                                ((vr + Q_HALF) >> Q_SHIFT).min(u32::from(ab)) as u8,
                                ((vg + Q_HALF) >> Q_SHIFT).min(u32::from(ab)) as u8,
                                ((vb + Q_HALF) >> Q_SHIFT).min(u32::from(ab)) as u8,
                                ab,
                            ];
                        }
                        if bad != 0 {
                            for (i, (pixel, &src)) in ob.iter_mut().zip(sb).enumerate() {
                                if (bad & (1 << i)) != 0 {
                                    *pixel = exact(x_base + i, src);
                                }
                            }
                        }
                    };
                    let (out_blocks, out_rest) = row[start..end].as_chunks_mut::<16>();
                    let (src_blocks, src_rest) = source[start..end].as_chunks::<16>();
                    for (blk, (ob, sb)) in out_blocks.iter_mut().zip(src_blocks).enumerate() {
                        let a0 = sb[0][3];
                        if a0 == 0 && sb.iter().all(|p| p[3] == 0) {
                            continue;
                        }
                        let x_base = start + blk * 16;
                        if let Some(table) = lut_ref
                            && a0 == 255
                            && sb.iter().all(|p| p[3] == 255)
                            && u0_m.is_finite()
                        {
                            let mut adds = [[0u8; 4]; 16];
                            let mut bad_mask = 0u8;
                            for (i, slot) in adds.iter_mut().enumerate() {
                                let idx = ((x_base + i) as f32 * slope_m + u0_m).abs() as usize;
                                let e = table[idx.min(M)];
                                bad_mask |= e[3];
                                *slot = e;
                            }
                            if bad_mask == 0 {
                                for i in 0..16 {
                                    let [rb, gb, bb, _] = sb[i];
                                    let [ar, ag, ab, _] = adds[i];
                                    ob[i] = [rb.saturating_add(ar), gb.saturating_add(ag), bb.saturating_add(ab), 255];
                                }
                            } else {
                                for i in 0..16 {
                                    let [ar, ag, ab, flag] = adds[i];
                                    if flag == 0 {
                                        let [rb, gb, bb, _] = sb[i];
                                        ob[i] = [rb.saturating_add(ar), gb.saturating_add(ag), bb.saturating_add(ab), 255];
                                    } else {
                                        ob[i] = exact(x_base + i, sb[i]);
                                    }
                                }
                            }
                        } else {
                            mixed_slice(x_base, ob, sb);
                        }
                    }
                    if !src_rest.is_empty() {
                        mixed_slice(start + out_blocks.len() * 16, out_rest, src_rest);
                    }
                }
            },
        );
        out
    }

    fn ripple(&self, content: &Content<'_>) -> Vec<u8> {
        let [x, y, given, _] = self.arguments[0];
        let origin = if given > 0. { [x, y] } else { self.size.map(|v| v / 2.) };
        let (height, frequency, decay) = (self.number(1, 12.), self.number(2, 15.), self.number(3, 8.));
        let (speed, elapsed) = (self.number(4, 1200.), self.time % self.number(5, 1.2));
        let cols = content.columns;
        let rows = content.rows;
        let ox = content.origin[0];
        let oy = content.origin[1];
        let dx = content.density[0];
        let dy = content.density[1];
        let mut out = vec![0u8; content.pixels.len() * 4];
        let dst = out.as_chunks_mut::<4>().0;
        if speed > 0. && elapsed <= 0. && elapsed.is_finite() && speed.is_finite() {
            for (pixel, &[r, g, b, a]) in dst.iter_mut().zip(content.pixels) {
                *pixel = [r.min(a), g.min(a), b.min(a), a];
            }
            return out;
        }
        let max_far_sq = if speed > 0. && elapsed > 0. && (elapsed * speed).is_finite() {
            let safe = (elapsed * speed) * 1.0001 + 1e-4;
            let sq = safe * safe;
            if sq.is_finite() { Some(sq) } else { None }
        } else {
            None
        };
        let n_workers = par_workers(content.pixels.len().saturating_mul(28), rows, 262_144, 600_000).min(10);
        let strip = strip_rows(rows, n_workers);
        par_strips(
            dst.chunks_mut(strip * cols).zip(content.pixels.chunks(strip * cols)).enumerate(),
            n_workers,
            |(bi, (out_chunk, src_chunk))| {
                let y0 = bi * strip;
                for (ly, (out_row, src_row)) in out_chunk
                    .chunks_exact_mut(cols)
                    .zip(src_chunk.chunks_exact(cols))
                    .enumerate()
                {
                    let py = ((y0 + ly) as f32 + 0.5 - oy) / dy;
                    let away_y = py - origin[1];
                    let away_y2 = away_y * away_y;
                    if let Some(limit_sq) = max_far_sq
                        && away_y2 > limit_sq
                    {
                        for (pixel, &[r, g, b, a]) in out_row.iter_mut().zip(src_row) {
                            *pixel = [r.min(a), g.min(a), b.min(a), a];
                        }
                        continue;
                    }
                    for (x, (pixel, &color)) in out_row.iter_mut().zip(src_row).enumerate() {
                        let px = (x as f32 + 0.5 - ox) / dx;
                        let away_x = px - origin[0];
                        let dist2 = away_x * away_x + away_y2;
                        if let Some(limit_sq) = max_far_sq
                            && dist2 > limit_sq
                        {
                            let [r, g, b, a] = color;
                            *pixel = [r.min(a), g.min(a), b.min(a), a];
                            continue;
                        }
                        let far = dist2.sqrt();
                        let t = elapsed - far / speed;
                        if t <= 0. {
                            let [r, g, b, a] = color;
                            *pixel = [r.min(a), g.min(a), b.min(a), a];
                            continue;
                        }
                        let rise = (frequency * t).sin() * (-decay * t).exp();
                        let push = if far > 0. { height * rise / far } else { 0. };
                        let [r, g, b, a] = content.sample([px + away_x * push, py + away_y * push]);
                        let light = 0.3 * rise * a;
                        let [rb, gb, bb, ab] = [r + light, g + light, b + light, a].map(|v| (v * 255. + 0.5) as u8);
                        *pixel = [rb.min(ab), gb.min(ab), bb.min(ab), ab];
                    }
                }
            },
        );
        out
    }

    fn mosaic(&self, content: &Content<'_>) -> Vec<u8> {
        let grid: [f32; 2] = from_fn(|i| self.arguments[0][i].floor().max(1.));
        let (step, coarse, fine) = (self.number(1, 0.08), positive(self.arguments[2][0], 2.), positive(self.arguments[2][1], 4.));
        let cell: [f32; 2] = from_fn(|i| self.size[i] / grid[i]);
        let rows = self.starts.len().checked_div(self.columns).unwrap_or(0);
        let width = content.columns;
        let height = content.rows;
        let point = |index: usize, axis: usize| (index as f32 + 0.5 - content.origin[axis]) / content.density[axis];
        let mut out = vec![0; content.pixels.len() * 4];
        let pixels = out.as_chunks_mut::<4>().0;
        let clamp = |[r, g, b, a]: [u8; 4]| [r.min(a), g.min(a), b.min(a), a];
        let reveal_slice = |dst: &mut [[u8; 4]], src: &[[u8; 4]]| {
            let (out_blocks, out_rest) = dst.as_chunks_mut::<16>();
            let (src_blocks, src_rest) = src.as_chunks::<16>();
            for (ob, sb) in out_blocks.iter_mut().zip(src_blocks) {
                let a0 = sb[0][3];
                if a0 == 0 && sb.iter().all(|p| p[3] == 0) {
                    continue;
                }
                if a0 == 255 && sb.iter().all(|p| p[3] == 255) {
                    ob.copy_from_slice(sb);
                } else {
                    for (pixel, &source) in ob.iter_mut().zip(sb) {
                        *pixel = clamp(source);
                    }
                }
            }
            for (pixel, &source) in out_rest.iter_mut().zip(src_rest) {
                *pixel = clamp(source);
            }
        };
        let stage = self.time / step;
        let stage_mode = |s: f32| -> u8 {
            if s < 0. {
                0
            } else if s >= 2. {
                3
            } else if s < 1. {
                1
            } else {
                2
            }
        };
        if rows == 0 {
            let mode = stage_mode(stage);
            if mode == 0 {
                return out;
            }
            if mode == 3 {
                let n_workers = par_workers(content.pixels.len().saturating_mul(4), height, 262_144, 350_000).min(8);
                let band = strip_rows(height, n_workers);
                par_strips(
                    pixels.chunks_mut(band * width).zip(content.pixels.chunks(band * width)),
                    n_workers,
                    |(dst, src)| reveal_slice(dst, src),
                );
                return out;
            }
        }
        let at = |v: f32, i: usize, count: usize| {
            let index = floor(v / cell[i]).max(0.).min(grid[i] - 1.);
            (((index + 0.5) / grid[i] * count as f32) as usize).min(count - 1)
        };
        let mut runs = Vec::new();
        if rows == 0 {
            runs.push((0, width, 0));
        } else {
            let mut from = 0;
            let mut column = at(point(0, 0), 0, self.columns);
            for x in 1..width {
                let next = at(point(x, 0), 0, self.columns);
                if next != column {
                    runs.push((from, x, column));
                    from = x;
                    column = next;
                }
            }
            runs.push((from, width, column));
        }
        let grid_rows = rows.max(1);
        let n_runs = runs.len();
        let mut modes = vec![0u8; grid_rows * n_runs];
        let mut need_kind = [false; 2];
        let mut any_visible = false;
        for row in 0..grid_rows {
            let row_modes = &mut modes[row * n_runs..(row + 1) * n_runs];
            for (ri, &(_, _, column)) in runs.iter().enumerate() {
                let s = if rows == 0 { stage } else { (self.time - self.starts[row * self.columns + column]) / step };
                let mode = stage_mode(s);
                row_modes[ri] = mode;
                any_visible |= mode != 0;
                if mode == 1 {
                    need_kind[0] = true;
                } else if mode == 2 {
                    need_kind[1] = true;
                }
            }
        }
        if !any_visible {
            return out;
        }
        let center = |v: f32, i: usize, parts: f32| {
            let block = cell[i] / parts;
            let shift = self.arguments[3][i] * block;
            (floor((v - shift) / block) + 0.5) * block + shift
        };
        let build_spans = |kind: usize| -> (Vec<(f32, usize, usize)>, Vec<Range<usize>>) {
            let parts = [coarse, fine][kind];
            let xs: Vec<f32> = (0..width).map(|x| center(point(x, 0), 0, parts)).collect();
            let mut spans = Vec::new();
            let mut ranges = Vec::with_capacity(n_runs);
            for &(from, to, _) in &runs {
                let start_idx = spans.len();
                let mut offset = from;
                for span in xs[from..to].chunk_by(|a, b| a.to_bits() == b.to_bits()) {
                    spans.push((span[0], offset, span.len()));
                    offset += span.len();
                }
                ranges.push(start_idx..spans.len());
            }
            (spans, ranges)
        };
        let kind_data: [Option<(Vec<(f32, usize, usize)>, Vec<Range<usize>>)>; 2] = [
            need_kind[0].then(|| build_spans(0)),
            need_kind[1].then(|| build_spans(1)),
        ];
        let mut row_plan = Vec::with_capacity(height);
        for y in 0..height {
            let py = point(y, 1);
            let row = if rows == 0 { 0 } else { at(py, 1, rows) };
            let cy0 = if need_kind[0] { center(py, 1, coarse) } else { 0. };
            let cy1 = if need_kind[1] { center(py, 1, fine) } else { 0. };
            row_plan.push((row, [cy0, cy1]));
        }
        let sample_cost = usize::from(need_kind[0] || need_kind[1]) * 4 + 4;
        let n_workers = par_workers(content.pixels.len().saturating_mul(sample_cost), height, 262_144, 350_000).min(8);
        let band = strip_rows(height, n_workers);
        par_strips(
            pixels.chunks_mut(band * width).zip(content.pixels.chunks(band * width)).enumerate(),
            n_workers,
            |(bi, (out_chunk, src_chunk))| {
                let y0 = bi * band;
                let band_rows = out_chunk.len() / width;
                let mut previous: Option<(usize, [u32; 2])> = None;
                for ly in 0..band_rows {
                    let (row, cy) = row_plan[y0 + ly];
                    let row_modes = &modes[row * n_runs..(row + 1) * n_runs];
                    let row_off = ly * width;
                    let cy_bits = cy.map(f32::to_bits);
                    let mut ri = 0;
                    while ri < n_runs {
                        let mode = row_modes[ri];
                        if mode == 0 {
                            ri += 1;
                            continue;
                        }
                        let (from, mut to, _) = runs[ri];
                        if mode == 3 {
                            while ri + 1 < n_runs && row_modes[ri + 1] == 3 {
                                ri += 1;
                                to = runs[ri].1;
                            }
                            reveal_slice(&mut out_chunk[row_off + from..row_off + to], &src_chunk[row_off + from..row_off + to]);
                            ri += 1;
                            continue;
                        }
                        let kind = (mode - 1) as usize;
                        if let Some((last, ys)) = previous
                            && last == row
                            && ys[kind] == cy_bits[kind]
                        {
                            out_chunk.copy_within(row_off - width + from..row_off - width + to, row_off + from);
                        } else if let Some((spans, ranges)) = &kind_data[kind] {
                            let cy_k = cy[kind];
                            for &(sx, x_off, len) in &spans[ranges[ri].clone()] {
                                let sample = content.sample([sx, cy_k]).map(|v| (v * 255. + 0.5) as u8);
                                out_chunk[row_off + x_off..row_off + x_off + len].fill(clamp(sample));
                            }
                        }
                        ri += 1;
                    }
                    previous = Some((row, cy_bits));
                }
            },
        );
        out
    }

    fn scatter(&self, content: &Content<'_>) -> Vec<u8> {
        self.scatter_at_rest(content).unwrap_or_else(|| self.scatter_pieces(content))
    }

    fn scatter_at_rest(&self, content: &Content<'_>) -> Option<Vec<u8>> {
        let &[columns, rows, block, ..] = self.starts else { return None };
        let count = columns.max(0.) as u64 * rows.max(0.) as u64;
        let map = [content.columns, content.rows].map(|side| side as f32);
        let covers = |axis: usize, count: f32| {
            count.floor() * block >= self.size[axis]
                && block * content.density[axis] >= 1.
                && content.origin[axis] == 0.
                && (self.size[axis] * content.density[axis] - map[axis]).abs() < 0.5
        };
        let still = self.time <= 0. && block > 0. && (block * 8.).fract() == 0. && (1..=1 << 22).contains(&count) && covers(0, columns) && covers(1, rows);
        if !still || content.pixels.iter().any(|pixel| pixel[3] != u8::MAX) {
            return None;
        }
        let end = |axis: usize| {
            let last = ((map[axis] / (block * content.density[axis])).ceil() - 1.) * block;
            if (last + 0.25 * block) * content.density[axis] - 0.5 < map[axis] { map[axis] as usize } else { (last * content.density[axis]).round() as usize }
        };
        let (right, bottom) = (end(0), end(1));
        let mut shown = content.pixels.as_flattened().to_vec();
        shown[bottom * content.columns * 4..].fill(0);
        if right < content.columns {
            shown.chunks_exact_mut(content.columns * 4).for_each(|row| row[right * 4..].fill(0));
        }
        Some(shown)
    }

    fn scatter_pieces(&self, content: &Content<'_>) -> Vec<u8> {
        const FLAG_PLAIN: u8 = 1;
        const FLAG_EXACT_STILL: u8 = 2;

        #[derive(Clone, Copy)]
        struct ActivePiece {
            origin: [f32; 2],
            center: [f32; 2],
            half: f32,
            alpha: f32,
            glow: f32,
            left: u32,
            right: u32,
            top: u32,
            bottom: u32,
            flags: u8,
        }

        let &[columns, rows, block, ..] = self.starts else { return vec![0; content.pixels.len() * 4] };
        let (columns, rows) = (columns.max(0.).min(4096. * 4096.) as u32, rows.max(0.).min(4096. * 4096.) as u32);
        let count = columns.saturating_mul(rows);
        if count == 0 || count > 1 << 22 || !(block > 0. && block.is_finite()) {
            return vec![0; content.pixels.len() * 4];
        }
        let given = self.arguments[0][1];
        let salt = if given != 0. { given.max(0.) as u32 } else { columns.wrapping_mul(257).wrapping_add(rows.wrapping_mul(131)) % 60_000 };
        let scatter = Scatter::new(self, [columns, rows], block, salt);
        let cols = content.columns;
        let pixels = [cols as f32, content.rows as f32];
        let dx = content.density[0];
        let dy = content.density[1];
        let ox = content.origin[0];
        let oy = content.origin[1];
        let is_pow2 = |v: f32| v.is_finite() && v > 0. && (v.to_bits() & 0x007f_ffff) == 0;
        let exact_grid_ok = ox == 0.
            && oy == 0.
            && is_pow2(block)
            && is_pow2(dx)
            && is_pow2(dy)
            && dx >= 1.
            && dy >= 1.
            && block * dx >= 1.
            && block * dy >= 1.
            && (columns as f64) * (block as f64) * (dx as f64) <= 4_194_304.
            && (rows as f64) * (block as f64) * (dy as f64) <= 4_194_304.;
        let covered = content.covered();
        let near = |count: u32, axis: usize| {
            let (side, Range { start, end }) = (block * content.density[axis], &covered[axis]);
            let (before, after) = (*start as f32 - side - 1., *end as f32 + 1.);
            let inside = |index: &u32| (before..after).contains(&(*index as f32 * side + content.origin[axis]));
            let first = (0..count).find(inside).unwrap_or(count);
            first..(first..count).find(|index| !inside(index)).unwrap_or(count)
        };
        let (near_x, near_y) = (near(columns, 0), near(rows, 1));
        let ny_len = near_y.len();
        let nx_len = near_x.len();
        if ny_len == 0 || nx_len == 0 {
            return vec![0; content.pixels.len() * 4];
        }
        let half_block = 0.5 * block;
        let all_still = exact_grid_ok
            && self.time <= 0.
            && scatter.arguments[1][0] >= 0.
            && scatter.arguments[1][0].is_finite()
            && scatter.arguments[1][1].is_finite()
            && scatter.arguments[1][2].is_finite()
            && scatter.arguments[2][0].is_finite()
            && scatter.arguments[2][1].is_finite()
            && scatter.direction[0].is_finite()
            && scatter.direction[1].is_finite()
            && scatter.age_denom.is_finite()
            && scatter.age_denom > 0.
            && scatter.far.is_finite()
            && scatter.far > 0.
            && scatter.dir_norm.is_finite()
            && scatter.dir_norm > 0.;
        if all_still {
            let cell_h = (block * dy) as usize;
            let cell_w = (block * dx) as usize;
            let mut out = vec![0u8; content.pixels.len() * 4];
            let out_px = out.as_chunks_mut::<4>().0;
            let workers = par_workers(nx_len.saturating_mul(ny_len).saturating_mul(16), ny_len, 200_000, 80_000).min(8);
            let y_first = near_y.start;
            let y_end = near_y.end;
            let first_px_row = (y_first as usize).saturating_mul(cell_h);
            let end_px_row = ((y_end as usize).saturating_mul(cell_h)).min(content.rows);
            if first_px_row < end_px_row {
                let batch = (ny_len / (workers * 4)).clamp(1, 16);
                let band_bytes = batch * cell_h * cols;
                let active_slice = &mut out_px[first_px_row * cols..end_px_row * cols];
                par_strips(active_slice.chunks_mut(band_bytes).enumerate(), workers, |(bi, out_band)| {
                    let r_start = y_first + (bi * batch) as u32;
                    let r_end = (r_start + batch as u32).min(y_end);
                    let total_band_rows = out_band.len() / cols;
                    for row in r_start..r_end {
                        let local_row = (row - r_start) as usize * cell_h;
                        let band_rows = cell_h.min(total_band_rows - local_row);
                        let py0 = (row as usize) * cell_h;
                        let orig_y = row as f32 * block;
                        let y_mid = (orig_y + 0.5 * block) * dy - 0.5;
                        let y0 = (orig_y + 0.25 * block) * dy - 0.5;
                        let y1 = (orig_y + 0.75 * block) * dy - 0.5;
                        let row_mid = content.scatter_row(y_mid);
                        let y_outside = y1 <= -1. || y0 >= pixels[1];
                        let mut row_0_cache: Option<Option<ScatterRow<'_>>> = None;
                        let mut row_1_cache: Option<Option<ScatterRow<'_>>> = None;
                        if row_mid.is_none() {
                            if y_outside {
                                continue;
                            }
                            let r0 = content.scatter_row(y0);
                            let r1 = content.scatter_row(y1);
                            if r0.is_none_or(|r| r.is_empty()) && r1.is_none_or(|r| r.is_empty()) {
                                continue;
                            }
                            row_0_cache = Some(r0);
                            row_1_cache = Some(r1);
                        }
                        for column in near_x.clone() {
                            let orig_x = column as f32 * block;
                            let x_mid = (orig_x + 0.5 * block) * dx - 0.5;
                            if !row_mid.is_some_and(|r| r.covered(x_mid)) {
                                if y_outside {
                                    continue;
                                }
                                let x0 = (orig_x + 0.25 * block) * dx - 0.5;
                                let x1 = (orig_x + 0.75 * block) * dx - 0.5;
                                if x1 <= -1. || x0 >= pixels[0] {
                                    continue;
                                }
                                let r0 = *row_0_cache.get_or_insert_with(|| content.scatter_row(y0));
                                if r0.is_none_or(|r| r.alpha_at(x0) <= 0. && r.alpha_at(x1) <= 0.) {
                                    let r1 = *row_1_cache.get_or_insert_with(|| content.scatter_row(y1));
                                    if r1.is_none_or(|r| r.alpha_at(x0) <= 0. && r.alpha_at(x1) <= 0.) {
                                        continue;
                                    }
                                }
                            }
                            let left = (column as usize) * cell_w;
                            let right = (left + cell_w).min(cols);
                            if left >= right {
                                continue;
                            }
                            for ly in 0..band_rows {
                                let y = py0 + ly;
                                let src = &content.pixels[y * cols + left..y * cols + right];
                                let dst = &mut out_band[(local_row + ly) * cols + left..(local_row + ly) * cols + right];
                                for (pixel, &[r, g, b, a]) in dst.iter_mut().zip(src) {
                                    *pixel = [r.min(a), g.min(a), b.min(a), a];
                                }
                            }
                        }
                    }
                });
            }
            return out;
        }
        let eval_row = |row: u32, out_pieces: &mut Vec<ActivePiece>| {
            let orig_y = row as f32 * block;
            let y_mid = (orig_y + 0.5 * block) * dy + oy - 0.5;
            let y0 = (orig_y + 0.25 * block) * dy + oy - 0.5;
            let y1 = (orig_y + 0.75 * block) * dy + oy - 0.5;
            let row_mid = content.scatter_row(y_mid);
            let y_outside = y1 <= -1. || y0 >= pixels[1];
            let mut row_0_cache: Option<Option<ScatterRow<'_>>> = None;
            let mut row_1_cache: Option<Option<ScatterRow<'_>>> = None;
            if row_mid.is_none() {
                if y_outside {
                    return;
                }
                let r0 = content.scatter_row(y0);
                let r1 = content.scatter_row(y1);
                if r0.is_none_or(|r| r.is_empty()) && r1.is_none_or(|r| r.is_empty()) {
                    return;
                }
                row_0_cache = Some(r0);
                row_1_cache = Some(r1);
            }
            let row_base = row * columns;
            for column in near_x.clone() {
                let index = row_base + column;
                let orig_x = column as f32 * block;
                let x_mid = (orig_x + 0.5 * block) * dx + ox - 0.5;
                if !row_mid.is_some_and(|r| r.covered(x_mid)) {
                    if y_outside {
                        continue;
                    }
                    let x0 = (orig_x + 0.25 * block) * dx + ox - 0.5;
                    let x1 = (orig_x + 0.75 * block) * dx + ox - 0.5;
                    if x1 <= -1. || x0 >= pixels[0] {
                        continue;
                    }
                    let r0 = *row_0_cache.get_or_insert_with(|| content.scatter_row(y0));
                    let e0 = r0.is_none_or(|r| r.alpha_at(x0) <= 0. && r.alpha_at(x1) <= 0.);
                    if e0 {
                        let r1 = *row_1_cache.get_or_insert_with(|| content.scatter_row(y1));
                        if r1.is_none_or(|r| r.alpha_at(x0) <= 0. && r.alpha_at(x1) <= 0.) {
                            continue;
                        }
                    }
                }
                let origin = [orig_x, orig_y];
                let Some(piece) = scatter.piece_at(column, row, index, origin) else { continue };
                let half = block * piece.scale * 0.5;
                if half.is_nan() || half <= 0. || piece.alpha <= 0. {
                    continue;
                }
                let span = |axis: usize| {
                    let edge = |v: f32| (v * content.density[axis] + content.origin[axis]).round().clamp(0., pixels[axis]);
                    let (from, to) = (edge(piece.center[axis] - half), edge(piece.center[axis] + half));
                    (from as u32, (to.max(from + 1.)).min(pixels[axis]) as u32)
                };
                let ((left, right), (top, bottom)) = (span(0), span(1));
                if left == right || top == bottom {
                    continue;
                }
                let plain = piece.alpha == 1. && piece.glow == 0.;
                let exact_still = plain
                    && exact_grid_ok
                    && half == half_block
                    && piece.center[0] == orig_x + half_block
                    && piece.center[1] == orig_y + half_block;
                let flags = u8::from(plain) | (u8::from(exact_still) << 1);
                out_pieces.push(ActivePiece {
                    origin,
                    center: piece.center,
                    half,
                    alpha: piece.alpha,
                    glow: piece.glow,
                    left,
                    right,
                    top,
                    bottom,
                    flags,
                });
            }
        };
        let p_workers = par_workers(nx_len.saturating_mul(ny_len).saturating_mul(48), ny_len, 200_000, 80_000).min(8);
        let pieces: Vec<ActivePiece> = if p_workers < 2 {
            let mut list = Vec::new();
            for row in near_y {
                eval_row(row, &mut list);
            }
            list
        } else {
            let chunk_rows = (ny_len / (p_workers * 2)).clamp(2, 16);
            let n_chunks = ny_len.div_ceil(chunk_rows);
            let mut buckets: Vec<Vec<ActivePiece>> = vec![Vec::new(); n_chunks];
            let y_base = near_y.start;
            let y_end = near_y.end;
            par_strips(buckets.iter_mut().enumerate(), p_workers, |(ci, bucket)| {
                let r0 = y_base + (ci * chunk_rows) as u32;
                let r1 = (r0 + chunk_rows as u32).min(y_end);
                for row in r0..r1 {
                    eval_row(row, bucket);
                }
            });
            let total: usize = buckets.iter().map(Vec::len).sum();
            let mut flat = Vec::with_capacity(total);
            for bucket in buckets {
                flat.extend(bucket);
            }
            flat
        };
        if pieces.is_empty() {
            return vec![0; content.pixels.len() * 4];
        }
        const BAND_H: usize = 8;
        let n_bands = content.rows.div_ceil(BAND_H);
        let mut counts = vec![0usize; n_bands];
        let mut band_all_exact = vec![true; n_bands];
        for p in &pieces {
            let b0 = p.top as usize / BAND_H;
            let b1 = (p.bottom as usize - 1) / BAND_H;
            let is_exact = p.flags & FLAG_EXACT_STILL != 0;
            for b in b0..=b1 {
                counts[b] += 1;
                if !is_exact {
                    band_all_exact[b] = false;
                }
            }
        }
        let mut offsets = vec![0usize; n_bands + 1];
        for b in 0..n_bands {
            offsets[b + 1] = offsets[b] + counts[b];
        }
        let mut cursor = offsets[..n_bands].to_vec();
        let mut band_pieces = vec![0u32; offsets[n_bands]];
        for (pi, p) in pieces.iter().enumerate() {
            let b0 = p.top as usize / BAND_H;
            let b1 = (p.bottom as usize - 1) / BAND_H;
            for cur in &mut cursor[b0..=b1] {
                band_pieces[*cur] = pi as u32;
                *cur += 1;
            }
        }
        let mut out = vec![0u8; content.pixels.len() * 4];
        let total_piece_area: usize = pieces
            .iter()
            .map(|p| (p.right - p.left) as usize * (p.bottom - p.top) as usize)
            .sum();
        let r_workers = par_workers(total_piece_area.saturating_mul(16), n_bands, 200_000, 150_000).min(8);
        par_strips_with(
            out.as_chunks_mut::<4>().0.chunks_mut(BAND_H * cols).enumerate(),
            r_workers,
            || (vec![CLEAR; BAND_H * cols], vec![0.0f32; cols]),
            |(band_sum, horizontal), (bi, out_chunk)| {
                let list = &band_pieces[offsets[bi]..offsets[bi + 1]];
                if list.is_empty() {
                    return;
                }
                let y_start = bi * BAND_H;
                let band_rows = out_chunk.len() / cols;
                let y_end = y_start + band_rows;
                if band_all_exact[bi] {
                    for &pi in list {
                        let p = &pieces[pi as usize];
                        let left = p.left as usize;
                        let right = p.right as usize;
                        let top = (p.top as usize).max(y_start);
                        let bottom = (p.bottom as usize).min(y_end);
                        for y in top..bottom {
                            let src = &content.pixels[y * cols + left..y * cols + right];
                            let dst = &mut out_chunk[(y - y_start) * cols + left..(y - y_start) * cols + right];
                            for (pixel, &[r, g, b, a]) in dst.iter_mut().zip(src) {
                                *pixel = [r.min(a), g.min(a), b.min(a), a];
                            }
                        }
                    }
                    return;
                }
                let sum = &mut band_sum[..band_rows * cols];
                sum.fill(CLEAR);
                for &pi in list {
                    let p = &pieces[pi as usize];
                    let left = p.left as usize;
                    let right = p.right as usize;
                    let width = right - left;
                    let top = (p.top as usize).max(y_start);
                    let bottom = (p.bottom as usize).min(y_end);
                    if p.flags & FLAG_EXACT_STILL != 0 {
                        for y in top..bottom {
                            let src = &content.pixels[y * cols + left..y * cols + right];
                            let start = (y - y_start) * cols + left;
                            let dst = &mut sum[start..start + width];
                            for (under, &[rb, gb, bb, ab]) in dst.iter_mut().zip(src) {
                                if (rb | gb | bb | ab) == 0 {
                                    continue;
                                }
                                let a = U8_INV255[usize::from(ab)];
                                let r = U8_INV255[usize::from(rb.min(ab))];
                                let g = U8_INV255[usize::from(gb.min(ab))];
                                let b = U8_INV255[usize::from(bb.min(ab))];
                                if ab == 255 || *under == CLEAR {
                                    *under = [r, g, b, a];
                                } else {
                                    let inv = 1. - a;
                                    *under = [
                                        r + under[0] * inv,
                                        g + under[1] * inv,
                                        b + under[2] * inv,
                                        a + under[3] * inv,
                                    ];
                                }
                            }
                        }
                        continue;
                    }
                    let span = 2. * p.half;
                    let orig0 = p.origin[0];
                    let orig1 = p.origin[1];
                    let c0 = p.center[0];
                    let c1 = p.center[1];
                    let half = p.half;
                    let h_slice = &mut horizontal[left..right];
                    for (i, value) in h_slice.iter_mut().enumerate() {
                        let point = ((left + i) as f32 + 0.5 - ox) / dx;
                        *value = (orig0 + ((point - c0 + half) / span).clamp(0., 1.) * block) * dx + ox - 0.5;
                    }
                    let plain = p.flags & FLAG_PLAIN != 0;
                    let pa = p.alpha;
                    let pg = p.glow;
                    for y in top..bottom {
                        let point_y = (y as f32 + 0.5 - oy) / dy;
                        let sy = (orig1 + ((point_y - c1 + half) / span).clamp(0., 1.) * block) * dy + oy - 0.5;
                        let Some(row) = content.scatter_row(sy) else { continue };
                        let start = (y - y_start) * cols + left;
                        let dst = &mut sum[start..start + width];
                        if plain {
                            for (under, &x) in dst.iter_mut().zip(h_slice.iter()) {
                                let color = row.sample_rgba(x);
                                if color == CLEAR {
                                    continue;
                                }
                                let alpha = color[3];
                                let cr = color[0].min(alpha);
                                let cg = color[1].min(alpha);
                                let cb = color[2].min(alpha);
                                if alpha == 1. || *under == CLEAR {
                                    *under = [cr, cg, cb, alpha];
                                } else {
                                    let inv = 1. - alpha;
                                    *under = [
                                        cr + under[0] * inv,
                                        cg + under[1] * inv,
                                        cb + under[2] * inv,
                                        alpha + under[3] * inv,
                                    ];
                                }
                            }
                        } else {
                            for (under, &x) in dst.iter_mut().zip(h_slice.iter()) {
                                let color = row.sample_rgba(x);
                                let alpha = color[3];
                                let glow = pg * alpha;
                                let cr = (color[0] + glow).min(alpha) * pa;
                                let cg = (color[1] + glow).min(alpha) * pa;
                                let cb = (color[2] + glow).min(alpha) * pa;
                                let ca = alpha * pa;
                                let inv = 1. - ca;
                                *under = [
                                    cr + under[0] * inv,
                                    cg + under[1] * inv,
                                    cb + under[2] * inv,
                                    ca + under[3] * inv,
                                ];
                            }
                        }
                    }
                }
                for (pixel, color) in out_chunk.iter_mut().zip(sum.iter()) {
                    if color[3] == 0. {
                        continue;
                    }
                    let a = (color[3].max(0.).min(1.) * 255. + 0.5) as u8;
                    let r = ((color[0].max(0.).min(1.) * 255. + 0.5) as u8).min(a);
                    let g = ((color[1].max(0.).min(1.) * 255. + 0.5) as u8).min(a);
                    let b = ((color[2].max(0.).min(1.) * 255. + 0.5) as u8).min(a);
                    *pixel = [r, g, b, a];
                }
            },
        );
        out
    }

    fn glow(&self, content: &Content<'_>) -> Vec<u8> {
        #[derive(Clone, Copy)]
        struct RayTap {
            dx: isize,
            dy: isize,
            w00: f32,
            w10: f32,
            w01: f32,
            w11: f32,
        }
        let (light, radius, strength) = (premultiplied(self.arguments[0], WHITE), self.number(1, 6.).clamp(1., 24.), self.number(2, 0.8).clamp(0., 2.));
        let mut rays = Vec::with_capacity(RINGS * RAYS);
        let mut total = 0.;
        let mut min_dy = isize::MAX;
        let mut max_dy = isize::MIN;
        let mut min_dx = isize::MAX;
        let mut max_dx = isize::MIN;
        let mut rays_ok = radius.is_finite()
            && strength.is_finite()
            && strength >= 0.
            && light.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v));
        for ring in 1..=RINGS {
            let (reach, weight) = (radius * ring as f32 / RINGS as f32, 1. - (ring - 1) as f32 * 0.3);
            for ray in 0..RAYS {
                let (sin, cos) = ((ray as f32 + ring as f32 * 0.5) * TAU / RAYS as f32).sin_cos();
                let (x, y) = (cos * reach * content.density[0], sin * reach * content.density[1]);
                let (left, top) = (floor(x), floor(y));
                let (across, down) = (x - left, y - top);
                let w00 = (1. - across) * (1. - down) * weight;
                let w10 = across * (1. - down) * weight;
                let w01 = (1. - across) * down * weight;
                let w11 = across * down * weight;
                if !(x.is_finite()
                    && y.is_finite()
                    && x.abs() <= 4096.
                    && y.abs() <= 4096.
                    && w00.is_finite()
                    && w10.is_finite()
                    && w01.is_finite()
                    && w11.is_finite()
                    && w00 >= 0.
                    && w10 >= 0.
                    && w01 >= 0.
                    && w11 >= 0.
                    && w00 <= 1.
                    && w10 <= 1.
                    && w01 <= 1.
                    && w11 <= 1.)
                {
                    rays_ok = false;
                }
                let dx = left as isize;
                let dy = top as isize;
                if w00 != 0. || w01 != 0. {
                    min_dx = min_dx.min(dx);
                    max_dx = max_dx.max(dx);
                }
                if w10 != 0. || w11 != 0. {
                    min_dx = min_dx.min(dx + 1);
                    max_dx = max_dx.max(dx + 1);
                }
                if w00 != 0. || w10 != 0. {
                    min_dy = min_dy.min(dy);
                    max_dy = max_dy.max(dy);
                }
                if w01 != 0. || w11 != 0. {
                    min_dy = min_dy.min(dy + 1);
                    max_dy = max_dy.max(dy + 1);
                }
                rays.push(RayTap { dx, dy, w00, w10, w01, w11 });
                total += weight;
            }
        }
        if rays_ok && total.is_finite() && total > 0. && min_dx <= max_dx && min_dy <= max_dy {
            let is_zero_light = strength == 0. || (light[0] == 0. && light[1] == 0. && light[2] == 0. && light[3] == 0.);
            if is_zero_light {
                let mut out = vec![0u8; content.pixels.len() * 4];
                for (dst_p, &[r, g, b, a]) in out.as_chunks_mut::<4>().0.iter_mut().zip(content.pixels) {
                    *dst_p = [r.min(a), g.min(a), b.min(a), a];
                }
                return out;
            }
            if max_dx - min_dx <= 512 && max_dy - min_dy <= 512 {
                let mut raw_taps: Vec<(isize, isize, f32)> = Vec::with_capacity(RINGS * RAYS * 4);
                let mut raw_count = 0usize;
                for &ray in &rays {
                    for (dy, dx, w) in [
                        (ray.dy, ray.dx, ray.w00),
                        (ray.dy, ray.dx + 1, ray.w10),
                        (ray.dy + 1, ray.dx, ray.w01),
                        (ray.dy + 1, ray.dx + 1, ray.w11),
                    ] {
                        if w == 0. {
                            continue;
                        }
                        raw_count += 1;
                        raw_taps.push((dy, dx, w));
                    }
                }
                if !raw_taps.is_empty() {
                    let cols = content.columns;
                    let rows = content.rows;
                    let pad_l = (-min_dx).max(0) as usize;
                    let pad_r = max_dx.max(0) as usize;
                    let stride = cols.saturating_add(pad_l).saturating_add(pad_r);
                    let ring_h = (max_dy - min_dy + 1) as usize;
                    if stride <= cols.saturating_add(512) && ring_h.saturating_mul(stride) <= 2_000_000 {
                        raw_taps.sort_unstable_by_key(|&(dy, dx, _)| (dy, dx));
                        let mut merged: Vec<(isize, isize, f64)> = Vec::with_capacity(raw_taps.len());
                        for (dy, dx, w) in raw_taps {
                            if let Some(last) = merged.last_mut() && last.0 == dy && last.1 == dx {
                                last.2 += f64::from(w);
                            } else {
                                merged.push((dy, dx, f64::from(w)));
                            }
                        }
                        let pad_l_i = pad_l as isize;
                        let mut taps: Vec<(usize, f32)> = Vec::with_capacity(merged.len());
                        let mut row_groups: Vec<(isize, usize, usize)> = Vec::new();
                        let mut rel_pos = 0.0f64;
                        let mut rel_neg = 0.0f64;
                        let mut merged_count = 0usize;
                        let mut merged_ok = true;
                        for (dy, dx, w_f64) in merged {
                            let wm = w_f64 as f32;
                            if !wm.is_finite() || wm <= 0. {
                                merged_ok = false;
                                break;
                            }
                            let diff = w_f64 - f64::from(wm);
                            if diff > 0. {
                                rel_pos = rel_pos.max(diff / w_f64);
                            } else if diff < 0. {
                                rel_neg = rel_neg.max((-diff) / w_f64);
                            }
                            let rel_x = (pad_l_i + dx) as usize;
                            merged_count += 1;
                            if let Some(last_g) = row_groups.last_mut() && last_g.0 == dy {
                                taps.push((rel_x, wm));
                                last_g.2 = taps.len();
                            } else {
                                let start = taps.len();
                                taps.push((rel_x, wm));
                                row_groups.push((dy, start, start + 1));
                            }
                        }
                        if merged_ok && merged_count > 0 {
                        let u = f64::from(f32::EPSILON) * 0.5;
                        let m = raw_count as f64 + 1.0;
                        let k_cnt = merged_count as f64 + 1.0;
                        let gamma_m = (m * u) / (1.0 - m * u);
                        let gamma_k = (k_cnt * u) / (1.0 - k_cnt * u);
                        let ratio_lo = (1.0 - gamma_m) / ((1.0 + gamma_k) * (1.0 + rel_neg));
                        let ratio_hi = (1.0 + gamma_m) / ((1.0 - gamma_k) * (1.0 - rel_pos));
                        let k_f = f64::from(strength) * 1.5 / f64::from(total);
                        let s_lo = (k_f * ratio_lo * (1.0 - 2.0e-6)) as f32;
                        let s_hi = (k_f * ratio_hi * (1.0 + 2.0e-6)) as f32;
                        let e_pad = ((m + k_cnt) * f64::from(f32::MIN_POSITIVE) * k_f + 1.0e-5) as f32;
                        let sat_sq = if s_lo > 0. {
                            ((255.0 + f64::from(e_pad)) / f64::from(s_lo) * (1.0 + 1.0e-5)) as f32
                        } else {
                            f32::INFINITY
                        };
                        let rows_i = rows as isize;
                        let cols_i = cols as isize;
                        let ring_h_i = ring_h as isize;
                        let work = content.pixels.len().saturating_mul(merged_count.max(1));
                        let n_workers = par_workers(work, rows, 500_000, 1_500_000).min(10);
                        let band = if n_workers < 2 {
                            rows.max(1)
                        } else {
                            rows.div_ceil(n_workers).max(32)
                        };
                        let mut out = vec![0u8; content.pixels.len() * 4];
                        let dst = out.as_chunks_mut::<4>().0;
                        let ref_pixel = |y: usize, x: usize| -> f32 {
                            let yi = y as isize;
                            let xi = x as isize;
                            let mut sum = 0.0f32;
                            for &ray in &rays {
                                let y0 = yi + ray.dy;
                                if y0 >= 0 && y0 < rows_i {
                                    let row = &content.pixels[y0 as usize * cols..y0 as usize * cols + cols];
                                    if ray.w00 != 0. {
                                        let sx = xi + ray.dx;
                                        if sx >= 0 && sx < cols_i {
                                            sum += f32::from(row[sx as usize][3]) * ray.w00;
                                        }
                                    }
                                    if ray.w10 != 0. {
                                        let sx = xi + ray.dx + 1;
                                        if sx >= 0 && sx < cols_i {
                                            sum += f32::from(row[sx as usize][3]) * ray.w10;
                                        }
                                    }
                                }
                                let y1 = y0 + 1;
                                if y1 >= 0 && y1 < rows_i {
                                    let row = &content.pixels[y1 as usize * cols..y1 as usize * cols + cols];
                                    if ray.w01 != 0. {
                                        let sx = xi + ray.dx;
                                        if sx >= 0 && sx < cols_i {
                                            sum += f32::from(row[sx as usize][3]) * ray.w01;
                                        }
                                    }
                                    if ray.w11 != 0. {
                                        let sx = xi + ray.dx + 1;
                                        if sx >= 0 && sx < cols_i {
                                            sum += f32::from(row[sx as usize][3]) * ray.w11;
                                        }
                                    }
                                }
                            }
                            sum
                        };
                        struct Slab {
                            data: Vec<f32>,
                            row_y: Vec<isize>,
                            row_span: Vec<Option<(usize, usize)>>,
                            flat_taps: Vec<(usize, f32)>,
                            near: Vec<f32>,
                        }
                        let tap_cap = taps.len();
                        par_strips_with(
                            dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)).enumerate(),
                            n_workers,
                            || Slab {
                                data: vec![0.0f32; ring_h * stride],
                                row_y: vec![isize::MIN; ring_h],
                                row_span: vec![None; ring_h],
                                flat_taps: Vec::with_capacity(tap_cap),
                                near: vec![0.0f32; cols],
                            },
                            |slab: &mut Slab, (bi, (out_chunk, src_chunk))| {
                                let y0 = bi * band;
                                for (ly, (out_row, src_row)) in out_chunk
                                    .chunks_exact_mut(cols)
                                    .zip(src_chunk.chunks_exact(cols))
                                    .enumerate()
                                {
                                    let y = y0 + ly;
                                    let yi = y as isize;
                                    slab.flat_taps.clear();
                                    let mut span_lo = cols;
                                    let mut span_hi = 0usize;
                                    for &(dy, start, end) in &row_groups {
                                        let sy = yi + dy;
                                        if sy < 0 || sy >= rows_i {
                                            continue;
                                        }
                                        let slot = sy.rem_euclid(ring_h_i) as usize;
                                        if slab.row_y[slot] != sy {
                                            slab.row_y[slot] = sy;
                                            let srow = &content.pixels[sy as usize * cols..sy as usize * cols + cols];
                                            if let Some(first) = srow.iter().position(|p| p[3] != 0) {
                                                let last = srow.iter().rposition(|p| p[3] != 0).unwrap_or(first);
                                                let base = slot * stride + pad_l;
                                                slab.data[base..base + first].fill(0.);
                                                for (dst_a, p) in slab.data[base + first..base + last + 1]
                                                    .iter_mut()
                                                    .zip(&srow[first..=last])
                                                {
                                                    *dst_a = f32::from(p[3]);
                                                }
                                                slab.data[base + last + 1..base + cols].fill(0.);
                                                slab.row_span[slot] = Some((first, last));
                                            } else {
                                                slab.row_span[slot] = None;
                                            }
                                        }
                                        if let Some((first, last)) = slab.row_span[slot] {
                                            let row_off = slot * stride;
                                            for &(rel_x, wm) in &taps[start..end] {
                                                slab.flat_taps.push((row_off + rel_x, wm));
                                            }
                                            span_lo = span_lo.min(first);
                                            span_hi = span_hi.max(last);
                                        }
                                    }
                                    if slab.flat_taps.is_empty() {
                                        for (dst_p, &[r, g, b, a]) in out_row.iter_mut().zip(src_row) {
                                            *dst_p = [r.min(a), g.min(a), b.min(a), a];
                                        }
                                        continue;
                                    }
                                    let active_x0 = (span_lo as isize - max_dx).max(0) as usize;
                                    let active_x1 = ((span_hi as isize - min_dx + 1).max(0) as usize).min(cols);
                                    for (dst_p, &[r, g, b, a]) in out_row[..active_x0].iter_mut().zip(&src_row[..active_x0]) {
                                        *dst_p = [r.min(a), g.min(a), b.min(a), a];
                                    }
                                    for (dst_p, &[r, g, b, a]) in out_row[active_x1..].iter_mut().zip(&src_row[active_x1..]) {
                                        *dst_p = [r.min(a), g.min(a), b.min(a), a];
                                    }
                                    if active_x0 >= active_x1 {
                                        continue;
                                    }
                                    let data = &slab.data;
                                    let flat = &slab.flat_taps;
                                    let mut cur = active_x0;
                                    while cur < active_x1 {
                                        let mut rx0 = cur;
                                        while rx0 < active_x1 && src_row[rx0][3] == 255 {
                                            rx0 += 1;
                                        }
                                        if rx0 > cur {
                                            out_row[cur..rx0].copy_from_slice(&src_row[cur..rx0]);
                                        }
                                        if rx0 >= active_x1 {
                                            break;
                                        }
                                        let mut rx1 = rx0 + 1;
                                        let mut op_run = 0usize;
                                        while rx1 < active_x1 {
                                            if src_row[rx1][3] == 255 {
                                                op_run += 1;
                                                if op_run == 16 {
                                                    rx1 -= 15;
                                                    break;
                                                }
                                            } else {
                                                op_run = 0;
                                            }
                                            rx1 += 1;
                                        }
                                        let rlen = rx1 - rx0;
                                        let near_s = &mut slab.near[..rlen];
                                        near_s.fill(0.);
                                        let mut it8 = flat.chunks_exact(8);
                                        for chunk in &mut it8 {
                                            let (o0, w0) = chunk[0];
                                            let (o1, w1) = chunk[1];
                                            let (o2, w2) = chunk[2];
                                            let (o3, w3) = chunk[3];
                                            let (o4, w4) = chunk[4];
                                            let (o5, w5) = chunk[5];
                                            let (o6, w6) = chunk[6];
                                            let (o7, w7) = chunk[7];
                                            let s0 = &data[o0 + rx0..o0 + rx1];
                                            let s1 = &data[o1 + rx0..o1 + rx1];
                                            let s2 = &data[o2 + rx0..o2 + rx1];
                                            let s3 = &data[o3 + rx0..o3 + rx1];
                                            let s4 = &data[o4 + rx0..o4 + rx1];
                                            let s5 = &data[o5 + rx0..o5 + rx1];
                                            let s6 = &data[o6 + rx0..o6 + rx1];
                                            let s7 = &data[o7 + rx0..o7 + rx1];
                                            for (sum, (((&v0, &v1), (&v2, &v3)), ((&v4, &v5), (&v6, &v7)))) in near_s
                                                .iter_mut()
                                                .zip(
                                                    s0.iter()
                                                        .zip(s1)
                                                        .zip(s2.iter().zip(s3))
                                                        .zip(s4.iter().zip(s5).zip(s6.iter().zip(s7))),
                                                )
                                            {
                                                let a = (v0 * w0 + v1 * w1) + (v2 * w2 + v3 * w3);
                                                let b = (v4 * w4 + v5 * w5) + (v6 * w6 + v7 * w7);
                                                *sum += a + b;
                                            }
                                        }
                                        let mut it4 = it8.remainder().chunks_exact(4);
                                        for chunk in &mut it4 {
                                            let (o0, w0) = chunk[0];
                                            let (o1, w1) = chunk[1];
                                            let (o2, w2) = chunk[2];
                                            let (o3, w3) = chunk[3];
                                            let s0 = &data[o0 + rx0..o0 + rx1];
                                            let s1 = &data[o1 + rx0..o1 + rx1];
                                            let s2 = &data[o2 + rx0..o2 + rx1];
                                            let s3 = &data[o3 + rx0..o3 + rx1];
                                            for (sum, ((&v0, &v1), (&v2, &v3))) in near_s
                                                .iter_mut()
                                                .zip(s0.iter().zip(s1).zip(s2.iter().zip(s3)))
                                            {
                                                *sum += (v0 * w0 + v1 * w1) + (v2 * w2 + v3 * w3);
                                            }
                                        }
                                        for &(o, w) in it4.remainder() {
                                            let s = &data[o + rx0..o + rx1];
                                            for (sum, &v) in near_s.iter_mut().zip(s) {
                                                *sum += v * w;
                                            }
                                        }
                                        let out_run = &mut out_row[rx0..rx1];
                                        let src_run = &src_row[rx0..rx1];
                                        for (i, (dst_p, (pixel, &sq))) in
                                            out_run.iter_mut().zip(src_run.iter().zip(near_s.iter())).enumerate()
                                        {
                                            let [rb, gb, bb, ab] = *pixel;
                                            if ab == 255 || sq == 0. {
                                                *dst_p = [rb.min(ab), gb.min(ab), bb.min(ab), ab];
                                                continue;
                                            }
                                            let oma = 1. - U8_NORM[usize::from(ab)];
                                            if sq >= sat_sq {
                                                let halo = 255. * oma;
                                                let r = (f32::from(rb) + light[0] * halo + 0.5) as u8;
                                                let g = (f32::from(gb) + light[1] * halo + 0.5) as u8;
                                                let b = (f32::from(bb) + light[2] * halo + 0.5) as u8;
                                                let a = (f32::from(ab) + light[3] * halo + 0.5) as u8;
                                                *dst_p = [r.min(a), g.min(a), b.min(a), a];
                                                continue;
                                            }
                                            let h0_lo = (sq * s_lo - e_pad).max(0.).min(255.);
                                            let h0_hi = (sq * s_hi + e_pad).min(255.);
                                            let halo_lo = h0_lo * oma;
                                            let halo_hi = h0_hi * oma;
                                            let pr = f32::from(rb);
                                            let pg = f32::from(gb);
                                            let pb = f32::from(bb);
                                            let pa = f32::from(ab);
                                            let ri = (pr + light[0] * halo_lo + 0.5) as u8;
                                            let gi = (pg + light[1] * halo_lo + 0.5) as u8;
                                            let bi = (pb + light[2] * halo_lo + 0.5) as u8;
                                            let ai = (pa + light[3] * halo_lo + 0.5) as u8;
                                            if ri == (pr + light[0] * halo_hi + 0.5) as u8
                                                && gi == (pg + light[1] * halo_hi + 0.5) as u8
                                                && bi == (pb + light[2] * halo_hi + 0.5) as u8
                                                && ai == (pa + light[3] * halo_hi + 0.5) as u8
                                            {
                                                *dst_p = [ri.min(ai), gi.min(ai), bi.min(ai), ai];
                                            } else {
                                                let n = ref_pixel(y, rx0 + i);
                                                let halo = (n / total * strength * 1.5).min(255.) * oma;
                                                let r = (pr + light[0] * halo + 0.5) as u8;
                                                let g = (pg + light[1] * halo + 0.5) as u8;
                                                let b = (pb + light[2] * halo + 0.5) as u8;
                                                let a = (pa + light[3] * halo + 0.5) as u8;
                                                *dst_p = [r.min(a), g.min(a), b.min(a), a];
                                            }
                                        }
                                        cur = rx1;
                                    }
                                }
                            },
                        );
                        return out;
                        }
                    }
                }
            }
        }
        let cols = content.columns;
        let rows = content.rows;
        let mut spans: Vec<Option<(isize, usize, usize)>> = Vec::with_capacity(rows);
        let mut total_alpha_len = 0usize;
        let mut min_y = rows;
        let mut max_y = 0usize;
        for (y, row) in content.pixels.chunks_exact(cols).enumerate() {
            if let Some(first) = row.iter().position(|p| p[3] != 0) {
                let last = row.iter().rposition(|p| p[3] != 0).unwrap_or(first);
                let len = last - first + 1;
                spans.push(Some((first as isize, total_alpha_len, len)));
                total_alpha_len += len;
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            } else {
                spans.push(None);
            }
        }
        let mut out = vec![0u8; content.pixels.len() * 4];
        if total_alpha_len == 0 {
            return out;
        }
        let mut alphas = Vec::with_capacity(total_alpha_len);
        for (row, span) in content.pixels.chunks_exact(cols).zip(&spans) {
            if let Some((first, _, len)) = *span {
                let start = first as usize;
                alphas.extend(row[start..start + len].iter().map(|p| f32::from(p[3])));
            }
        }
        let active_y0 = (min_y as isize - max_dy).max(0) as usize;
        let active_y1 = ((max_y as isize - min_dy + 1).max(0) as usize).min(rows);
        let active_rows = active_y1.saturating_sub(active_y0);
        let avg_span = total_alpha_len / (max_y - min_y + 1).max(1);
        let work = active_rows.saturating_mul(avg_span.max(1)).saturating_mul(RINGS * RAYS * 4);
        let n_workers = par_workers(work, active_rows, 500_000, 1_000_000).min(10);
        let band = strip_rows(rows, n_workers);
        let dst = out.as_chunks_mut::<4>().0;
        let apply_one = |near: &mut [f32], dx: isize, w: f32, first: isize, source: &[f32]| -> bool {
            if w == 0. {
                return false;
            }
            let offset = first - dx;
            let Some(target) = near.get_mut(offset.max(0) as usize..) else { return false };
            let Some(src) = source.get((-offset).max(0) as usize..) else { return false };
            if target.is_empty() || src.is_empty() {
                return false;
            }
            for (sum, &alpha) in target.iter_mut().zip(src) {
                *sum += alpha * w;
            }
            true
        };
        let apply_pair = |near: &mut [f32], dx: isize, w0: f32, w1: f32, first: isize, source: &[f32]| -> bool {
            if w0 == 0. {
                return apply_one(near, dx + 1, w1, first, source);
            }
            if w1 == 0. {
                return apply_one(near, dx, w0, first, source);
            }
            let len = source.len();
            let off0 = first - dx;
            let off1 = off0 - 1;
            let s0_lo = (-off0).max(0) as usize;
            let s1_lo = (-off1).max(0) as usize;
            let t0_lo = off0.max(0) as usize;
            let t1_lo = off1.max(0) as usize;
            let n0 = cols.saturating_sub(t0_lo).min(len.saturating_sub(s0_lo));
            let n1 = cols.saturating_sub(t1_lo).min(len.saturating_sub(s1_lo));
            if n0 == 0 && n1 == 0 {
                return false;
            }
            let t0_hi = t0_lo + n0;
            let t1_hi = t1_lo + n1;
            let c_lo = t0_lo.max(t1_lo);
            let c_hi = t0_hi.min(t1_hi);
            if t1_lo < c_lo && t1_lo < t1_hi {
                near[t1_lo] += source[s1_lo] * w1;
            }
            if c_lo < c_hi {
                let count = c_hi - c_lo;
                let s0 = &source[s0_lo + (c_lo - t0_lo)..s0_lo + (c_lo - t0_lo) + count];
                let s1 = &source[s1_lo + (c_lo - t1_lo)..s1_lo + (c_lo - t1_lo) + count];
                for ((sum, &a0), &a1) in near[c_lo..c_hi].iter_mut().zip(s0).zip(s1) {
                    *sum += a0 * w0;
                    *sum += a1 * w1;
                }
            }
            if c_hi < t0_hi {
                let idx = t0_hi - 1;
                near[idx] += source[s0_lo + (idx - t0_lo)] * w0;
            }
            true
        };
        par_strips_with(
            dst.chunks_mut(band * cols).zip(content.pixels.chunks(band * cols)).enumerate(),
            n_workers,
            || vec![0.0f32; cols],
            |near, (bi, (out_chunk, src_chunk))| {
                let y0 = bi * band;
                for (ly, (out_row, src_row)) in out_chunk
                    .chunks_exact_mut(cols)
                    .zip(src_chunk.chunks_exact(cols))
                    .enumerate()
                {
                    let y = y0 + ly;
                    if y < active_y0 || y >= active_y1 {
                        for (dst_p, &[r, g, b, a]) in out_row.iter_mut().zip(src_row) {
                            *dst_p = [r.min(a), g.min(a), b.min(a), a];
                        }
                        continue;
                    }
                    near.fill(0.);
                    let mut touched = false;
                    for &ray in &rays {
                        let s0 = y.checked_add_signed(ray.dy).filter(|f| *f < rows).and_then(|f| spans[f]);
                        let s1 = y.checked_add_signed(ray.dy + 1).filter(|f| *f < rows).and_then(|f| spans[f]);
                        if let (Some((f0, off0, len0)), Some((f1, off1, len1))) = (s0, s1)
                            && f0 == f1
                            && len0 == len1
                            && ray.w00 != 0.
                            && ray.w10 != 0.
                            && ray.w01 != 0.
                            && ray.w11 != 0.
                        {
                            let r0 = &alphas[off0..off0 + len0];
                            let r1 = &alphas[off1..off1 + len1];
                            let o0 = f0 - ray.dx;
                            let o1 = o0 - 1;
                            let s0_lo = (-o0).max(0) as usize;
                            let s1_lo = (-o1).max(0) as usize;
                            let t0_lo = o0.max(0) as usize;
                            let t1_lo = o1.max(0) as usize;
                            let n0 = cols.saturating_sub(t0_lo).min(len0.saturating_sub(s0_lo));
                            let n1 = cols.saturating_sub(t1_lo).min(len0.saturating_sub(s1_lo));
                            if n0 > 0 || n1 > 0 {
                                touched = true;
                                let t0_hi = t0_lo + n0;
                                let t1_hi = t1_lo + n1;
                                let c_lo = t0_lo.max(t1_lo);
                                let c_hi = t0_hi.min(t1_hi);
                                if t1_lo < c_lo && t1_lo < t1_hi {
                                    near[t1_lo] += r0[s1_lo] * ray.w10;
                                    near[t1_lo] += r1[s1_lo] * ray.w11;
                                }
                                if c_lo < c_hi {
                                    let cnt = c_hi - c_lo;
                                    let b0 = s0_lo + (c_lo - t0_lo);
                                    let b1 = s1_lo + (c_lo - t1_lo);
                                    let a00 = &r0[b0..b0 + cnt];
                                    let a10 = &r0[b1..b1 + cnt];
                                    let a01 = &r1[b0..b0 + cnt];
                                    let a11 = &r1[b1..b1 + cnt];
                                    for ((((sum, &v00), &v10), &v01), &v11) in
                                        near[c_lo..c_hi].iter_mut().zip(a00).zip(a10).zip(a01).zip(a11)
                                    {
                                        *sum += v00 * ray.w00;
                                        *sum += v10 * ray.w10;
                                        *sum += v01 * ray.w01;
                                        *sum += v11 * ray.w11;
                                    }
                                }
                                if c_hi < t0_hi {
                                    let idx = t0_hi - 1;
                                    let si = s0_lo + (idx - t0_lo);
                                    near[idx] += r0[si] * ray.w00;
                                    near[idx] += r1[si] * ray.w01;
                                }
                            }
                            continue;
                        }
                        if let Some((f0, off0, len0)) = s0 {
                            touched |= apply_pair(near, ray.dx, ray.w00, ray.w10, f0, &alphas[off0..off0 + len0]);
                        }
                        if let Some((f1, off1, len1)) = s1 {
                            touched |= apply_pair(near, ray.dx, ray.w01, ray.w11, f1, &alphas[off1..off1 + len1]);
                        }
                    }
                    if !touched {
                        for (dst_p, &[r, g, b, a]) in out_row.iter_mut().zip(src_row) {
                            *dst_p = [r.min(a), g.min(a), b.min(a), a];
                        }
                        continue;
                    }
                    for (dst_p, (pixel, &n)) in out_row.iter_mut().zip(src_row.iter().zip(near.iter())) {
                        let halo = (n / total * strength * 1.5).min(255.) * (1. - f32::from(pixel[3]) / 255.);
                        let r = (f32::from(pixel[0]) + light[0] * halo + 0.5) as u8;
                        let g = (f32::from(pixel[1]) + light[1] * halo + 0.5) as u8;
                        let b = (f32::from(pixel[2]) + light[2] * halo + 0.5) as u8;
                        let a = (f32::from(pixel[3]) + light[3] * halo + 0.5) as u8;
                        *dst_p = [r.min(a), g.min(a), b.min(a), a];
                    }
                }
            },
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [200, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 200, 255];
    const EMPTY: [u8; 4] = [0; 4];

    fn arguments(given: &[[f32; 4]]) -> Arguments {
        from_fn(|i| given.get(i).copied().unwrap_or_default())
    }

    fn draw(kind: Builtin, time: f32, given: &[[f32; 4]], starts: &[f32], side: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Vec<[u8; 4]> {
        let pixels: Vec<_> = (0..side * side).map(|i| pixel(i % side, i / side)).collect();
        let content = Content { pixels: &pixels, columns: side, rows: side, origin: [0.; 2], density: [1.; 2] };
        let shade = BuiltinShade { kind, time, size: [side as f32; 2], arguments: arguments(given), starts, columns: starts.len(), passes: &[] };
        shade.draw(&content).unwrap().as_chunks::<4>().0.to_vec()
    }

    #[test]
    fn a_glow_is_the_same_wherever_its_view_stands() {
        let glow = |side: usize, x: usize, y: usize| {
            let block = |column: usize, row: usize| {
                let (column, row) = (column.wrapping_sub(x), row.wrapping_sub(y));
                if column < 6 && row < 4 && column != row { RED } else { EMPTY }
            };
            draw(Builtin::Glow, 0., &[[1.; 4], [8., 0., 0., 0.]], &[], side, block)
        };
        let middle = glow(48, 20, 22);
        assert!(middle[22 * 48 + 14][3] > 0 && middle[22 * 48 + 20][3] > 0);
        for (side, x, y) in [(48, 0, 0), (48, 42, 44), (48, 3, 40), (12, 0, 5), (12, 6, 8), (7, 1, 3)] {
            let moved = glow(side, x, y);
            for row in 0..side {
                for column in 0..side {
                    let from = (row + 22).checked_sub(y).zip((column + 20).checked_sub(x)).filter(|(row, column)| *row < 48 && *column < 48);
                    let expected = from.map_or(EMPTY, |(row, column)| middle[row * 48 + column]);
                    assert_eq!(moved[row * side + column], expected, "{side} {x} {y} {column} {row}");
                }
            }
        }
    }

    #[test]
    fn color_effects_keep_the_coverage() {
        let half = |_, _| [100, 0, 0, 128];
        assert_eq!(draw(Builtin::Grayscale, 0., &[[1., 0., 0., 0.]], &[], 2, half), [[21, 21, 21, 128]; 4]);
        assert_eq!(draw(Builtin::Grayscale, 0., &[], &[], 2, half), [[100, 0, 0, 128]; 4]);
        assert_eq!(draw(Builtin::Tint, 0., &[[0., 0., 1., 1.]], &[], 2, half), [[0, 0, 128, 128]; 4]);
        assert_eq!(draw(Builtin::Tint, 0., &[[0., 0., 1., 1.], [0.5, 0., 0., 0.]], &[], 2, half), [[50, 0, 64, 128]; 4]);
        for pixel in draw(Builtin::Noise, 0.3, &[[1., 0., 0., 0.]], &[], 16, half) {
            assert!(pixel[3] == 128 && pixel[..3].iter().all(|v| *v <= 128), "{pixel:?}");
        }
        assert_eq!(draw(Builtin::Noise, 0.3, &[], &[], 8, |_, _| EMPTY), [EMPTY; 64]);
    }

    #[test]
    fn a_shimmer_crosses_the_view_and_leaves_it() {
        let bright = |time: f32| {
            let row = draw(Builtin::Shimmer, time, &[[0.; 4], [0.2, 0., 0., 0.], [1., 0., 0., 0.]], &[], 40, |_, _| RED);
            (0..40).filter(|x| row[*x][1] > 60).collect::<Vec<_>>()
        };
        let (early, late) = (bright(0.4), bright(0.7));
        assert!(!early.is_empty() && !late.is_empty() && early[0] < late[0], "{early:?} {late:?}");
        assert!(bright(0.).is_empty());
        assert_eq!(bright(0.4), bright(5.4));
    }

    #[test]
    fn a_wave_moves_rows_and_shows_nothing_outside_the_content() {
        let given = [[4., 0., 0., 0.], [1e6, 0., 0., 0.], [1., 0., 0., 0.]];
        let row = |_, y| if y == 10 { RED } else { EMPTY };
        let shown = draw(Builtin::Wave, TAU / 4., &given, &[], 20, row);
        assert_eq!((shown[6 * 20 + 5], shown[10 * 20 + 5]), (RED, EMPTY));
        let full = draw(Builtin::Wave, TAU / 4., &given, &[], 20, |_, _| RED);
        assert_eq!((full[15 * 20 + 5], full[17 * 20 + 5]), (RED, EMPTY));
    }

    #[test]
    fn wave_columns_match_per_pixel_sampling() {
        let mut rng = 43u32;
        for (columns, rows) in [(1, 1), (1, 2), (3, 5), (8, 8), (12, 17), (63, 2), (64, 3), (65, 2), (1024, 1), (16, 16), (1, 300), (127, 51)] {
            let pixels: Vec<_> = (0..columns * rows).map(|_| {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                let [r, g, b, a] = rng.to_le_bytes();
                [r.min(a), g.min(a), b.min(a), a]
            }).collect();
            for density in [[0.75, 1.25], [1., 1.], [2., 2.], [0.03125, 9.25]] {
                for origin in [[0., 0.], [0.3, -1.7], [73.25, -8.5]] {
                    let content = Content { pixels: &pixels, columns, rows, origin, density };
                    for (height, length, speed, time) in [(4., 40., 2., 0.3), (13., 19., 1.5, 0.8), (-4., -40., -2., 1.5), (1e-38, 1e-38, 1e-38, 1e-38), (1e6, 1e6, 1e6, 1e6)] {
                        let given = [[height, 0., 0., 0.], [length, 0., 0., 0.], [speed, 0., 0., 0.]];
                        let shade = BuiltinShade { kind: Builtin::Wave, time, size: [columns as f32, rows as f32], arguments: arguments(&given), starts: &[], columns: 0, passes: &[] };
                        let expected = content.each(|[x, y], _| content.sample([x, y + (x / length * TAU + time * speed).sin() * height]));
                        assert_eq!(shade.draw(&content).unwrap(), expected);
                    }
                }
            }
        }
    }

    #[test]
    fn shimmer_matches_the_light_of_every_pixel() {
        let mut rng = 47u32;
        for (columns, rows) in [(1, 1), (15, 2), (16, 2), (17, 3), (31, 2), (32, 2), (33, 3), (127, 9), (400, 5)] {
            let pixels: Vec<_> = (0..columns * rows).map(|_| {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                rng.to_le_bytes()
            }).collect();
            for (density, origin) in [([1., 1.], [0., 0.]), ([2., 2.], [0.3, -1.7]), ([0.75, 1.25], [73.25, -8.5])] {
                let content = Content { pixels: &pixels, columns, rows, origin, density };
                let size = [columns as f32 / density[0], rows as f32 / density[1]];
                for (light, width, period) in [([1., 1., 1., 0.3], 0.35, 2.), ([1., 0.4, 0., 1.], 0.02, 1.6), ([0.2, 0.9, 1., 0.7], 3., 0.7), ([1., 1., 1., 1.], -0.2, 1.)] {
                    for step in 0..24 {
                        let time = step as f32 * 0.09;
                        let given = [light, [width, 0., 0., 0.], [period, 0., 0., 0.]];
                        let shade = BuiltinShade { kind: Builtin::Shimmer, time, size, arguments: arguments(&given), starts: &[], columns: 0, passes: &[] };
                        let (ink, width, period) = (premultiplied(shade.arguments[0], WHITE), shade.number(1, 0.35), shade.number(2, 1.6));
                        let span = (size[0] + size[1] * 0.3).max(1.);
                        let turn = time / period;
                        let band = (turn - turn.floor()) * (1. + 2. * width) - width;
                        let expected = content.each(|[x, y], color| {
                            let far = (((x + y * 0.3) / span - band).abs() / width).clamp(0., 1.);
                            let share = (1. - far * far * (3. - 2. * far)) * 0.6 * color[3];
                            lit(color, |i| ink[i] * share)
                        });
                        assert_eq!(shade.draw(&content).unwrap(), expected, "{columns}x{rows}, {density:?}, {width}, {time}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_ripple_starts_at_its_origin_and_repeats() {
        let given = [[5.5, 5.5, 1., 0.], [3., 0., 0., 0.], [15., 0., 0., 0.], [1., 0., 0., 0.], [100., 0., 0., 0.], [1., 0., 0., 0.]];
        let shown = |time: f32| draw(Builtin::Ripple, time, &given, &[], 40, |_, _| RED);
        assert_eq!(shown(0.), vec![RED; 1600]);
        let early = shown(0.1);
        assert!(early[5 * 40 + 5][1] > 30);
        assert_eq!(early[5 * 40 + 35], RED);
        assert_eq!(early, shown(1.1).iter().zip(&early).map(|(a, b)| if (0..4).all(|i| a[i].abs_diff(b[i]) <= 1) { *b } else { *a }).collect::<Vec<_>>());
    }

    #[test]
    fn blocks_show_the_content_at_their_centre() {
        let halves = |x, _| if x < 2 { RED } else { BLUE };
        let shown = draw(Builtin::Pixellate, 0., &[[4., 0., 0., 0.]], &[], 8, halves);
        assert_eq!(shown[0], [100, 0, 100, 255]);
        assert!(shown.iter().enumerate().all(|(i, pixel)| *pixel == if i % 8 < 4 { shown[0] } else { BLUE }));
    }

    #[test]
    fn pixellate_spans_match_per_pixel_sampling() {
        let mut rng = 43u32;
        for (columns, rows) in [(1, 1), (1, 300), (3, 5), (4, 4), (7, 9), (12, 17), (63, 2), (64, 3), (65, 8), (1024, 1), (16, 16), (127, 51)] {
            let pixels: Vec<_> = (0..columns * rows).map(|_| {
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                let [r, g, b, a] = rng.to_le_bytes();
                [r.min(a), g.min(a), b.min(a), a]
            }).collect();
            for density in [[0.75, 1.25], [1., 1.], [2., 2.], [0.03125, 9.25], [f32::MIN_POSITIVE, 2.], [f32::MAX, f32::MAX]] {
                for origin in [[0., 0.], [0.3, -1.7], [73.25, -8.5], [f32::MAX, -f32::MAX]] {
                    let content = Content { pixels: &pixels, columns, rows, origin, density };
                    for given in [0., 0.25, 1., 2., 3., 6., 7.25, 64., -7., f32::MIN_POSITIVE, f32::MAX, f32::INFINITY, f32::NAN] {
                        let shade = BuiltinShade { kind: Builtin::Pixellate, time: 0., size: [columns as f32, rows as f32], arguments: arguments(&[[given, 0., 0., 0.]]), starts: &[], columns: 0, passes: &[] };
                        let cell = shade.number(0, 6.);
                        let expected = content.each(|position, _| content.sample(position.map(|v| (floor(v / cell) + 0.5) * cell)));
                        assert_eq!(shade.draw(&content).unwrap(), expected, "{columns}x{rows}, {origin:?}, {density:?}, {given}");
                    }
                }
            }
        }
    }

    #[test]
    fn pixellate_preserves_following_blur_passes() {
        let (columns, rows) = (32, 24);
        let pixels: Vec<_> = (0..columns * rows).map(|i| {
            let a = (i * 13 + 19) as u8;
            [(i as u8).min(a), ((i * 3) as u8).min(a), ((i * 7) as u8).min(a), a]
        }).collect();
        let content = Content { pixels: &pixels, columns, rows, origin: [0.3, -1.7], density: [1., 2.] };
        let size = [32., 12.];
        let reference = content.each(|position, _| content.sample(position.map(|v| (floor(v / 6.) + 0.5) * 6.)));
        for given in [&[1.2, 0.8, 0., 0., 0., 0., 0.][..], &[2., 1., 3., 0., 0., 0., 0., 1., 2., 4., 1., 1., 20., 8.][..]] {
            let shade = BuiltinShade { kind: Builtin::Pixellate, time: 0., size, arguments: arguments(&[[6., 0., 0., 0.]]), starts: &[], columns: 0, passes: given };
            let expected = passes::draw(reference.as_chunks().0, columns, content.origin, content.density, size, &passes::read(given));
            assert_eq!(shade.draw(&content).unwrap(), expected);
        }
    }

    #[test]
    fn a_mosaic_keeps_the_shape_of_rectangular_cells_as_it_sharpens() {
        let pixels: Vec<_> = (0..16).flat_map(|y| (0..48).map(move |x| [4 * x + 2, 8 * y + 4, 0, 255])).collect();
        let content = Content { pixels: &pixels, columns: 48, rows: 16, origin: [0., 0.], density: [1., 1.] };
        let args = arguments(&[[4., 2., 0., 0.], [0.1, 0., 0., 0.]]);
        for (time, width, height) in [(0.05, 6, 4), (0.15, 3, 2), (0.25, 1, 1)] {
            let shade = BuiltinShade { kind: Builtin::Mosaic, time, size: [48., 16.], arguments: args, starts: &[], columns: 0, passes: &[] };
            let shown = shade.draw(&content).unwrap();
            assert_eq!(shown.len(), 48 * 16 * 4);
            for (i, pixel) in shown.chunks_exact(4).enumerate() {
                let x = (i % 48) as u8 / width * width;
                let y = (i / 48) as u8 / height * height;
                assert_eq!(pixel, [4 * x + 2 * width, 8 * y + 4 * height, 0, 255], "stage {time}, pixel {i}");
            }
        }
    }

    #[test]
    fn a_mosaic_reveals_each_cell_from_its_own_start() {
        let given = [[2., 1., 0., 0.], [1., 0., 0., 0.]];
        let stripes = |x, _| if x % 4 < 2 { RED } else { BLUE };
        let shown = |time: f32| draw(Builtin::Mosaic, time, &given, &[0., 5.], 16, stripes);
        let first = shown(0.5);
        assert!(first[..4].iter().all(|pixel| *pixel == first[0]) && first[0] != RED);
        assert_eq!(first[8..16], [EMPTY; 8]);
        let sharp = shown(2.);
        assert_eq!((sharp[0], sharp[2], sharp[12]), (RED, BLUE, EMPTY));
        assert_eq!(shown(7.)[8..12], [RED, RED, BLUE, BLUE]);
    }

    fn scatter(time: f32, given: &[[f32; 4]], side: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Vec<[u8; 4]> {
        let block = given.first().map_or(2., |first| first[0]);
        let cells = (side as f32 / block).ceil();
        draw(Builtin::Scatter, time, given, &[cells, cells, block], side, pixel)
    }

    #[test]
    fn an_opaque_scatter_that_has_not_started_is_drawn_without_its_blocks() {
        let given = [[2., 0., 480000., 0.], [0.38, 0.16, 0.18, 9.], [-1., 0., 0., 0.], [125., 0.35, -0.3, -0.45], [-1500., -870., 0.8, 3.9], [0.32, 0.6, 0.3, 0.], [1.5, 0.25, 0.22, 0.35], [0.96, 0.09, 0., 0.]];
        for (columns, rows) in [(61, 47), (64, 33), (97, 50), (1, 1)] {
            let pixels: Vec<_> = (0..columns * rows).map(|i| [(i % 251) as u8, (i * 7 % 241) as u8, (i * 13 % 239) as u8, 255]).collect();
            for density in [1., 1.25, 1.5, 1.75, 2., 2.5, 3.] {
                let content = Content { pixels: &pixels, columns, rows, origin: [0.; 2], density: [density; 2] };
                let size = [columns as f32 / density, rows as f32 / density];
                for block in [1., 2., 2.5, 3., 4., 5., 6., 8.] {
                    let starts = [(size[0] / block).ceil(), (size[1] / block).ceil(), block];
                    let shade = BuiltinShade { kind: Builtin::Scatter, size, time: 0., arguments: arguments(&given), starts: &starts, columns: 0, passes: &[] };
                    assert!(shade.scatter_at_rest(&content) == Some(shade.scatter_pieces(&content)), "{columns}x{rows}, density {density}, block {block}");
                }
            }
        }
    }

    #[test]
    fn a_scatter_holds_the_content_before_the_front_reaches_it() {
        let given = [[4., 1., 0., 0.], [1., 0., 0., 0.], [1., 0., 0., 0.], [0.; 4], [0.; 4], [0.1, 0.1, 0., 0.]];
        let halves = |x, _| if x < 16 { RED } else { BLUE };
        assert_eq!(scatter(0., &given, 32, halves), (0..32 * 32).map(|i| halves(i % 32, 0)).collect::<Vec<_>>());
        let early = scatter(0.3, &given, 32, halves);
        assert!(early[..8].iter().all(|pixel| *pixel == EMPTY), "{:?}", &early[..8]);
        assert!(early[24..32].iter().all(|pixel| *pixel == BLUE));
        assert!(scatter(2., &given, 32, halves).iter().all(|pixel| *pixel == EMPTY));
    }

    #[test]
    fn scattered_blocks_fly_with_the_wind_and_fade() {
        let given = [[4., 1., 0., 0.], [0.; 4], [1., 0., 0., 0.], [0.; 4], [0., -40., 0., 0.], [1., 1., 0.2, 0.]];
        let dot = |x: usize, y: usize| if (12..16).contains(&x) && (16..20).contains(&y) { RED } else { EMPTY };
        let shown = scatter(0.5, &given, 32, dot);
        let ink: Vec<_> = (0..32 * 32).filter(|i| shown[*i][3] > 0).collect();
        assert!(!ink.is_empty() && ink.iter().all(|i| i / 32 >= 11 && i / 32 < 15), "{ink:?}");
        assert!(ink.iter().all(|i| shown[*i][3] < 255 && shown[*i][0] <= shown[*i][3]));
    }

    #[test]
    fn a_radial_scatter_leaves_the_centre_first() {
        let given = [[4., 1., 0., 0.], [1., 0., 0., 0.], [16., 16., 1., 0.], [0.; 4], [0.; 4], [0.1, 0.1, 0., 0.]];
        let shown = scatter(0.3, &given, 32, |_, _| RED);
        assert_eq!((shown[16 * 32 + 16], shown[0]), (EMPTY, RED));
    }

    fn scatter_block_by_block(shade: &BuiltinShade<'_>, content: &Content<'_>) -> Vec<u8> {
        let &[columns, rows, block, ..] = shade.starts else { return Vec::new() };
        let scatter = Scatter::new(shade, [columns as u32, rows as u32], block, shade.arguments[0][1] as u32);
        let mut sum = vec![CLEAR; content.pixels.len()];
        for index in 0..columns as u32 * rows as u32 {
            let origin = [(index % columns as u32) as f32 * block, (index / columns as u32) as f32 * block];
            let empty = [[0.5, 0.5], [0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]].iter().all(|at| content.sample([origin[0] + at[0] * block, origin[1] + at[1] * block])[3] <= 0.);
            let Some(piece) = scatter.piece(index, origin).filter(|piece| !empty && piece.scale > 0. && piece.alpha > 0.) else { continue };
            let half = block * piece.scale * 0.5;
            let span = |axis: usize, most: usize| {
                let edge = |v: f32| ((v * content.density[axis] + content.origin[axis]).round().max(0.) as usize).min(most);
                let from = edge(piece.center[axis] - half);
                from..edge(piece.center[axis] + half).max(from + 1).min(most)
            };
            for y in span(1, content.rows) {
                for x in span(0, content.columns) {
                    let color = content.sample(from_fn(|i| {
                        let point = ([x, y][i] as f32 + 0.5 - content.origin[i]) / content.density[i];
                        origin[i] + ((point - piece.center[i] + half) / (2. * half)).clamp(0., 1.) * block
                    }));
                    let (alpha, under) = (color[3] * piece.alpha, &mut sum[y * content.columns + x]);
                    *under = from_fn(|i| if i < 3 { (color[i] + piece.glow * color[3]).min(color[3]) * piece.alpha } else { alpha } + under[i] * (1. - alpha));
                }
            }
        }
        sum.iter().flat_map(|color| {
            let [r, g, b, a] = color.map(|v| (v.clamp(0., 1.) * 255. + 0.5) as u8);
            [r.min(a), g.min(a), b.min(a), a]
        }).collect()
    }

    #[test]
    fn a_scatter_skips_only_blocks_without_content() {
        let shade = |x: usize, y: usize| [(x * 37 + y * 11) as u8, (x * 5) as u8, (y * 23) as u8, 255];
        let padded = |x: usize, y: usize| if (14..47).contains(&x) && (15..30).contains(&y) { shade(x, y) } else { EMPTY };
        let faint = |x: usize, y: usize| if y == 9 && (5..52).contains(&x) || (9..33).contains(&y) && (28..31).contains(&x) { [1, 0, 1, 1] } else { EMPTY };
        let clear = |_: usize, _: usize| EMPTY;
        let pictures: [(&str, &dyn Fn(usize, usize) -> [u8; 4]); 4] = [("full", &shade), ("padded", &padded), ("faint", &faint), ("clear", &clear)];
        for (name, picture) in pictures {
            let pixels: Vec<_> = (0..61 * 47).map(|i| picture(i % 61, i / 61)).collect();
            for (density, origin) in [([1.; 2], [0.; 2]), ([2.; 2], [0.; 2]), ([1.5, 1.25], [0.3, -1.7]), ([2.9, 0.61], [12.5, 4.])] {
                let content = Content { pixels: &pixels, columns: 61, rows: 47, origin, density };
                let size = [61. / density[0], 47. / density[1]];
                for (block, front) in [(1., [1., 0.3, 0., 0.]), (2., [size[0] / 2., size[1] / 2., 1., 0.]), (7.3, [-0.4, 1., 0., 0.])] {
                    let given = [[block, 9., 0., 0.], [0.8, 0.3, 0.2, 3.], front, [60., 0.5, 0.2, -0.4], [20., -240., 0.8, 1.5], [0.35, 0.75, 0.6, 0.1], [1.2, 0.4, 0.7, 0.5], [0.2, 0.4, 0., 0.]];
                    let starts = [(size[0] / block).ceil(), (size[1] / block).ceil(), block, 0.];
                    for time in [0., 0.2, 0.55, 1.1] {
                        let shade = BuiltinShade { kind: Builtin::Scatter, time, size, arguments: arguments(&given), starts: &starts, columns: 0, passes: &[] };
                        let (shown, expected) = (shade.draw(&content).unwrap(), scatter_block_by_block(&shade, &content));
                        assert!(shown == expected, "{name}, {density:?}, block {block}, {time} s");
                        if time == 0. && block == 1. && density == [1.; 2] {
                            assert_eq!(shown.as_chunks().0, pixels, "{name}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_scatter_without_a_grid_draws_nothing() {
        let shown = draw(Builtin::Scatter, 0., &[], &[], 8, |_, _| RED);
        assert_eq!(shown, [EMPTY; 64]);
    }

    #[test]
    fn a_glow_surrounds_the_content() {
        let square = |x: usize, y: usize| if (12..20).contains(&x) && (12..20).contains(&y) { BLUE } else { EMPTY };
        let shown = draw(Builtin::Glow, 0., &[[1., 0., 0., 1.], [6., 0., 0., 0.], [1., 0., 0., 0.]], &[], 32, square);
        assert_eq!((shown[16 * 32 + 16], shown[0]), (BLUE, EMPTY));
        let (near, far) = (shown[16 * 32 + 10], shown[16 * 32 + 7]);
        assert!(near[3] > far[3] && far[3] > 0 && near[0] == near[3] && near[2] == 0, "{near:?} {far:?}");
    }

    fn ref_sample(content: &Content<'_>, position: [f32; 2]) -> Color {
        let x = position[0] * content.density[0] + content.origin[0] - 0.5;
        let y = position[1] * content.density[1] + content.origin[1] - 0.5;
        if !(x > -1. && y > -1. && x < content.columns as f32 && y < content.rows as f32) {
            return CLEAR;
        }
        let (left, top) = ((x + 1.) as i32 - 1, (y + 1.) as i32 - 1);
        let (right, bottom) = (x - left as f32, y - top as f32);
        let (above, below) = ((1. - bottom) / 255., bottom / 255.);
        let mut color = CLEAR;
        for (pixel, share) in [
            (content.texel(left, top), (1. - right) * above),
            (content.texel(left + 1, top), right * above),
            (content.texel(left, top + 1), (1. - right) * below),
            (content.texel(left + 1, top + 1), right * below),
        ] {
            for (sum, v) in color.iter_mut().zip(pixel) {
                *sum += v * share;
            }
        }
        color
    }

    fn ref_random(x: f32, y: f32) -> f32 {
        let v = (x * 12.9898 + y * 78.233).sin() * 43_758.547;
        v - floor(v)
    }

    fn ref_mix<const N: usize>(from: [f32; N], to: [f32; N], amount: f32) -> [f32; N] {
        from_fn(|i| from[i] + (to[i] - from[i]) * amount)
    }

    fn ref_draw_base(shade: &BuiltinShade<'_>, content: &Content<'_>) -> Vec<u8> {
        let each_ref = |f: &dyn Fn([f32; 2], Color) -> Color| -> Vec<u8> {
            let point = |index: usize, axis: usize| (index as f32 + 0.5 - content.origin[axis]) / content.density[axis];
            let mut out = vec![0u8; content.pixels.len() * 4];
            for (y, (row_out, row_in)) in out
                .as_chunks_mut::<4>()
                .0
                .chunks_exact_mut(content.columns)
                .zip(content.pixels.chunks_exact(content.columns))
                .enumerate()
            {
                for (x, (dst, src)) in row_out.iter_mut().zip(row_in).enumerate() {
                    let c = src.map(|v| f32::from(v) / 255.);
                    let [r, g, b, a] = f([point(x, 0), point(y, 1)], c).map(|v| (v * 255. + 0.5) as u8);
                    *dst = [r.min(a), g.min(a), b.min(a), a];
                }
            }
            out
        };
        match shade.kind {
            Builtin::Grayscale => {
                let amount = shade.arguments[0][0].clamp(0., 1.);
                each_ref(&|_, [r, g, b, a]| {
                    let gray = r * GRAY[0] + g * GRAY[1] + b * GRAY[2];
                    ref_mix([r, g, b, a], [gray, gray, gray, a], amount)
                })
            }
            Builtin::Tint => {
                let ([r, g, b, _], amount) = (premultiplied(shade.arguments[0], CLEAR), shade.number(1, 1.).clamp(0., 1.));
                each_ref(&|_, color| ref_mix(color, [r * color[3], g * color[3], b * color[3], color[3]], amount))
            }
            Builtin::Shimmer => {
                let (light, width, period) = (premultiplied(shade.arguments[0], WHITE), shade.number(1, 0.35), shade.number(2, 1.6));
                let span = (shade.size[0] + shade.size[1] * 0.3).max(1.);
                let turn = shade.time / period;
                let band = (turn - turn.floor()) * (1. + 2. * width) - width;
                each_ref(&|[x, y], color| {
                    let far = (((x + y * 0.3) / span - band).abs() / width).clamp(0., 1.);
                    let share = (1. - far * far * (3. - 2. * far)) * 0.6 * color[3];
                    lit(color, |i| light[i] * share)
                })
            }
            Builtin::Noise => {
                let (amount, tick) = (shade.number(0, 0.08).clamp(0., 1.), shade.tick());
                each_ref(&|position, color| {
                    let [x, y]: [f32; 2] = from_fn(|i| floor(position[i] * content.density[i]) + tick);
                    let grain = (ref_random(x, y) - 0.5) * amount * color[3];
                    lit(color, |_| grain)
                })
            }
            Builtin::Wave => {
                let (height, length, speed) = (shade.number(0, 4.), shade.number(1, 40.), shade.number(2, 2.));
                each_ref(&|[x, y], _| ref_sample(content, [x, y + (x / length * TAU + shade.time * speed).sin() * height]))
            }
            Builtin::Ripple => {
                let [x, y, given, _] = shade.arguments[0];
                let origin = if given > 0. { [x, y] } else { shade.size.map(|v| v / 2.) };
                let (height, frequency, decay) = (shade.number(1, 12.), shade.number(2, 15.), shade.number(3, 8.));
                let (speed, elapsed) = (shade.number(4, 1200.), shade.time % shade.number(5, 1.2));
                content.map_pixels(|position, color| {
                    let away: [f32; 2] = from_fn(|i| position[i] - origin[i]);
                    let far = length(away);
                    let t = elapsed - far / speed;
                    if t <= 0. {
                        return color;
                    }
                    let rise = (frequency * t).sin() * (-decay * t).exp();
                    let push = if far > 0. { height * rise / far } else { 0. };
                    let [r, g, b, a] = ref_sample(content, from_fn(|i| position[i] + away[i] * push));
                    let light = 0.3 * rise * a;
                    [r + light, g + light, b + light, a].map(|v| (v * 255. + 0.5) as u8)
                })
            }
            Builtin::Pixellate => {
                let cell = shade.number(0, 6.);
                each_ref(&|position, _| ref_sample(content, position.map(|v| (floor(v / cell) + 0.5) * cell)))
            }
            Builtin::Glow => {
                let (light, radius, strength) = (premultiplied(shade.arguments[0], WHITE), shade.number(1, 6.).clamp(1., 24.), shade.number(2, 0.8).clamp(0., 2.));
                let mut taps = Vec::with_capacity(RINGS * RAYS * 4);
                let mut total = 0.;
                for ring in 1..=RINGS {
                    let (reach, weight) = (radius * ring as f32 / RINGS as f32, 1. - (ring - 1) as f32 * 0.3);
                    for ray in 0..RAYS {
                        let (sin, cos) = ((ray as f32 + ring as f32 * 0.5) * TAU / RAYS as f32).sin_cos();
                        let (x, y) = (cos * reach * content.density[0], sin * reach * content.density[1]);
                        let (left, top) = (floor(x), floor(y));
                        let (across, down) = (x - left, y - top);
                        for (dx, dy, share) in [(0, 0, (1. - across) * (1. - down)), (1, 0, across * (1. - down)), (0, 1, (1. - across) * down), (1, 1, across * down)] {
                            taps.push((left as isize + dx, top as isize + dy, share * weight));
                        }
                        total += weight;
                    }
                }
                let alphas: Vec<f32> = content.pixels.iter().map(|p| f32::from(p[3])).collect();
                let mut near = vec![0.0f32; content.columns];
                let mut out = Vec::with_capacity(content.pixels.len() * 4);
                for (y, row) in content.pixels.chunks_exact(content.columns).enumerate() {
                    near.fill(0.);
                    for &(dx, dy, share) in &taps {
                        let Some(from) = y.checked_add_signed(dy).filter(|f| *f < content.rows) else { continue };
                        let src = &alphas[from * content.columns..(from + 1) * content.columns];
                        for (x, n) in near.iter_mut().enumerate().take(content.columns) {
                            let Some(sx) = x.checked_add_signed(dx).filter(|sx| *sx < content.columns) else { continue };
                            *n += src[sx] * share;
                        }
                    }
                    for (pixel, &n) in row.iter().zip(&near) {
                        let halo = (n / total * strength * 1.5).min(255.) * (1. - f32::from(pixel[3]) / 255.);
                        let [r, g, b, a]: [u8; 4] = from_fn(|i| (f32::from(pixel[i]) + light[i] * halo + 0.5) as u8);
                        out.extend([r.min(a), g.min(a), b.min(a), a]);
                    }
                }
                out
            }
            Builtin::Scatter => scatter_block_by_block(shade, content),
            Builtin::Mosaic => shade.mosaic(content),
            Builtin::Identity => content.pixels.as_flattened().to_vec(),
        }
    }

    #[test]
    fn randomized_builtin_effects_match_scalar_reference_bit_for_bit() {
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            seed
        };
        let rf = |n: u64, lo: f32, hi: f32| lo + ((n >> 40) as f32 / ((1u32 << 24) as f32)) * (hi - lo);
        let kinds = [
            Builtin::Grayscale,
            Builtin::Tint,
            Builtin::Shimmer,
            Builtin::Noise,
            Builtin::Wave,
            Builtin::Ripple,
            Builtin::Pixellate,
            Builtin::Glow,
            Builtin::Scatter,
        ];
        for case in 0..360 {
            let kind = kinds[case % kinds.len()];
            let (w, h) = if case % 9 == 0 && kind != Builtin::Scatter {
                (160 + (next() % 48) as usize, 120 + (next() % 40) as usize)
            } else if kind == Builtin::Scatter {
                (20 + (next() % 56) as usize, 20 + (next() % 48) as usize)
            } else {
                (1 + (next() % 80) as usize, 1 + (next() % 64) as usize)
            };
            let mode = next() % 4;
            let pixels: Vec<[u8; 4]> = (0..w * h)
                .map(|idx| {
                    let x = idx % w;
                    let y = idx / w;
                    let v = next();
                    if mode == 0 && !(x >= w / 4 && x < w * 3 / 4 && y >= h / 4 && y < h * 3 / 4) {
                        return EMPTY;
                    }
                    if mode == 1 && (x + y).is_multiple_of(3) {
                        return EMPTY;
                    }
                    if mode == 2 && (x < w / 2) {
                        return EMPTY;
                    }
                    let a = if next().is_multiple_of(2) { 255 } else { ((v >> 56) & 255) as u8 };
                    [(((v >> 48) & 255) as u8).min(a), (((v >> 40) & 255) as u8).min(a), (((v >> 32) & 255) as u8).min(a), a]
                })
                .collect();
            let density = [[1., 1.], [2., 2.], [1.5, 1.25], [0.75, 1.5]][(next() % 4) as usize];
            let origin = [[0., 0.], [0.3, -1.7], [4.5, 2.25]][(next() % 3) as usize];
            let size = [w as f32 / density[0], h as f32 / density[1]];
            let content = Content { pixels: &pixels, columns: w, rows: h, origin, density };
            let time = rf(next(), 0., 1.8);
            let mut starts = Vec::new();
            let given = match kind {
                Builtin::Grayscale => arguments(&[[rf(next(), 0., 1.), 0., 0., 0.]]),
                Builtin::Tint => arguments(&[
                    [rf(next(), 0., 1.), rf(next(), 0., 1.), rf(next(), 0., 1.), rf(next(), 0., 1.)],
                    [rf(next(), 0., 1.), 0., 0., 0.],
                ]),
                Builtin::Shimmer => arguments(&[
                    [rf(next(), 0., 1.), rf(next(), 0., 1.), rf(next(), 0., 1.), rf(next(), 0., 1.)],
                    [rf(next(), 0.05, 1.5), 0., 0., 0.],
                    [rf(next(), 0.4, 2.5), 0., 0., 0.],
                ]),
                Builtin::Noise => arguments(&[[rf(next(), 0., 1.), 0., 0., 0.]]),
                Builtin::Wave => arguments(&[
                    [rf(next(), -12., 12.), 0., 0., 0.],
                    [rf(next(), 4., 80.), 0., 0., 0.],
                    [rf(next(), -3., 3.), 0., 0., 0.],
                ]),
                Builtin::Ripple => arguments(&[
                    [rf(next(), 0., size[0]), rf(next(), 0., size[1]), if next().is_multiple_of(2) { 1. } else { 0. }, 0.],
                    [rf(next(), 1., 18.), 0., 0., 0.],
                    [rf(next(), 4., 24.), 0., 0., 0.],
                    [rf(next(), 1., 12.), 0., 0., 0.],
                    [rf(next(), 80., 1400.), 0., 0., 0.],
                    [rf(next(), 0.5, 2.0), 0., 0., 0.],
                ]),
                Builtin::Pixellate => arguments(&[[rf(next(), 1., 12.), 0., 0., 0.]]),
                Builtin::Glow => arguments(&[
                    [rf(next(), 0., 1.), rf(next(), 0., 1.), rf(next(), 0., 1.), rf(next(), 0.1, 1.)],
                    [rf(next(), 1., 16.), 0., 0., 0.],
                    [rf(next(), 0.1, 2.0), 0., 0., 0.],
                ]),
                Builtin::Scatter => {
                    let block = [2., 3., 4., 5.][(next() % 4) as usize];
                    let cols = (size[0] / block).ceil().max(1.);
                    let rows = (size[1] / block).ceil().max(1.);
                    starts = vec![cols, rows, block];
                    let salt = (1 + next() % 50) as f32;
                    arguments(&[
                        [block, salt, 0., 0.],
                        [rf(next(), 0.2, 0.8), rf(next(), 0., 0.4), rf(next(), 0., 0.3), rf(next(), 0., 6.)],
                        [rf(next(), -1., 1.), rf(next(), -1., 1.), if next().is_multiple_of(3) { 1. } else { 0. }, 0.],
                        [rf(next(), 0., 80.), rf(next(), 0., 1.), rf(next(), -0.5, 0.5), rf(next(), -0.5, 0.5)],
                        [rf(next(), -120., 120.), rf(next(), -180., 80.), rf(next(), 0., 1.), rf(next(), 0., 3.)],
                        [rf(next(), 0.2, 0.7), rf(next(), 0.4, 1.0), rf(next(), 0., 0.7), rf(next(), 0., 0.2)],
                        [rf(next(), 0.5, 1.5), rf(next(), 0.2, 1.0), rf(next(), 0., 0.6), rf(next(), 0.2, 1.0)],
                        [rf(next(), 0., 0.3), rf(next(), 0.1, 0.5), 0., 0.],
                    ])
                }
                _ => arguments(&[]),
            };
            let shade = BuiltinShade { kind, time, size, arguments: given, starts: &starts, columns: 0, passes: &[] };
            let got = shade.draw_base(&content).unwrap();
            let want = ref_draw_base(&shade, &content);
            assert_eq!(got, want, "shade mismatch case={case} kind={kind:?} {w}x{h} density={density:?} mode={mode}");
        }
    }

    #[test]
    fn wave_columns_q22_matches_scalar_reference_on_edges() {
        let mut seed = 0x517c_c1b7_2722_0a95u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            seed
        };
        for &(columns, rows) in &[(1, 8), (2, 9), (7, 12), (17, 13), (63, 19), (64, 20), (65, 25), (127, 51)] {
            let pixels: Vec<[u8; 4]> = (0..columns * rows)
                .map(|_| next().to_le_bytes()[..4].try_into().unwrap())
                .collect();
            for &density in &[[1., 1.], [2., 2.], [0.5, 0.5], [1.5, 1.25]] {
                for &origin in &[[0., 0.], [-0.0, 0.0], [0.3, -1.7], [100., -50.]] {
                    let content = Content { pixels: &pixels, columns, rows, origin, density };
                    for &(height, length, speed, time) in &[
                        (4., 40., 2., 0.),
                        (4., 40., 2., 0.3),
                        (4., 4., 1., 0.),
                        (0.0001, 10., 1., 0.25),
                        (-8.5, 17., -1.5, 1.2),
                        (1e6, 40., 2., 0.3),
                        (4., f32::INFINITY, 2., 0.3),
                        (f32::NAN, 40., 2., 0.3),
                        (4., 40., f32::NAN, 0.3),
                        (4., 40., 2., f32::INFINITY),
                    ] {
                        let given = [[height, 0., 0., 0.], [length, 0., 0., 0.], [speed, 0., 0., 0.]];
                        let shade = BuiltinShade {
                            kind: Builtin::Wave,
                            time,
                            size: [columns as f32, rows as f32],
                            arguments: arguments(&given),
                            starts: &[],
                            columns: 0,
                            passes: &[],
                        };
                        let expected = content.each(|[x, y], _| {
                            content.sample([x, y + (x / length * TAU + time * speed).sin() * height])
                        });
                        assert_eq!(
                            shade.draw_base(&content).unwrap(),
                            expected,
                            "wave mismatch {columns}x{rows} d={density:?} o={origin:?} h={height} l={length} s={speed} t={time}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn tint_fast_path_matches_reference_across_sizes_alphas_and_edges() {
        const PART: f32 = 1.0 / 255.0;
        const COARSE: f32 = f32::from_bits(PART.to_bits() & !0xff);
        const FINE: f32 = (1.0 / 255.0 - COARSE as f64) as f32;
        for ab in 0..=255u8 {
            let f = f32::from(ab);
            assert_eq!((f * COARSE + f * FINE).to_bits(), (f / 255.0).to_bits());
            assert_eq!((f / 255. * 255. + 0.5) as u8, ab);
        }
        let baseline_tint = |shade: &BuiltinShade<'_>, content: &Content<'_>| -> Vec<u8> {
            let ([tr, tg, tb, _], amount) =
                (premultiplied(shade.arguments[0], CLEAR), shade.number(1, 1.).clamp(0., 1.));
            let mut out = vec![0u8; content.pixels.len() * 4];
            for (pixel, &[rb, gb, bb, ab]) in out.as_chunks_mut::<4>().0.iter_mut().zip(content.pixels) {
                let r = f32::from(rb) / 255.;
                let g = f32::from(gb) / 255.;
                let b = f32::from(bb) / 255.;
                let a = f32::from(ab) / 255.;
                let or = ((r + (tr * a - r) * amount) * 255. + 0.5) as u8;
                let og = ((g + (tg * a - g) * amount) * 255. + 0.5) as u8;
                let ob = ((b + (tb * a - b) * amount) * 255. + 0.5) as u8;
                let oa = (a * 255. + 0.5) as u8;
                *pixel = [or.min(oa), og.min(oa), ob.min(oa), oa];
            }
            out
        };
        let edge_colors: [Color; 9] = [
            [0.0, 0.0, 0.0, 0.0],
            [0.2, 0.55, 0.9, 0.85],
            [1.0, 1.0, 1.0, 1.0],
            [f32::NAN, 0.5, 0.25, 1.0],
            [f32::INFINITY, f32::NEG_INFINITY, -0.0, 0.5],
            [0.3, 0.7, 0.1, f32::NAN],
            [0.3, 0.7, 0.1, f32::INFINITY],
            [2.0, -1.0, 0.5, 1.0],
            [-0.0, -0.0, -0.0, 1.0],
        ];
        let edge_amounts = [0.0, 0.25, 0.5, 0.73, 1.0, -0.5, 1.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        for &(w, h) in &[(1usize, 1usize), (16, 16), (32, 31), (32, 32), (48, 32), (35, 31)] {
            for mode in 0..3 {
                let mut pixels = Vec::with_capacity(w * h);
                for i in 0..w * h {
                    let ab = match mode {
                        0 => 255,
                        1 => 0,
                        _ => match i / 16 % 4 {
                            0 => 255,
                            1 => 0,
                            _ => match i % 5 {
                                0 => 0,
                                1 => 255,
                                _ => 1 + ((i * 37) % 254) as u8,
                            },
                        },
                    };
                    let rb = ((i * 53 + 17) % 256) as u8;
                    let gb = ((i * 97 + 41) % 256) as u8;
                    let bb = ((i * 131 + 73) % 256) as u8;
                    pixels.push([rb, gb, bb, ab]);
                }
                let content = Content {
                    pixels: &pixels,
                    columns: w,
                    rows: h,
                    origin: [0.0, 0.0],
                    density: [1.0, 1.0],
                };
                for &color in &edge_colors {
                    for &amount in &edge_amounts {
                        let shade = BuiltinShade {
                            kind: Builtin::Tint,
                            time: 0.0,
                            size: [w as f32, h as f32],
                            arguments: arguments(&[color, [amount, 0.0, 0.0, 0.0]]),
                            starts: &[],
                            columns: 0,
                            passes: &[],
                        };
                        let got = shade.draw_base(&content).unwrap();
                        assert_eq!(got, baseline_tint(&shade, &content), "tint baseline mismatch {w}x{h} mode={mode} color={color:?} amount={amount}");
                        if !amount.is_nan() {
                            assert_eq!(got, ref_draw_base(&shade, &content), "tint ref mismatch {w}x{h} mode={mode} color={color:?} amount={amount}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn grayscale_fast_path_matches_reference_across_sizes_alphas_and_edges() {
        let baseline_grayscale = |shade: &BuiltinShade<'_>, content: &Content<'_>| -> Vec<u8> {
            let amount = shade.arguments[0][0].clamp(0., 1.);
            let mut out = vec![0u8; content.pixels.len() * 4];
            for (pixel, &[rb, gb, bb, ab]) in out.as_chunks_mut::<4>().0.iter_mut().zip(content.pixels) {
                let r = f32::from(rb) / 255.;
                let g = f32::from(gb) / 255.;
                let b = f32::from(bb) / 255.;
                let a = f32::from(ab) / 255.;
                let gray = r * GRAY[0] + g * GRAY[1] + b * GRAY[2];
                let or = ((r + (gray - r) * amount) * 255. + 0.5) as u8;
                let og = ((g + (gray - g) * amount) * 255. + 0.5) as u8;
                let ob = ((b + (gray - b) * amount) * 255. + 0.5) as u8;
                let oa = (a * 255. + 0.5) as u8;
                *pixel = [or.min(oa), og.min(oa), ob.min(oa), oa];
            }
            out
        };
        let edge_amounts = [
            0.0,
            -0.0,
            f32::MIN_POSITIVE,
            1e-10,
            1e-5,
            0.001,
            0.25,
            0.37,
            0.5,
            0.5_f32.next_down(),
            0.5_f32.next_up(),
            0.73,
            0.999,
            1.0_f32.next_down(),
            1.0,
            -0.5,
            1.5,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        for &(w, h) in &[(1usize, 1usize), (16, 16), (32, 31), (32, 32), (48, 32), (35, 31)] {
            for mode in 0..3 {
                let mut pixels = Vec::with_capacity(w * h);
                for i in 0..w * h {
                    let ab = match mode {
                        0 => 255,
                        1 => 0,
                        _ => match i / 16 % 4 {
                            0 => 255,
                            1 => 0,
                            _ => match i % 5 {
                                0 => 0,
                                1 => 255,
                                _ => 1 + ((i * 37) % 254) as u8,
                            },
                        },
                    };
                    let rb = ((i * 53 + 17) % 256) as u8;
                    let gb = ((i * 97 + 41) % 256) as u8;
                    let bb = ((i * 131 + 73) % 256) as u8;
                    pixels.push([rb, gb, bb, ab]);
                }
                if !pixels.is_empty() {
                    pixels[0] = [0, 14, 76, 255];
                }
                let content = Content {
                    pixels: &pixels,
                    columns: w,
                    rows: h,
                    origin: [0.0, 0.0],
                    density: [1.0, 1.0],
                };
                for &amount in &edge_amounts {
                    let shade = BuiltinShade {
                        kind: Builtin::Grayscale,
                        time: 0.0,
                        size: [w as f32, h as f32],
                        arguments: arguments(&[[amount, 0.0, 0.0, 0.0]]),
                        starts: &[],
                        columns: 0,
                        passes: &[],
                    };
                    let got = shade.draw_base(&content).unwrap();
                    assert_eq!(got, baseline_grayscale(&shade, &content), "grayscale baseline mismatch {w}x{h} mode={mode} amount={amount}");
                    if !amount.is_nan() {
                        assert_eq!(got, ref_draw_base(&shade, &content), "grayscale ref mismatch {w}x{h} mode={mode} amount={amount}");
                    }
                }
            }
        }
        let mut boundary_pixels = Vec::with_capacity(256 * 4);
        for g in 0..=255u8 {
            boundary_pixels.push([0, g, 76, 255]);
            boundary_pixels.push([g, g, g, 255]);
            boundary_pixels.push([255, g, 0, g]);
            boundary_pixels.push([g, 0, 255, 128]);
        }
        let boundary_content = Content {
            pixels: &boundary_pixels,
            columns: 32,
            rows: 32,
            origin: [0.0, 0.0],
            density: [1.0, 1.0],
        };
        for &amount in &[0.0, 0.25, 0.37, 0.5, 0.73, 1.0] {
            let shade = BuiltinShade {
                kind: Builtin::Grayscale,
                time: 0.0,
                size: [32.0, 32.0],
                arguments: arguments(&[[amount, 0.0, 0.0, 0.0]]),
                starts: &[],
                columns: 0,
                passes: &[],
            };
            assert_eq!(shade.draw_base(&boundary_content).unwrap(), baseline_grayscale(&shade, &boundary_content));
        }
    }

    #[test]
    fn shimmer_fast_path_matches_reference_across_sizes_alphas_and_edges() {
        let baseline_shimmer = |shade: &BuiltinShade<'_>, content: &Content<'_>| -> Vec<u8> {
            const SLANT: f32 = 0.3;
            let (light, width, period) = (premultiplied(shade.arguments[0], WHITE), shade.number(1, 0.35), shade.number(2, 1.6));
            let span = (shade.size[0] + shade.size[1] * SLANT).max(1.);
            let turn = shade.time / period;
            let band = (turn - turn.floor()) * (1. + 2. * width) - width;
            let mut out = vec![0u8; content.pixels.len() * 4];
            for (y, (row, source)) in out
                .as_chunks_mut::<4>()
                .0
                .chunks_exact_mut(content.columns)
                .zip(content.pixels.chunks_exact(content.columns))
                .enumerate()
            {
                let py = (y as f32 + 0.5 - content.origin[1]) / content.density[1];
                for (x, (pixel, &[rb, gb, bb, ab])) in row.iter_mut().zip(source).enumerate() {
                    let px = (x as f32 + 0.5 - content.origin[0]) / content.density[0];
                    let far = ((((px + py * SLANT) / span - band).abs()) / width).clamp(0., 1.);
                    let r = f32::from(rb) / 255.;
                    let g = f32::from(gb) / 255.;
                    let b = f32::from(bb) / 255.;
                    let a = f32::from(ab) / 255.;
                    let share = (1. - far * far * (3. - 2. * far)) * 0.6 * a;
                    let or = ((r + light[0] * share).max(0.).min(a) * 255. + 0.5) as u8;
                    let og = ((g + light[1] * share).max(0.).min(a) * 255. + 0.5) as u8;
                    let ob = ((b + light[2] * share).max(0.).min(a) * 255. + 0.5) as u8;
                    let oa = (a * 255. + 0.5) as u8;
                    *pixel = [or.min(oa), og.min(oa), ob.min(oa), oa];
                }
            }
            out
        };
        let lights: [Color; 9] = [
            [0.0, 0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0, 0.6],
            [1.0, 1.0, 1.0, 1.0],
            [0.3, 0.7, 1.0, 0.85],
            [0.0, 0.0, 0.0, 1.0],
            [-0.5, 0.5, 1.5, 1.0],
            [2.5, 1.0, 0.2, 1.0],
            [f32::NAN, 0.5, 0.5, 1.0],
            [f32::INFINITY, 0.5, 0.5, 1.0],
        ];
        let params = [
            (0.35, 1.6, 0.7),
            (0.8, 1.6, 0.7),
            (0.02, 1.6, 0.5),
            (3.0, 0.7, 0.35),
            (-0.2, 1.0, 0.4),
            (0.0, 0.0, 0.0),
            (0.35, 1.6, -1.2),
            (f32::NAN, 1.6, 0.7),
            (0.35, f32::INFINITY, 0.7),
            (0.35, 1.6, f32::NAN),
        ];
        for &(w, h) in &[(1usize, 1usize), (17, 3), (64, 65), (97, 53), (128, 64)] {
            for mode in 0..4 {
                let pixels: Vec<[u8; 4]> = (0..w * h)
                    .map(|i| {
                        let ab = match mode {
                            0 => 255,
                            1 => 0,
                            2 => match (i / 16) % 4 {
                                0 => 255,
                                1 => 0,
                                _ => 1 + ((i * 37) % 254) as u8,
                            },
                            _ => (i * 53 + 11) as u8,
                        };
                        let rb = ((i * 53 + 17) % 256) as u8;
                        let gb = ((i * 97 + 41) % 256) as u8;
                        let bb = ((i * 131 + 73) % 256) as u8;
                        [rb, gb, bb, ab]
                    })
                    .collect();
                for &(density, origin) in &[
                    ([1.0, 1.0], [0.0, 0.0]),
                    ([2.0, 2.0], [0.3, -1.7]),
                    ([0.75, 1.25], [1e5, -1e5]),
                ] {
                    let content = Content { pixels: &pixels, columns: w, rows: h, origin, density };
                    let size = [w as f32 / density[0], h as f32 / density[1]];
                    for &light in &lights {
                        for &(width, period, time) in &params {
                            let shade = BuiltinShade {
                                kind: Builtin::Shimmer,
                                time,
                                size,
                                arguments: arguments(&[light, [width, 0., 0., 0.], [period, 0., 0., 0.]]),
                                starts: &[],
                                columns: 0,
                                passes: &[],
                            };
                            assert_eq!(
                                shade.draw_base(&content).unwrap(),
                                baseline_shimmer(&shade, &content),
                                "shimmer mismatch {w}x{h} mode={mode} density={density:?} origin={origin:?} light={light:?} width={width} period={period} time={time}"
                            );
                        }
                    }
                }
            }
        }
        let neg_dy_pixels = vec![[100u8, 100, 100, 255]; 64 * 64];
        let neg_dy_cases = [
            ([0.0, 100000.0], [1.0, -1.0], [64.0, 64.0], 0.35, 1.6, 0.7),
            ([0.0, 100000.0], [1.0, -1.0], [64.0, 64.0], 0.35, 1.0, 0.42),
            ([0.0, 0.0], [1e15, 1.0], [64.0, 64.0], 0.35, 1.6, 0.7),
            ([0.0, 0.0], [1e-15, 1.0], [64.0, 64.0], 0.35, 1.6, 0.7),
            ([0.0, 100000.0], [1e20, -2.0], [64.0, 64.0], 0.35, 1.6, 0.7),
        ];
        for &(origin, density, size, width, period, time) in &neg_dy_cases {
            let content = Content { pixels: &neg_dy_pixels, columns: 64, rows: 64, origin, density };
            let shade = BuiltinShade {
                kind: Builtin::Shimmer,
                time,
                size,
                arguments: arguments(&[[1.0, 1.0, 1.0, 1.0], [width, 0., 0., 0.], [period, 0., 0., 0.]]),
                starts: &[],
                columns: 0,
                passes: &[],
            };
            assert_eq!(
                shade.shimmer(&content),
                baseline_shimmer(&shade, &content),
                "shimmer direct edge mismatch origin={origin:?} density={density:?}"
            );
        }
        let target_band = 360.865_75_f32;
        let target_time = (target_band + 0.35) / 1.7;
        let qa_content = Content { pixels: &neg_dy_pixels, columns: 64, rows: 64, origin: [0.0, 100000.0], density: [1.0, -1.0] };
        let qa_shade = BuiltinShade {
            kind: Builtin::Shimmer,
            time: target_time,
            size: [64.0, 64.0],
            arguments: arguments(&[[1.0, 1.0, 1.0, 1.0], [0.35, 0., 0., 0.], [1.0, 0., 0., 0.]]),
            starts: &[],
            columns: 0,
            passes: &[],
        };
        assert_eq!(qa_shade.shimmer(&qa_content), baseline_shimmer(&qa_shade, &qa_content));
    }

    #[test]
    fn glow_matches_reference_bit_for_bit() {
        let glow_ref = |shade: &BuiltinShade<'_>, content: &Content<'_>| -> Vec<u8> {
            let (light, radius, strength) = (
                premultiplied(shade.arguments[0], WHITE),
                shade.number(1, 6.).clamp(1., 24.),
                shade.number(2, 0.8).clamp(0., 2.),
            );
            let mut rays = Vec::with_capacity(RINGS * RAYS);
            let mut total = 0.0f32;
            for ring in 1..=RINGS {
                let (reach, weight) = (radius * ring as f32 / RINGS as f32, 1. - (ring - 1) as f32 * 0.3);
                for ray in 0..RAYS {
                    let (sin, cos) = ((ray as f32 + ring as f32 * 0.5) * TAU / RAYS as f32).sin_cos();
                    let (x, y) = (cos * reach * content.density[0], sin * reach * content.density[1]);
                    let (left, top) = (floor(x), floor(y));
                    let (across, down) = (x - left, y - top);
                    rays.push((
                        left as isize,
                        top as isize,
                        (1. - across) * (1. - down) * weight,
                        across * (1. - down) * weight,
                        (1. - across) * down * weight,
                        across * down * weight,
                    ));
                    total += weight;
                }
            }
            let cols = content.columns;
            let rows = content.rows;
            let mut out = vec![0u8; content.pixels.len() * 4];
            if content.pixels.iter().all(|p| p[3] == 0) {
                return out;
            }
            let alpha = |y: isize, x: isize| -> f32 {
                if y < 0 || x < 0 || y >= rows as isize || x >= cols as isize {
                    0.
                } else {
                    f32::from(content.pixels[y as usize * cols + x as usize][3])
                }
            };
            let row_spans: Vec<Option<(isize, isize)>> = content
                .pixels
                .chunks_exact(cols)
                .map(|row| {
                    let first = row.iter().position(|p| p[3] != 0)? as isize;
                    let last = row.iter().rposition(|p| p[3] != 0).unwrap_or(first as usize) as isize;
                    Some((first, last))
                })
                .collect();
            for y in 0..rows {
                let yi = y as isize;
                let mut touched = false;
                for &(dx, dy, w00, w10, w01, w11) in &rays {
                    let check = |ry: isize, sx: isize, w: f32| -> bool {
                        if w == 0. || ry < 0 || ry >= rows as isize {
                            return false;
                        }
                        if let Some((f, l)) = row_spans[ry as usize] {
                            let lo = f - sx;
                            let hi = l - sx;
                            hi >= 0 && lo < cols as isize
                        } else {
                            false
                        }
                    };
                    touched |= check(yi + dy, dx, w00)
                        || check(yi + dy, dx + 1, w10)
                        || check(yi + dy + 1, dx, w01)
                        || check(yi + dy + 1, dx + 1, w11);
                }
                if !touched {
                    for x in 0..cols {
                        let [r, g, b, a] = content.pixels[y * cols + x];
                        let i = (y * cols + x) * 4;
                        out[i..i + 4].copy_from_slice(&[r.min(a), g.min(a), b.min(a), a]);
                    }
                    continue;
                }
                for x in 0..cols {
                    let xi = x as isize;
                    let mut n = 0.0f32;
                    for &(dx, dy, w00, w10, w01, w11) in &rays {
                        let add = |n: &mut f32, ry: isize, sx: isize, w: f32| {
                            if w == 0. || ry < 0 || ry >= rows as isize {
                                return;
                            }
                            if let Some((f, l)) = row_spans[ry as usize] {
                                let tx = xi + sx;
                                if tx >= f && tx <= l {
                                    *n += alpha(ry, tx) * w;
                                }
                            }
                        };
                        add(&mut n, yi + dy, dx, w00);
                        add(&mut n, yi + dy, dx + 1, w10);
                        add(&mut n, yi + dy + 1, dx, w01);
                        add(&mut n, yi + dy + 1, dx + 1, w11);
                    }
                    let pixel = content.pixels[y * cols + x];
                    let i = (y * cols + x) * 4;
                    let halo = (n / total * strength * 1.5).min(255.) * (1. - f32::from(pixel[3]) / 255.);
                    let r = (f32::from(pixel[0]) + light[0] * halo + 0.5) as u8;
                    let g = (f32::from(pixel[1]) + light[1] * halo + 0.5) as u8;
                    let b = (f32::from(pixel[2]) + light[2] * halo + 0.5) as u8;
                    let a = (f32::from(pixel[3]) + light[3] * halo + 0.5) as u8;
                    out[i..i + 4].copy_from_slice(&[r.min(a), g.min(a), b.min(a), a]);
                }
            }
            out
        };
        let lights: &[[f32; 4]] = &[
            [1., 1., 1., 1.],
            [0., 0., 0., 0.],
            [0., 0., 0., 1.],
            [1., 0.7, 0.2, 0.9],
            [0.33, 0.67, 0.91, 0.45],
            [-0.0, -0.0, -0.0, 0.5],
            [-0.5, 0.5, 1.5, 0.8],
            [2., 2., 2., 1.],
            [1e-20, 1e-20, 1e-20, 1e-20],
            [f32::NAN, 0., 0., 1.],
            [f32::INFINITY, 0., 0., 1.],
        ];
        let configs: &[(f32, f32, [f32; 2], [f32; 2])] = &[
            (6., 0.8, [1., 1.], [0., 0.]),
            (0., 0., [1., 1.], [0., 0.]),
            (1., -0.0, [1., 1.], [-0., -0.]),
            (2.5, 1e-30, [1.5, 2.0], [-100.5, 200.25]),
            (12., 1.2, [2., 2.], [1e20, -1e20]),
            (24., 2.0, [1., 1.], [0., 0.]),
            (24., 5.0, [3., 1.], [0., 0.]),
            (6., 0.001, [1e-6, 1e-6], [0., 0.]),
            (6., 0.8, [1e-30, 1.], [0., 0.]),
            (6., 0.8, [500., 500.], [0., 0.]),
            (f32::NAN, 1., [1., 1.], [0., 0.]),
            (6., f32::NAN, [1., 1.], [0., 0.]),
            (f32::INFINITY, 1., [1., 1.], [0., 0.]),
            (6., f32::INFINITY, [1., 1.], [0., 0.]),
            (6., f32::NEG_INFINITY, [1., 1.], [0., 0.]),
            (6., -1., [1., 1.], [0., 0.]),
        ];
        for &(w, h) in &[(1usize, 1usize), (1, 64), (64, 1), (3, 7), (31, 33), (63, 65), (65, 65), (129, 67)] {
            for mode in 0..4 {
                let mut pixels = Vec::with_capacity(w * h);
                let mut s = 0x1234_5678_9abc_def0u64 ^ ((w as u64) << 32) ^ (h as u64) ^ (mode as u64 * 7);
                let mut next_u8 = || -> u8 {
                    s ^= s << 13;
                    s ^= s >> 7;
                    s ^= s << 17;
                    (s >> 24) as u8
                };
                for i in 0..w * h {
                    let a = match mode {
                        0 => 0,
                        1 => 255,
                        2 => if (i / w) == h / 2 && (i % w) == w / 2 { 255 } else if i % 7 == 0 { next_u8() } else { 0 },
                        _ => next_u8(),
                    };
                    pixels.push([next_u8(), next_u8(), next_u8(), a]);
                }
                for (ci, &(radius, strength, density, origin)) in configs.iter().enumerate() {
                    let content = Content {
                        pixels: &pixels,
                        columns: w,
                        rows: h,
                        origin,
                        density,
                    };
                    let light = lights[ci % lights.len()];
                    let shade = BuiltinShade {
                        kind: Builtin::Glow,
                        time: 0.,
                        size: [w as f32 / density[0], h as f32 / density[1]],
                        arguments: arguments(&[light, [radius, 0., 0., 0.], [strength, 0., 0., 0.]]),
                        starts: &[],
                        columns: 0,
                        passes: &[],
                    };
                    let got = shade.draw_base(&content).unwrap();
                    let expected = glow_ref(&shade, &content);
                    assert_eq!(got, expected, "glow mismatch {w}x{h} mode={mode} ci={ci} r={radius} s={strength} d={density:?}");
                }
            }
        }
        let mut edge_pixels = vec![[0u8; 4]; 64 * 64];
        for y in 0..64 {
            for x in 0..64 {
                let a = if (y + x) % 2 == 0 { 255 } else { ((y * 17 + x * 31) % 256) as u8 };
                edge_pixels[y * 64 + x] = [255, 128, 0, a];
            }
        }
        let edge_content = Content {
            pixels: &edge_pixels,
            columns: 64,
            rows: 64,
            origin: [0., 0.],
            density: [1., 1.],
        };
        for &light in lights {
            for &strength in &[0.0, 0.25, 0.5, 0.75, 0.8, 1.0, 1.5, 2.0] {
                let shade = BuiltinShade {
                    kind: Builtin::Glow,
                    time: 0.,
                    size: [64., 64.],
                    arguments: arguments(&[light, [6., 0., 0., 0.], [strength, 0., 0., 0.]]),
                    starts: &[],
                    columns: 0,
                    passes: &[],
                };
                assert_eq!(shade.draw_base(&edge_content).unwrap(), glow_ref(&shade, &edge_content));
            }
        }
    }

    #[test]
    fn mosaic_fast_path_matches_reference_across_sizes_and_edges() {
        let baseline_mosaic = |shade: &BuiltinShade<'_>, content: &Content<'_>| -> Vec<u8> {
            let grid: [f32; 2] = from_fn(|i| shade.arguments[0][i].floor().max(1.));
            let (step, coarse, fine) = (shade.number(1, 0.08), positive(shade.arguments[2][0], 2.), positive(shade.arguments[2][1], 4.));
            let cell: [f32; 2] = from_fn(|i| shade.size[i] / grid[i]);
            let rows = shade.starts.len().checked_div(shade.columns).unwrap_or(0);
            let width = content.columns;
            let point = |index: usize, axis: usize| (index as f32 + 0.5 - content.origin[axis]) / content.density[axis];
            let mut out = vec![0; content.pixels.len() * 4];
            let pixels = out.as_chunks_mut::<4>().0;
            let clamp = |[r, g, b, a]: [u8; 4]| [r.min(a), g.min(a), b.min(a), a];
            let reveal = |line: &mut [[u8; 4]], start: usize| {
                for (pixel, &source) in line.iter_mut().zip(&content.pixels[start..]) {
                    *pixel = clamp(source);
                }
            };
            let at = |v: f32, i: usize, count: usize| {
                let index = floor(v / cell[i]).max(0.).min(grid[i] - 1.);
                (((index + 0.5) / grid[i] * count as f32) as usize).min(count - 1)
            };
            let stage = shade.time / step;
            let mut runs = Vec::new();
            if rows == 0 {
                if stage < 0. {
                    return out;
                }
                if stage >= 2. {
                    reveal(pixels, 0);
                    return out;
                }
                runs.push((0, width, 0));
            } else {
                let mut from = 0;
                let mut column = at(point(0, 0), 0, shade.columns);
                for x in 1..width {
                    let next = at(point(x, 0), 0, shade.columns);
                    if next != column {
                        runs.push((from, x, column));
                        from = x;
                        column = next;
                    }
                }
                runs.push((from, width, column));
            }
            let center = |v: f32, i: usize, parts: f32| {
                let block = cell[i] / parts;
                let shift = shade.arguments[3][i] * block;
                (floor((v - shift) / block) + 0.5) * block + shift
            };
            let mut centers: [Option<Vec<f32>>; 2] = [None, None];
            let mut previous: Option<(usize, [u32; 2])> = None;
            for y in 0..content.rows {
                let py = point(y, 1);
                let row = if rows == 0 { 0 } else { at(py, 1, rows) };
                let cy = [coarse, fine].map(|parts| center(py, 1, parts));
                for &(from, to, column) in &runs {
                    let stage = if rows == 0 { stage } else { (shade.time - shade.starts[row * shade.columns + column]) / step };
                    if stage < 0. {
                        continue;
                    }
                    let start = y * width + from;
                    let end = y * width + to;
                    if stage >= 2. {
                        reveal(&mut pixels[start..end], start);
                        continue;
                    }
                    let kind = if stage < 1. { 0 } else { 1 };
                    if let Some((last, ys)) = previous && last == row && ys[kind] == cy[kind].to_bits() {
                        pixels.copy_within(start - width..end - width, start);
                    } else {
                        let xs = centers[kind].get_or_insert_with(|| {
                            let parts = [coarse, fine][kind];
                            (0..width).map(|x| center(point(x, 0), 0, parts)).collect()
                        });
                        let mut offset = start;
                        for span in xs[from..to].chunk_by(|a, b| a.to_bits() == b.to_bits()) {
                            let sample = content.sample([span[0], cy[kind]]).map(|v| (v * 255. + 0.5) as u8);
                            pixels[offset..offset + span.len()].fill(clamp(sample));
                            offset += span.len();
                        }
                    }
                }
                previous = Some((row, cy.map(f32::to_bits)));
            }
            out
        };
        let mut seed = 0xd6e8_feb8_6659_fd93u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            seed
        };
        let times = [-0.2, -0.0, 0.0, 0.04, 0.08, 0.12, 0.16, 0.25, 0.5, 1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
        let starts_4x3: [f32; 12] = [-0.5, 0.0, 0.06, 0.14, 0.22, 0.30, 0.02, 0.18, 0.40, 0.10, f32::NAN, f32::INFINITY];
        let starts_hidden: [f32; 12] = [10.0; 12];
        for &(w, h) in &[(1usize, 1usize), (17, 3), (32, 31), (64, 65), (97, 53)] {
            for mode in 0..3 {
                let pixels: Vec<[u8; 4]> = (0..w * h)
                    .map(|i| {
                        let v = next().to_le_bytes();
                        let a = match mode {
                            0 => 255,
                            1 => 0,
                            _ => match (i / 16) % 4 {
                                0 => 0,
                                1 => 255,
                                _ => v[3],
                            },
                        };
                        [v[0], v[1], v[2], a]
                    })
                    .collect();
                for &(density, origin) in &[
                    ([1.0, 1.0], [0.0, 0.0]),
                    ([2.0, 2.0], [0.3, -1.7]),
                    ([0.75, 1.25], [-0.0, 5.25]),
                ] {
                    let content = Content { pixels: &pixels, columns: w, rows: h, origin, density };
                    let size = [w as f32 / density[0], h as f32 / density[1]];
                    for &(starts, cols) in &[(&[][..], 0usize), (&starts_4x3[..], 4usize), (&starts_hidden[..], 4usize)] {
                        for &shift in &[[0.0, 0.0, 0.0, 0.0], [0.25, -0.5, 0.0, 0.0]] {
                            for &step in &[0.08, 0.0, f32::NAN] {
                                for &time in &times {
                                    let shade = BuiltinShade {
                                        kind: Builtin::Mosaic,
                                        time,
                                        size,
                                        arguments: arguments(&[[4.0, 3.0, 0.0, 0.0], [step, 0.0, 0.0, 0.0], [2.0, 4.0, 0.0, 0.0], shift]),
                                        starts,
                                        columns: cols,
                                        passes: &[],
                                    };
                                    assert_eq!(
                                        shade.draw_base(&content).unwrap(),
                                        baseline_mosaic(&shade, &content),
                                        "mosaic mismatch {w}x{h} mode={mode} d={density:?} o={origin:?} cols={cols} shift={shift:?} step={step} time={time}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        let edge_pixels: Vec<[u8; 4]> = (0..64 * 32).map(|i| [(i * 17) as u8, (i * 31) as u8, (i * 53) as u8, (i * 7) as u8]).collect();
        for &(density, origin) in &[([1.0, -1.0], [0.0, 100.0]), ([-1.5, 0.5], [10.0, -5.0]), ([f32::MIN_POSITIVE, 2.0], [0.0, 0.0])] {
            let content = Content { pixels: &edge_pixels, columns: 64, rows: 32, origin, density };
            let shade = BuiltinShade {
                kind: Builtin::Mosaic,
                time: 0.12,
                size: [64.0, 32.0],
                arguments: arguments(&[[4.0, 2.0, 0.0, 0.0], [0.08, 0.0, 0.0, 0.0], [2.0, 4.0, 0.0, 0.0]]),
                starts: &starts_4x3,
                columns: 4,
                passes: &[],
            };
            assert_eq!(shade.mosaic(&content), baseline_mosaic(&shade, &content));
        }
        let large_pixels: Vec<[u8; 4]> = (0..640 * 480)
            .map(|i| {
                let a = match (i / 16) % 4 {
                    0 => 0,
                    1 => 255,
                    _ => (i * 29) as u8,
                };
                [(i * 13) as u8, (i * 37) as u8, (i * 71) as u8, a]
            })
            .collect();
        let large_content = Content { pixels: &large_pixels, columns: 640, rows: 480, origin: [0.0, 0.0], density: [1.0, 1.0] };
        for &(starts, cols, time) in &[
            (&[][..], 0usize, 0.5),
            (&[][..], 0usize, 0.04),
            (&[][..], 0usize, 0.12),
            (&starts_4x3[..], 4usize, 0.18),
        ] {
            let shade = BuiltinShade {
                kind: Builtin::Mosaic,
                time,
                size: [640.0, 480.0],
                arguments: arguments(&[[16.0, 12.0, 0.0, 0.0], [0.08, 0.0, 0.0, 0.0], [2.0, 4.0, 0.0, 0.0]]),
                starts,
                columns: cols,
                passes: &[],
            };
            assert_eq!(shade.draw_base(&large_content).unwrap(), baseline_mosaic(&shade, &large_content));
        }
    }

    #[test]
    fn pixellate_fast_path_matches_reference_across_sizes_alphas_and_edges() {
        let reference = |content: &Content<'_>, cell: f32| -> Vec<u8> {
            let point = |index: usize, axis: usize| (index as f32 + 0.5 - content.origin[axis]) / content.density[axis];
            let mut out = vec![0u8; content.pixels.len() * 4];
            for (y, row) in out.as_chunks_mut::<4>().0.chunks_exact_mut(content.columns).enumerate() {
                let py = point(y, 1);
                for (x, out_px) in row.iter_mut().enumerate() {
                    let px = point(x, 0);
                    let sx = (floor(px / cell) + 0.5) * cell;
                    let sy = (floor(py / cell) + 0.5) * cell;
                    let [r, g, b, a] = content.sample([sx, sy]).map(|v| (v * 255. + 0.5) as u8);
                    *out_px = [r.min(a), g.min(a), b.min(a), a];
                }
            }
            out
        };
        let mut rng = 0x517c_c1b7u32;
        let mut next = || {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            rng
        };
        let mut checked = 0usize;
        for &(columns, rows) in &[(1, 1), (1, 17), (17, 1), (2, 2), (3, 5), (4, 4), (7, 9), (33, 19), (127, 63)] {
            for alpha_mode in 0..4u8 {
                let pixels: Vec<[u8; 4]> = (0..columns * rows)
                    .map(|_| {
                        let [r, g, b, ra] = next().to_le_bytes();
                        match alpha_mode {
                            0 => [0, 0, 0, 0],
                            1 => [r, g, b, 255],
                            2 => [r.min(ra), g.min(ra), b.min(ra), ra],
                            _ => [r, g, b, if ra & 7 == 0 { 0 } else { ra }],
                        }
                    })
                    .collect();
                for &density in &[[1., 1.], [2., 2.], [0.75, 1.25], [0.5, 3.], [f32::MIN_POSITIVE, 2.], [f32::MAX, f32::MAX]] {
                    for &origin in &[[0., 0.], [-0.0, 0.0], [0.3, -1.7], [-5.5, 12.25], [1000., -1000.], [f32::MAX, -f32::MAX]] {
                        let content = Content { pixels: &pixels, columns, rows, origin, density };
                        for &given in &[
                            -0.0,
                            0.0,
                            0.25,
                            0.5,
                            1.0,
                            2.0,
                            3.0,
                            5.5,
                            6.0,
                            16.0,
                            64.0,
                            -4.0,
                            f32::MIN_POSITIVE,
                            f32::MAX,
                            f32::INFINITY,
                            f32::NEG_INFINITY,
                            f32::NAN,
                        ] {
                            let shade = BuiltinShade {
                                kind: Builtin::Pixellate,
                                time: 0.0,
                                size: [columns as f32, rows as f32],
                                arguments: arguments(&[[given, 0., 0., 0.]]),
                                starts: &[],
                                columns: 0,
                                passes: &[],
                            };
                            let cell = shade.number(0, 6.);
                            assert_eq!(
                                shade.draw_base(&content).unwrap(),
                                reference(&content, cell),
                                "{columns}x{rows} a={alpha_mode} d={density:?} o={origin:?} cell={given}"
                            );
                            checked += 1;
                        }
                    }
                }
            }
        }
        let (lw, lh) = (640, 480);
        let large_pixels: Vec<[u8; 4]> = (0..lw * lh)
            .map(|i| {
                let [r, g, b, ra] = next().to_le_bytes();
                let a = if (i / 16) % 4 == 0 { 0 } else if (i / 16) % 4 == 1 { 255 } else { ra };
                [r, g, b, a]
            })
            .collect();
        for &(density, origin, given) in &[
            ([1., 1.], [0., 0.], 0.5),
            ([1., 1.], [0., 0.], 1.0),
            ([1., 1.], [0., 0.], 2.0),
            ([1., 1.], [0., 0.], 3.0),
            ([1., 1.], [0.3, -0.7], 5.5),
            ([2., 2.], [0., 0.], 6.0),
            ([2., 1.5], [-2.25, 1.75], 4.0),
            ([1., 1.], [0., 0.], f32::NAN),
            ([1., 1.], [0., 0.], f32::INFINITY),
            ([1., 1.], [0., 0.], -0.0),
        ] {
            let content = Content { pixels: &large_pixels, columns: lw, rows: lh, origin, density };
            let shade = BuiltinShade {
                kind: Builtin::Pixellate,
                time: 0.0,
                size: [lw as f32 / density[0], lh as f32 / density[1]],
                arguments: arguments(&[[given, 0., 0., 0.]]),
                starts: &[],
                columns: 0,
                passes: &[],
            };
            let cell = shade.number(0, 6.);
            assert_eq!(shade.draw_base(&content).unwrap(), reference(&content, cell));
            checked += 1;
        }
        assert!(checked > 22_000);
    }
}
