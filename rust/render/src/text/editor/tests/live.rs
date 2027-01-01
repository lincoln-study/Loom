use super::*;
use NumberedStep::*;
use loom_runtime::controls::numbers::{EmptyTexts, Run};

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
            ask: false,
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
    check(&layout, "a日本b", (3, 3), Some(1..3));
    assert!(layout.change_question().is_none() && !layout.can_undo());
    step(&mut layout, Unmark { ask: true });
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
    step(&mut layout, Unmark { ask: false });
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
    step(&mut layout, Unmark { ask: true });
    let first = layout.change_question().unwrap().0;
    mark(&mut layout, "hao", 3..3);
    step(&mut layout, insert("好", true));
    step(&mut layout, Unmark { ask: true });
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
                ask: false,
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
    step(&mut layout, Unmark { ask: true });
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
    step(
        &mut layout,
        Register {
            owner: None,
            action: 2,
        },
    );
    step(
        &mut layout,
        Register {
            owner: None,
            action: 3,
        },
    );
    step(&mut layout, EndGroup);
    step(&mut layout, Undo);
    assert_eq!(layout.history_action(), Some(3));
    assert!(layout.numbered_step(None, vec![], Redo).is_none());
    step(
        &mut layout,
        Register {
            owner: None,
            action: 4,
        },
    );
    step(&mut layout, numbered_change(0..3, "new", &[(3, 1)], false));
    step(&mut layout, ContinueHistory);
    assert_eq!(layout.history_action(), Some(2));
    step(
        &mut layout,
        Register {
            owner: None,
            action: 5,
        },
    );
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
        step(
            &mut layout,
            Register {
                owner: None,
                action: n,
            },
        );
    }
    assert!(layout.held_actions().eq(2..=101));
    step(&mut layout, Undo);
    assert_eq!(layout.history_action(), Some(101));
    step(
        &mut layout,
        Register {
            owner: None,
            action: 102,
        },
    );
    step(&mut layout, ContinueHistory);
    assert!(layout.can_redo());
    step(
        &mut layout,
        Register {
            owner: None,
            action: 103,
        },
    );
    assert!(layout.held_actions().eq((2..=100).chain([103])));
    step(&mut layout, ClearHistory(None));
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
    assert_eq!(step(&mut layout, ClearHistory(None)), [1, 2]);
    assert!(step(&mut layout, ClearHistory(None)).is_empty());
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

fn ask_to_replace(layout: &mut Layout, range: Range<usize>, text: &str, number: u32) -> u64 {
    let units: Vec<_> = text.encode_utf16().collect();
    let runs = if units.is_empty() {
        vec![]
    } else {
        vec![Run {
            text: units.len(),
            number,
        }]
    };
    step(
        layout,
        Propose {
            range: range.clone(),
            units: units.clone(),
            runs,
        },
    );
    let (question, proposed, value, _) = layout.change_question().unwrap();
    assert_eq!(proposed, range);
    assert_eq!(value, units);
    question
}

#[test]
fn moving_numbered_text_asks_both_questions_and_undo_restores_the_original_selection() {
    for accept in [false, true] {
        let mut layout = numbered("ab🦆", &[(2, 1), (2, 3)]);
        select(&mut layout, 4, 2);
        let source = 2..4;
        let destination = layout.drop_selection(source.clone(), 0, true).unwrap();
        assert_eq!(destination, 0..2);
        step(&mut layout, BeginGroup);
        let question = ask_to_replace(&mut layout, source.clone(), "", 1);
        step(
            &mut layout,
            Answer {
                question,
                accept: true,
            },
        );
        check(&layout, "ab", (2, 2), None);
        let question = ask_to_replace(&mut layout, 0..0, "🦆", 3);
        check(&layout, "ab", (2, 2), None);
        step(&mut layout, Answer { question, accept });
        let selected = if accept {
            check(&layout, "🦆ab", (2, 2), None);
            assert_eq!(layout.text().number(0), Some(3));
            assert_eq!(layout.last_edit(), Some((0..0, 0..2)));
            destination
        } else {
            step(&mut layout, numbered_change(2..2, "🦆", &[(2, 3)], true));
            check(&layout, "ab🦆", (4, 4), None);
            source
        };
        select(&mut layout, selected.start, selected.end);
        step(&mut layout, EndGroup);
        assert!(layout.can_undo());
        step(&mut layout, Undo);
        check(&layout, "ab🦆", (4, 2), None);
        assert!(!layout.can_undo());
        step(&mut layout, Redo);
        if accept {
            check(&layout, "🦆ab", (0, 2), None);
        } else {
            check(&layout, "ab🦆", (2, 4), None);
        }
    }
}

