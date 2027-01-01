use super::{
    Error,
    resources::{ShapedText, SharedText},
};
use loom_render::{
    Frame,
    list::TextLine,
    page_font::{LineHeight, PageFont},
    page_text::{
        KeptText, MarkedText, QuoteBox, TextBackground, TextFastKey, TextLayerKey, TextOutput,
        TextRequest,
    },
    text::{EvaluatedProperty, Session, Value, Values},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::Arc,
    hash::{BuildHasherDefault, Hasher},
};

#[derive(Default)]
pub(super) struct IdHash(u64);

impl Hasher for IdHash {
    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^ (h >> 33)
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0 ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

const MAX_KEY_BYTES: usize = 65_536;
const MAX_VALUE_DEPTH: usize = 16;
const MAX_CACHED_ENTRIES: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Environment {
    pub session: u64,
    pub resources: u64,
    pub scale: u64,
    pub theme: u64,
    pub dark: bool,
}

enum CachedLines {
    Empty,
    One(TextLine),
    Many(Box<[TextLine]>),
    Placed(Arc<super::resources::Placement>, [f64; 2]),
}

impl CachedLines {
    fn collect(
        lines: &[TextLine],
        block: &ShapedText,
        headers: &[ShapedText],
    ) -> Result<Self, Error> {
        let slot = |mut line: TextLine| {
            line.block = if line.block == block.handle() {
                0
            } else {
                1 + headers
                    .iter()
                    .position(|other| other.handle() == line.block)
                    .ok_or(Error::Resource)? as u32
            };
            Ok::<_, Error>(line)
        };
        Ok(match lines {
            [] => Self::Empty,
            [one] => Self::One(slot(*one)?),
            many => Self::Many(many.iter().copied().map(slot).collect::<Result<_, _>>()?),
        })
    }

