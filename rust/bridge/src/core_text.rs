#![forbid(unsafe_code)]

use crate::{
    border::system::{Chars, Font, Glyph, Line, List, Object, Setter, Text, Typesetter, Written},
    page::{
        fonts::{self, Room as Space},
        host::{Asker, FUNCTION},
    },
};
use loom_render::text::{
    MeasuredLine,
    block_layout::{Backdrop, Block, Options},
    label::{
        self, Wanted,
        flow::{self, Flowed},
        walk::{self, BALANCE, LineSource, Lines, Measure, Room},
    },
    letter_breaks,
    stack::{Stack, Stacking},
};
use loom_runtime::{
    environment::{ink_scale, outline},
    host::{TextCluster, TextFacts, TextFont, TextFrame, TextQuery, TextRow},
    layout::text::BaselineFont,
    model::Value,
    values::{Error, Values},
};
use loom_text_tools::MarkdownSearch;
use std::{
    collections::HashMap,
    ops::Range,
    sync::{LazyLock, Mutex, MutexGuard, OnceLock},
};

const LINE_OFFSET: f64 = 100.;
const WINDOW: usize = 64;
const PROSE: isize = 128;
const FILLER: u16 = 0x6d;
const ELLIPSIS: &str = "\u{2026}";
const MOST_ANSWERS: usize = 1024;
const MOST_BYTES: usize = 1 << 20;
const MOST_OF_ONE: usize = 64 << 10;
const MOST_FONTS: usize = 128;

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Kept {
    fonts: HashMap<Vec<u8>, Option<Object<Font>>>,
    recent: HashMap<Vec<u8>, Vec<u8>>,
    earlier: HashMap<Vec<u8>, Vec<u8>>,
    bytes: usize,
}

impl Kept {
    fn answer(&mut self, question: &[u8]) -> Option<Vec<u8>> {
        if let Some(known) = self.recent.get(question) {
            return Some(known.clone());
        }
        let (question, known) = self.earlier.remove_entry(question)?;
        self.keep(question, known.clone());
        Some(known)
    }

    fn keep(&mut self, question: Vec<u8>, answer: Vec<u8>) {
        let bytes = question.len() + answer.len();
        if bytes > MOST_OF_ONE {
            return;
        }
        if self.recent.len() >= MOST_ANSWERS || self.bytes + bytes > MOST_BYTES {
            (self.earlier, self.bytes) = (std::mem::take(&mut self.recent), 0);
        }
        self.bytes += bytes;
        self.recent.insert(question, answer);
    }
}

pub struct Fonts {
    asker: Asker,
    pub sign: Vec<u8>,
}

impl Fonts {
    pub fn of(asker: Asker) -> Option<Self> {
        let sign = asker.ask_with(FUNCTION, &mut vec![0; 4], |sign| Some(sign.to_vec()))?;
        Some(Self { asker, sign })
    }

