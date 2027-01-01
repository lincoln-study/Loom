use super::*;
use NumberedStep::*;
use loom_runtime::controls::numbers::Run;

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
            typing: None,
            replacing: None,
            units: text.encode_utf16().collect(),
            clause,
        },
    );
}

fn insert(text: &str, ask: bool) -> NumberedStep {
    Insert {
        typing: None,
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
                typing: None,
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

#[test]
fn host_callbacks_can_add_inverse_steps() {
    let mut layout = numbered("old", &[(3, 1)]);
    step(&mut layout, BeginGroup);
    step(&mut layout, Register(2));
    step(&mut layout, Register(3));
    step(&mut layout, EndGroup);
    step(&mut layout, Undo);
    assert_eq!(layout.history_action(), Some(3));
    assert!(layout.numbered_step(None, vec![], Redo).is_none());
    step(&mut layout, Register(4));
    step(&mut layout, numbered_change(0..3, "new", &[(3, 1)], false));
    step(&mut layout, ContinueHistory);
    assert_eq!(layout.history_action(), Some(2));
    step(&mut layout, Register(5));
    step(&mut layout, ContinueHistory);
    assert_eq!(layout.history_action(), None);
    assert!(layout.can_redo() && !layout.can_undo());
    step(&mut layout, Redo);
    assert_eq!(layout.history_action(), Some(5));
    step(&mut layout, ContinueHistory);
    assert_eq!(layout.history_action(), Some(4));
    step(&mut layout, ContinueHistory);
    assert_eq!(layout.history_action(), None);
    assert_eq!(layout.held_actions().count(), 0);
}

#[test]
fn expired_callbacks_are_returned_once() {
    let mut layout = numbered("", &[]);
    for n in 1..=101 {
        step(&mut layout, Register(n));
    }
    assert!(layout.held_actions().eq(2..=101));
    step(&mut layout, Undo);
    assert_eq!(layout.history_action(), Some(101));
    step(&mut layout, Register(102));
    step(&mut layout, ContinueHistory);
    assert!(layout.can_redo());
    step(&mut layout, Register(103));
    assert!(layout.held_actions().eq((2..=100).chain([103])));
    step(&mut layout, ClearHistory);
    assert_eq!(layout.held_actions().count(), 0);
    assert!(!layout.can_undo() && !layout.can_redo());
}

#[test]
fn edits_keep_selection_and_exact_utf16_runs() {
    let mut layout = numbered("abc🦆\0中", &[(3, 0), (2, 3), (1, 2), (1, 1)]);
    select(&mut layout, 3, 7);
    for lengths in [[1, 2, 0], [2, 0, 2], [usize::MAX, 1, 1]] {
        let edit = numbered_change(
            3..7,
            "🦆\0中",
            &[(lengths[0], 3), (lengths[1], 2), (lengths[2], 1)],
            true,
        );
        assert!(layout.numbered_step(None, vec![], edit).is_none());
        assert!(!layout.can_undo());
    }
    step(&mut layout, insert("x", false));
    step(&mut layout, Undo);
    check(&layout, "abc🦆\0中", (3, 7), None);
    assert_eq!(
        layout
            .text()
            .numbers(3..7)
            .map(|r| (r.text, r.number))
            .collect::<Vec<_>>(),
        [(2, 3), (1, 2), (1, 1)]
    );
}

#[test]
fn deleting_an_edit_releases_each_native_run_once() {
    let mut layout = numbered("abc", &[(1, 1), (2, 2)]);
    assert!(step(&mut layout, numbered_change(0..3, "", &[], true)).is_empty());
    assert_eq!(step(&mut layout, ClearHistory), [1, 2]);
    assert!(step(&mut layout, ClearHistory).is_empty());
    assert!(!layout.can_undo() && !layout.can_redo());
}

#[test]
fn adjacent_erasures_group_separately_from_typed_letters() {
    let mut layout = numbered("ab", &[(2, 1)]);
    step(&mut layout, insert("cd", false));
    for at in [3, 2] {
        step(
            &mut layout,
            Erase {
                range: at..at + 1,
                ask: true,
            },
        );
        let question = layout.change_question().unwrap().0;
        step(
            &mut layout,
            Answer {
                question,
                accept: true,
            },
        );
    }
    check(&layout, "ab", (2, 2), None);
    step(&mut layout, Undo);
    check(&layout, "abcd", (4, 4), None);
    step(&mut layout, Undo);
    check(&layout, "ab", (2, 2), None);
    step(&mut layout, Redo);
    step(&mut layout, Redo);
    check(&layout, "ab", (2, 2), None);
}

#[test]
fn declining_a_proposed_paste_leaves_selection_and_numbers_unchanged() {
    let mut layout = numbered("ab", &[(2, 1)]);
    select(&mut layout, 2, 0);
    step(
        &mut layout,
        Propose {
            range: 0..2,
            units: "气".encode_utf16().collect(),
            runs: vec![Run { number: 1, text: 1 }],
        },
    );
    let question = layout.change_question().unwrap().0;
    step(
        &mut layout,
        Answer {
            question,
            accept: false,
        },
    );
    check(&layout, "ab", (2, 0), None);
    assert!(!layout.can_undo());
    assert_eq!(layout.text().number(0), Some(1));
}

#[test]
fn moving_numbered_text_asks_both_questions_and_undo_restores_the_original_selection() {
    let mut layout = numbered("ab🦆", &[(2, 1), (2, 3)]);
    select(&mut layout, 4, 2);
    let request = || Drop {
        source: 2..4,
        target: 0,
        moving: true,
        ask: true,
    };
    for accept in [false, true] {
        step(&mut layout, request());
        let (question, range, units, _) = layout.change_question().unwrap();
        assert_eq!(range, 2..4);
        assert!(units.is_empty());
        step(
            &mut layout,
            Answer {
                question,
                accept: true,
            },
        );
        let (question, range, units, _) = layout.change_question().unwrap();
        assert_eq!(range, 0..0);
        assert_eq!(String::from_utf16(units).unwrap(), "🦆");
        step(&mut layout, Answer { question, accept });
        if !accept {
            check(&layout, "ab🦆", (4, 2), None);
            assert!(!layout.can_undo());
        }
    }
    check(&layout, "🦆ab", (0, 2), None);
    assert_eq!(layout.text().number(0), Some(3));
    assert_eq!(layout.last_edit(), Some((0..4, 0..4)));
    step(&mut layout, Undo);
    check(&layout, "ab🦆", (4, 2), None);
    assert!(!layout.can_undo());
    step(&mut layout, Redo);
    check(&layout, "🦆ab", (0, 2), None);
}

#[test]
fn interrupting_the_destination_question_cannot_remove_the_source_or_replay_the_drop() {
    let mut layout = numbered("abc", &[(3, 1)]);
    select(&mut layout, 0, 1);
    step(
        &mut layout,
        Drop {
            source: 0..1,
            target: 3,
            moving: true,
            ask: true,
        },
    );
    let question = layout.change_question().unwrap().0;
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    let (question, range, _, _) = layout.change_question().unwrap();
    assert_eq!(range, 2..2);
    step(&mut layout, numbered_change(1..2, "X", &[(1, 1)], true));
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    check(&layout, "aXc", (2, 2), None);
    step(&mut layout, Undo);
    check(&layout, "abc", (0, 1), None);
    assert!(!layout.can_undo());
}

#[test]
fn a_filter_answer_cannot_move_the_caret_of_a_replaced_document() {
    let mut layout = numbered("abc", &[(3, 1)]);
    let proposed = Selection {
        anchor: 2,
        head: 1,
        ..Selection::default()
    };
    step(&mut layout, OfferSelection(proposed));
    let (question, selection) = layout.selection_question().unwrap();
    assert_eq!(selection, proposed);
    check(&layout, "abc", (3, 3), None);
    step(&mut layout, numbered_change(0..3, "new!", &[(4, 1)], true));
    step(
        &mut layout,
        Filtered {
            question,
            range: 0..1,
        },
    );
    check(&layout, "new!", (4, 4), None);
    step(&mut layout, OfferSelection(proposed));
    let id = layout.selection_question().unwrap().0;
    step(
        &mut layout,
        Filtered {
            question,
            range: 0..0,
        },
    );
    assert_eq!(layout.selection_question().unwrap().0, id);
    step(
        &mut layout,
        Filtered {
            question: id,
            range: 1..4,
        },
    );
    check(&layout, "new!", (4, 1), None);
}

#[test]
fn the_next_letter_and_its_typing_number_arrive_in_the_same_step() {
    let mut layout = numbered("ab", &[(1, 1), (1, 2)]);
    select(&mut layout, 2, 2);
    step(
        &mut layout,
        Insert {
            typing: Some(2),
            replacing: None,
            units: vec![99],
            ask: false,
        },
    );
    check(&layout, "abc", (3, 3), None);
    assert_eq!(layout.text().number(2), Some(2));
    assert_eq!(layout.typing_number(), Some(2));
    step(&mut layout, Undo);
    check(&layout, "ab", (2, 2), None);
    step(&mut layout, Redo);
    check(&layout, "abc", (3, 3), None);
    assert_eq!(layout.text().number(2), Some(2));
}
