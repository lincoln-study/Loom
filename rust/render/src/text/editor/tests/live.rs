use super::*;
use NumberedStep::*;

fn step(layout: &mut Layout, step: NumberedStep) -> Vec<u32> {
    layout.numbered_step(None, vec![], step).unwrap()
}

fn select(layout: &mut Layout, anchor: usize, head: usize) {
    step(
        layout,
        Select(Selection {
            anchor,
            head,
            ..Selection::default()
        }),
    );
}

fn mark(layout: &mut Layout, text: &str, clause: Range<usize>) {
    step(
        layout,
        Mark {
            replacing: None,
            units: text.encode_utf16().collect(),
            clause,
        },
    );
}

fn insert(text: &str, ask: bool) -> NumberedStep {
    Insert {
        replacing: None,
        units: text.encode_utf16().collect(),
        ask,
    }
}

fn check(layout: &Layout, text: &str, selection: (usize, usize), marked: Option<Range<usize>>) {
    assert_eq!(
        layout.text().units(),
        text.encode_utf16().collect::<Vec<_>>()
    );
    assert_eq!(
        (layout.selection().anchor, layout.selection().head),
        selection
    );
    assert_eq!(layout.marked(), marked);
}

#[test]
fn an_app_edit_during_a_marked_text_question_drops_the_old_answer() {
    let mut layout = numbered("a🦆b", &[(1, 1), (2, 3), (1, 1)]);
    select(&mut layout, 1, 3);
    mark(&mut layout, "にほん", 1..3);
    check(&layout, "aにほんb", (2, 4), Some(1..4));
    step(&mut layout, insert("日本", true));
    let (question, range, units, _) = layout.change_question().unwrap();
    assert_eq!(range, 1..3);
    assert_eq!(String::from_utf16(units).unwrap(), "日本");
    check(&layout, "a🦆b", (1, 3), None);
    step(
        &mut layout,
        numbered_change(0..4, "draft", &[(5, 1)], false),
    );
    mark(&mut layout, "한", 1..1);
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    check(&layout, "draft한", (6, 6), Some(5..6));
    step(&mut layout, insert("한글", false));
    check(&layout, "draft한글", (7, 7), None);
    step(&mut layout, Undo);
    check(&layout, "draft", (5, 5), None);
    assert!(layout.numbered_step(None, vec![], Undo).is_none());
}

#[test]
fn a_stale_answer_cannot_consume_the_next_composition_question() {
    let mut layout = numbered("ab", &[(2, 1)]);
    mark(&mut layout, "ni", 2..2);
    step(&mut layout, insert("你", true));
    let first = layout.change_question().unwrap().0;
    mark(&mut layout, "hao", 3..3);
    step(&mut layout, insert("好", true));
    let next = layout.change_question().unwrap().0;
    assert_ne!(first, next);
    step(
        &mut layout,
        Answer {
            question: first,
            accept: true,
        },
    );
    assert_eq!(layout.change_question().unwrap().0, next);
    step(
        &mut layout,
        Answer {
            question: next,
            accept: true,
        },
    );
    step(
        &mut layout,
        Answer {
            question: next,
            accept: true,
        },
    );
    check(&layout, "ab好", (3, 3), None);
    step(&mut layout, Undo);
    check(&layout, "ab", (2, 2), None);
}

#[test]
fn cancelling_or_refusing_preedit_keeps_the_old_numbers_and_backward_selection() {
    let mut layout = numbered("x🦆", &[(1, 1), (2, 3)]);
    select(&mut layout, 3, 1);
    for cancel in [true, false] {
        mark(&mut layout, "g", 9..10);
        check(&layout, "xg", (2, 2), Some(1..2));
        mark(&mut layout, "글", 0..1);
        if cancel {
            mark(&mut layout, "", 0..0);
        } else {
            step(&mut layout, Unmark { ask: true });
            let question = layout.change_question().unwrap().0;
            step(
                &mut layout,
                Answer {
                    question,
                    accept: false,
                },
            );
        }
        check(&layout, "x🦆", (3, 1), None);
        assert_eq!(layout.text().number(1), Some(3));
        assert!(layout.numbered_step(None, vec![], Undo).is_none());
    }
}