    fn kept(&self) -> Option<MutexGuard<'static, Kept>> {
        if self.sign.is_empty() { None } else { KEPT.lock().ok() }
    }

    pub fn known(&self, question: &[u8]) -> Option<Vec<u8>> {
        self.kept()?.answer(question)
    }

    pub fn keep(&self, question: Vec<u8>, answer: Vec<u8>) {
        if let Some(mut kept) = self.kept() {
            kept.keep(question, answer);
        }
    }

    fn font(&self, mut look: Vec<u8>) -> Option<Object<Font>> {
        let key = [&self.sign[..], &look].concat();
        if let Some(known) = self.kept().and_then(|kept| kept.fonts.get(&key).cloned()) {
            return known;
        }
        let font = self.asker.ask_with(FUNCTION, &mut look, Object::<Font>::described);
        if let Some(mut kept) = self.kept() {
            if kept.fonts.len() >= MOST_FONTS {
                kept.fonts.clear();
            }
            kept.fonts.insert(key, font.clone());
        }
        font
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Ask {
    pub label: label::Ask,
    pub first: isize,
    pub exact: bool,
    pub hard_breaks: bool,
    pub prose: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Found {
    pub width: f64,
    pub height: f64,
    pub box_width: f64,
    pub boxes: usize,
    pub mark_at: isize,
    pub wants_mark: bool,
    pub mark_styled: bool,
    pub truncated: bool,
    pub has_source: bool,
    pub is_short: bool,
    pub stacking: Stacking,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Row {
    pub location: isize,
    pub length: isize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub boxed: bool,
    pub contains_rtl: bool,
}

pub struct Known<'a> {
    pub lines: &'a Object<List>,
    pub spans: &'a [Wanted],
}

pub struct Given<'a> {
    pub text: &'a Object<Text>,
    pub setter: Setter<'a>,
    pub filler: &'a Object<Chars>,
    pub mark: Option<&'a Object<Line>>,
    pub known: Option<Known<'a>>,
}

pub enum Stop {
    Refused,
    Mark { at: isize, styled: bool },
}

#[derive(Clone)]
pub struct Piece {
    line: Object<Line>,
    start: isize,
    length: isize,
}

struct Units {
    held: [u16; WINDOW],
    first: isize,
    count: isize,
}

impl Units {
    fn at(&mut self, text: &Object<Text>, at: isize) -> u16 {
        if at < self.first || at >= self.first + self.count {
            let length = text.len();
            self.count = length.min(WINDOW as isize);
            self.first = (at - WINDOW as isize / 2).clamp(0, length - self.count);
            if !text.characters(self.first, &mut self.held[..self.count as usize]) {
                self.count = 0;
            }
        }
        let place = usize::try_from(at - self.first).unwrap_or_default();
        self.held.get(place).copied().unwrap_or_default()
    }
}

struct Typeset<'a> {
    given: &'a Given<'a>,
    length: isize,
    first: isize,
    offset: f64,
    units: Units,
    prose: bool,
    made: Vec<Piece>,
}

impl Typeset<'_> {
    fn piece(&mut self, start: isize, count: isize, offset: f64) -> Result<Piece, Stop> {
        let length = count.min(self.length - start);
        let known = self.given.known.as_ref().and_then(|known| {
            let at = known.spans.iter().position(|span| (span.start, span.length) == (start, length))?;
            known.lines.line(at)
        });
        let line = known.or_else(|| self.given.setter.line(start - self.first, length, offset));
        let piece = Piece { line: line.ok_or(Stop::Refused)?, start, length };
        self.made.push(piece.clone());
        Ok(piece)
    }
}

impl LineSource for Typeset<'_> {
    type Line = Piece;
    type Stop = Stop;

    fn len(&self) -> isize {
        self.length
    }

    fn suggested(&mut self, start: isize, width: f64) -> Result<isize, Stop> {
        if start >= self.length {
            return Ok(0);
        }
        let (first, setter) = (self.first, &self.given.setter);
        if self.prose {
            let (units, text) = (&mut self.units, self.given.text);
            let count = letter_breaks::length_of_line(
                |at| units.at(text, at + first),
                self.length - first,
                start - first,
                width,
                || setter.suggest_cluster(start - first, width).unwrap_or_default(),
            );
            if let Some(count) = count {
                return Ok(count);
            }
        }
        setter.suggest_line(start - first, width).ok_or(Stop::Refused)
    }

    fn cluster_end(&mut self, start: isize, width: f64) -> Result<isize, Stop> {
        let count = self.given.setter.suggest_cluster(start - self.first, width);
        Ok(start + count.ok_or(Stop::Refused)?.max(1) - 1)
    }

    fn composed(&mut self, start: isize) -> isize {
        self.given.text.composed(start).map_or(self.length - start, |(_, length)| length)
    }

    fn paragraph(&mut self, start: isize) -> Result<(isize, isize), Stop> {
        self.given.text.line_bounds(start).ok_or(Stop::Refused)
    }

    fn line(&mut self, start: isize, count: isize) -> Result<Piece, Stop> {
        self.piece(start, count, self.offset)
    }

    fn closing(&mut self, start: isize, count: isize) -> Result<Piece, Stop> {
        self.piece(start, count, 0.)
    }

    fn mark(&mut self, at: isize, styled: bool) -> Result<f64, Stop> {
        self.given.mark.map(Object::width).ok_or(Stop::Mark { at, styled })
    }

    fn cut(&mut self, piece: &Piece, room: f64, truncation: u8) -> Result<Option<Piece>, Stop> {
        let kind = match truncation {
            1 => 2,
            2 => 0,
            _ => 1,
        };
        let mark = self.given.mark.ok_or(Stop::Refused)?;
        Ok(piece.line.truncated(room, kind, mark).map(|line| Piece { line, ..*piece }))
    }

    fn marked(&mut self) -> Result<Piece, Stop> {
        let line = self.given.mark.cloned().ok_or(Stop::Refused)?;
        Ok(Piece { line, start: 0, length: 0 })
    }

    fn contains_rtl(&self, piece: &Piece) -> bool {
        piece.line.contains_rtl()
    }

    fn measure(&self, piece: &Piece) -> Measure {
        Measure {
            start: piece.start,
            length: piece.length,
            width: piece.line.width(),
            trailing: piece.line.trailing(),
        }
    }

    fn broken(
        &mut self,
        start: isize,
        contents_end: isize,
        width: f64,
        mark: f64,
    ) -> Result<Piece, Stop> {
        let (text, held) = (self.given.text, self.given.mark.ok_or(Stop::Refused)?);
        let line = (|| {
            let kept = text.filled_prefix(contents_end, self.given.filler, width)?;
            let typesetter = Object::<Typesetter>::new(&kept)?;
            let setter = Setter::of(&typesetter, kept.len());
            let paragraph = if contents_end > start {
                setter.line(start, contents_end - start, 0.)?.width()
            } else {
                0.
            };
            let length = kept.len() - start;
            let room = width.min((paragraph + mark).ceil());
            let line = setter.line(start, length, 0.)?.truncated(room, 1, held);
            Some(Piece { line: line.unwrap_or_else(|| held.clone()), start, length })
        })();
        line.ok_or(Stop::Refused)
    }
}

