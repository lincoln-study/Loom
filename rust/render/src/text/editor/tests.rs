mod selection;

use super::*;
use loom_runtime::{controls::Point, model::Frame};
use std::{ops::Range, sync::Arc};

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 ^ (self.0 >> 29)
    }

    fn below(&mut self, bound: usize) -> usize {
        let bound = bound as u64;
        let mut wide = u128::from(self.next()) * u128::from(bound);
        while (wide as u64) < bound.wrapping_neg() % bound {
            wide = u128::from(self.next()) * u128::from(bound);
        }
        (wide >> 64) as usize
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

fn system(size: f64) -> Arc<Font> {
    Arc::new(Font {
        size,
        ascender: size * 0.967,
        descender: -size * 0.211,
        underline: -size * 0.1,
        thickness: size * 0.05,
        ..Font::default()
    })
}

fn style(size: f64) -> Style {
    Style {
        font: system(size),
        ..Style::default()
    }
}

#[derive(Clone, Default)]
struct Sample(Vec<(String, Style)>);

impl Sample {
    fn plain(text: &str, size: f64) -> Self {
        Self(vec![(text.into(), style(size))])
    }

    fn paragraph(text: &str, change: impl FnOnce(&mut ParagraphStyle)) -> Self {
        let mut style = style(13.);
        change(&mut style.paragraph);
        Self(vec![(text.into(), style)])
    }

    fn inline(width: f64, height: f64, offset: f64) -> Self {
        Self(vec![(
            "\u{fffc}".into(),
            Style {
                attachment: Some(Attachment {
                    width,
                    height,
                    offset,
                }),
                ..style(13.)
            },
        )])
    }

    fn joined(parts: impl IntoIterator<Item = Self>) -> Self {
        Self(parts.into_iter().flat_map(|part| part.0).collect())
    }

    fn random(random: &mut Random, words: usize, breaks: bool) -> Self {
        const LATIN: &[&str] = &[
            "The",
            "quick",
            "brown",
            "fox,",
            "well-known",
            "(note)",
            "3.14",
            "Съешь",
            "ещё",
            "мягких",
            "булок.",
        ];
        const WIDE: &[&str] = &[
            "👍🏽",
            "👨‍👩‍👧",
            "🇫🇷",
            "❤️",
            "今天天气很好，",
            "公园散步",
            "日本語",
            "e\u{301}te\u{301}",
        ];
        const BIDI: &[&str] = &[
            "مرحبا",
            "سلام",
            "لا",
            "١٢٣",
            "שלום",
            "עולם",
            "(בדיקה)",
            "123",
            "abc",
        ];
        let mut result = Vec::new();
        for _ in 0..words {
            let words = random.pick(&[LATIN, LATIN, WIDE, BIDI]);
            let word = random.pick(words);
            let space = random.pick(&[" ", " ", "  ", ""]);
            let end = if breaks && random.below(8) == 0 {
                random.pick(&["\n", "\r\n", "\n\n"])
            } else {
                ""
            };
            result.push((
                format!("{word}{space}{end}"),
                style(random.pick(&[13., 13., 17.])),
            ));
            if random.below(12) == 0 {
                result.extend(Self::inline(20., 24., 4.).0);
            }
        }
        Self(result)
    }

    fn put(&self, layout: &mut Layout, range: Range<usize>) {
        let units: Vec<_> = self
            .0
            .iter()
            .flat_map(|part| part.0.encode_utf16())
            .collect();
        layout.replace(
            range,
            &units,
            self.0
                .iter()
                .map(|(text, style)| (text.encode_utf16().count(), Arc::new(style.clone()))),
        );
    }
}

fn settings(width: f64, padding: f64) -> Settings {
    Settings {
        width,
        padding,
        plain: system(12.),
        ..Settings::default()
    }
}

fn laid(sample: &Sample, width: f64, padding: f64) -> Layout {
    let mut layout = Layout::new(settings(width, padding));
    sample.put(&mut layout, 0..0);
    layout
}

fn plain(text: &str, width: f64) -> Layout {
    laid(&Sample::plain(text, 13.), width, 0.)
}

fn styled(
    text: &str,
    width: f64,
    padding: f64,
    change: impl FnOnce(&mut ParagraphStyle),
) -> Layout {
    laid(&Sample::paragraph(text, change), width, padding)
}

fn width(text: &str) -> f64 {
    plain(text, 0.).used().unwrap().width
}

fn rows(layout: &mut Layout) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut end = 0;
    while end < layout.text().len() {
        let row = layout.line(end);
        end = row.range.end;
        rows.push(row);
    }
    rows
}