    fn as_slice(&self) -> &[TextLine] {
        match self {
            Self::Empty | Self::Placed(..) => &[],
            Self::One(one) => std::slice::from_ref(one),
            Self::Many(many) => many,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FastSignature {
    session_revision: u64,
    instance: u32,
    kind: u8,
    alignment: u8,
    natural: bool,
    indents_from_right: bool,
    dims: [u64; 11],
    marked: Option<MarkedText>,
    reveal: Option<[u64; 3]>,
}

impl FastSignature {
    pub(super) fn of(key: &TextFastKey) -> Self {
        Self {
            session_revision: key.session_revision,
            instance: key.instance,
            kind: key.kind,
            alignment: key.alignment as u8,
            natural: key.natural,
            indents_from_right: key.indents_from_right,
            dims: [
                key.frame.width.to_bits(),
                key.frame.height.to_bits(),
                (key.inner.x - key.frame.x).to_bits(),
                (key.inner.y - key.frame.y).to_bits(),
                key.inner.width.to_bits(),
                key.inner.height.to_bits(),
                key.color[0].to_bits(),
                key.color[1].to_bits(),
                key.color[2].to_bits(),
                key.color[3].to_bits(),
                key.uncovered.to_bits(),
            ],
            marked: key.marked,
            reveal: key.reveal.map(|r| [r.from.to_bits(), r.to.to_bits(), r.progress.to_bits()]),
        }
    }

    fn same_paint(&self, next: &Self) -> bool {
        Self {
            session_revision: next.session_revision,
            instance: next.instance,
            ..*self
        } == *next
    }

    pub(super) fn matches(&self, next: &Self, reused_row: bool) -> bool {
        if *self == *next {
            return true;
        }
        reused_row
            && self.session_revision.wrapping_add(1) == next.session_revision
            && self.kind == next.kind
            && self.alignment == next.alignment
            && self.natural == next.natural
            && self.indents_from_right == next.indents_from_right
            && self.dims == next.dims
            && self.marked == next.marked
            && self.reveal == next.reveal
    }
}

struct Painted {
    environment: u64,
    fast: FastSignature,
    origin: [f64; 2],
    block: SharedText,
    lines: CachedLines,
    extras: Option<Box<Extras>>,
}

struct Extras {
    headers: Vec<SharedText>,
    backgrounds: Box<[TextBackground]>,
    spoilers: Box<[Frame]>,
    quotes: Box<[QuoteBox]>,
    clip: Option<Frame>,
    reveal_bands: Option<Box<[Frame]>>,
}

impl Extras {
    fn collect(output: &TextOutput<'_>, headers: Vec<SharedText>) -> Option<Box<Self>> {
        let backgrounds = output.written_backgrounds();
        let spoilers = output.written_spoilers();
        let quotes = output.written_quotes();
        let clip = output.current_clip();
        let bands = output.current_reveal_bands();
        if headers.is_empty() && backgrounds.is_empty() && spoilers.is_empty() && quotes.is_empty()
            && clip.is_none() && bands.is_none()
        {
            return None;
        }
        Some(Box::new(Self {
            headers,
            backgrounds: backgrounds.into(),
            spoilers: spoilers.into(),
            quotes: quotes.into(),
            clip,
            reveal_bands: bands.map(Into::into),
        }))
    }
}

impl Painted {
    fn collect(
        environment: u64,
        fast: FastSignature,
        frame: Frame,
        output: &TextOutput<'_>,
        block: &ShapedText,
        headers: &[ShapedText],
        placement: Option<(Arc<super::resources::Placement>, [f64; 2])>,
    ) -> Result<Self, Error> {
        let lines = match placement {
            Some((placed, origin)) => CachedLines::Placed(placed, origin),
            None => CachedLines::collect(output.written_lines(), block, headers)?,
        };
        let headers = headers
            .iter()
            .map(ShapedText::share)
            .collect::<Result<_, _>>()?;
        Ok(Self {
            environment,
            fast,
            origin: [frame.x, frame.y],
            block: block.share()?,
            lines,
            extras: Extras::collect(output, headers),
        })
    }

    fn emit(
        &self,
        frame: Frame,
        output: &mut TextOutput<'_>,
        blocks: &mut Vec<ShapedText>,
    ) -> Result<(), Error> {
        let first = blocks.len();
        blocks.push(self.block.attach());
        if let Some(extras) = &self.extras {
            blocks.extend(extras.headers.iter().map(SharedText::attach));
        }
        if let Some(bands) = self.extras.as_ref().and_then(|e| e.reveal_bands.as_ref()) {
            output.place_reveal_bands(Some(bands.to_vec()));
        }
        let dx = frame.x - self.origin[0];
        let dy = frame.y - self.origin[1];
        let moved = dx != 0. || dy != 0.;
        if let CachedLines::Placed(placed, [x, y]) = &self.lines {
            placed.paint(blocks[first].handle(), [x + dx, y + dy], output)?;
        }
        for mut line in self.lines.as_slice().iter().copied() {
            line.block = blocks[first + line.block as usize].handle();
            if moved {
                line.x = (f64::from(line.x) + dx) as f32;
                line.baseline = (f64::from(line.baseline) + dy) as f32;
            }
            output.line(line)?;
        }
        let Some(extras) = &self.extras else { return Ok(()) };
        let shifted = |mut rect: Frame| {
            if moved {
                rect.x += dx;
                rect.y += dy;
            }
            rect
        };
        for &background in &extras.backgrounds {
            output.background(TextBackground { frame: shifted(background.frame), ..background })?;
        }
        for &spoiler in &extras.spoilers {
            output.spoiler(shifted(spoiler))?;
        }
        for &quote in &extras.quotes {
            output.quote(QuoteBox { frame: shifted(quote.frame), ..quote })?;
        }
        if let Some(clip) = extras.clip {
            output.set_clip(Some(shifted(clip)));
        }
        Ok(())
    }
}

#[derive(Default)]
struct Entry {
    stamp: u64,
    layout: Option<super::desktop_rows::Prepared>,
    paint: Option<Arc<Painted>>,
}

struct Binding {
    paint: Arc<Painted>,
    stamp: u64,
    command: u32,
    fast: FastSignature,
    key: Arc<[u8]>,
}

#[derive(Default)]
struct PreparedTextCache {
    environment: Option<Environment>,
    version: Version,
    changed: u64,
    frame: u64,
    touched: usize,
    entries: HashMap<Arc<[u8]>, Entry>,
    bindings: HashMap<u64, Binding, BuildHasherDefault<IdHash>>,
    protected: bool,
}

#[derive(Default)]
pub(super) struct PageText(RefCell<PreparedTextCache>);

impl PageText {
    pub(super) fn of<'a>(session: &'a Session<'_>) -> &'a Self {
        session
            .prepared_text(Self::replaced)
            .expect("desktop page text owner")
    }

    fn replaced(&mut self, protection_changed: bool) {
        let cache = self.0.get_mut();
        cache.version.revision = cache.version.revision.wrapping_add(1);
        if protection_changed {
            cache.entries.clear();
            cache.bindings.clear();
            cache.protected = false;
        } else if std::mem::take(&mut cache.protected) {
            cache.entries.retain(|key, _| key[0] == 0);
            cache.bindings.retain(|_, binding| binding.key[0] == 0);
        }
    }

    fn sync(&self) {
        let fonts = crate::desktop::text::generation();
        let mut cache = self.0.borrow_mut();
        if cache.version.fonts != fonts {
            cache.version.fonts = fonts;
            cache.entries.clear();
            cache.bindings.clear();
        }
    }

    pub(super) fn begin(&self, env: Environment) -> Drawing<'_> {
        self.sync();
        let mut cache = self.0.borrow_mut();
        cache.frame = cache.frame.wrapping_add(1);
        if cache.frame == 0 || cache.environment.is_some_and(|before| before != env) {
            cache.bindings.clear();
            cache.changed = cache.frame;
            if cache.frame == 0
                || cache.environment.is_some_and(|before| {
                    before.theme != env.theme
                        || before.dark != env.dark
                        || before.session != env.session
                })
            {
                cache.entries.clear();
            }
        }
        cache.environment = Some(env);
        cache.touched = 0;
        Drawing {
            page: self,
            scratch: Vec::new(),
            pending: None,
            written: 0,
        }
    }

    pub(super) fn query<'a>(&'a self, request: &TextRequest<'_>) -> Option<Lookup<'a>> {
        self.sync();
        let capacity = self
            .0
            .borrow()
            .bindings
            .get(&request.identity.0)
            .map_or(0, |binding| binding.key.len());
        let mut bytes = Vec::with_capacity(capacity);
        encode(
            &mut bytes,
            loom_render::Kind::Text as u8,
            request.inner.width,
            request.alignment as u8,
            request.natural,
            request.color,
            request.uncovered,
            request.indents_from_right,
            request.font,
            request.properties,
            request.values,
        )?;
        Some(Lookup {
            version: self.0.borrow().version,
            page: self,
            key: bytes.into(),
        })
    }

    pub(super) fn insert(
        &self,
        Finished {
            key,
            layout,
            version,
        }: Finished,
    ) {
        if version.fonts != crate::desktop::text::generation() {
            return;
        }
        let mut cache = self.0.borrow_mut();
        if version != cache.version {
            return;
        }
        if cache.entries.len() >= MAX_CACHED_ENTRIES && !cache.entries.contains_key(&key) {
            return;
        }
        cache.protected |= key[0] != 0;
        let frame = cache.frame;
        let entry = cache.entries.entry(key).or_default();
        entry.layout = Some(layout);
        entry.paint = None;
        if entry.stamp != frame {
            entry.stamp = frame;
            cache.touched += 1;
        }
    }

    #[cfg(test)]
    pub(super) fn check_available(&self) {
        assert!(self.0.try_borrow_mut().is_ok());
    }

    #[cfg(test)]
    pub(super) fn take_finished(&self) -> Finished {
        let mut cache = self.0.borrow_mut();
        assert_eq!(cache.entries.len(), 1);
        let (key, entry) = cache.entries.drain().next().unwrap();
        Finished {
            key,
            layout: entry.layout.unwrap(),
            version: cache.version,
        }
    }

    #[cfg(test)]
    pub(super) fn content(&self) -> std::sync::Weak<[u8]> {
        let cache = self.0.borrow();
        assert_eq!(cache.entries.len(), 1);
        Arc::downgrade(cache.entries.keys().next().unwrap())
    }

    #[cfg(test)]
    pub(super) fn reused_before(&self, revision: u64) -> usize {
        self.0
            .borrow()
            .bindings
            .values()
            .filter(|entry| entry.fast.session_revision < revision)
            .count()
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Version {
    fonts: u64,
    revision: u64,
}

pub(super) struct Finished {
    version: Version,
    key: Arc<[u8]>,
    layout: super::desktop_rows::Prepared,
}

pub(super) struct Lookup<'a> {
    version: Version,
    page: &'a PageText,
    key: Arc<[u8]>,
}

impl Lookup<'_> {
    pub(super) fn find(&self) -> Option<super::desktop_rows::Prepared> {
        let mut cache = self.page.0.borrow_mut();
        if self.version != cache.version {
            return None;
        }
        let frame = cache.frame;
        let entry = cache.entries.get_mut(&self.key)?;
        let layout = entry.layout.clone()?;
        if entry.stamp != frame {
            entry.stamp = frame;
            cache.touched += 1;
        }
        Some(layout)
    }

    pub(super) fn finished(self, layout: super::desktop_rows::Prepared) -> Finished {
        Finished {
            version: self.version,
            key: self.key,
            layout,
        }
    }

    pub(super) fn insert(self, layout: super::desktop_rows::Prepared) {
        let page = self.page;
        page.insert(self.finished(layout));
    }

    #[cfg(test)]
    pub(super) fn check_available(&self) {
        self.page.check_available();
    }

    pub(super) fn inline(&mut self, widths: &[u8]) {
        let mut key = Vec::with_capacity(self.key.len() + widths.len() + 2);
        key.extend_from_slice(&self.key);
        key.extend_from_slice(&u16::MAX.to_le_bytes());
        key.extend_from_slice(widths);
        self.key = key.into();
    }

    pub(super) fn protected(&self) -> bool {
        self.key[0] != 0
    }
}

pub(super) struct Drawing<'a> {
    page: &'a PageText,
    scratch: Vec<u8>,
    pending: Option<(u64, Arc<[u8]>)>,
    written: usize,
}

impl<'a> Drawing<'a> {
    pub(super) fn finish(self) {
        let mut cache = self.page.0.borrow_mut();
        let frame = cache.frame;
        if self.written != cache.bindings.len() {
            cache.bindings.retain(|_, binding| binding.stamp == frame);
        }
        if cache.touched != cache.entries.len() {
            cache.entries.retain(|_, entry| entry.stamp == frame);
        }
    }

