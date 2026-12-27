use crate::{Frame, Projected, Triangle, math::*};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialPoint {
    pub world: [f32; 3],
    pub normal: [f32; 3],
    pub local: [f32; 3],
    pub local_normal: [f32; 3],
    pub color: [f32; 4],
    pub screen: [f32; 2],
}

pub trait MaterialShader: std::fmt::Debug + Send + Sync {
    fn cost(&self) -> f64;
    fn is_flat(&self) -> bool {
        false
    }
    fn shade(&self, p: MaterialPoint) -> [f32; 4];
    fn shade_all(&self, points: &[MaterialPoint], colors: &mut [[f32; 4]]) {
        for (color, &p) in colors.iter_mut().zip(points) {
            *color = self.shade(p);
        }
    }
}

const ROOM: usize = 64;
const SIZES: usize = 5;
const WORK: f64 = 1e8;
const STILL_WORK: f64 = 6e9;
const MARGIN: f64 = 0.75;

#[derive(Default)]
pub(crate) struct Shades {
    colors: Vec<[u32; 4]>,
    waiting: Vec<Waiting>,
}

#[derive(Clone, Copy)]
struct Waiting {
    index: usize,
    x: usize,
    y: usize,
    place: Place,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Pixel(usize, usize),
    Block(usize, usize),
}

impl Shades {
    pub fn bytes(&self) -> usize {
        self.colors.capacity() * size_of::<[u32; 4]>() + self.waiting.capacity() * size_of::<Waiting>()
    }

    #[inline]
    pub fn found(&self, frame: &Frame, i: usize, ids: [u32; 4], id: u32) -> Option<u32> {
        let colors = self.colors.get(i)?;
        frame.is_shaded_alone(id).then(|| colors[ids.iter().position(|&other| other == id).unwrap_or(0)])
    }
}

#[derive(Clone)]
struct Reach {
    bounds: [usize; 4],
    rows: [usize; 2],
    blocks: [f64; SIZES],
    flats: Vec<u32>,
}

struct Load {
    surface: usize,
    bounds: [usize; 4],
    rows: [usize; 2],
    flats: Vec<u32>,
    costs: [f64; SIZES],
    shared_from: usize,
    before: usize,
    shift: usize,
}

impl Load {
    fn least(&self) -> f64 {
        self.costs[SIZES - 1]
    }
}

fn fit(loads: &mut [Load], share: f64, remembers: bool) -> f64 {
    let mut sum = 0.;
    for load in loads.iter_mut().filter(|load| load.shift < SIZES) {
        let known = if remembers && load.before < SIZES { load.before } else { 0 };
        let fits = |&shift: &usize| load.costs[shift] <= share * if shift < known { MARGIN } else { 1. };
        load.shift = (0..SIZES - 1).find(fits).unwrap_or(SIZES - 1);
        sum += load.costs[load.shift];
    }
    sum
}

fn settle(loads: &mut [Load], halvings: &mut u32) {
    let mut order: Vec<_> = (0..loads.len()).collect();
    order.sort_by(|&a, &b| loads[b].least().total_cmp(&loads[a].least()));
    let mut sum = 0.;
    for &i in &order {
        if loads[i].least() <= WORK && loads[i].before < SIZES {
            loads[i].shift = SIZES - 1;
            sum += loads[i].least();
        }
    }
    for &i in &order {
        if sum > WORK && loads[i].shift < SIZES {
            loads[i].shift = SIZES;
            sum -= loads[i].least();
        }
    }
    for &i in order.iter().rev() {
        if loads[i].shift == SIZES && sum + loads[i].least() <= WORK * MARGIN {
            loads[i].shift = SIZES - 1;
            sum += loads[i].least();
        }
    }
    let before = std::mem::take(halvings);
    while *halvings < 27 {
        let share = WORK / f64::from(1u32 << *halvings);
        let grows = *halvings < before;
        if !(grows && fit(loads, share, false) > WORK * MARGIN) && fit(loads, share, true) <= WORK {
            break;
        }
        *halvings += 1;
    }
}

pub(crate) struct Samples {
    shift: usize,
    corners: Vec<[f32; 3]>,
    flats: Vec<u32>,
    rows: [usize; 2],
    costs: [f64; SIZES],
    shared_from: usize,
    bounds: [usize; 4],
    shared: bool,
    columns: usize,
    left: usize,
    top: usize,
    pixels: Vec<OnceLock<(usize, u32)>>,
    edges: Mutex<HashMap<(usize, usize), u32>>,
}

