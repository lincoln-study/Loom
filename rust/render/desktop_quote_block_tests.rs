use super::{Layout, Quote as Bar, Quoted, Quotes};
use super::super::{TableRange, content_tests, desktop_rows::{self, Cut}, page_lines_tests, resources::{Face, Paragraphs, Row, ShapedText, Span}};
use crate::desktop::text::{SHAPED, tests::install_bundled};
use loom_render::{Kind, runtime::{Align, Size}, text::{FirstLineIndent, LineGrid}};

#[derive(Clone, Copy)]
struct Quote {
    space: f64,
    header: Option<&'static str>,
}

const QUOTE: Quote = Quote { space: 4., header: None };
const FACE: Face<'static> = Face { family: ".SystemUIFont", size: 13., weight: 400., flags: 0, color: 0xff };

#[derive(Clone, Copy)]
struct Look {
    width: f64,
    limit: usize,
    cut: Cut,
    line_height: Option<f64>,
}

const LOOK: Look = Look { width: 200., limit: usize::MAX, cut: Cut::End, line_height: None };

struct Block {
    layout: Layout,
    rows: Vec<Row>,
    widths: Vec<f64>,
    truncated: bool,
    advance: f64,
}

fn bar(space: f64, header: Option<&'static str>) -> Bar<'static> {
    Bar { id: "", color: [0., 0., 1., 1.], space, code: false, collapsible: false, secondary: None, tertiary: None, icon: None, header, link: None }
}

fn block(parts: &[(&str, Option<Quote>)], look: Look) -> Block { block_of(parts, &[], look) }

fn block_of(parts: &[(&str, Option<Quote>)], cuts: &[u32], look: Look) -> Block {
    install_bundled();
    let (mut text, mut ranges, mut spans) = (String::new(), Vec::new(), Vec::new());
    for (part, quote) in parts {
        let bytes = TableRange { start: text.len() as u32, count: part.len() as u32 };
        text.push_str(part);
        let end = bytes.start + bytes.count;
        let inside = cuts.iter().copied().filter(|at| (bytes.start + 1..end).contains(at));
        let mut start = bytes.start;
        for at in inside.chain([end]) {
            spans.push(Span { bytes: TableRange { start, count: at - start }, face: Face { color: FACE.color + start, ..FACE }, gap: 0., kern: 0., attachment: None });
            start = at;
        }
        if let Some(Quote { space, header }) = *quote {
            ranges.push(Quoted { bytes, quote: bar(space, header) });
        }
    }
    let quotes = Quotes { ranges: &ranges, length: text.len() as u32 };
    let inset = desktop_rows::Inset::Quotes(quotes);
    let (mut rows, _, _, narrowest, mut end) =
        desktop_rows::rows(&mut Paragraphs::default(), &text, &spans, FACE, look.width, inset, look.limit, look.cut, desktop_rows::Flow::Page(None)).unwrap();
    let shaped = ShapedText::prepare(&text, FACE, &spans, &rows).unwrap();
    let metrics = FACE.metrics().unwrap();
    let (ascent, descent) = (f64::from(metrics.ascent), f64::from(metrics.descent));
    let height = (ascent + descent).floor();
    let grid = look.line_height.map_or_else(|| LineGrid::new(height, (height * 0.12).floor(), 0.), |height| LineGrid::fixed_height(ascent, descent, height));
    let line_height = look.line_height.unwrap_or(height);
    let titles = quotes.titles(Face { weight: 500., ..FACE }, false).unwrap();
    let steps = [line_height, grid.advance() - line_height];
    let layout = desktop_rows::quoted(quotes, &shaped, titles, &mut rows, &mut end, steps, look.limit, look.cut, narrowest.ceil().min(look.width)).unwrap();
    let truncated = (end as usize) < text.len() || rows.last().is_some_and(|row| row.cut.is_some());
    let widths = layout.widths.iter().map(|line| line.width).collect();
    Block { layout, rows, widths, truncated, advance: grid.advance() }
}

impl Block {
    fn leads(&self) -> Vec<f64> {
        self.layout.bands.iter().map(|band| band.origin[0]).collect()
    }

    fn baselines(&self) -> Vec<f64> {
        self.layout.bands.iter().map(|band| band.origin[1]).collect()
    }
}

#[test]
fn one_box_holds_every_wrapped_line_of_a_quote() {
    let words = "ab ".repeat(60);
    let plain = block(&[(words.as_str(), None)], LOOK);
    let quoted = block(&[("before\n", None), (words.as_str(), Some(QUOTE)), ("\nafter", None)], LOOK);
    let [part] = &quoted.layout.boxes[..] else { panic!("{} boxes", quoted.layout.boxes.len()) };
    let (frame, last) = (part.frame, quoted.rows.len() - 1);
    assert!(plain.widths.iter().any(|&width| width > 172.));
    assert!(last > 2 && frame.x + frame.width <= 200.);
    for (index, (band, width)) in quoted.layout.bands.iter().zip(&quoted.widths).enumerate() {
        let inside = band.origin[1] - band.ascent >= frame.y && band.origin[1] + band.descent <= frame.y + frame.height;
        assert_eq!(inside, (1..last).contains(&index), "{index}");
        assert!(width + 28. <= frame.width, "{index} {width} {}", frame.width);
    }
}

#[test]
fn every_quote_keeps_its_own_box_and_its_lines_start_where_they_did() {
    let quote = Some(QUOTE);
    let spans = [("one", quote), ("\n", None), ("a longer line", quote), ("\n\nplain\n", None), ("three\n\n", quote)];
    let block = block(&spans, LOOK);
    assert_eq!(block.rows.len(), 6);
    assert_eq!(block.layout.boxes.len(), 3);
    assert!(block.layout.boxes.iter().all(|part| part.frame.width == block.layout.boxes[0].frame.width));
    assert_eq!(block.leads(), [8., 8., 0., 0., 8., 8.]);
    assert_eq!(block.rows.iter().map(|row| row.bytes.start).collect::<Vec<_>>(), [0, 4, 18, 19, 25, 31]);
}

#[test]
fn the_last_allowed_line_of_a_quote_is_cut_without_a_box() {
    let spans = [("before\n", None), ("one\ntwo\nthree", Some(QUOTE)), ("\nafter", None)];
    let whole = block(&spans, LOOK);
    assert_eq!((whole.rows.len(), whole.layout.boxes.len(), whole.truncated), (5, 1, false));
    for (limit, count) in [(1, 0), (2, 0), (3, 1), (4, 1)] {
        let block = block(&spans, Look { limit, ..LOOK });
        assert_eq!((block.rows.len(), block.layout.boxes.len(), block.truncated), (limit, count, true), "limit {limit}");
    }
    let last = block(&spans, Look { limit: 2, ..LOOK });
    assert!(last.widths[1] > whole.widths[1]);
    assert_eq!(last.leads()[1], 8.);
    let source = r#"ZStack { Text(spans: [["text": "before\n"], ["text": "one\ntwo\nthree", "quote": ["id": "q"]], ["text": "\nafter"]]).font(size: 13).lineLimit(2).textAlign("end").fillWidth() }"#;
    content_tests::run_sized(source, false, Size { width: 200., height: 200. }, |stage| {
        let snapshot = stage.page.snapshot().unwrap();
        let at = snapshot.session.instances().iter().position(|item| item.kind == Kind::Text as u8).unwrap() as u32;
        let spot = snapshot.layout.text_spot(snapshot.session, at, Default::default()).unwrap().unwrap();
        let left = stage.host.at_spot(spot, snapshot.session, |laid, request| {
            assert_eq!(request.alignment, Align::End);
            let quotes = laid.quotes.as_ref().unwrap();
            Ok(quotes.bands(request.block_origin(quotes.size), request)[1].origin[0] - request.inner.x)
        });
        assert!((left.unwrap() - (200. - last.widths[1])).abs() < 0.001, "{left:?} {}", last.widths[1]);
    });
}

#[test]
fn a_cut_quote_line_keeps_the_room_of_the_others() {
    let words = "ab ".repeat(60);
    let rest = format!("\n{words}");
    for (mode, cut) in [("tail", Cut::End), ("middle", Cut::Middle), ("head", Cut::Start), ("clip", Cut::Clip)] {
        for limit in 1..=3 {
            let block = block(&[(words.as_str(), Some(QUOTE))], Look { limit, cut, ..LOOK });
            let last = limit - 1;
            assert_eq!((block.rows.len(), block.truncated), (limit, true), "{mode} {limit}");
            assert_eq!(block.leads()[last], 8., "{mode} {limit}");
            assert!(block.widths[last] > 150. && block.widths[last] <= 172., "{mode} {limit} {}", block.widths[last]);
            assert!(block.layout.size.width <= 200., "{mode} {limit}");
        }
        let after = block(&[("one", Some(QUOTE)), (rest.as_str(), None)], Look { limit: 2, cut, ..LOOK });
        assert_eq!(after.leads()[1], 0., "{mode}");
        assert!(after.widths[1] > 180. && after.widths[1] <= 200., "{mode} {}", after.widths[1]);
    }
}

#[test]
fn a_cut_quote_ends_like_a_text_without_its_inset() {
    let text = "a quote that is longer than the lines it may take, so its end stays hidden behind the ellipsis";
    for (mode, cut) in [("tail", Cut::End), ("middle", Cut::Middle), ("head", Cut::Start)] {
        for space in [4., 10.] {
            let end = |block: &Block| block.rows.last().and_then(|row| row.cut).map(|cut| (cut.start, cut.count));
            let quoted = block(&[(text, Some(Quote { space, ..QUOTE }))], Look { limit: 2, cut, ..LOOK });
            let plain = block(&[(text, None)], Look { width: 180. - space * 2., limit: 2, cut, ..LOOK });
            assert!(end(&plain).is_some(), "{mode} {space}");
            assert_eq!(end(&quoted), end(&plain), "{mode} {space}");
            assert_eq!(quoted.widths, plain.widths, "{mode} {space}");
        }
    }
}

#[test]
fn lines_of_both_directions_with_a_tab_break_before_a_quote_as_without_it() {
    let before = "עולם quick\ta … שלום incomprehensibilities ";
    let long = before.find("incomprehensibilities").unwrap() as u32;
    for width in (50..=150).step_by(10).map(f64::from) {
        let lines = |quote| {
            let block = block(&[(before, None), ("brown the fox", quote)], Look { width, ..LOOK });
            let count = block.rows.partition_point(|row| row.bytes.start + row.bytes.count <= long);
            assert!(count > 0 && block.widths[..count].iter().all(|&line| line <= width), "{width} {:?}", block.widths);
            block.rows[..=count].iter().map(|row| row.bytes.start).collect::<Vec<_>>()
        };
        assert_eq!(lines(Some(QUOTE)), lines(None), "{width}");
    }
}

#[test]
fn a_header_stays_inside_a_text_with_tall_lines() {
    let block = block(&[("site", Some(Quote { header: Some("Swift"), ..QUOTE }))], Look { line_height: Some(80.), ..LOOK });
    let quote = block.layout.boxes[0].frame;
    assert!(quote.y >= 0.);
    assert!(quote.y + 22. < block.layout.size.height);
    assert_eq!(quote.height, 108.);
}

#[test]
fn words_of_a_span_of_their_own_inside_a_quote_keep_its_frame_and_lines() {
    let quote = Some(Quote { header: Some("Header"), ..QUOTE });
    let look = Look { width: 140., ..LOOK };
    let (before, after) = (("Before\n", None), ("\nafter the quote", None));
    let plain = block(&[before, ("quoted words that wrap onto more lines", quote), after], look);
    let lit = block_of(&[before, ("quoted words that wrap onto more lines", quote), after], &[14, 19], look);
    let frames = |block: &Block| block.layout.boxes.iter().map(|part| part.frame).map(|frame| [frame.x, frame.y, frame.width, frame.height]).collect::<Vec<_>>();
    assert!(plain.rows.len() > 3 && frames(&plain).len() == 1);
    assert_eq!((frames(&lit), lit.baselines(), lit.leads()), (frames(&plain), plain.baselines(), plain.leads()));
}

#[test]
fn a_grown_text_shapes_only_its_new_end() {
    install_bundled();
    for (quoted, head) in [(false, "Answer:\n"), (true, "Quoted:\n")] {
        let mut cache = Paragraphs::default();
        let mut body = String::from("opening");
        for step in 0..90 {
            body += [" words", " keep", " coming", " into", " this", " reply"][step % 6];
            let text = format!("{head}{body}");
            let (start, length) = (head.len() as u32, text.len() as u32);
            let spans = vec![Span { bytes: TableRange { start: 0, count: length }, face: FACE, gap: 0., kern: 0., attachment: None }];
            let part = [Quoted { bytes: TableRange { start, count: length - start }, quote: bar(4., None) }];
            let quotes = Quotes { ranges: &part[..usize::from(quoted)], length };
            let indent = FirstLineIndent::new(0., 300., false);
            SHAPED.take();
            desktop_rows::faces(&mut cache, &text, spans, FACE, 300., indent, quotes, usize::MAX, Cut::End, desktop_rows::Flow::Page(None)).unwrap();
            let shaped = SHAPED.take();
            if step < 30 {
                continue;
            }
            let end = &text[text.len() - 120..];
            assert!(!shaped.is_empty() && shaped.iter().all(|part| end.contains(part.trim_end())), "{quoted} {step} {shaped:?}");
        }
    }
}

fn words(source: &str, at: impl Fn(&page_lines_tests::Page, f64, f64) -> Vec<f64>, block: &Block) -> Vec<String> {
    let _guard = crate::desktop::media::tests::exclusive();
    let mut page = page_lines_tests::Page::open_sized(source, [200., 200.], false);
    page.paint();
    let band = &block.layout.bands[0];
    let heights = at(&page, band.ascent, band.descent);
    heights.iter().filter_map(|&y| Some(page.marked(0, [14., y], 0)?.1)).collect()
}

#[test]
fn a_point_belongs_to_the_nearest_line() {
    let quoted = block(&[("before\n", None), ("one\ntwo", Some(QUOTE)), ("\nafter", None)], LOOK);
    let lines = quoted.baselines();
    let gaps: Vec<_> = lines.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert!(gaps[0] > gaps[1] && gaps[2] > gaps[1], "{gaps:?}");
    let source = r#"ZStack { Text(spans: [["text": "before\n"], ["text": "one\ntwo", "quote": ["id": "q"]], ["text": "\nafter"]]).font(size: 13).fillWidth() }"#;
    let middles = words(source, |_, ascent, _| lines.iter().map(|line| line - ascent / 2.).collect(), &quoted);
    assert_eq!(middles, ["before", "one", "two", "after"]);
    assert_eq!(words(source, |_, _, _| vec![-10., quoted.layout.size.height + 10.], &quoted), ["before", "after"]);
    let plain = block(&[("one\ntwo\nthree", None)], LOOK);
    let source = r#"ZStack { Text(spans: [["text": "one\ntwo\nthree"]]).font(size: 13).fillWidth() }"#;
    let line = plain.advance;
    assert_eq!(words(source, |_, _, _| vec![0., line, 2. * line], &plain), ["one", "two", "three"]);
    assert_eq!(words(source, |_, _, _| vec![line - 0.01, 2. * line - 0.01, 3. * line - 0.01], &plain), ["one", "two", "three"]);
}

#[test]
fn a_tall_line_is_hit_where_its_letters_are() {
    let tall = block(&[("one\ntwo\n", None), ("three\nfour", Some(QUOTE))], Look { line_height: Some(80.), ..LOOK });
    let source = r#"ZStack { Text(spans: [["text": "one\ntwo\n"], ["text": "three\nfour", "quote": ["id": "q"]]]).font(size: 13).lineHeight(points: 80).fillWidth() }"#;
    let lines = tall.baselines();
    let top = words(source, |_, ascent, _| lines.iter().map(|line| line - ascent).collect(), &tall);
    let bottom = words(source, |_, _, descent| lines.iter().map(|line| line + descent).collect(), &tall);
    assert_eq!(top, ["one", "two", "three", "four"]);
    assert_eq!(bottom, ["one", "two", "three", "four"]);
}
