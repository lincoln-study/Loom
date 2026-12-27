use super::super::{Frame as Recorded, LoomPathPlace, PathStyleKey, Shape, corners, loom_path_begin, loom_path_trace, mix_u64, outline, rect, stage};
use super::{
    Batch, Error, Item, MAX_GROUP_DEPTH, Quad,
    exit_groups::{adjust_opacity, copy_shape, slide, stretch, stretched},
    placement,
    scene_batch::{self, Line, placed},
    soft,
    transform::{contour, straightened},
};
use loom_render::{
    drawing::{self, ExitMoment, ExitSlides},
    geometry::Affine,
    motion::effects::{FIN_COUNT, STEP_INTERVAL, STOPPED_ALPHA, fin_alpha},
};
use std::{ops::Range, rc::Rc, sync::Arc};
use tiny_skia::Transform;

#[derive(Clone, Copy)]
struct Spin {
    at: usize,
    corner: [f64; 2],
    base: Affine,
    shown: Affine,
    under: Option<u32>,
}

#[derive(Clone, Copy)]
pub(super) struct Turned {
    back: Affine,
    shown: Option<Affine>,
}

impl Spin {
    fn turned(&self, slides: &ExitSlides, since: f64, moment: ExitMoment) -> Option<Turned> {
        let held = placed(slides.held(self.at, self.corner, since)?).then(self.base);
        let back = self.shown.inverse().filter(|_| held == self.shown)?;
        let shown = slides.turned(self.at, self.corner, since, moment);
        Some(Turned { back, shown: shown.map(|turn| placed(turn).then(self.base)) })
    }
}

pub(super) enum Pen {
    Kept,
    Up,
    Down { width: f32, dash: Vec<f32> },
    Box(Quad),
}

#[derive(Clone)]
pub(super) enum Trace {
    Still,
    Shape(Rc<scene_batch::Trace>),
    Points(Rc<[u8]>, Rc<[f32]>),
    Contour(Quad, f64),
    Boxed(Quad),
    Line(Line),
    Soft(Rc<Soft>),
}

impl Trace {
    fn pen(&self, slides: Option<&ExitSlides>, t: Affine, moment: ExitMoment) -> Option<Pen> {
        match self {
            Self::Shape(shape) => trace(&shape.verbs, &shape.points, t),
            Self::Points(verbs, points) => trace(verbs, points, t),
            Self::Boxed(q) if t.straight() => return Some(Pen::Box(straightened(*q, t))),
            Self::Boxed(q) => contour(*q, 0., t),
            Self::Contour(q, inset) => contour(*q, *inset, t),
            Self::Line(line) => return Some(line.pen(slides?, t, moment)),
            Self::Still | Self::Soft(_) => return None,
        }
        Some(Pen::Kept)
    }
}

pub(super) fn trace(verbs: &[u8], points: &[f32], t: Affine) {
    loom_path_begin();
    loom_path_trace(verbs.into(), points.into(), LoomPathPlace { a: t.a, b: t.b, c: t.c, d: t.d, tx: t.tx, ty: t.ty });
}

pub(super) struct Soft {
    pub record: Rc<Recorded>,
    pub slides: Arc<ExitSlides>,
    pub at: usize,
    pub blur: f64,
    pub scale: f64,
    pub span: usize,
}

impl Soft {
    pub(super) fn replay(&self, moment: ExitMoment, factor: f64, slid: Option<drawing::Slid>, scale: f64, by: [f64; 2]) -> Result<(), Error> {
        let place = |value: f32, axis: usize| (f64::from(value) * scale + by[axis]) as f32;
        soft::loom_blur_begin();
        let copied = stage(|s| {
            for item in &self.record.items {
                let mut shape = copy_shape(&item.shape, &self.record, &mut s.frame, 0, Default::default())?;
                if let Some(slid) = slid {
                    slide(&mut shape, slid);
                }
                adjust_opacity(&mut shape, &mut s.frame.stops, factor);
                let mut clip = item.clip;
                if scale != 1. || by != [0.; 2] {
                    stretch(&mut shape, scale, place);
                    if let Shape::Text(_, _, _, _, size, zooms, ..) = &mut shape {
                        *zooms = s.zooms(*size);
                    }
                    clip = stretched(&clip, scale, place);
                }
                if let Shape::Path(outline, _) = &shape {
                    s.layers.record(s.keeps_steps(&outline.area), s.frame.items.len(), &outline.contours);
                }
                s.frame.items.push(Item { clip, shape, curve: item.curve });
            }
            Ok(())
        });
        let blur = self.slides.blur(self.at, moment).unwrap_or(self.blur);
        soft::loom_blur_end((blur * self.scale * scale) as f32);
        copied
    }
}

#[derive(Clone, Copy)]
pub(super) struct Fin {
    pub index: usize,
    pub since: f64,
}