    fn bind(
        &mut self,
        id: u64,
        command: u32,
        fast: FastSignature,
        key: Arc<[u8]>,
        paint: Arc<Painted>,
    ) {
        let mut cache = self.page.0.borrow_mut();
        let stamp = cache.frame;
        if let Some(entry) = cache.entries.get_mut(&key)
            && entry.stamp != stamp
        {
            entry.stamp = stamp;
            cache.touched += 1;
        }
        cache.bindings.insert(
            id,
            Binding {
                paint,
                stamp,
                command,
                fast,
                key,
            },
        );
        self.written += 1;
    }

    pub(super) fn reuse_kept(
        &mut self,
        text: KeptText,
        frame: Frame,
        output: &mut TextOutput<'_>,
        blocks: &mut Vec<ShapedText>,
    ) -> Result<bool, Error> {
        let id = text.identity.0;
        let (key, fast, paint) = {
            let cache = self.page.0.borrow();
            let Some(binding) = cache.bindings.get(&id) else {
                return Ok(false);
            };
            if binding.stamp == cache.frame || binding.command != text.before {
                return Ok(false);
            }
            let paint = binding.paint.clone();
            if !paint.fast.same_paint(&binding.fast) {
                return Ok(false);
            }
            (binding.key.clone(), binding.fast, paint)
        };
        self.bind(id, text.command, fast, key, paint.clone());
        paint.emit(frame, output, blocks)?;
        Ok(true)
    }