fn pieces(layout: &mut Layout) -> Vec<String> {
    rows(layout)
        .into_iter()
        .map(|row| layout.text().string(row.range))
        .collect()
}

fn dictionary(text: &str) -> Vec<usize> {
    match text {
        "我们周末去" => vec![2, 4, 5],
        "พรุ่งนี้เรา" => vec![5, 8, 11],
        "公园散步" => vec![2, 4],
        _ => Vec::new(),
    }
}

fn editor(layout: Layout) -> Editor {
    Editor::new(layout, dictionary)
}

fn right(frame: &Frame) -> f64 {
    frame.x + frame.width
}

fn bottom(frame: &Frame) -> f64 {
    frame.y + frame.height
}

fn near(one: f64, other: f64) {
    assert!((one - other).abs() <= 0.01, "{one} {other}");
}

#[test]
fn words_wrap_and_their_spaces_hang() {
    let mut laid = plain("aaa bbb   ccc", width("aaa bbb") + 1.);
    assert_eq!(pieces(&mut laid), ["aaa bbb   ", "ccc"]);
    let lines = rows(&mut laid);
    assert_eq!(right(&lines[0].used), laid.settings().width);
    assert_eq!(lines[1].rect.y, bottom(&lines[0].rect));
    assert_eq!(laid.trailing(9), laid.settings().width);
    assert_eq!(laid.line(10).range, 10..13);
}

#[test]
fn every_line_break_ends_a_line_and_the_last_one_opens_an_empty_line() {
    let mut laid = plain("a\r\nb\n\nc\u{2028}d\n", 200.);
    assert_eq!(
        pieces(&mut laid),
        ["a\r\n", "b\n", "\n", "c\u{2028}", "d\n"]
    );
    let lines = rows(&mut laid);
    assert_eq!(
        laid.last_empty_line(),
        Frame {
            x: 0.,
            y: bottom(&lines[4].rect),
            width: 200.,
            height: lines[2].rect.height
        }
    );
    assert_eq!(
        bottom(&laid.used().unwrap()),
        bottom(&laid.last_empty_line())
    );
    assert_eq!(plain("a", 200.).last_empty_line().height, 0.);
}

#[test]
fn an_empty_text_has_one_empty_line() {
    let mut laid = Layout::new(settings(80., 5.));
    let last = laid.last_empty_line();
    assert!(last.height > 0.);
    assert_eq!(last.width, 80.);
    assert_eq!(
        laid.used(),
        Some(Frame {
            x: 0.,
            y: 0.,
            width: 10.,
            height: last.height
        })
    );
    assert_eq!(laid.segments(&(0..0)), []);
    assert_eq!(laid.hit(Point { x: 9., y: 9. }).0, 0);
}

#[test]
fn a_newline_reaches_the_right_edge_and_segments_follow_lines() {
    let mut laid = laid(&Sample::plain("ab\ncd", 13.), 100., 5.);
    let segments = laid.segments(&(1..4));
    assert_eq!(
        segments
            .iter()
            .map(|segment| segment.range.clone())
            .collect::<Vec<_>>(),
        [1..3, 3..4]
    );
    assert_eq!(
        segments
            .iter()
            .map(|segment| segment.continues)
            .collect::<Vec<_>>(),
        [true, false]
    );
    assert_eq!(right(&segments[0].bounds), 95.);
    near(segments[0].bounds.x, laid.trailing(0));
    assert_eq!(segments[1].bounds.x, 5.);
    assert_eq!(
        laid.glyph(3),
        Point {
            x: 5.,
            y: laid.glyph(1).y
        }
    );
    near(right(&laid.line(0).used), laid.trailing(1) + 5.);
}

#[test]
fn alignment_places_the_ink_of_a_line() {
    let ink = width("ab");
    for (edge, x) in [
        (Edge::Left, 5.),
        (Edge::Center, 5. + (90. - ink) / 2.),
        (Edge::Right, 95. - ink),
    ] {
        let mut laid = styled("ab\ncd   ", 100., 5., |style| style.alignment = edge);
        near(laid.glyph(0).x, x);
        near(laid.line(0).used.x, x - 5.);
        assert!(right(&laid.line(3).used) <= 100.);
    }
    assert_eq!(
        right(
            &styled("ab\n", 100., 5., |style| style.alignment = Edge::Right)
                .used()
                .unwrap()
        ),
        100.
    );
}