pub fn lay(
    given: &Given,
    ask: Ask,
    options: Option<&Options>,
    blocks: &[Block],
    rows: &mut [Row],
    boxes: &mut [Backdrop],
) -> Option<(Object<List>, Found)> {
    let label::Ask { width, cuts_only_when_text_remains: is_page, .. } = ask.label;
    let length = given.text.len();
    let has_room = if is_page || options.is_some() { !width.is_nan() } else { width > 0. && width.is_finite() };
    if (length <= 0 && !is_page) || !has_room || ask.first < 0 || ask.first > length {
        return None;
    }
    let mut units = Units { held: [0; WINDOW], first: 0, count: 0 };
    let prose = ask.prose && ask.first < length && letter_breaks::reads(units.at(given.text, ask.first));
    let mut source = Typeset {
        given,
        length,
        first: ask.first,
        offset: if is_page || options.is_some_and(|options| options.quote) { 0. } else { LINE_OFFSET },
        units,
        prose,
        made: Vec::new(),
    };
    let laid = match options {
        Some(options) => flowed(&mut source, ask.label, options, blocks, rows, boxes),
        None => stacked(&mut source, ask, rows),
    };
    let (lines, found) = match laid {
        Ok(laid) => laid,
        Err(Stop::Refused) => return None,
        Err(Stop::Mark { at, styled }) => {
            let found = Found { wants_mark: true, mark_at: at, mark_styled: styled, ..Found::default() };
            (std::mem::take(&mut source.made), found)
        }
    };
    Some((Object::<List>::of(lines.iter().map(|piece| &piece.line))?, found))
}

fn flowed(
    source: &mut Typeset,
    ask: label::Ask,
    options: &Options,
    blocks: &[Block],
    rows: &mut [Row],
    boxes: &mut [Backdrop],
) -> Result<(Vec<Piece>, Found), Stop> {
    let mut laid = Flowed::new(options, blocks);
    flow::flow(source, options, blocks, ask.reserve, ask.truncation, &mut laid)?;
    for (slot, row) in rows.iter_mut().zip(&laid.rows) {
        let Piece { start, length, .. } = row.line;
        *slot = Row { location: start, length, x: row.x, y: row.y, boxed: row.boxed, ..Row::default() };
    }
    boxes.iter_mut().zip(&laid.boxes).for_each(|(slot, found)| *slot = *found);
    let is_short = rows.len() < laid.rows.len() || boxes.len() < laid.boxes.len();
    let has_source = options.quote && laid.source.is_some();
    let found = Found {
        width: laid.flow.width,
        height: laid.flow.height,
        box_width: laid.flow.box_width,
        boxes: laid.boxes.len(),
        truncated: laid.truncated,
        has_source,
        is_short,
        ..Found::default()
    };
    Ok((laid.rows.into_iter().map(|row| row.line).chain(laid.source.filter(|_| has_source)).collect(), found))
}