    pub(super) fn reuse_fast(
        &mut self,
        key: &TextFastKey,
        output: &mut TextOutput<'_>,
        blocks: &mut Vec<ShapedText>,
    ) -> Result<bool, Error> {
        let next = FastSignature::of(key);
        let id = key.identity.0;
        let (content, paint) = {
            let cache = self.page.0.borrow();
            let Some(binding) = cache.bindings.get(&id) else {
                return Ok(false);
            };
            if binding.stamp == cache.frame || !binding.fast.matches(&next, key.reused_row) {
                return Ok(false);
            }
            let paint = binding.paint.clone();
            if !paint.fast.same_paint(&next) {
                return Ok(false);
            }
            (binding.key.clone(), paint)
        };
        self.bind(id, key.command, next, content, paint.clone());
        paint.emit(key.frame, output, blocks)?;
        Ok(true)
    }

    pub(super) fn reuse(
        &mut self,
        key: &TextLayerKey<'_>,
        session: &Session<'_>,
        output: &mut TextOutput<'_>,
        blocks: &mut Vec<ShapedText>,
    ) -> Result<bool, Error> {
        self.pending = None;
        let fast = &key.fast;
        let id = fast.identity.0;
        if encode(
            &mut self.scratch,
            fast.kind,
            fast.inner.width,
            fast.alignment as u8,
            fast.natural,
            fast.color,
            fast.uncovered,
            fast.indents_from_right,
            key.font,
            &shaping_properties(session, fast.instance, key.properties),
            key.values,
        )
        .is_none()
        {
            return Ok(false);
        }
        let next = FastSignature::of(fast);
        let (content, paint) = {
            let cache = self.page.0.borrow();
            if cache
                .bindings
                .get(&id)
                .is_some_and(|binding| binding.stamp == cache.frame)
            {
                return Ok(false);
            }
            match cache.entries.get_key_value(self.scratch.as_slice()) {
                Some((content, entry)) => {
                    let paint = entry
                        .paint
                        .as_ref()
                        .filter(|paint| paint.environment == cache.changed);
                    (content.clone(), paint.cloned())
                }
                None => (Arc::from(self.scratch.as_slice()), None),
            }
        };
        self.pending = Some((id, content.clone()));
        let Some(paint) = paint.filter(|paint| paint.fast.same_paint(&next)) else {
            return Ok(false);
        };
        self.bind(id, fast.command, next, content, paint.clone());
        paint.emit(fast.frame, output, blocks)?;
        Ok(true)
    }

