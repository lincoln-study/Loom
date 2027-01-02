use super::*;
use super::super::resources::loom_paragraphs_open;
use crate::desktop::text::{loom_text_x, tests::install_with_system_fonts};
use loom_render::text::{
    editor::HOST,
    label::{Ask as LabelAsk, Label, Look, Missing, Source, Span, Stacked},
    stack::Stack,
};

#[derive(Clone, Copy)]
struct Piece<'a> {
    text: &'a str,
    size: f32,
    weight: f32,
    kern: f32,
}

fn piece(text: &str) -> Piece<'_> {
    Piece { text, size: 14., weight: 400., kern: 0. }
}

#[derive(Clone, Copy)]
struct Ask {
    width: f64,
    limit: usize,
    cut: Cut,
    base: Option<f32>,
}

const WIDE: Ask = Ask { width: f64::INFINITY, limit: usize::MAX, cut: Cut::End, base: None };

fn within(width: f64) -> Ask {
    Ask { width, ..WIDE }
}

struct Block {
    text: String,
    laid: Laid<'static>,
    size: Size,
    widths: Vec<f64>,
}

fn spanned(pieces: &[Piece], ask: Ask) -> Block {
    install_with_system_fonts();
    let face = |size, weight| Face { family: ".SystemUIFont", size, weight, flags: 0, color: 0xff };
    let mut text = String::new();
    let mut spans = Vec::new();
    for piece in pieces {
        let bytes = range(text.len() as u32, (text.len() + piece.text.len()) as u32);
        text.push_str(piece.text);
        spans.push(super::Span { bytes, face: face(piece.size, piece.weight), gap: 0., kern: piece.kern, attachment: None });
    }
    let base = face(ask.base.unwrap_or(pieces[0].size), pieces[0].weight);
    let indent = loom_render::text::FirstLineIndent::new(0., ask.width, false);
    let laid = faces(&mut Paragraphs::default(), &text, spans, base, ask.width, indent, Default::default(), ask.limit, ask.cut, Flow::Page(None)).unwrap();
    let size = laid.measured(&mut Vec::new(), ask.width).unwrap().size;
    let widths = (0..laid.rows.len()).map(|line| laid.block.measured_line(line as u32, false).unwrap().width).collect();
    Block { text, laid, size, widths }
}

fn block(text: &str, ask: Ask) -> Block {
    spanned(&[piece(text)], ask)
}

impl Block {
    fn lines(&self) -> usize {
        self.laid.rows.len()
    }

    fn start(&self, line: usize) -> usize {
        self.laid.rows[line].bytes.start as usize
    }

    fn end(&self, line: usize) -> usize {
        let bytes = self.laid.rows[line].bytes;
        (bytes.start + bytes.count) as usize
    }

    fn shown(&self) -> Vec<&str> {
        (0..self.lines()).map(|line| &self.text[self.start(line)..self.end(line)]).collect()
    }

    fn truncated(&self) -> bool {
        (self.laid.end as usize) < self.text.len()
    }

    fn x(&self, line: u32, byte: usize) -> f64 {
        f64::from(loom_text_x(self.laid.block.handle(), line, byte as u32))
    }

    fn widest(&self) -> f64 {
        self.widths.iter().copied().fold(f64::MIN, f64::max)
    }
}

fn steps(from: f64, through: f64, by: f64) -> impl Iterator<Item = f64> {
    (0..).map(move |step| from + by * f64::from(step)).take_while(move |&width| width <= through)
}

#[test]
fn tabs_break_and_draw_at_the_same_stops() {
    let code = "if x {\n\tlet a = 1\n\t\treturn a\n}";
    let made = block(code, WIDE);
    for (line, letter, at) in [(1, 'l', 28.), (2, 'r', 56.)] {
        let x = made.x(line, code.find(letter).unwrap());
        assert!((x - at).abs() <= 0.01, "{letter} {x}");
    }
    let table = "ab\tcd\tef\tgh\tij";
    assert_eq!(block(table, within(85.)).shown(), ["ab\tcd\tef\t", "gh\tij"]);
    for text in [table, code, "\u{5d0}\u{5d1}\t\u{5d2}\t12", "ab\t\u{5d0}\u{5d1}\t\u{5d2}"] {
        for width in steps(30., 200., 7.) {
            let made = block(text, within(width));
            assert!(made.widths.iter().all(|&line| line <= width + 0.01), "{text} {width} {:?}", made.widths);
        }
    }
}