fn stacked(source: &mut Typeset, ask: Ask, rows: &mut [Row]) -> Result<(Vec<Piece>, Found), Stop> {
    let label::Ask { width, height, spacing, lift, stack, alignment, truncation, .. } = ask.label;
    let stacking = stack.stacking(alignment, height, spacing, lift);
    let balances = truncation == BALANCE;
    let room = Room {
        width: if balances && stacking.ends_at <= 0 { walk::balanced(source, width)? } else { width },
        truncation: if balances { 0 } else { truncation },
        hard_breaks: ask.hard_breaks,
        start: ask.label.start,
        done: ask.label.above,
        indent: ask.label.indent,
        cuts_only_when_text_remains: ask.label.cuts_only_when_text_remains,
    };
    let mut laid = Lines::default();
    if !walk::stack(source, stacking, room, &mut laid)?
        || (laid.lines.is_empty() && !(ask.label.cuts_only_when_text_remains && ask.label.start == source.length))
    {
        return Err(Stop::Refused);
    }
    let mut found = Found {
        truncated: laid.truncated,
        has_source: ask.label.cuts_only_when_text_remains && laid.source.is_some(),
        stacking,
        ..Found::default()
    };
    if ask.label.cuts_only_when_text_remains {
        let above = usize::try_from(ask.label.above).map_err(|_| Stop::Refused)?;
        let count = above.checked_add(laid.lines.len()).ok_or(Stop::Refused)?;
        if let Some(rows) = rows.get_mut(..count) {
            for (slot, piece) in rows[above..].iter_mut().zip(&laid.lines) {
                *slot = Row {
                    location: piece.start,
                    length: piece.length,
                    width: source.measure(piece).ink(),
                    contains_rtl: (ask.label.natural || stack.limit == 0) && piece.line.contains_rtl(),
                    ..Row::default()
                };
            }
            let measures: Vec<_> = rows.iter().map(|row| MeasuredLine {
                width: row.width,
                right_to_left: row.contains_rtl,
            }).collect();
            (found.width, found.height) = ask.label.place(&measures, |place| {
                let row = &mut rows[place.line];
                (row.x, row.y) = (place.x, place.baseline);
            });
        } else {
            found.is_short = true;
        }
    } else {
        found.width = laid.lines.iter().fold(0f64, |widest, piece| {
            let ink = source.measure(piece).ink();
            widest.max(if ask.exact { ink } else { ink.ceil() })
        });
    }
    let has_source = found.has_source;
    Ok((laid.lines.into_iter().chain(laid.source.filter(|_| has_source)).collect(), found))
}

struct Words {
    text: Object<Text>,
    units: Vec<u16>,
    font: Object<Font>,
    kern: f64,
    height: f64,
    spacing: f64,
}