#[test]
fn interrupting_the_destination_question_cannot_remove_the_source_or_replay_the_drop() {
    let mut layout = numbered("abc", &[(3, 1)]);
    select(&mut layout, 0, 1);
    let at = layout.drop_selection(0..1, 3, true).unwrap().start;
    assert_eq!(at, 2);
    step(&mut layout, BeginGroup);
    let question = ask_to_replace(&mut layout, 0..1, "", 1);
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    let question = ask_to_replace(&mut layout, at..at, "a", 1);
    check(&layout, "bc", (0, 0), None);
    step(&mut layout, numbered_change(0..2, "aXc", &[(3, 1)], true));
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    step(&mut layout, EndGroup);
    check(&layout, "aXc", (3, 3), None);
    step(&mut layout, Undo);
    check(&layout, "abc", (0, 1), None);
    assert!(!layout.can_undo());
}

#[test]
fn an_internal_drop_can_touch_either_edge_but_cannot_split_its_source() {
    let layout = numbered("abCDefgh", &[(8, 1)]);
    for (target, moving, expected) in [
        (1, true, Some(1..3)),
        (7, true, Some(5..7)),
        (2, true, Some(2..4)),
        (4, true, Some(2..4)),
        (3, true, None),
        (3, false, None),
        (7, false, Some(7..9)),
        (9, false, None),
    ] {
        assert_eq!(layout.drop_selection(2..4, target, moving), expected);
    }
    for source in [1..1, 2..9, usize::MAX..usize::MAX] {
        assert_eq!(layout.drop_selection(source, 0, true), None);
    }
}