#[test]
fn thai_lines_end_between_words() {
    let words = ["เรา", "ไป", "เที่ยว", "ทะเล", "กัน", "ไหม"];
    let text = words.concat();
    let ends: Vec<usize> = (1..=words.len()).map(|count| words[..count].concat().len()).collect();
    let longest = words.iter().map(|word| block(word, WIDE).widths[0]).fold(f64::MIN, f64::max);
    let mut tried = 0;
    for width in steps(longest + 1., block(&text, WIDE).widths[0], 3.) {
        let made = block(&text, within(width));
        tried += 1;
        assert!(made.lines() > 1, "{width}");
        for line in 0..made.lines() {
            assert!(ends.contains(&made.end(line)), "{:?} {width}", made.shown());
        }
    }
    assert!(tried > 0);
}

#[test]
fn painted_lines_are_as_wide_as_the_layout_says() {
    for (first, rest) in [
        ("Plain text t", "hat wraps onto a second and a third line"),
        ("שלום עולם, o", "ne two (12:45) مرحبا بالعالم"),
        ("R\u{e9}sum\u{e9} 👩\u{200d}👩\u{200d}👧 and", " 👋🏽 日本語のテキスト"),
    ] {
        let bold = Piece { weight: 700., kern: 0.5, ..piece(rest) };
        for width in steps(60., 300., 20.) {
            let made = spanned(&[piece(first), bold], within(width));
            assert_eq!(made.start(0), 0);
            assert_eq!(made.end(made.lines() - 1), made.text.len());
            for line in 1..made.lines() {
                assert_eq!(made.start(line), made.end(line - 1), "{first}");
            }
            let widest = made.widest();
            assert!((widest - made.size.width).abs() <= 1.5, "{first} {width} {widest} {}", made.size.width);
            assert!(widest <= width + 0.5, "{first} {width} {widest}");
        }
    }
}

#[test]
fn breaking_inside_a_word_fits_the_glyphs_on_each_line() {
    for (text, width) in [("المحادثات", 78.), ("التحديثات", 76.), ("ToToToTo", 56.)] {
        let made = spanned(&[Piece { size: 28., ..piece(text) }], within(width));
        assert_eq!(made.shown().concat(), text);
        let widest = made.widest();
        assert!(widest <= width + 0.5, "{text} {widest}");
        assert!((widest - made.size.width).abs() <= 1., "{text} {widest} {}", made.size.width);
    }
}

#[test]
fn lines_end_before_the_newline() {
    assert_eq!(block("\u{e9} one\n\ntwo\n", WIDE).shown(), ["\u{e9} one", "", "two"]);
    assert_eq!(block("a\0b", WIDE).end(0), 3);
}

#[test]
fn paragraph_byte_offsets_keep_embedded_nuls_and_multibyte_cuts() {
    let text = "\u{e9}\0👩🏽\u{200d}💻\n\n五e\u{301}\n";
    assert_eq!(block(text, WIDE).shown(), ["\u{e9}\0👩🏽\u{200d}💻", "", "五e\u{301}"]);
    let letters = ["汉", "字", "👩🏽\u{200d}💻", "\u{e9}"].repeat(8);
    let long = letters.concat();
    let boundaries: Vec<usize> = (0..=letters.len()).map(|count| letters[..count].concat().len()).collect();
    for cut in [Cut::Start, Cut::Middle, Cut::End] {
        let hidden = block(&long, Ask { limit: 1, cut, ..within(120.) }).laid.rows[0].cut.unwrap();
        for edge in [hidden.start, hidden.start + hidden.count] {
            assert!(boundaries.contains(&(edge as usize)), "{edge}");
        }
        assert!(hidden.count > 0);
    }
}

#[test]
fn a_zero_width_label_does_not_split_composed_characters() {
    let letters = ["A", "👨🏽\u{200d}💻", "e\u{301}", "🇬🇧", "B"];
    let text = letters.concat();
    let collapsed = block(&text, within(0.));
    assert_eq!(collapsed.shown(), letters);
    assert_eq!(collapsed.size.height, block(&text, within(1.)).size.height);
    let clipped = block(&text, Ask { limit: 2, cut: Cut::Clip, ..within(0.) });
    assert_eq!(clipped.end(1), "A👨🏽\u{200d}💻".len());
}