#[test]
fn a_justified_line_reaches_both_edges_except_the_last() {
    let mut laid = styled("aaa bbb ccc ddd", width("aaa bbb ccc") + 6., 0., |style| {
        style.justified = true
    });
    assert_eq!(pieces(&mut laid), ["aaa bbb ccc ", "ddd"]);
    near(laid.trailing(10), laid.settings().width);
    near(
        laid.trailing(3) - laid.glyph(3).x,
        laid.trailing(7) - laid.glyph(7).x,
    );
    near(laid.trailing(14), width("ddd"));
    let drawn = laid
        .drawing(
            Frame {
                x: 0.,
                y: 0.,
                width: 200.,
                height: 1.,
            },
            1.,
        )
        .unwrap();
    let starts: Vec<_> = drawn.pieces.iter().map(|piece| piece.origin.x).collect();
    assert_eq!(starts, [0., laid.glyph(4).x, laid.glyph(8).x]);
}

#[test]
fn a_paragraph_style_moves_and_spaces_lines() {
    let height =
        |change: fn(&mut ParagraphStyle)| styled("a", 200., 0., change).line(0).rect.height;
    let line = height(|_| ());
    let mut laid = styled("aaa bbb\nccc", width("aaa") + 20., 0., |style| {
        (style.first_indent, style.indent, style.tail_indent) = (10., 4., -5.);
        (style.line_spacing, style.before, style.after) = (3., 7., 9.);
    });
    assert_eq!(pieces(&mut laid), ["aaa ", "bbb\n", "ccc"]);
    let lines = rows(&mut laid);
    assert_eq!(
        lines.iter().map(|row| row.used.x).collect::<Vec<_>>(),
        [10., 4., 10.]
    );
    assert_eq!(
        lines.iter().map(|row| row.rect.height).collect::<Vec<_>>(),
        [line + 3., line + 12., line + 7.]
    );
    assert_eq!(lines[2].used.y, lines[2].rect.y + 7.);
    assert_eq!(height(|style| style.multiple = 1.5), line * 1.5);
    assert_eq!(height(|style| style.minimum = 40.), 40.);
    assert_eq!(height(|style| style.maximum = 9.), 9.);
}

#[test]
fn the_tallest_font_of_a_line_sets_its_height() {
    let (small, large) = (
        Layout::typed_height(&system(13.)),
        Layout::typed_height(&system(30.)),
    );
    let mut laid = laid(
        &Sample::joined([
            Sample::plain("a", 13.),
            Sample::plain("b", 30.),
            Sample::plain("\nc\n", 13.),
        ]),
        200.,
        0.,
    );
    assert!(large > small);
    assert_eq!(
        rows(&mut laid)
            .iter()
            .map(|row| row.rect.height.round())
            .collect::<Vec<_>>(),
        [large, small]
    );
    assert_eq!(laid.glyph(0).y, laid.glyph(1).y);
}

#[test]
fn the_later_units_of_an_emoji_sit_at_its_end() {
    let mut laid = plain("a👨‍👩‍👧b", 200.);
    let (left, right) = (laid.glyph(1).x, laid.glyph(9).x);
    assert!(right > left);
    for index in 2..=8 {
        near(laid.glyph(index).x, right);
    }
    let hit = laid.hit(Point {
        x: left + (right - left) * 0.75,
        y: 1.,
    });
    assert_eq!(hit.0, 1);
    near(hit.1, 0.75);
    assert_eq!(laid.segments(&(3..4))[0].range, 1..9);
}

#[test]
fn points_outside_the_lines_go_to_the_nearest_character() {
    let mut laid = plain("ab\ncd", 200.);
    let second = laid.line(3).rect.y + laid.line(3).rect.height / 2.;
    assert_eq!(laid.hit(Point { x: 50., y: -4. }).0, 0);
    assert_eq!(laid.hit(Point { x: -9., y: second }), (3, 0.));
    assert_eq!(laid.hit(Point { x: 150., y: 1. }).0, 2);
    assert_eq!(laid.hit(Point { x: 0., y: 900. }), (4, 1.));
}