    pub(super) fn laid(&mut self, fast: &TextFastKey) -> Option<&[u8]> {
        let (_, key) = self
            .pending
            .as_ref()
            .filter(|(at, _)| *at == fast.identity.0)?;
        if key[0] != 0 {
            return None;
        }
        let buf = &mut self.scratch;
        buf.truncate(key.len());
        for value in [
            fast.frame.width,
            fast.frame.height,
            fast.inner.x - fast.frame.x,
            fast.inner.y - fast.frame.y,
            fast.inner.height,
        ] {
            push(buf, &value.to_bits().to_le_bytes())?;
        }
        push(
            buf,
            &[
                u8::from(fast.marked.is_some()),
                u8::from(fast.reveal.is_some()),
            ],
        )?;
        if let Some(marked) = fast.marked {
            for value in [marked.from, marked.to, marked.color, marked.stamp] {
                push(buf, &value.to_le_bytes())?;
            }
        }
        if let Some(reveal) = fast.reveal {
            for value in [reveal.from, reveal.to, reveal.progress] {
                push(buf, &value.to_bits().to_le_bytes())?;
            }
        }
        Some(buf)
    }

    pub(super) fn lookup(&self, id: u64) -> Option<Lookup<'a>> {
        let (_, key) = self.pending.as_ref().filter(|(at, _)| *at == id)?;
        Some(Lookup {
            version: self.page.0.borrow().version,
            page: self.page,
            key: key.clone(),
        })
    }