impl Samples {
    fn index(&self, x: usize, y: usize) -> usize {
        ((y >> self.shift) - self.top) * self.columns + ((x >> self.shift) - self.left)
    }

    fn work(&self) -> f64 {
        self.costs.get(self.shift).copied().unwrap_or(0.)
    }

    fn has_blocks(&self) -> bool {
        (1..SIZES).contains(&self.shift)
    }

    fn new(bounds: [usize; 4], costs: [f64; SIZES], shared_from: usize, shift: usize) -> Self {
        let [left, top, right, bottom] = bounds.map(|v| v >> shift);
        let columns = right - left + 1;
        let count = if (1..SIZES).contains(&shift) { columns * (bottom - top + 1) } else { 0 };
        Self {
            shift,
            corners: Vec::new(),
            flats: Vec::new(),
            rows: [top, bottom],
            costs,
            shared_from,
            bounds,
            shared: shift >= shared_from,
            columns,
            left,
            top,
            pixels: vec![OnceLock::new(); count],
            edges: Mutex::default(),
        }
    }
}

fn mix<const N: usize>([a, b, c]: [[f32; N]; 3], w: [f32; 3]) -> [f32; N] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * w[1] + (c[i] - a[i]) * w[2])
}

fn point_at(v: &Projected) -> MaterialPoint {
    let w = if v.clip[3] != 0. { v.clip[3] } else { 1. };
    MaterialPoint {
        world: v.world,
        normal: v.normal,
        local: v.local,
        local_normal: v.local_normal,
        color: v.color,
        screen: [v.clip[0], -v.clip[1]].map(|at| at / w * 0.5 + 0.5),
    }
}

fn visit_quads(line: &[[u32; 4]], mut load: impl FnMut(usize, usize)) {
    let mut brushes = [(0, 0); 8];
    for (x, ids) in line.iter().enumerate() {
        if *ids == [0; 4] {
            continue;
        }
        for &id in ids {
            let brush = &mut brushes[id as usize & 7];
            if brush.0 == id && x < brush.1 {
                continue;
            }
            *brush = (id, x + 4);
            if id != 0 {
                load(x, id as usize - 1);
            }
        }
    }
}

impl Frame {
    pub(crate) fn sample_bytes(&self) -> usize {
        self.samples.capacity() * size_of::<Option<Samples>>()
            + self
                .samples
                .iter()
                .flatten()
                .map(|s| {
                    let edges = s.edges.lock().unwrap_or_else(|e| e.into_inner());
                    s.corners.capacity() * size_of::<[f32; 3]>()
                        + s.flats.capacity() * size_of::<u32>()
                        + s.pixels.capacity() * size_of::<OnceLock<(usize, u32)>>()
                        + edges.capacity() * size_of::<((usize, usize), u32)>()
                })
                .sum::<usize>()
    }