impl Words {
    fn of(v: Values<'_>, words: &fonts::Words<'_>, is_styled: bool, fonts: &Fonts) -> Option<Self> {
        let font = |(_, look): &(String, fonts::Asked<'_>)| fonts.font(look.question(v, is_styled)?);
        let fonts = words.runs.iter().map(font).collect::<Option<Vec<_>>>()?;
        let units: Vec<Vec<u16>> = words.runs.iter().map(|(text, _)| text.encode_utf16().collect()).collect();
        let runs = words.runs.iter().zip(&units).zip(&fonts).map(|(((_, look), units), font)| {
            Written { units, font, kern: look.kern(v), is_mark: false }
        });
        let text = Object::<Text>::written(&runs.collect::<Vec<_>>())?;
        let kern = words.runs.first()?.1.kern(v);
        let font = fonts.into_iter().next()?;
        let height = (font.ascent() + font.descent()).floor();
        let spacing = (height * 0.12).floor();
        Some(Self { text, units: units.concat(), font, kern, height, spacing })
    }

    fn lift(&self) -> f64 {
        let name = self.font.name();
        let baseline = |font: &Object<Font>, name| BaselineFont {
            name,
            monospaced: font.is_monospaced(),
            line_height: (font.ascent() + font.descent()).floor(),
            cap_height: font.cap_height(),
        };
        let system = if name.starts_with('.') { None } else { Object::<Font>::system(self.font.size()) };
        baseline(&self.font, &name).lift(self.height, self.spacing, system.as_ref().map(|font| baseline(font, "")))
    }

    fn lines(&self, label: label::Ask, exact: bool, hard_breaks: bool) -> Option<(Vec<Object<Line>>, Found)> {
        let length = self.text.len();
        let (typesetter, filler) = (Object::<Typesetter>::new(&self.text)?, Object::<Chars>::of(&[FILLER])?);
        let ask = Ask { label, first: 0, exact, hard_breaks, prose: length >= PROSE };
        let laid = |mark, known| {
            let given = Given { text: &self.text, setter: Setter::of(&typesetter, length), filler: &filler, mark, known };
            lay(&given, ask, None, &[], &mut [], &mut [])
        };
        let (mut lines, mut found) = laid(None, None)?;
        if found.wants_mark {
            let units: Vec<u16> = ELLIPSIS.encode_utf16().collect();
            let mark = Written { units: &units, font: &self.font, kern: self.kern, is_mark: true };
            let mark = Object::<Line>::of(&Object::<Text>::written(&[mark])?)?;
            let spans: Vec<Wanted> = made(&lines).map(|line| line.range()).map(|(start, length)| Wanted { start, length }).collect();
            (lines, found) = laid(Some(&mark), Some(Known { lines: &lines, spans: &spans }))?;
        }
        let mut lines: Vec<_> = made(&lines).collect();
        if found.has_source {
            lines.pop();
        }
        Some((lines, found))
    }

    fn groups(&self, glyphs: &[Glyph]) -> Vec<(isize, Range<usize>)> {
        let (mut groups, mut at) = (Vec::new(), 0);
        while let Some(glyph) = glyphs.get(at) {
            let (start, length) = self.text.composed(glyph.index).unwrap_or((glyph.index, 1));
            let joined = glyphs[at + 1..].iter().take_while(|glyph| (start..start + length).contains(&glyph.index));
            let end = at + 1 + joined.count();
            groups.push((start, at..end));
            at = end;
        }
        groups
    }

    fn clusters(&self, lines: &[Object<Line>]) -> Vec<TextCluster> {
        let (length, lift) = (self.text.len(), self.lift());
        let mut found = Vec::new();
        for (line, shaped) in lines.iter().enumerate() {
            let top = line as f64 * (self.height + self.spacing);
            let (ascent, descent) = shaped.heights();
            let mut before = 0;
            for run in shaped.runs() {
                let (glyphs, is_mark) = (run.glyphs(), run.is_mark());
                let own = run.font();
                let font = own.as_ref().unwrap_or(&self.font);
                let (font, size) = (font.name(), font.size());
                let groups = if is_mark { vec![(-1, 0..glyphs.len())] } else { self.groups(&glyphs) };
                let last = run.end();
                let mut starts: Vec<isize> = groups.iter().map(|(start, _)| *start).collect();
                starts.sort_unstable();
                for (start, part) in groups.into_iter().filter(|(_, part)| !part.is_empty()) {
                    let (left, right) = glyphs[part.clone()].iter().fold((f64::MAX, f64::MIN), |(left, right), glyph| {
                        (left.min(glyph.x), right.max(glyph.x + glyph.advance))
                    });
                    let right = right.max(left);
                    let end = self.text.composed(start).map_or(start, |(at, count)| cluster_end(&starts, start, at + count, last).min(length));
                    let units = usize::try_from(start).ok().map(|start| start..end as usize);
                    let text = match &units {
                        Some(units) => String::from_utf16_lossy(self.units.get(units.clone()).unwrap_or_default()),
                        None => ELLIPSIS.into(),
                    };
                    let carets = if is_mark { [left, left + (right - left)] } else { [start, end].map(|at| shaped.caret(at)) };
                    found.push(TextCluster {
                        text,
                        index: units.map(|units| units.start),
                        line,
                        edges: [left, right],
                        carets: Some(carets),
                        is_backwards: false,
                        top,
                        baseline: top + self.height - self.spacing * 2. + lift,
                        ascent,
                        descent,
                        font: font.clone(),
                        size,
                        glyphs: part.len(),
                        glyph_index: before + part.start,
                    });
                }
                before += glyphs.len();
            }
        }
        found
    }
}

fn cluster_end(starts: &[isize], start: isize, character_end: isize, run_end: isize) -> isize {
    let next = starts.get(starts.partition_point(|&other| other <= start)).copied().unwrap_or(run_end);
    character_end.max(next.min(run_end))
}

fn made(lines: &Object<List>) -> impl Iterator<Item = Object<Line>> {
    (0..).map_while(|at| lines.line(at))
}

fn search() -> MarkdownSearch {
    static KNOWN: OnceLock<MarkdownSearch> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        let chars = |text: &str| Object::<Chars>::of(&text.encode_utf16().collect::<Vec<_>>());
        let finds = |text| chars(text).zip(chars("**")).is_some_and(|(text, mark)| text.starts_with(&mark));
        if !finds("**\u{1acf}") {
            MarkdownSearch::Unicode17
        } else if finds("**\u{cc7}") {
            MarkdownSearch::Unicode15
        } else {
            MarkdownSearch::Unicode16
        }
    })
}