    pub(super) fn store(
        &mut self,
        key: &TextLayerKey<'_>,
        output: &TextOutput<'_>,
        block: &ShapedText,
        headers: &[ShapedText],
        request: Option<&TextRequest<'_>>,
    ) -> Result<(), Error> {
        let id = key.fast.identity.0;
        let Some(lookup) = self.lookup(id) else {
            return Ok(());
        };
        let fast = FastSignature::of(&key.fast);
        let placement = request.and_then(|request| {
            let placed = lookup.find()?.placement()?;
            let origin = request.block_origin(placed.size);
            Some((placed, origin))
        });
        let environment = self.page.0.borrow().changed;
        let paint = Arc::new(Painted::collect(
            environment,
            fast,
            key.fast.frame,
            output,
            block,
            headers,
            placement,
        )?);
        {
            let mut cache = self.page.0.borrow_mut();
            if cache.entries.len() >= MAX_CACHED_ENTRIES && !cache.entries.contains_key(&lookup.key)
            {
                return Ok(());
            }
            cache.protected |= lookup.protected();
            cache.entries.entry(lookup.key.clone()).or_default().paint = Some(paint.clone());
        }
        self.bind(id, key.fast.command, fast, lookup.key, paint);
        Ok(())
    }
}

fn push(buf: &mut Vec<u8>, bytes: &[u8]) -> Option<()> {
    if bytes.len() > MAX_KEY_BYTES.saturating_sub(buf.len()) {
        return None;
    }
    buf.extend_from_slice(bytes);
    Some(())
}

fn push_str(buf: &mut Vec<u8>, text: &str) -> Option<()> {
    push(buf, &(text.len() as u32).to_le_bytes())?;
    push(buf, text.as_bytes())
}

fn push_opt_str(buf: &mut Vec<u8>, text: Option<&str>) -> Option<()> {
    match text {
        None => push(buf, &[0]),
        Some(text) => {
            push(buf, &[1])?;
            push_str(buf, text)
        }
    }
}

fn push_value(buf: &mut Vec<u8>, values: Values<'_>, value: Value, depth: usize) -> Option<()> {
    if depth == 0 {
        return None;
    }
    match value {
        Value::Null => push(buf, &[0]),
        Value::Bool(b) => push(buf, &[1, u8::from(b)]),
        Value::Int(n) => {
            push(buf, &[2])?;
            push(buf, &n.to_le_bytes())
        }
        Value::Double(n) => {
            push(buf, &[3])?;
            push(buf, &n.to_bits().to_le_bytes())
        }
        Value::String(id) => {
            push(buf, &[4])?;
            push_str(buf, values.string(id).ok()?)
        }
        Value::List(range) => {
            let items = values.list(range).ok()?;
            push(buf, &[5])?;
            push(buf, &(items.len() as u32).to_le_bytes())?;
            for &item in items {
                push_value(buf, values, item, depth - 1)?;
            }
            Some(())
        }
        Value::Record(id) => {
            let (keys, fields) = values.record(id).ok()?;
            push(buf, &[6])?;
            push(buf, &(keys.len() as u32).to_le_bytes())?;
            for (&k, &v) in keys.iter().zip(fields) {
                push_str(buf, values.string(k).ok()?)?;
                push_value(buf, values, v, depth - 1)?;
            }
            Some(())
        }
        Value::Spans(id) => {
            let spans = values.spans(id).ok()?;
            push(buf, &[7, u8::from(spans.plain)])?;
            push_str(buf, values.string(spans.text).ok()?)?;
            push(buf, &(spans.runs.len() as u32).to_le_bytes())?;
            for run in spans.runs {
                push(buf, &run.location.to_le_bytes())?;
                push(buf, &run.length.to_le_bytes())?;
                push_value(buf, values, run.attributes, depth - 1)?;
            }
            Some(())
        }
    }
}

fn affects_text(key: u16) -> bool {
    matches!(key, 0 | 27 | 37 | 54 | 55 | 67 | 125 | 131 | 132 | 134 | 139 | 145 | 149 | 215 | 216 | 271 | 272)
}

pub(super) fn shaping_properties<'a>(
    session: &Session<'_>,
    instance: u32,
    properties: &'a [EvaluatedProperty],
) -> std::borrow::Cow<'a, [EvaluatedProperty]> {
    let mut result = std::borrow::Cow::Borrowed(properties);
    if session.protected_ancestor(instance) && !protected(properties, session.values()) {
        result.to_mut().push(EvaluatedProperty {
            key: 164,
            value: Value::Bool(true),
            action: None,
            binding: None,
        });
    }
    result
}