#[test]
fn composition_across_explicit_ranges_is_one_undo_step() {
    let mut layout = numbered("abcd", &[(1, 1), (2, 2), (1, 1)]);
    select(&mut layout, 1, 2);
    mark(&mut layout, "한", 1..1);
    for (range, text) in [(3..4, "글"), (0..1, "🦆")] {
        step(
            &mut layout,
            Mark {
                replacing: Some(range),
                units: text.encode_utf16().collect(),
                clause: 2..2,
            },
        );
    }
    check(&layout, "🦆한c글", (2, 2), Some(0..2));
    step(&mut layout, Unmark { ask: false });
    step(&mut layout, Undo);
    check(&layout, "abcd", (1, 2), None);
    assert_eq!(layout.text().number(1), Some(2));
    step(&mut layout, Redo);
    check(&layout, "🦆한c글", (2, 2), None);
}

#[test]
fn undo_after_the_app_edits_during_a_marked_question_restores_only_the_host_edit() {
    let mut layout = numbered("abc", &[(1, 1), (2, 2)]);
    select(&mut layout, 1, 3);
    mark(&mut layout, "nihao", 5..5);
    step(&mut layout, insert("你好", true));
    let ticket = layout.change_question().unwrap().0;
    check(&layout, "abc", (1, 3), None);
    step(&mut layout, numbered_change(1..3, "🦆!", &[(3, 1)], true));
    let late = || Answer {
        question: ticket,
        accept: true,
    };
    step(&mut layout, late());
    check(&layout, "a🦆!", (4, 4), None);
    assert!(layout.change_question().is_none());
    assert!(layout.numbered_step(None, vec![], Redo).is_none());
    step(&mut layout, Undo);
    step(&mut layout, late());
    check(&layout, "abc", (1, 3), None);
    assert_eq!(layout.text().number(1), Some(2));
    assert!(layout.numbered_step(None, vec![], Undo).is_none());
    step(&mut layout, Redo);
    check(&layout, "a🦆!", (4, 4), None);
    assert!(layout.numbered_step(None, vec![], Redo).is_none());
}

#[test]
fn typing_groups_end_at_selection_and_restyle_preserves_undo() {
    let mut layout = numbered("", &[]);
    for text in ["a", "🦆", "c"] {
        step(&mut layout, insert(text, false));
    }
    assert!(layout.can_undo());
    assert!(!layout.can_redo());
    select(&mut layout, 3, 3);
    step(&mut layout, insert("x", true));
    let ticket = layout.change_question().unwrap().0;
    assert!(layout.last_edit().is_none());
    step(
        &mut layout,
        Answer {
            question: ticket,
            accept: true,
        },
    );
    assert_eq!(layout.last_edit(), Some((3..3, 3..4)));
    let restyle = Restyle {
        range: 1..4,
        runs: vec![loom_runtime::controls::numbers::Run { text: 3, number: 1 }],
        typing: Some(1),
    };
    layout
        .numbered_step(None, vec![registration(1, 0, 1, 1)], restyle)
        .unwrap();
    check(&layout, "a🦆xc", (4, 4), None);
    step(&mut layout, Undo);
    check(&layout, "a🦆c", (3, 3), None);
    assert_eq!(layout.text().number(1), Some(1));
    step(&mut layout, Undo);
    assert_eq!(layout.last_edit(), Some((0..4, 0..0)));
    check(&layout, "", (0, 0), None);
    assert!(!layout.can_undo());
    assert!(layout.can_redo());
    step(&mut layout, Redo);
    assert_eq!(layout.last_edit(), Some((0..0, 0..4)));
    step(&mut layout, Redo);
    check(&layout, "a🦆xc", (4, 4), None);
    assert_eq!(layout.text().number(3), Some(1));
}