#[test]
fn a_right_to_left_line_runs_from_the_right() {
    let mut laid = styled("שלום abc", 200., 0., |style| {
        style.alignment = Edge::Right
    });
    assert!(laid.is_right_to_left(0));
    assert!(!plain("abc שלום", 200.).is_right_to_left(0));
    assert!(laid.glyph(0).x > laid.glyph(3).x);
    assert!(laid.glyph(7).x > laid.glyph(5).x);
    assert!(laid.glyph(0).x > laid.glyph(7).x);
    near(laid.trailing(0), 200.);
}

#[test]
fn attachments_take_their_box() {
    let mut laid = laid(
        &Sample::joined([
            Sample::plain("a", 13.),
            Sample::inline(30., 40., 6.),
            Sample::plain("b", 13.),
        ]),
        200.,
        0.,
    );
    let (line, origin) = (laid.line(0), laid.glyph(1));
    assert_eq!(line.rect.height, 40.);
    near(laid.trailing(1) - origin.x, 30.);
    assert_eq!(origin.y, 40.);
    assert_eq!(laid.glyph(0).y, 34.);
}

#[test]
fn a_host_moves_lines_and_spaces_paragraphs() {
    let mut laid = laid(&Sample::plain("aaa\nbbb\n", 13.), 100., 0.);
    let height = laid.line(0).rect.height;
    let rules = Rules {
        lines: vec![(0, 0., 100.), (4, 10., 70.)],
        before: vec![(0, 0.), (4, 5.), (8, 0.)],
        after: vec![(3, 6.), (7, 0.)],
    };
    laid.set(Settings {
        rules: Some(rules),
        ..laid.settings().clone()
    });
    let rects: Vec<_> = rows(&mut laid).iter().map(|row| row.rect).collect();
    assert_eq!(
        rects,
        [
            Frame {
                x: 0.,
                y: 0.,
                width: 100.,
                height: height + 6.
            },
            Frame {
                x: 10.,
                y: height + 6.,
                width: 70.,
                height: height + 5.
            }
        ]
    );
    assert_eq!(laid.line(4).used.x, 10.);
    assert_eq!(laid.last_empty_line().x, 10.);
    laid.set(Settings {
        rules: None,
        ..laid.settings().clone()
    });
    assert_eq!(laid.line(4).rect.y, height);
}

#[test]
fn one_line_ends_with_an_ellipsis_and_keeps_the_whole_text_in_reach() {
    let cut = width("aaa bb") + width("…");
    let mut laid = laid(&Sample::plain("aaa bb WWWW\nddd\n", 13.), cut + 1., 0.);
    laid.set(Settings {
        one_line: true,
        ..laid.settings().clone()
    });
    near(laid.used().unwrap().width, cut);
    assert_eq!(laid.used().unwrap().height, laid.line(0).rect.height);
    assert_eq!(
        laid.segments(&(0..16))
            .iter()
            .map(|segment| segment.range.clone())
            .collect::<Vec<_>>(),
        [0..12]
    );
    laid.replace(3..12, &[], []);
    assert_eq!(laid.used().unwrap().width, width("aaaddd"));
}

#[test]
fn a_word_ends_with_its_paragraph() {
    assert_eq!(editor(plain("one two\n\nthree", 200.)).word(5), 4..7);
}

#[test]
fn letters_too_wide_for_the_container_go_one_to_a_line() {
    let mut narrow = plain("WW", 3.);
    assert_eq!(pieces(&mut narrow), ["W", "W"]);
    assert_eq!(narrow.line(0).used.width, 3.);
    assert_eq!(laid(&Sample::plain("ab", 13.), 10., 8.).glyph(0).x, 8.);
}

fn check(layout: &mut Layout, note: &str) {
    let mut fresh = Layout::new(layout.settings().clone());
    let text = layout.text().clone();
    let styles = text
        .runs(0..text.len())
        .map(|(range, style)| (range.len(), style.clone()))
        .collect::<Vec<_>>();
    fresh.replace(0..0, text.units(), styles);
    let lines = rows(layout);
    assert_eq!(lines, rows(&mut fresh), "{note}");
    assert_eq!(layout.used(), fresh.used(), "{note}");
    assert_eq!(layout.last_empty_line(), fresh.last_empty_line(), "{note}");
    assert_eq!(
        lines.iter().map(|row| row.range.len()).sum::<usize>(),
        text.len(),
        "{note}"
    );
    for index in (0..text.len()).step_by(7) {
        assert_eq!(layout.glyph(index), fresh.glyph(index), "{note}");
    }
}