pub(super) fn protected(properties: &[EvaluatedProperty], values: Values<'_>) -> bool {
    properties.iter().any(|prop| {
        prop.action.is_none()
            && match (prop.key, prop.value) {
                (56, Value::String(id)) => values.string(id).is_ok_and(|value| value == "never"),
                (164, value) => values.truth(value).unwrap_or(true),
                _ => false,
            }
    })
}

fn encode(
    buf: &mut Vec<u8>,
    kind: u8,
    width: f64,
    alignment: u8,
    natural: bool,
    color: [f64; 4],
    uncovered: f64,
    indents_from_right: bool,
    font: PageFont<'_>,
    properties: &[EvaluatedProperty],
    values: Values<'_>,
) -> Option<()> {
    buf.clear();
    let protected = protected(properties, values);
    for prop in properties.iter().filter(|p| p.action.is_none()) {
        match (prop.key, prop.value) {
            (244, Value::String(id)) if !values.string(id).ok()?.is_empty() => return None,
            (131, Value::String(id)) if !values.string(id).ok()?.is_empty() => return None,
            (131, value) if values.truth(value).ok()? => return None,
            _ => {}
        }
    }
    push(
        buf,
        &[
            u8::from(protected),
            kind,
            alignment,
            u8::from(natural),
            u8::from(indents_from_right),
        ],
    )?;
    push(buf, &crate::desktop::text::generation().to_le_bytes())?;
    for value in [width, color[0], color[1], color[2], color[3], uncovered] {
        push(buf, &value.to_bits().to_le_bytes())?;
    }
    push_opt_str(buf, font.style)?;
    match font.size {
        None => push(buf, &[0])?,
        Some(size) => {
            push(buf, &[1])?;
            push(buf, &size.to_bits().to_le_bytes())?;
        }
    }
    push_opt_str(buf, font.weight)?;
    push(
        buf,
        &[
            match font.monospaced {
                None => 0,
                Some(false) => 1,
                Some(true) => 2,
            },
            u8::from(font.digits),
        ],
    )?;
    push_opt_str(buf, font.design)?;
    match font.line_height {
        None => push(buf, &[0])?,
        Some(LineHeight::Multiple(v)) => {
            push(buf, &[1])?;
            push(buf, &v.to_bits().to_le_bytes())?;
        }
        Some(LineHeight::Points(v)) => {
            push(buf, &[2])?;
            push(buf, &v.to_bits().to_le_bytes())?;
        }
    }
    match font.features {
        None => push(buf, &[0])?,
        Some(features) => {
            push(buf, &[1])?;
            push_value(buf, values, features, MAX_VALUE_DEPTH)?;
        }
    }
    for prop in properties
        .iter()
        .filter(|p| p.action.is_none() && affects_text(p.key))
    {
        push(buf, &prop.key.to_le_bytes())?;
        push_value(buf, values, prop.value, MAX_VALUE_DEPTH)?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use loom_render::{Kind, runtime::{Align, TextReveal}};

    fn key(session_revision: u64, instance: u32) -> TextFastKey {
        let frame = Frame { x: 0., y: 0., width: 100., height: 20. };
        TextFastKey {
            command: 0,
            identity: Default::default(),
            element: 0,
            instance,
            kind: Kind::Text as u8,
            session_revision,
            reused_row: false,
            frame,
            local: frame,
            inner: frame,
            color: [0., 0., 0., 1.],
            alignment: Align::Start,
            natural: false,
            indents_from_right: false,
            uncovered: 0.,
            marked: None,
            reveal: None,
        }
    }

    #[test]
    fn fast_signature_matches_reused_row_only_on_single_step_rearrangement() {
        let original = key(10, 42);
        let shifted = key(11, 35);
        let skipped = key(12, 35);
        let mut resized = shifted;
        resized.frame.width = 120.;
        let mut revealed = shifted;
        revealed.reveal = Some(TextReveal { from: 0., to: 10., progress: 0.5 });

        let prev = FastSignature::of(&original);
        assert!(prev.matches(&FastSignature::of(&original), false));
        assert!(prev.matches(&FastSignature::of(&shifted), true));
        assert!(!prev.matches(&FastSignature::of(&shifted), false));
        assert!(!prev.matches(&FastSignature::of(&skipped), true));
        assert!(!prev.matches(&FastSignature::of(&resized), true));
        assert!(!prev.matches(&FastSignature::of(&revealed), true));
    }

    #[test]
    fn fast_signature_reuses_only_equal_marked_text() {
        let current = key(10, 42);
        let reused = TextFastKey { reused_row: true, ..key(11, 35) };
        let mark = MarkedText { from: 2, to: 5, color: 0x2848_68ff, stamp: 0 };
        let cases = [
            (None, None),
            (None, Some(mark)),
            (Some(mark), Some(mark)),
            (Some(mark), None),
            (Some(mark), Some(MarkedText { from: 3, ..mark })),
            (Some(mark), Some(MarkedText { to: 6, ..mark })),
            (Some(mark), Some(MarkedText { color: 0x4868_88ff, ..mark })),
            (Some(mark), Some(MarkedText { stamp: 1, ..mark })),
        ];
        for (before, marked) in cases {
            let previous = FastSignature::of(&TextFastKey { marked: before, ..current });
            for base in [current, reused] {
                let next = FastSignature::of(&TextFastKey { marked, ..base });
                assert_eq!(
                    previous.matches(&next, base.reused_row),
                    before == marked,
                    "marked text {before:?} -> {marked:?}, reused row: {}",
                    base.reused_row,
                );
            }
        }
    }

    #[test]
    fn a_frame_that_reuses_plain_labels_retires_only_the_missing_rows() {
        use super::super::{DesktopMeasurer, NativePage};
        use loom_render::{list::Trust, runtime::{Page, PageEvent, PageSurface, Size, SlotId, StateInput}};
        let _guard = crate::desktop::media::tests::exclusive();
        crate::desktop::text::tests::install_bundled();
        let source = r#"
            state rows = []
            ScrollView {
                List {
                    for row in rows key row.id {
                        Text(row.text).font(size: 14).frame(height: 40).fillWidth()
                    }
                }
            }
        "#;
        let options = loom_compiler::Options {
            trust: loom_compiler::Trust::App, prelude: None,
            libraries: &loom_compiler::libraries::Libraries::standard(), resolver: None,
            source_id: None, lints: false, pixels: false,
        };
        let data = loom_compiler::compile(source, &options).unwrap().document.encoded().unwrap();
        let mut host = DesktopMeasurer::new(1.);
        let mut surface = PageSurface { viewport: Size { width: 200., height: 240. }, ..Default::default() };
        let mut page = Page::open_bytes(&data, Trust::App, &[], &[], surface, &mut host).unwrap();
        page.set_scene_only(true);
        let mut native = NativePage::default();
        let rows = [1, 2, 3].map(|i| [("id", StateInput::Int(i)), ("text", StateInput::Text("Message"))]);
        let items = rows.each_ref().map(|r| StateInput::Record(r));
        for count in [3, 3, 1, 0, 2] {
            surface.now += 1.;
            let change = PageEvent::Set(SlotId(0), StateInput::List(&items[..count]));
            let snapshot = page.step(&[change], &[], surface, &mut host).unwrap();
            native.prepare(&snapshot, |_| false).unwrap();
            let cache = super::PageText::of(snapshot.session).0.borrow();
            assert_eq!(cache.bindings.len(), count);
            assert_eq!(cache.entries.len(), usize::from(count > 0));
            assert!(
                cache
                    .bindings
                    .values()
                    .all(|binding| binding.stamp == cache.frame)
            );
            assert!(
                cache
                    .entries
                    .values()
                    .all(|e| e.stamp == cache.frame && e.paint.as_ref().unwrap().extras.is_none())
            );
        }
    }
}