#[test]
fn a_filter_keeps_the_direction_and_exact_utf16_edges_even_inside_an_emoji() {
    for (reversed, answer, expected) in [
        (true, 1..4, (4, 1)),
        (true, 4..16, (5, 4)),
        (false, 3..3, (3, 3)),
        (false, 1..2, (1, 2)),
        (false, 0..5, (0, 5)),
        (false, 99..100, (5, 5)),
        (true, 2..4, (4, 2)),
        (false, 3..4, (3, 4)),
    ] {
        let mut layout = numbered("a🦆bc", &[(5, 1)]);
        select(&mut layout, 4, 4);
        let (anchor, head) = if reversed { (4, 3) } else { (3, 4) };
        step(
            &mut layout,
            OfferSelection(Selection {
                anchor,
                head,
                ..Selection::default()
            }),
        );
        let question = layout.selection_question().unwrap().0;
        assert_eq!(
            layout.kept_range(answer.clone()),
            expected.0.min(expected.1)..expected.0.max(expected.1)
        );
        step(
            &mut layout,
            Filtered {
                question,
                range: answer,
            },
        );
        check(&layout, "a🦆bc", expected, None);
        assert!(!layout.can_undo());
    }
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

#[test]
fn replacing_the_entire_document_releases_actions_only_after_a_valid_reset() {
    let mut layout = numbered("old", &[(3, 1)]);
    step(
        &mut layout,
        Register {
            owner: None,
            action: 2,
        },
    );
    select(&mut layout, 1, 3);
    mark(&mut layout, "中文", 0..2);
    let reset = |range| Reset {
        range,
        units: "new".encode_utf16().collect(),
        runs: vec![Run { text: 3, number: 1 }],
    };
    assert!(layout.numbered_step(None, vec![], reset(0..2)).is_none());
    check(&layout, "o中文", (1, 3), Some(1..3));
    assert!(layout.held_actions().eq([2]));
    step(&mut layout, reset(0..3));
    check(&layout, "new", (3, 3), None);
    assert!(!layout.can_undo() && !layout.can_redo());
    assert_eq!(layout.held_actions().count(), 0);
}

fn automatic(range: Range<usize>, text: &str, ask: bool) -> NumberedStep {
    Correct {
        range,
        token: 41,
        units: text.encode_utf16().collect(),
        quotes: true,
        ask,
    }
}

#[test]
fn an_automatic_correction_preserves_the_word_style_and_the_later_typing_style() {
    let mut layout = numbered("cant now", &[(4, 1), (4, 0)]);
    let typing = layout.typing_number();
    step(&mut layout, automatic(0..4, "can't", true));
    let (question, range, units, runs) = layout.change_question().unwrap();
    assert_eq!(range, 0..4);
    assert_eq!(String::from_utf16(units).unwrap(), "can’t");
    assert_eq!(runs.len(), 1);
    assert_eq!((runs[0].number, runs[0].text), (1, 5));
    assert!(layout.take_correction().is_none());
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    assert_eq!(layout.take_correction(), Some((41, 0..4)));
    assert!(layout.take_correction().is_none());
    check(&layout, "can’t now", (9, 9), None);
    assert_eq!(layout.typing_number(), typing);
    assert!((0..5).all(|i| layout.text().number(i) == Some(1)));
    assert!((5..9).all(|i| layout.text().number(i) == Some(0)));
    step(&mut layout, Undo);
    check(&layout, "cant now", (8, 8), None);
    step(&mut layout, Redo);
    check(&layout, "can’t now", (9, 9), None);
    assert!(layout.take_correction().is_none());
}

#[test]
fn refusal_or_reentry_during_spelling_never_marks_a_correction_as_applied() {
    let mut layout = numbered("teh wrold ", &[(10, 1)]);
    step(&mut layout, automatic(0..3, "the", true));
    let question = layout.change_question().unwrap().0;
    step(
        &mut layout,
        Answer {
            question,
            accept: false,
        },
    );
    assert!(!layout.can_undo());
    assert!(layout.take_correction().is_none());
    step(&mut layout, automatic(4..9, "world", false));
    assert_eq!(layout.take_correction(), Some((41, 4..9)));
    check(&layout, "teh world ", (10, 10), None);
    step(&mut layout, automatic(0..3, "the", true));
    let question = layout.change_question().unwrap().0;
    step(&mut layout, numbered_change(0..10, "host", &[(4, 1)], true));
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    assert!(layout.take_correction().is_none());
    check(&layout, "host", (4, 4), None);
    step(&mut layout, Undo);
    check(&layout, "teh world ", (10, 10), None);
}

#[test]
fn an_empty_mark_cancels_preedit_but_asks_before_deleting_a_selection() {
    let mut layout = numbered("a🦆b", &[(1, 1), (2, 3), (1, 1)]);
    select(&mut layout, 1, 3);
    let empty = || Mark {
        replacing: None,
        units: Vec::new(),
        typing: None,
        clause: 0..0,
        ask: true,
    };
    mark(&mut layout, "한글", 2..2);
    step(&mut layout, empty());
    check(&layout, "a🦆b", (1, 3), None);
    assert!(layout.change_question().is_none());
    step(&mut layout, empty());
    let (question, range, units, _) = layout.change_question().unwrap();
    assert_eq!(range, 1..3);
    assert!(units.is_empty());
    step(
        &mut layout,
        Answer {
            question,
            accept: false,
        },
    );
    check(&layout, "a🦆b", (1, 3), None);
    assert!(!layout.can_undo());
    step(&mut layout, empty());
    let question = layout.change_question().unwrap().0;
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    check(&layout, "ab", (1, 1), None);
    step(&mut layout, Undo);
    check(&layout, "a🦆b", (1, 3), None);
    assert_eq!(layout.text().number(1), Some(3));
}

#[test]
fn closing_one_host_drops_only_its_open_and_grouped_callbacks() {
    let mut layout = numbered("", &[]);
    step(&mut layout, BeginGroup);
    assert_eq!(layout.grouping_level(), 1);
    step(
        &mut layout,
        Register {
            owner: Some(1),
            action: 11,
        },
    );
    step(
        &mut layout,
        Register {
            owner: None,
            action: 12,
        },
    );
    step(
        &mut layout,
        Register {
            owner: Some(2),
            action: 13,
        },
    );
    step(&mut layout, ClearHistory(Some(1)));
    assert_eq!(layout.grouping_level(), 1);
    step(&mut layout, EndGroup);
    assert_eq!(layout.grouping_level(), 0);
    assert!(layout.held_actions().eq([12, 13]));
    step(&mut layout, ClearHistory(Some(2)));
    assert!(layout.held_actions().eq([12]));
    step(&mut layout, Undo);
    assert_eq!(layout.history_action(), Some(12));
    step(&mut layout, ContinueHistory);
    assert!(!layout.can_undo() && !layout.can_redo());
}

#[test]
fn refreshing_a_formatted_prefix_keeps_the_empty_last_line_at_its_original_height() {
    fn formatted(text: &str) -> Layout {
        let mut layout = Layout::new(settings(300., 0.));
        let normal = registration(0, 0, 0, 0);
        let mut large = registration(1, 0, 1, 1);
        large.2.style = Arc::new(style(21.));
        let change = numbered_change(0..0, text, &[(2, 0), (3, 1)], false);
        layout
            .numbered_step(Some(Default::default()), vec![normal, large], change)
            .unwrap();
        layout
    }
    let mut partial = formatted("abXY\n");
    let mut fresh = formatted("acXY\n");
    assert_eq!(partial.typing_number(), Some(1));
    step(&mut partial, numbered_change(1..2, "c", &[(1, 0)], false));
    assert_eq!(partial.typing_number(), fresh.typing_number());
    assert_eq!(partial.last_empty_line(), fresh.last_empty_line());
    assert_eq!(partial.used(), fresh.used());
    step(&mut partial, numbered_change(1..2, "d", &[(1, 0)], true));
    assert_eq!(partial.typing_number(), Some(0));
    assert!(partial.last_empty_line().height < fresh.last_empty_line().height);
}

#[test]
fn ending_typing_inside_a_host_group_keeps_the_group_open() {
    let mut layout = numbered("", &[]);
    step(&mut layout, BeginGroup);
    step(&mut layout, insert("a", false));
    assert_eq!(layout.grouping_level(), 1);
    step(&mut layout, BreakGroup);
    assert_eq!(layout.grouping_level(), 1);
    assert!(!layout.can_undo());
    step(&mut layout, insert("b", false));
    step(&mut layout, EndGroup);
    assert_eq!(layout.grouping_level(), 0);
    step(&mut layout, Undo);
    check(&layout, "", (0, 0), None);
    assert!(!layout.can_undo());
    step(&mut layout, Redo);
    check(&layout, "ab", (2, 2), None);
}

#[test]
fn registering_an_undo_action_while_answering_keeps_the_commit_and_the_host_action() {
    let mut layout = numbered("ab", &[(2, 1)]);
    mark(&mut layout, "かん", 2..2);
    step(&mut layout, insert("漢", true));
    step(&mut layout, Unmark { ask: true });
    let question = layout.change_question().unwrap().0;
    step(&mut layout, BeginGroup);
    step(
        &mut layout,
        Register {
            owner: None,
            action: 7,
        },
    );
    assert_eq!(layout.change_question().unwrap().0, question);
    step(
        &mut layout,
        Answer {
            question,
            accept: true,
        },
    );
    step(&mut layout, EndGroup);
    check(&layout, "ab漢", (3, 3), None);
    step(&mut layout, Undo);
    check(&layout, "ab", (2, 2), None);
    assert_eq!(layout.history_action(), Some(7));
    step(&mut layout, ContinueHistory);
    assert!(layout.history_action().is_none());
    assert!(!layout.can_undo());
}

#[test]
fn refreshed_defaults_take_effect_on_an_empty_reset_or_selection_and_release_the_old_look() {
    for reset in [false, true] {
        let mut layout = numbered("", &[]);
        let defaults = EmptyTexts {
            paragraph: 2,
            code: 2,
            quote: 2,
            author: 2,
            caption: 2,
        };
        let refresh = || Restyle {
            range: 0..0,
            runs: vec![],
            typing: None,
        };
        assert!(
            layout
                .numbered_step(Some(defaults), vec![], refresh())
                .is_none()
        );
        assert_eq!(layout.typing_number(), Some(0));
        layout
            .numbered_step(Some(defaults), vec![registration(2, 0, 2, 2)], refresh())
            .unwrap();
        assert_eq!(layout.typing_number(), Some(0));
        let released = if reset {
            step(
                &mut layout,
                Reset {
                    range: 0..0,
                    units: vec![],
                    runs: vec![],
                },
            )
        } else {
            step(&mut layout, Select(Selection::default()))
        };
        assert!(released.contains(&0));
        assert_eq!(layout.typing_number(), Some(2));
        step(&mut layout, insert("a", false));
        assert_eq!(layout.text().number(0), Some(2));
    }
}

#[test]
fn the_host_observes_each_patch_of_a_single_grouped_undo_and_redo() {
    let mut layout = numbered("abCDefgh", &[(2, 1), (2, 3), (4, 1)]);
    select(&mut layout, 2, 4);
    step(&mut layout, BeginGroup);
    step(&mut layout, numbered_change(2..4, "", &[], true));
    step(&mut layout, numbered_change(5..5, "CD", &[(2, 3)], true));
    step(&mut layout, EndGroup);
    select(&mut layout, 5, 7);
    for redo in [false, true] {
        step(&mut layout, Replay { redo });
        check(&layout, "abefgh", (2, 2), None);
        assert!(layout.has_next_action());
        assert_eq!(layout.history_action(), None);
        step(&mut layout, ContinueHistory);
        assert!(!layout.has_next_action());
        if redo {
            check(&layout, "abefgCDh", (5, 7), None);
        } else {
            check(&layout, "abCDefgh", (2, 4), None);
        }
        assert_eq!(layout.can_redo(), !redo);
        assert_eq!(layout.can_undo(), redo);
        assert_eq!(layout.grouping_level(), 0);
    }
}

#[test]
fn replacing_text_during_a_grouped_undo_stops_the_remaining_edits() {
    for reset in [false, true] {
        let mut layout = numbered("abcd", &[(4, 1)]);
        select(&mut layout, 4, 4);
        step(&mut layout, insert("e", false));
        step(&mut layout, insert("f", false));
        step(&mut layout, Replay { redo: false });
        check(&layout, "abcde", (5, 5), None);
        assert!(layout.has_next_action());
        if reset {
            step(
                &mut layout,
                Reset {
                    range: 0..5,
                    units: vec![],
                    runs: vec![],
                },
            );
        } else {
            step(&mut layout, numbered_change(0..5, "", &[], true));
        }
        assert!(!layout.has_next_action());
        step(&mut layout, ContinueHistory);
        check(&layout, "", (0, 0), None);
        assert!(!layout.can_undo() && !layout.can_redo());
        assert_eq!(layout.grouping_level(), 0);
    }
}

#[test]
fn reset_in_the_selection_notice_before_a_marked_commit_keeps_the_hosts_text() {
    let mut layout = numbered("abc", &[(3, 1)]);
    select(&mut layout, 1, 3);
    mark(&mut layout, "你好", 2..2);
    step(&mut layout, insert("nihao", true));
    check(&layout, "anihao", (6, 6), Some(1..6));
    assert!(layout.change_question().is_none() && !layout.can_undo());
    step(
        &mut layout,
        Reset {
            range: 0..6,
            units: "host".encode_utf16().collect(),
            runs: vec![Run { text: 4, number: 1 }],
        },
    );
    step(&mut layout, Unmark { ask: true });
    check(&layout, "host", (4, 4), None);
    assert!(layout.change_question().is_none() && !layout.can_undo() && !layout.can_redo());
}

#[test]
fn the_same_unset_font_follows_each_preceding_run_across_replace_and_undo() {
    let mut layout = Layout::new(settings(300., 0.));
    let mut plain = registration(0, 0, 0, 0);
    plain.2 = loom_runtime::controls::numbers::Look {
        style: Arc::new(style(12.)),
        ..Default::default()
    };
    let mut big = registration(1, 0, 1, 1);
    big.2.style = Arc::new(style(23.));
    let mut small = registration(2, 0, 2, 2);
    small.2.style = Arc::new(style(9.));
    layout
        .numbered_step(
            Some(Default::default()),
            vec![plain, big, small],
            numbered_change(
                0..0,
                "ab一二cdef",
                &[(2, 0), (2, 1), (2, 0), (1, 2), (1, 0)],
                false,
            ),
        )
        .unwrap();
    let sizes = |layout: &Layout| {
        (0..layout.text().len())
            .map(|i| layout.text().style(i).unwrap().font.size)
            .collect::<Vec<_>>()
    };
    let initial = [12., 12., 23., 23., 23., 23., 9., 9.];
    assert_eq!(sizes(&layout), initial);
    step(&mut layout, numbered_change(2..4, "Z", &[(1, 2)], true));
    assert_eq!(sizes(&layout), [12., 12., 9., 9., 9., 9., 9.]);
    assert_eq!(layout.text().number(3), Some(0));
    assert_eq!(layout.last_edit(), Some((2..4, 2..3)));
    step(&mut layout, Undo);
    assert_eq!(sizes(&layout), initial);
    assert_eq!(layout.text().number(4), Some(0));
    step(&mut layout, Redo);
    assert_eq!(sizes(&layout), [12., 12., 9., 9., 9., 9., 9.]);
    let mut reference = Layout::new(settings(300., 0.));
    reference.replace(0..0, &[97, 10], [(2, Arc::new(style(23.)))]);
    step(
        &mut layout,
        numbered_change(0..7, "a\n", &[(1, 1), (1, 0)], true),
    );
    assert_eq!(layout.typing_number(), Some(0));
    assert_eq!(layout.last_empty_line(), reference.last_empty_line());
    select(&mut layout, 0, 0);
    assert_eq!(layout.last_empty_line(), reference.last_empty_line());
}