pub fn asks_renderer(v: Values<'_>, args: &[Value]) -> Result<bool, Error> {
    let holds_runs = match args.first() {
        Some(Value::List(_)) => true,
        Some(&Value::Spans(id)) => !v.spans(id)?.runs.is_empty(),
        _ => false,
    };
    match args.get(1) {
        Some(&font @ Value::Record(_)) if holds_runs => v.truth(v.lookup(font, "rendered")?),
        _ => Ok(false),
    }
}

pub fn ink(v: Values<'_>, args: &[Value], fonts: &Fonts) -> Option<Option<[f64; 4]>> {
    let at = |index: usize| args.get(index).copied().unwrap_or(Value::Null);
    let scale = match at(2) {
        Value::Null => None,
        scale => match v.double(scale).and_then(ink_scale) {
            None => return Some(None),
            scale => scale,
        },
    };
    let Some(words) = fonts::words(v, "text.ink", at(0), at(1), search()) else { return Some(None) };
    let (text, look) = words.runs.first()?;
    let (font, units) = (fonts.font(look.question(v, false)?)?, text.encode_utf16().collect::<Vec<_>>());
    let kern = if scale.is_none() { look.kern(v) } else { 0. };
    let text = Object::<Text>::written(&[Written { units: &units, font: &font, kern, is_mark: false }])?;
    let line = Object::<Line>::of(&text)?;
    Some(match scale {
        None => line.outlined(),
        Some(scale) => line.mask().map(|[x, y, width, height]| {
            let found = outline(x, y, width, height, scale);
            [found.x, found.y, found.width, found.height]
        }),
    })
}