impl Fin {
    fn alpha(self, now: f64) -> f64 {
        let phase = ((now / STEP_INTERVAL).floor() as i64).rem_euclid(FIN_COUNT);
        fin_alpha(FIN_COUNT - self.index as i64 + phase, 0).max(STOPPED_ALPHA)
    }
}

#[derive(Clone)]
pub(super) struct Note {
    at: usize,
    key: u64,
    t: Affine,
    under: Option<u32>,
    trace: Trace,
    fin: Option<Fin>,
    is_keyed: bool,
}

impl Note {
    pub(super) fn soft(&self) -> Option<&Soft> {
        match &self.trace {
            Trace::Soft(soft) => Some(soft),
            _ => None,
        }
    }

    pub(super) fn shade(&self, now: f64) -> f64 {
        self.fin.map_or(1., |fin| fin.alpha(now) / fin.alpha(fin.since))
    }
}

#[derive(Default)]
pub(super) struct Journal {
    pub motion: Option<(Arc<ExitSlides>, f64)>,
    notes: Vec<Note>,
    turns: Vec<Spin>,
    is_placed: bool,
}

impl Journal {
    pub(super) fn len(&self) -> usize {
        self.notes.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.notes.is_empty() && self.turns.is_empty()
    }

    pub(super) fn truncate(&mut self, count: usize) {
        self.notes.truncate(count);
    }

    pub(super) fn cleared(mut self) -> Self {
        self.notes.clear();
        self.turns.clear();
        self.motion = None;
        self
    }

    pub(super) fn within(&self, items: &Range<usize>) -> Range<usize> {
        let first = self.notes.partition_point(|note| note.at + MAX_GROUP_DEPTH <= items.start);
        first..first + self.notes[first..].partition_point(|note| note.at < items.end)
    }

    pub(super) fn found(&self, notes: Range<usize>, record: &[Item], items: &Range<usize>) -> Vec<(usize, &Note)> {
        let notes = self.notes.get(notes).unwrap_or_default();
        if self.is_placed {
            return notes.iter().map(|note| (note.at, note)).collect();
        }
        let place = |note: &'_ Note| {
            let mut near = note.at.max(items.start)..items.end.min(note.at + MAX_GROUP_DEPTH);
            near.find(|&at| record.get(at).and_then(|item| key(&item.shape)) == Some(note.key))
        };
        let mut found: Vec<_> = notes.iter().filter_map(|note| Some((place(note)?, note))).collect();
        found.sort_by_key(|(at, _)| *at);
        found.dedup_by_key(|(at, _)| *at);
        found
    }

    pub(super) fn part(&self, notes: Range<usize>, items: &Range<usize>) -> Self {
        let notes: Vec<_> = stage(|s| {
            let found = self.found(notes, &s.frame.items, items);
            found.into_iter().map(|(at, note)| Note { at, ..note.clone() }).collect()
        });
        let turns = if notes.iter().any(|note| note.under.is_some()) { self.turns.clone() } else { Vec::new() };
        Self { motion: self.motion.clone(), notes, turns, is_placed: true }
    }

    pub(super) fn shift(&mut self, shift: impl Fn(usize) -> usize) {
        for note in &mut self.notes {
            note.at = shift(note.at);
        }
    }

    pub(super) fn append(&mut self, below: &Self) {
        let count = self.turns.len() as u32;
        let under = |under: Option<u32>| under.map(|turn| turn + count);
        self.turns.extend(below.turns.iter().map(|turn| Spin { under: under(turn.under), ..*turn }));
        self.notes.extend(below.notes.iter().map(|note| Note { under: under(note.under), ..note.clone() }));
        self.motion = self.motion.take().or_else(|| below.motion.clone());
    }

    pub(super) fn turned(&self, moment: ExitMoment) -> Vec<Option<Turned>> {
        let Some((slides, since)) = &self.motion else { return vec![None; self.turns.len()] };
        self.turns.iter().map(|turn| turn.turned(slides, *since, moment)).collect()
    }

    pub(super) fn redrawn(&self, note: &Note, shape: &Shape, turned: &[Option<Turned>], moment: ExitMoment) -> Option<Option<Shape>> {
        let (mut t, mut moves, mut under) = (note.t, note.is_keyed, note.under);
        while let Some(turn) = under {
            under = self.turns[turn as usize].under;
            if let Some(Turned { back, shown }) = turned[turn as usize] {
                moves = true;
                t = shown.map_or(t, |shown| t.then(back).then(shown));
            }
        }
        if moves && t.is_finite() { self.drawn(note, shape, t, moment) } else { None }
    }

    fn drawn(&self, note: &Note, shape: &Shape, t: Affine, moment: ExitMoment) -> Option<Option<Shape>> {
        let pen = || note.trace.pen(self.motion.as_ref().map(|(slides, _)| &**slides), t, moment);
        Some(Some(match shape {
            Shape::Masked(inner, clips) => match self.drawn(note, inner, t, moment)? {
                Some(inner) => Shape::Masked(Box::new(inner), clips.clone()),
                None => return Some(None),
            },
            Shape::Quad(_, _, fill, edges, border) => match pen()? {
                Pen::Box(q) => {
                    let ([x, y, w, h], [tl, tr, br, bl]) = (placement(q.shape.frame), q.shape.radii);
                    Shape::Quad(rect(x, y, w, h), corners(tl, tr, br, bl), *fill, gpui::Edges::all(gpui::px(q.border)), *border)
                }
                Pen::Kept if *edges == Default::default() => Shape::Path(stage(|s| outline(s, PathStyleKey::Fill(false)))?, *fill),
                _ => return None,
            },
            Shape::Path(old, fill) => {
                let mut style = old.contours.style;
                let dash = match pen()? {
                    Pen::Up => return Some(None),
                    Pen::Box(_) => return None,
                    Pen::Kept => old.contours.dash.to_vec(),
                    Pen::Down { width: wide, dash } => {
                        if let PathStyleKey::Stroke { width, .. } = &mut style {
                            *width = wide.to_bits();
                        }
                        dash
                    }
                };
                let turned = stage(|s| {
                    s.dash.extend(dash);
                    outline(s, style)
                });
                Shape::Path(turned?, *fill)
            }
            Shape::Turned(old) => {
                let [a, b, c, d, x, y] = [t.a, t.b, t.c, t.d, t.tx, t.ty].map(|v| v as f32);
                Shape::Turned(Rc::new(old.turned(Transform::from_row(a, b, c, d, x, y))))
            }
            _ => return None,
        }))
    }

    pub(super) fn softened(&self, notes: Range<usize>) -> impl Iterator<Item = &[Item]> {
        self.notes.get(notes).unwrap_or_default().iter().filter_map(|note| Some(&note.soft()?.record.items[..]))
    }
}