    pub(crate) fn prepare_shaders(&mut self) {
        self.samples.clear();
        if !self.surfaces.iter().any(|s| s.shader.is_some()) {
            return;
        }
        self.samples.resize_with(self.surfaces.len(), || None);
        let nothing = Reach {
            bounds: [usize::MAX, usize::MAX, 0, 0],
            rows: [usize::MAX, 0],
            blocks: [0.; SIZES],
            flats: Vec::new(),
        };
        let mut reaches = vec![nothing; self.surfaces.len()];
        for (i, t) in self.triangles.iter().enumerate() {
            let Some(program) = &self.surfaces[t.surface as usize].shader else { continue };
            let Reach { bounds: b, rows, blocks, flats } = &mut reaches[t.surface as usize];
            *rows = [rows[0].min(t.min_y), rows[1].max(t.max_y)];
            if program.is_flat() && self.is_flat(t) {
                flats.push(i as u32);
                continue;
            }
            b[0] = b[0].min(t.min_x);
            b[1] = b[1].min(t.min_y);
            b[2] = b[2].max(t.max_x);
            b[3] = b[3].max(t.max_y);
            let [a, b, c] = t.corners(self).map(|v| v.screen);
            let area =
                ((b[0] - a[0]) as f64 * (c[1] - a[1]) as f64 - (b[1] - a[1]) as f64 * (c[0] - a[0]) as f64).abs() * 0.5;
            for (k, sum) in blocks.iter_mut().enumerate() {
                let cols = ((t.max_x >> k) - (t.min_x >> k) + 1) as f64;
                let rows = ((t.max_y >> k) - (t.min_y >> k) + 1) as f64;
                *sum += (cols * rows).min(area / (1 << (2 * k)) as f64 + 2. * (cols + rows));
            }
        }
        let mut loads = Vec::new();
        for (i, Reach { bounds, rows, blocks, flats }) in reaches.into_iter().enumerate() {
            let Some(program) = self.surfaces[i].shader.as_ref() else { continue };
            if rows[0] > rows[1] {
                continue;
            }
            let [left, top, right, bottom] = if bounds[0] > bounds[2] { [0; 4] } else { bounds };
            let mut shared_from = SIZES;
            let mut costs = blocks;
            for (shift, cost) in costs.iter_mut().enumerate() {
                let columns = (right >> shift) - (left >> shift) + 1;
                let rows = (bottom >> shift) - (top >> shift) + 1;
                let all = (columns * rows) as f64;
                if shift > 0 && *cost > 2. * all {
                    shared_from = shared_from.min(shift);
                }
                if shift >= shared_from {
                    *cost = cost.min(all);
                }
                *cost = (*cost + flats.len() as f64) * program.cost();
            }
            loads.push(Load {
                surface: i,
                bounds: [left, top, right, bottom],
                rows,
                flats,
                costs,
                shared_from,
                before: self.settled.get(&self.surfaces[i].node).copied().unwrap_or(0),
                shift: SIZES,
            });
        }
        settle(&mut loads, &mut self.halvings);
        self.settled.clear();
        let mut left = WORK;
        for load in loads {
            let known = self.settled.entry(self.surfaces[load.surface].node).or_default();
            *known = load.shift.max(*known);
            let mut samples = Samples::new(load.bounds, load.costs, load.shared_from, load.shift);
            (samples.rows, samples.flats) = (load.rows, load.flats);
            if load.shift == SIZES {
                samples.corners = self.shade_corners(load.surface, &mut left);
            }
            self.samples[load.surface] = Some(samples);
            self.shade_flats(load.surface);
        }
    }

    fn is_flat(&self, t: &Triangle) -> bool {
        let [a, b, c] = t.corners(self).map(|v| (v.normal, v.color, v.local_normal));
        a == b && a == c
    }

    fn shade_flats(&mut self, surface: usize) {
        let (Some(program), Some(samples)) = (&self.surfaces[surface].shader, &self.samples[surface]) else { return };
        let is_done = |&id: &u32| self.triangles[id as usize].even.is_some();
        if samples.shift == SIZES || samples.flats.first().is_none_or(is_done) {
            return;
        }
        for ids in samples.flats.chunks(ROOM) {
            let mut points = [MaterialPoint::default(); ROOM];
            let mut shaded = [[0.; 4]; ROOM];
            for (point, &id) in points.iter_mut().zip(ids) {
                *point = point_at(&self.vertices[self.triangles[id as usize].vertices[0] as usize]);
            }
            program.shade_all(&points[..ids.len()], &mut shaded[..ids.len()]);
            for (&id, color) in ids.iter().zip(shaded) {
                self.triangles[id as usize].face.even = Some(pack(xyz(color)));
            }
        }
    }

    fn shade_corners(&self, surface: usize, left: &mut f64) -> Vec<[f32; 3]> {
        let (Some(program), Some(span)) = (&self.surfaces[surface].shader, self.spans.get(surface)) else {
            return Vec::new();
        };
        let work = program.cost() * span.len() as f64;
        if work > *left {
            return Vec::new();
        }
        *left -= work;
        let mut colors = Vec::with_capacity(span.len());
        for vertices in self.vertices[span.clone()].chunks(ROOM) {
            let mut points = [MaterialPoint::default(); ROOM];
            let mut shaded = [[0.; 4]; ROOM];
            for (point, v) in points.iter_mut().zip(vertices) {
                *point = point_at(v);
            }
            program.shade_all(&points[..vertices.len()], &mut shaded[..vertices.len()]);
            let finite = |color| xyz(color).map(|c: f32| if c.is_finite() { c } else { 0. });
            colors.extend(shaded[..vertices.len()].iter().copied().map(finite));
        }
        colors
    }

