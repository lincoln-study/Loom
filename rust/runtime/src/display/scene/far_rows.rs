use super::*;

const FAR_MARGIN: f64 = 400.;

#[derive(Clone, Copy)]
struct Place {
    clip: Frame,
    origin: [f64; 2],
    shift: Option<Shift>,
    chosen: Option<u32>,
    is_listed: bool,
    takes_rows: bool,
}

struct Row {
    area: Option<Frame>,
    views: Vec<u32>,
    is_bound: bool,
    is_cycling: bool,
    repeats: bool,
}

impl PageLayout {
    pub(super) fn keep_loops_of_far_rows(&mut self, window: &Scope<'_>) {
        let (mut known, mut kept) = (Map::default(), Vec::new());
        for e in self.movers.waiting_loops() {
            if self.layout.tree.is_live(e) {
                self.place_inside(self.layout.tree.n(e).parent, window, &mut known, &mut kept);
            }
        }
        self.movers.keep_loops(&kept);
    }

    fn place_inside(&self, e: u32, window: &Scope<'_>, known: &mut Map<u32, Option<Place>>, kept: &mut Vec<u32>) -> Option<Place> {
        if e == NIL {
            return Some(Place { clip: window.clip, origin: window.origin, shift: None, chosen: None, is_listed: false, takes_rows: true });
        }
        if let Some(&place) = known.get(&e) {
            return place;
        }
        let outer = self.place_inside(self.layout.tree.n(e).parent, window, known, kept);
        let place = outer.and_then(|outer| self.step_into(e, &outer, window, kept));
        known.insert(e, place);
        place
    }

    fn step_into(&self, e: u32, place: &Place, window: &Scope<'_>, kept: &mut Vec<u32>) -> Option<Place> {
        let node = self.layout.tree.n(e);
        let (kind, own) = (node.kind, node.frame);
        if self.layout.tree.style(e).has(flag::HIDDEN)
            || self.paints[e as usize].masks
            || place.chosen.is_some_and(|chosen| !self.holds(e, chosen))
        {
            return None;
        }
        if kind.transparent() {
            return Some(Place { is_listed: place.is_listed || kind == Kind::ForEach, ..*place });
        }
        let scope = Scope { clip: place.clip, origin: place.origin, shift: place.shift.as_ref(), ..*window };
        let mut is_listed = place.is_listed && place.takes_rows;
        if is_listed {
            let row = self.row(e, scope.origin);
            let margin = scope.cull_margin() / CULL_MARGIN * FAR_MARGIN;
            if row.is_bound && row.is_cycling && row.area.is_some_and(|area| !touches_margin(area, scope.clip, margin)) {
                kept.extend(row.views);
                return None;
            }
            is_listed = row.repeats;
        }
        let (shown, layer) = (self.movers.shown(e), self.layer(e, own));
        let is_moved = self.entrances.pose(e).is_some()
            || shown.is_some_and(|shown| (shown.frame.x - layer.x).abs().max((shown.frame.y - layer.y).abs()) > 1e-9);
        let inside = self.inside(e, kind, own, layer, shown, &scope)?;
        let effects = self.effects.get(&e).map(Arc::as_ref);
        let scrolls = matches!(kind, Kind::Scroll | Kind::HScroll);
        let offset = if scrolls { self.layout.tree.offset(e) } else { Default::default() };
        let slide = if scrolls { self.movers.updates.slide(e) } else { [0.; 2] };
        Some(Place {
            clip: inside.clip,
            origin: [inside.content.x - offset.x - slide[0], inside.content.y - offset.y - slide[1]],
            shift: inside.shift,
            chosen: (kind == Kind::Fits).then(|| self.layout.tree.chosen(e)),
            is_listed,
            takes_rows: place.takes_rows
                && !is_moved
                && self.blur(e, shown, effects) == 0.
                && effects.is_none_or(|fx| !fx.guarded && fx.extra.as_deref().is_none_or(|extra| {
                    extra.mask.is_none() && extra.shader.is_none() && extra.replicas.is_none()
                })),
        })
    }

    fn row(&self, e: u32, origin: [f64; 2]) -> Row {
        let mut row = Row { area: None, views: Vec::new(), is_bound: true, is_cycling: true, repeats: true };
        self.survey(e, origin, &mut row);
        row
    }

    fn survey(&self, e: u32, origin: [f64; 2], row: &mut Row) {
        let tree = &self.layout.tree;
        if tree.style(e).has(flag::HIDDEN) {
            return;
        }
        let node = tree.n(e);
        let mut inner = origin;
        if !node.kind.transparent() {
            let effects = self.effects.get(&e).map(Arc::as_ref);
            let frame = Frame { x: node.frame.x + origin[0], y: node.frame.y + origin[1], ..node.frame };
            row.area = Some(row.area.map_or(frame, |area| around_both(area, frame)));
            row.is_bound &= self.stays_within_its_frame(e, node.kind, effects);
            row.is_cycling &= self.movers.only_cycles(e, effects);
            row.repeats &= repeats(node.kind, effects);
            row.views.push(e);
            inner = [frame.x, frame.y];
        }
        if row.is_bound || row.repeats {
            for &child in tree.children(e) {
                self.survey(child, inner, row);
            }
        }
    }

    fn stays_within_its_frame(&self, e: u32, kind: Kind, effects: Option<&Effects>) -> bool {
        let (node, paint) = (self.layout.tree.n(e), &self.paints[e as usize]);
        !matches!(kind, Kind::Scroll | Kind::HScroll | Kind::Fits)
            && !node.has(bit::RTL)
            && !paint.masks
            && paint.opacity == 1.
            && !self.is_fractional(e)
            && self.posed(e, node.frame).is_none()
            && self.entrances.pose(e).is_none()
            && !self.matching.named(e)
            && effects.is_none_or(|fx| is_simple(fx) && !fx.one_sided && has_near_shadow(fx))
            && effects.and_then(|fx| fx.extra.as_deref()).is_none_or(|extra| extra.mask.is_none() && extra.scroll_path.is_none())
    }
}

fn repeats(kind: Kind, effects: Option<&Effects>) -> bool {
    let is_known = matches!(
        kind,
        Kind::VStack | Kind::HStack | Kind::ZStack | Kind::Text | Kind::Image | Kind::Spacer | Kind::Divider
            | Kind::Button | Kind::List | Kind::Grid | Kind::Rect | Kind::Circle | Kind::Wrap | Kind::Media
    );
    is_known && effects.is_none_or(is_simple)
}

fn is_simple(effects: &Effects) -> bool {
    effects.blur == 0.
        && effects.mixing.is_none()
        && !effects.guarded
        && effects.extra.as_deref().is_none_or(|extra| {
            extra.replicas.is_none()
                && extra.shader.is_none()
                && extra.emitter.is_none()
                && extra.matrix.is_none()
                && extra.depth.is_none()
                && extra.text_path.is_none()
        })
}

fn has_near_shadow(effects: &Effects) -> bool {
    effects.shadow.as_ref().is_none_or(|shadow| {
        let [x, y] = shadow.offset;
        shadow.radius + x.abs().max(y.abs()) <= 40.
    })
}

fn around_both(a: Frame, b: Frame) -> Frame {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let (right, bottom) = ((a.x + a.width).max(b.x + b.width), (a.y + a.height).max(b.y + b.height));
    Frame { x, y, width: right - x, height: bottom - y }
}