#[test]
fn a_limited_text_is_shortened_where_its_style_asks() {
    let text = "one two three four five six seven";
    let width = block(text, WIDE).widths[0] / 2.;
    for (name, cut) in [("end", Cut::End), ("middle", Cut::Middle), ("start", Cut::Start)] {
        let made = block(text, Ask { limit: 1, cut, ..within(width) });
        assert!(made.truncated());
        assert_eq!(made.lines(), 1);
        assert!(made.widths[0] <= width + 0.5, "{name} {}", made.widths[0]);
        assert!(made.widths[0] > width * 0.7, "{name} {}", made.widths[0]);
        let tail_shown = made.x(0, text.len() - 1) < made.widths[0] - 1.;
        assert_eq!(tail_shown, name != "end", "{name}");
    }
    assert!(block(text, within(width)).lines() > 1);
    let clipped = block(text, Ask { limit: 1, cut: Cut::Clip, ..within(width) });
    assert!(clipped.truncated());
    assert!(clipped.end(0) < text.len());
    let first = block("one\ntwo", Ask { limit: 1, ..within(300.) });
    assert!(first.truncated());
    assert!(first.widths[0] > block("one", WIDE).widths[0]);
}

#[test]
fn lines_joined_in_one_row_are_measured_as_they_are_drawn() {
    let text = "Mara\n\nTy\noffice";
    for (name, cut) in [("middle", Cut::Middle), ("start", Cut::Start)] {
        let whole = block(text, Ask { limit: 1, cut, ..WIDE });
        assert_eq!(whole.lines(), 1);
        assert!((whole.widths[0] - whole.size.width).abs() <= 1., "{name}");
        let widths: Vec<f64> = (0..8).map(|step| whole.widths[0] - 8. + f64::from(step)).collect();
        for width in widths {
            let made = block(text, Ask { limit: 1, cut, ..within(width) });
            assert!(made.widths[0] <= width + 0.5, "{name} {width} {}", made.widths[0]);
        }
    }
}

#[test]
fn balanced_lines_are_closer_in_width() {
    let text = "Balanced titles do not leave one word alone";
    let width = block(text, WIDE).widths[0] * 0.8;
    let plain = block(text, within(width));
    let balanced = block(text, Ask { cut: Cut::Balance, ..within(width) });
    assert_eq!((plain.lines(), balanced.lines()), (2, 2));
    assert!((balanced.widths[0] - balanced.widths[1]).abs() < (plain.widths[0] - plain.widths[1]).abs());
}

#[test]
fn the_elements_own_font_sets_the_line_height() {
    let spans = [Piece { size: 10., ..piece("small") }, piece(" large")];
    let own = spanned(&spans, Ask { base: Some(14.), ..WIDE });
    let first = spanned(&spans, WIDE);
    assert_eq!(own.laid.grid.advance(), block("x", WIDE).laid.grid.advance());
    assert!(first.laid.grid.advance() < own.laid.grid.advance());
}

struct Measured(Label);

fn measured(text: &str, advance: impl Fn(u16) -> f64) -> Measured {
    loom_paragraphs_open();
    let host = HOST.get().unwrap();
    let units: Vec<u16> = text.encode_utf16().collect();
    let (mut spans, mut looks): (Vec<Span>, Vec<Look>) = Default::default();
    let (mut end, mut before) = (0, None);
    for character in text.chars() {
        let from = end;
        end += character.len_utf16();
        let width = units[from..end].iter().map(|&unit| advance(unit)).sum::<f64>();
        if before != Some('\r') || character != '\n' {
            spans.push(Span { end: 0, style: looks.len() as isize });
            looks.push(Look { attached: true, ..Look::default() });
        }
        let last = looks.len() - 1;
        spans[last].end = end as isize;
        looks[last].width += width;
        before = Some(character);
    }
    let (breaks, readings) = ((host.breaks)(text), (host.readings)(text));
    let source = Source { units: &units, spans: &spans, looks: &looks, fonts: Vec::new(), breaks: Some(&breaks), readings: &readings };
    Measured(Label::open(source).unwrap())
}

impl Measured {
    fn asked(&self, ask: LabelAsk) -> Option<Stacked> {
        self.0.stack(ask, |at, styled| Err(Missing::Mark { at, styled })).unwrap()
    }

    fn suggested_ends(&self, width: f64) -> Vec<isize> {
        let (mut start, mut ends) = (0, Vec::new());
        while start < self.0.len() {
            let stack = Stack { limit: 1, mode: 1 };
            let ask = LabelAsk { start, length: -1, width, stack, truncation: 4, cuts_only_when_text_remains: true, keeps_widest_line: true, ..Default::default() };
            let mut count = self.asked(ask).and_then(|found| found.lines.first().map(|line| line.row.length)).unwrap_or(0);
            if count <= 0 {
                count = self.0.cluster_length(start, width).unwrap().max(1);
            }
            start += count;
            ends.push(start);
        }
        ends
    }