fn align(layout: &mut Layout, at: usize, interface: bool) -> Vec<(Range<usize>, bool)> {
    let changes = layout.misaligned(at..at, interface);
    for (range, right) in &changes {
        let runs: Vec<_> = layout
            .text()
            .runs(range.clone())
            .map(|(part, style)| {
                let mut style = Style::clone(style);
                (style.paragraph.alignment, style.paragraph.justified) =
                    (if *right { Edge::Right } else { Edge::Natural }, false);
                (part.len(), Arc::new(style))
            })
            .collect();
        layout.restyle(range.clone(), runs);
    }
    changes
}

#[test]
fn an_edited_layout_equals_a_fresh_one() {
    for seed in 0..16 {
        let mut random = Random((seed as u64 + 1).wrapping_mul(7919));
        let padding = if seed % 2 == 0 { 0. } else { 5. };
        let mut layout = laid(
            &Sample::random(&mut random, 40, true),
            [40., 120., 300.][seed % 3],
            padding,
        );
        for step in 0..12 {
            let start = random.below(layout.text().len() + 1);
            let length = random.below(9.min(layout.text().len() - start) + 1);
            let sample = if step % 3 == 0 {
                Sample::default()
            } else {
                Sample::random(&mut random, step % 4, true)
            };
            sample.put(&mut layout, start..start + length);
            if step % 2 == 0 {
                align(&mut layout, start, false);
            }
            if step % 3 != 1 {
                check(&mut layout, &format!("seed {seed} step {step}"));
            }
        }
    }
}

#[test]
fn a_long_paragraph_keeps_its_untouched_lines() {
    for seed in 0..3 {
        let mut random = Random((seed + 1u64).wrapping_mul(104_729));
        let mut layout = laid(&Sample::random(&mut random, 450, false), 240., 0.);
        for step in 0..12 {
            layout.used();
            let start = random.below(layout.text().len());
            let length = if step % 3 == 0 {
                2.min(layout.text().len() - start)
            } else {
                0
            };
            Sample::random(&mut random, step % 3, false).put(&mut layout, start..start + length);
            if step % 2 == 1 {
                check(&mut layout, &format!("seed {seed} step {step}"));
            }
        }
    }
}

#[test]
fn carriage_returns_join_and_split_around_edits() {
    let mut laid = plain("a\rb", 200.);
    let mut step = |range: Range<usize>, text: &str, expected: &[&str]| {
        Sample::plain(text, 13.).put(&mut laid, range);
        assert_eq!(pieces(&mut laid), expected);
    };
    step(2..2, "\n", &["a\r\n", "b"]);
    step(2..2, "x", &["a\r", "x\n", "b"]);
    step(2..3, "", &["a\r\n", "b"]);
    step(2..3, "", &["a\r", "b"]);
    step(0..3, "", &[]);
}

#[test]
fn an_edit_inside_a_letter_keeps_the_rest_of_it() {
    for (text, range, left) in [
        ("e\u{301}x", 1..2, "ex"),
        ("👍🏽x", 2..4, "👍x"),
        ("🇫🇷x", 2..4, "🇫x"),
        ("👨‍👩‍👧x", 3..6, "👨‍👧x"),
    ] {
        let mut layout = laid(
            &Sample::joined([Sample::plain(text, 13.), Sample::plain("\nb", 20.)]),
            200.,
            0.,
        );
        layout.replace(range, &[], []);
        assert!(
            layout
                .text()
                .units()
                .iter()
                .copied()
                .eq(format!("{left}\nb").encode_utf16())
        );
        check(&mut layout, text);
        Sample::plain("a", 30.).put(&mut layout, 1..1);
        assert_eq!(layout.text().style(1).unwrap().font.size, 30.);
        check(&mut layout, text);
    }
}

#[test]
fn letter_spacing_is_laid_out() {
    let mut layout = plain("aaaa", 200.);
    layout.restyle(
        0..4,
        [(
            4,
            Arc::new(Style {
                kern: 2.,
                ..style(13.)
            }),
        )],
    );
    near(layout.used().unwrap().width, width("aaaa") + 8.);
}