    pub(crate) fn finer_bands(&mut self) -> Option<(std::ops::Range<usize>, usize)> {
        let mut order: Vec<_> = self.samples.iter_mut().flatten().collect();
        if !order.iter().any(|s| s.shift > 0) {
            return None;
        }
        order.sort_by(|a, b| a.costs[0].total_cmp(&b.costs[0]));
        let mut work = order.iter().map(|s| s.work()).sum::<f64>();
        let mut start = usize::MAX;
        let mut end = 0;
        let mut changed = false;
        for s in order {
            start = start.min(s.rows[0] / crate::BAND);
            end = end.max(s.rows[1] / crate::BAND + 1);
            let held = s.work();
            if let Some(shift) = s.costs[..s.shift].iter().position(|cost| cost - held <= STILL_WORK - work) {
                work += s.costs[shift] - held;
                let finer = Samples::new(s.bounds, s.costs, s.shared_from, shift);
                *s = Samples { rows: s.rows, flats: std::mem::take(&mut s.flats), ..finer };
                changed = true;
            }
        }
        if !changed {
            return None;
        }
        (0..self.samples.len()).for_each(|surface| self.shade_flats(surface));
        let per_draw = ((end - start) as f64 * (WORK / work).min(1.)) as usize;
        Some((start..end, per_draw.max(1)))
    }

    fn shader_owner(&self, index: usize, t: &Triangle) -> usize {
        if index == 0 {
            return index;
        }
        let prior = &self.triangles[index - 1];
        if prior.surface == t.surface && t.vertices.iter().filter(|i| prior.vertices.contains(i)).count() == 2 {
            let normal = self.vertices[t.vertices[0] as usize].normal;
            if t.vertices.iter().chain(&prior.vertices).all(|&i| self.vertices[i as usize].normal == normal) {
                return index - 1;
            }
        }
        index
    }

    fn is_shaded_alone(&self, id: u32) -> bool {
        let Some(t) = self.triangles.get((id as usize).wrapping_sub(1)) else { return false };
        t.even.is_none() && matches!(&self.samples[t.surface as usize], Some(samples) if samples.shift == 0)
    }

    fn wait(&self, shades: &mut Shades, index: usize, x: usize, y: usize, place: Place) {
        if shades.waiting.len() == ROOM {
            self.settle(shades);
        }
        shades.waiting.push(Waiting { index, x, y, place });
    }