pub fn facts(query: &TextQuery<'_>, fonts: &Fonts) -> Option<TextFacts> {
    let v = query.values;
    let is_sized = matches!(query.name, "text.measure" | "text.size");
    let nothing = || match query.name {
        "text.frames" => TextFacts::Frames(Vec::new()),
        "text.clusters" => TextFacts::Clusters(Vec::new()),
        "text.lines" => TextFacts::Rows(Vec::new()),
        _ => TextFacts::Size([0.; 2], 0),
    };
    let Some(read) = fonts::words(v, query.name, query.text, query.font, search()) else {
        return is_sized.then(nothing);
    };
    let Some((_, look)) = read.runs.first() else { return Some(nothing()) };
    if query.name == "text.font" {
        let font = fonts.font(look.question(v, false)?)?;
        return Some(TextFacts::Font(TextFont {
            ascent: font.ascent(),
            descent: font.descent(),
            leading: font.leading(),
            cap_height: font.cap_height(),
            x_height: font.x_height(),
        }));
    }
    let words = Words::of(v, &read, query.name != "text.lines", fonts)?;
    if words.units.is_empty() {
        return Some(nothing());
    }
    let Space { width, lines: limit } = Space::new(query.max_width, query.line_limit);
    let label = label::Ask { length: -1, width, truncation: read.truncation, ..label::Ask::default() };
    if query.name == "text.lines" {
        let (lines, _) = words.lines(label::Ask { truncation: 0, cuts_only_when_text_remains: true, ..label }, false, true)?;
        let baseline = words.height - words.spacing * 2. + words.lift();
        let row = |line: Object<Line>| {
            let (start, length) = line.range();
            let units = words.units.get(start as usize..(start + length) as usize)?;
            let width = line.width() - line.trailing();
            Some(TextRow { text: String::from_utf16_lossy(units), width, baseline, ink: line.drawn() })
        };
        return lines.into_iter().map(row).collect::<Option<_>>().map(TextFacts::Rows);
    }
    let label = label::Ask { stack: Stack { limit: limit as isize, mode: 0 }, ..label };
    let Some((lines, found)) = words.lines(label, query.name == "text.size", !is_sized) else { return Some(nothing()) };
    let advance = words.height + words.spacing;
    Some(match query.name {
        "text.clusters" => TextFacts::Clusters(words.clusters(&lines)),
        "text.frames" => {
            let baseline = words.height - words.spacing * 2. + words.lift();
            let frame = |(at, line): (usize, &Object<Line>)| TextFrame {
                y: at as f64 * advance + baseline,
                width: line.width() - line.trailing(),
                height: words.height,
                is_right_to_left: if limit == at as i64 + 1 {
                    line.contains_rtl()
                } else {
                    line.runs().next().is_some_and(|run| run.reads_rtl())
                },
            };
            TextFacts::Frames(lines.iter().enumerate().map(frame).collect())
        }
        _ => TextFacts::Size([found.width, lines.len() as f64 * advance], lines.len() as i64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(at: usize) -> Vec<u8> {
        at.to_le_bytes().to_vec()
    }

    #[test]
    fn a_ligature_covers_the_text_up_to_the_next_cluster_in_any_order() {
        let ends = |starts: &[isize], run_end| {
            let mut sorted = starts.to_vec();
            sorted.sort_unstable();
            starts.iter().map(|&start| cluster_end(&sorted, start, start + 1, run_end)).collect::<Vec<_>>()
        };
        assert_eq!(ends(&[0, 1, 4, 5], 6), [1, 4, 5, 6]);
        assert_eq!(ends(&[4, 1, 0, 1, 5], 6), [5, 4, 1, 4, 6]);
        assert_eq!(ends(&[0, 1], 4), [1, 4]);
        assert_eq!(ends(&[1, 0], 4), [4, 1]);
        let mixed: Vec<isize> = (0..100).map(|at| at * 37 % 100 * 2).chain([0]).collect();
        assert_eq!(ends(&mixed, 200), mixed.iter().map(|start| start + 2).collect::<Vec<_>>());
        assert_eq!(cluster_end(&[0], 0, 2, 1), 2);
    }

    #[test]
    fn the_memory_is_bounded_and_used_answers_stay() {
        for length in [1, 4000] {
            let mut kept = Kept::default();
            let (used, most) = (question(usize::MAX), MOST_ANSWERS.min(MOST_BYTES / (length + 8)));
            kept.keep(used.clone(), vec![7]);
            for at in 0..most * 5 {
                kept.keep(question(at), vec![1; length]);
                assert_eq!(kept.answer(&used), Some(vec![7]));
                assert!(kept.bytes <= MOST_BYTES && kept.recent.len().max(kept.earlier.len()) <= MOST_ANSWERS);
            }
            assert_eq!(kept.answer(&question(0)), None);
            assert_eq!(kept.answer(&question(most * 5 - 1)), Some(vec![1; length]));
        }
    }

    #[test]
    fn the_letters_of_a_hundred_names_are_kept_and_a_long_answer_is_not() {
        let mut kept = Kept::default();
        (0..100).for_each(|at| kept.keep(question(at), vec![1; 8000]));
        assert!((0..100).all(|at| kept.answer(&question(at)).is_some()));
        for (length, is_kept) in [(MOST_OF_ONE - 8, true), (MOST_OF_ONE - 7, false)] {
            kept.keep(question(200 + length), vec![1; length]);
            assert_eq!(kept.answer(&question(200 + length)).is_some(), is_kept);
        }
    }
}