#[test]
fn only_paragraphs_of_the_wrong_side_are_aligned() {
    let mut layout = plain("aשלום\n", 200.);
    layout.replace(0..1, &[], []);
    assert_eq!(align(&mut layout, 0, false), [(0..5, true)]);
    assert_eq!(align(&mut layout, 0, false), []);
    near(layout.trailing(0), 200.);
    let mut layout = plain("abc\n", 200.);
    assert_eq!(align(&mut layout, 0, true), [(0..4, true)]);
    assert_eq!(align(&mut layout, 4, false), []);
}

#[test]
fn flags_move_with_the_text() {
    for (range, text, expected) in [
        (5..5, "XY", "..###..###...."),
        (2..2, "XY", "....######...."),
        (8..8, "XY", "..######......"),
        (4..6, "XYZ", "..##...##...."),
        (4..6, "", "..####...."),
        (0..4, "Q", ".####...."),
        (1..9, "XYZ", "......."),
    ] {
        let mut layout = plain("abcdefghijkl", 200.);
        layout.flags.set(2..8, Some(1));
        Sample::plain(text, 13.).put(&mut layout, range);
        let shown: String = (0..layout.text().len())
            .map(|at| {
                if layout.flags.at(at).is_none() {
                    '.'
                } else {
                    '#'
                }
            })
            .collect();
        assert_eq!(shown, expected);
    }
}

#[test]
fn flags_join_split_and_clear() {
    let mut flags = Marks::default();
    flags.set(0..2, Some(1));
    flags.set(4..6, Some(2));
    flags.set(2..4, Some(1));
    assert_eq!(flags.runs(), [(0..4, 1), (4..6, 2)]);
    assert_eq!(flags.at(5), Some(&(4..6, 2)));
    flags.set(1..5, None);
    assert_eq!(flags.runs(), [(0..1, 1), (5..6, 2)]);
}

#[test]
fn random_flags_equal_a_value_for_each_character() {
    let mut random = Random(104_729);
    for round in 0..60 {
        let (mut flags, mut values) = (Marks::default(), vec![0; 60]);
        for step in 0..40 {
            let start = random.below(values.len() + 1);
            let end = values.len().min(start + random.below(13));
            let value = random.below(4);
            match value {
                0 => flags.set(start..end, None),
                3 => flags.edit(start..end, 6),
                _ => flags.set(start..end, Some(value)),
            }
            values.splice(
                start..end,
                vec![value % 3; if value == 3 { 6 } else { end - start }],
            );
            let shown: Vec<_> = (0..values.len())
                .map(|at| flags.at(at).map_or(0, |run| run.1))
                .collect();
            assert_eq!(shown, values, "round {round} step {step}");
            let runs = (0..values.len())
                .filter(|&at| values[at] != 0 && (at == 0 || values[at - 1] != values[at]))
                .count();
            assert_eq!(flags.runs().len(), runs, "round {round} step {step}");
        }
    }
}

#[test]
fn marked_text_is_underlined_in_the_visible_lines() {
    let mut laid = plain("abc\ndef\nghi", 200.);
    let rect = laid.line(4).rect;
    laid.underlines.set(1..5, Some(Underline::Marked));
    laid.underlines.set(5..6, Some(Underline::Clause));
    let drawn = laid
        .drawing(
            Frame {
                y: rect.y + 1.,
                height: rect.height - 2.,
                ..rect
            },
            2.,
        )
        .unwrap();
    assert_eq!(
        drawn
            .pieces
            .iter()
            .map(|piece| piece.origin)
            .collect::<Vec<_>>(),
        [Point {
            x: 0.,
            y: rect.y + laid.glyph(4).y
        }]
    );
    assert_eq!(
        drawn
            .fills
            .iter()
            .map(|fill| fill.frame.x)
            .collect::<Vec<_>>(),
        [0., laid.glyph(5).x]
    );
    assert!(drawn.fills[1].frame.height > drawn.fills[0].frame.height);
    let used = laid.used().unwrap();
    assert_eq!(
        laid.drawing(
            Frame {
                x: 0.,
                y: 0.,
                ..used
            },
            2.
        )
        .unwrap()
        .fills
        .len(),
        3
    );
    laid.underlines = Marks::default();
    assert_eq!(laid.drawing(rect, 2.).unwrap().fills.len(), 0);
    assert_eq!(
        laid.drawing(
            Frame {
                x: 0.,
                y: 900.,
                width: 10.,
                height: 10.
            },
            2.
        ),
        None
    );
}