    fn wait_for_block(&self, shades: &mut Shades, samples: &Samples, index: usize, x: usize, y: usize) {
        let t = &self.triangles[index];
        let owner = if samples.shared { 0 } else { self.shader_owner(index, t) };
        let at = samples.index(x, y);
        let place = Place::Block(at, owner);
        let is_same = |w: &Waiting| w.place == place && self.triangles[w.index].surface == t.surface;
        let is_known = match samples.pixels[at].get() {
            Some(&(saved, _)) if saved == owner => true,
            Some(_) => samples.edges.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&(at, owner)),
            None => false,
        };
        if !is_known && !shades.waiting.iter().any(is_same) {
            self.wait(shades, index, x, y, place);
        }
    }

    fn settle(&self, shades: &mut Shades) {
        let Shades { colors, waiting } = shades;
        while let Some(first) = waiting.first() {
            let surface = self.triangles[first.index].surface;
            let is_next = |w: &Waiting| self.triangles[w.index].surface == surface;
            let mut points = [MaterialPoint::default(); ROOM];
            let mut shaded = [[0.; 4]; ROOM];
            let mut count = 0;
            for w in waiting.iter().filter(|w| is_next(w)) {
                points[count] = self.material_point(&self.triangles[w.index], w.x, w.y);
                count += 1;
            }
            if let Some(program) = &self.surfaces[surface as usize].shader {
                program.shade_all(&points[..count], &mut shaded[..count]);
            }
            for (w, color) in waiting.iter().filter(|w| is_next(w)).zip(shaded) {
                let color = pack(xyz(color));
                match (w.place, &self.samples[surface as usize]) {
                    (Place::Pixel(i, sample), _) => colors[i][sample] = color,
                    (Place::Block(at, owner), Some(samples))
                        if samples.pixels[at].get_or_init(|| (owner, color)).0 != owner =>
                    {
                        let mut edges = samples.edges.lock().unwrap_or_else(|e| e.into_inner());
                        edges.entry((at, owner)).or_insert(color);
                    }
                    _ => {}
                }
            }
            waiting.retain(|w| !is_next(w));
        }
    }

    pub(crate) fn prime_shaders(&self, owners: &[[u32; 4]], top: usize, shades: &mut Shades) {
        shades.colors.clear();
        if self.samples.iter().flatten().any(|s| s.shift == 0) {
            shades.colors.resize(owners.len(), [0; 4]);
            for (i, ids) in owners.iter().enumerate() {
                for (sample, &id) in ids.iter().enumerate() {
                    if !ids[..sample].contains(&id) && self.is_shaded_alone(id) {
                        let (x, y) = (i % self.width, top + i / self.width);
                        self.wait(shades, id as usize - 1, x, y, Place::Pixel(i, sample));
                    }
                }
            }
            self.settle(shades);
        }
        if !self.samples.iter().flatten().any(Samples::has_blocks) {
            return;
        }
        for (row, line) in owners.chunks_exact(self.width).enumerate() {
            let y = top + row;
            visit_quads(line, |x, index| {
                let t = &self.triangles[index];
                let Some(samples) = &self.samples[t.surface as usize] else { return };
                if t.even.is_some() || !samples.has_blocks() {
                    return;
                }
                let k = samples.shift;
                let center = |v: usize, limit: usize| (((v >> k) << k) + (1 << (k - 1))).min(limit - 1);
                let cy = center(y, self.height);
                for xx in x..(x + 4).min(self.width) {
                    if xx != x && !line[xx].contains(&(index as u32 + 1)) {
                        continue;
                    }
                    let cx = center(xx, self.width);
                    if !samples.shared {
                        if cx == xx && cy == y {
                            self.wait_for_block(shades, samples, index, xx, y);
                        }
                        continue;
                    }
                    if samples.pixels[samples.index(xx, y)].get().is_some() {
                        continue;
                    }
                    let middle = owners[(cy - top) * self.width + cx].iter().find_map(|&id| {
                        let j = id.checked_sub(1)? as usize;
                        (self.triangles[j].surface == t.surface).then_some(j)
                    });
                    if let Some(j) = middle {
                        self.wait_for_block(shades, samples, j, cx, cy);
                    } else {
                        self.wait_for_block(shades, samples, index, xx, y);
                    }
                }
            });
        }
        self.settle(shades);
    }

    fn material_point(&self, t: &Triangle, x: usize, y: usize) -> MaterialPoint {
        let v = t.corners(self);
        let w = shares(t.weight_at(x, y));
        MaterialPoint {
            world: mix(v.map(|p| p.world), w),
            normal: mix(v.map(|p| p.normal), w),
            local: mix(v.map(|p| p.local), w),
            local_normal: mix(v.map(|p| p.local_normal), w),
            color: mix(v.map(|p| p.color), w),
            screen: [(x as f32 + 0.5) / self.width as f32, (y as f32 + 0.5) / self.height as f32],
        }
    }

    pub(crate) fn shader_color(&self, index: usize, t: &Triangle, x: usize, y: usize) -> Option<u32> {
        let i = t.surface as usize;
        let program = self.surfaces[i].shader.as_ref()?;
        let samples = self.samples.get(i)?.as_ref()?;
        let shade = || pack(xyz(program.shade(self.material_point(t, x, y))));
        let k = samples.shift;
        if k == 0 {
            return Some(shade());
        }
        if k == SIZES {
            let first = self.spans.get(i)?.start;
            let [a, b, c] = t.vertices.map(|v| samples.corners.get(v as usize - first).copied());
            return Some(pack(interpolate([a?, b?, c?], shares(t.weight_at(x, y)))));
        }
        let owner = if samples.shared { 0 } else { self.shader_owner(index, t) };
        let at = samples.index(x, y);
        let &(saved, color) = samples.pixels[at].get_or_init(|| (owner, shade()));
        if owner == saved {
            return Some(color);
        }
        let mut edges = samples.edges.lock().unwrap_or_else(|e| e.into_inner());
        Some(*edges.entry((at, owner)).or_insert_with(shade))
    }
}

#[test]
fn overlapping_quads_keep_the_first_visible_triangle_across_a_block_boundary() {
    let line = [[0; 4], [2; 4], [2; 4], [2; 4], [1, 2, 3, 0], [2; 4]];
    let mut seen = Vec::new();
    visit_quads(&line, |x, index| {
        for i in x..(x + 4).min(line.len()) {
            if i == 4 && line[i].contains(&(index as u32 + 1)) {
                seen.push(index);
            }
        }
    });
    assert_eq!(seen, [1, 0, 2]);
}
