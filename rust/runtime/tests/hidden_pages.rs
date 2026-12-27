#![forbid(unsafe_code)]
use loom_runtime::{
    access::AccessHost,
    host::Effect,
    layout::{
        box_model::Size,
        engine::TextAnswer,
        page::{TextHost, TextItem},
        tree::{Kind, NIL},
    },
    model::{Trust, Value},
    page::{Page, Scroll, Surface},
    session::{Event, Input},
};

const PAGES: &str = include_str!("fixtures/hidden-pages.txt");
const BOUND: &str = include_str!("fixtures/bound-pages.txt");
const FULL_VIEW: usize = 14;

struct Host;

impl AccessHost for Host {}
impl TextHost for Host {
    fn text(&mut self, _: TextItem<'_>, _: f64) -> TextAnswer {
        TextAnswer { size: Size::default(), reusable: true }
    }

    fn image(&mut self, _: &str) -> Size {
        Size::default()
    }
}

struct Pages {
    page: Page<'static>,
    surface: Surface,
    appeared: Vec<i64>,
}

impl Pages {
    fn open(hex: &str) -> Self {
        let hex = hex.trim();
        let digits = (0..hex.len()).step_by(2);
        let data: Vec<u8> = digits.map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let surface = Surface { viewport: Size { width: 300., height: 400. }, ..Surface::default() };
        let page = Page::open_bytes(data.leak(), Trust::App, &[], &[], surface, &mut Host).unwrap();
        let mut pages = Self { page, surface, appeared: Vec::new() };
        pages.hear();
        pages
    }

    fn hear(&mut self) {
        for effect in self.page.snapshot().unwrap().session.effects() {
            if let Effect::Emit { args, .. } = effect
                && let [Value::Int(row)] = args[..]
            {
                self.appeared.push(row);
            }
        }
    }

    fn step(&mut self, events: &[Event<'_>], scrolls: &[Scroll]) {
        self.surface.now += 1.;
        self.page.step(events, scrolls, self.surface, &mut Host).unwrap();
        self.hear();
    }

    fn turn(&mut self, to: i64) {
        self.step(&[Event::Handler("turn", &[Input::Int(to)])], &[]);
        self.step(&[], &[]);
    }

    fn views(&self, kind: Kind) -> Vec<u32> {
        let shown = self.page.snapshot().unwrap();
        let views = (0..shown.session.instances().len()).filter_map(|index| shown.layout.element(index));
        views.filter(|&view| shown.layout.layout.tree.n(view).kind == kind).collect()
    }

    fn scroll(&mut self, view: u32, distance: f64) {
        let instance = self.page.snapshot().unwrap().layout.instance(view).unwrap();
        self.step(&[], &[Scroll { instance, distance }]);
    }

    fn built_rows(&self) -> Vec<usize> {
        let shown = self.page.snapshot().unwrap();
        let tree = &shown.layout.layout.tree;
        let lists = self.views(Kind::ForEach).into_iter().filter(|&list| tree.is_lazy(list));
        lists.map(|list| tree.rows(list).elements.iter().filter(|&&row| row != NIL).count()).collect()
    }

    fn top_row(&self, scroll: u32) -> (usize, f64) {
        let (_, row, place) = self.page.snapshot().unwrap().layout.row_in_view(scroll).unwrap();
        (row, place)
    }
}

#[test]
fn a_page_behind_the_shown_one_builds_its_rows_when_it_is_turned_to() {
    let mut pages = Pages::open(PAGES);
    assert_eq!(pages.built_rows(), [3, 0]);
    assert_eq!(pages.appeared, [1, 2, 3]);
    pages.turn(1);
    assert!(pages.built_rows()[1] >= FULL_VIEW);
    assert_eq!(pages.appeared[3..6], [11, 12, 13]);
}

#[test]
fn a_page_that_is_pulled_into_view_has_its_rows() {
    let mut pages = Pages::open(PAGES);
    let pager = pages.views(Kind::HScroll)[0];
    pages.scroll(pager, 40.);
    assert!(pages.built_rows()[1] >= FULL_VIEW);
}

#[test]
fn a_list_behind_the_shown_page_stays_at_its_row() {
    let mut pages = Pages::open(PAGES);
    pages.turn(1);
    let second = pages.views(Kind::Scroll)[1];
    pages.scroll(second, 95.);
    let (row, place) = pages.top_row(second);
    pages.turn(0);
    pages.step(&[Event::Handler("insert", &[])], &[]);
    pages.turn(1);
    assert_eq!(pages.top_row(second), (row + 2, place));
}

#[test]
fn every_page_is_laid_out_where_a_state_holds_a_scroll_position() {
    let pages = Pages::open(BOUND);
    assert!(pages.built_rows()[1] >= FULL_VIEW);
}