fn key(shape: &Shape) -> Option<u64> {
    match shape {
        Shape::Path(outline, _) => Some(outline.key),
        Shape::Turned(turned) => Some(turned.place.bits().iter().fold(turned.id, |key, &bits| mix_u64(key, bits.into()))),
        Shape::Image(image) => Some(place_key(Arc::as_ptr(&image.data).addr() as u64, &image.bounds)),
        Shape::Quad(bounds, ..) | Shape::Group(_, bounds) => Some(place_key(0, bounds)),
        Shape::Masked(inner, _) => key(inner),
        _ => None,
    }
}

fn place_key(id: u64, bounds: &gpui::Bounds<gpui::Pixels>) -> u64 {
    let sides = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()];
    sides.into_iter().fold(id, |key, side| mix_u64(key, f32::from(side).to_bits().into()))
}

impl Batch<'_> {
    pub(super) fn turn(&mut self, at: usize, corner: [f64; 2], base: Affine, shown: Affine) {
        let under = self.spinning.replace(self.journal.turns.len() as u32);
        self.journal.turns.push(Spin { at, corner, base, shown, under });
    }

    pub(super) fn spins_from(&self) -> Option<usize> {
        self.spinning.is_some().then(|| stage(|s| s.frame.items.len()))
    }

    pub(super) fn fin(&mut self, start: usize, fin: Fin) {
        if self.journal.notes.last().is_none_or(|note| note.at != start) {
            self.note(start, Affine::IDENTITY, false, || Trace::Still);
        }
        if let Some(note) = self.journal.notes.last_mut().filter(|note| note.at == start) {
            note.fin = Some(fin);
        }
    }

    pub(super) fn spins(&mut self, from: Option<usize>, t: Affine, trace: impl FnOnce() -> Trace) {
        if let Some(start) = from {
            self.note(start, t, false, trace);
        }
    }

    pub(super) fn note(&mut self, start: usize, t: Affine, is_keyed: bool, trace: impl FnOnce() -> Trace) {
        let key = stage(|s| match s.frame.items.get(start..) {
            Some([item]) => key(&item.shape),
            _ => None,
        });
        if let Some(key) = key {
            self.journal.notes.pop_if(|note| note.at == start);
            self.journal.notes.push(Note { at: start, key, t, under: self.spinning, trace: trace(), fin: None, is_keyed });
        }
    }

    pub(super) fn soft(&mut self, start: usize, soft: Soft) {
        let key = stage(|s| s.frame.items.get(start).and_then(|item| key(&item.shape)));
        self.journal.truncate(self.journal.notes.partition_point(|note| note.at < start));
        if let Some(key) = key {
            let trace = Trace::Soft(Rc::new(soft));
            self.journal.notes.push(Note { at: start, key, t: Affine::IDENTITY, under: None, trace, fin: None, is_keyed: false });
        }
    }
}