    fn stacked(&self, width: f64) -> Option<(f64, Vec<(isize, isize)>)> {
        let ask = LabelAsk { length: -1, width, height: 16., spacing: 1., ..Default::default() };
        let found = self.asked(ask)?;
        Some((found.width, found.lines.iter().map(|line| (line.row.location, line.row.length)).collect()))
    }
}

#[test]
fn texts_measured_ten_points_a_unit_end_their_lines_where_core_text_ends_them() {
    let cases: [(f64, &[&str]); 19] = [
        (15., &["nice to see you ", ":) and you ... ", "ok"]),
        (16., &["nice to see ", "you :) and ", "you ... ok"]),
        (18., &["nice to see you :) ", "and you ... ok"]),
        (14., &["open https://", "t.me/durov/", "123?a=b now"]),
        (21., &["open https://t.me/", "durov/123?a=b now"]),
        (24., &["open https://t.me/durov/", "123?a=b now"]),
        (5., &["maybe ", "( a ) ", "or ", "12/25 ", "/help"]),
        (7., &["maybe ( ", "a ) or ", "12/25 /", "help"]),
        (21., &["maybe ( a ) or ", "12/25 /help"]),
        (9., &["ну привет ", ":-) кто-", "то -ли"]),
        (10., &["ну ", "привет :-) ", "кто-то -ли"]),
        (22., &["ну привет :-) кто-то ", "-ли"]),
        (7., &["שלום ", "בן-", "אדם :) ", "טוב"]),
        (11., &["שלום בן-אדם ", ":) טוב"]),
        (12., &["שלום בן-", "אדם :) טוב"]),
        (7., &["one\u{a0}two ", "three\u{a0}! ", "x"]),
        (13., &["one\u{a0}two ", "three\u{a0}! x"]),
        (4., &["今天很", "好，", "走 :) ", "吧。"]),
        (7., &["今天很好，", "走 :) 吧。"]),
    ];
    for (columns, lines) in cases {
        let ends: Vec<isize> = lines.iter().scan(0, |end, line| {
            *end += line.encode_utf16().count() as isize;
            Some(*end)
        }).collect();
        assert_eq!(measured(&lines.concat(), |_| 10.).suggested_ends(columns * 10.), ends, "{lines:?} {columns}");
    }
}

const SAMPLES: [&str; 36] = [
    "word", "a", "и", "דג", "7", "12", "https://t.me/a/2", "a/b-c", "кто-то", "בן-אדם", "f(x)$", "$(5)", "天气", "。", "👍", ":)", "...", "!",
    "( a )", "(", "->", "-v", "№5", "\u{a0}", "\u{202f}", "\u{2007}", "\u{ad}", "co\u{ad}op", "\u{200b}", "\u{3000}", "\u{2009}", "\t", "\n",
    "\r\n", "a\u{a0}", " \u{a0} ",
];

struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        let mut product = u128::from(self.next()) * u128::from(bound);
        if (product as u64) < bound {
            let threshold = bound.wrapping_neg() % bound;
            while (product as u64) < threshold {
                product = u128::from(self.next()) * u128::from(bound);
            }
        }
        (product >> 64) as u64
    }

    fn between(&mut self, low: f64, high: f64) -> f64 {
        let most = 1_u64 << 53;
        let found = self.below(most + 1);
        if found == most { high } else { (high - low) * (found as f64 * (f64::EPSILON / 2.)) + low }
    }

    fn sample(&mut self) -> String {
        (0..1 + self.below(9)).map(|_| {
            let sample = SAMPLES[self.below(SAMPLES.len() as u64) as usize];
            [sample, ["", "", " ", " ", "  "][self.below(5) as usize]].concat()
        }).collect()
    }
}

#[test]
fn stacked_lines_fit_their_own_width() {
    for (text, width) in [("a \u{a0}", 10.), ("a b b\u{a0}", 60.)] {
        assert_eq!(measured(text, |_| 10.).stacked(80.).unwrap().0, width, "{text:?}");
    }
    let mut random = SplitMix(6);
    let mut checked = 0;
    for _ in 0..3000 {
        let text = random.sample();
        let width = random.between(20., 260.);
        let narrow = [0., -0.4, 10.][random.below(3) as usize];
        let label = measured(&text, |unit| if unit == 0xad { narrow } else { 10. });
        if text.contains('\t') {
            continue;
        }
        let Some((wide, lines)) = label.stacked(width).filter(|&(wide, _)| wide > 0.) else { continue };
        checked += 1;
        assert!(wide <= width.ceil(), "{text:?} {width} {wide}");
        assert_eq!(label.stacked(width.min(wide)).unwrap().1, lines, "{text:?} {width}");
    }
    assert!(checked > 1000, "{checked}");
}
