use super::*;

fn packet(tag: u8, string: &str) -> Packet {
    let mut packet = Packet(Output(typed(state_runs(0..0, string, 160., &[]))));
    packet.0.0[0] = tag;
    if matches!(tag, 8 | 9) {
        packet = packet.flags(&[false]).counts(&[0]).flags(&[false]);
    }
    packet
}

#[derive(Debug, PartialEq)]
struct Patch {
    old: Range<usize>,
    text: String,
    runs: Vec<(usize, u32)>,
}

struct Reply {
    selection: (usize, usize),
    marked: Option<Range<usize>>,
    lines: Vec<(Range<usize>, bool)>,
    undo: bool,
    redo: bool,
    typing: Option<bool>,
    patch: Option<Patch>,
    question: Option<(u64, Patch)>,
}

fn patch(input: &mut Input) -> Option<Patch> {
    let old = input.range()?;
    let units = input.list(|i| Some(u16::from_le_bytes(i.take()?)))?;
    let text = String::from_utf16(&units).ok()?;
    let runs = input.list(|i| Some((i.count()?, i.id()?)))?;
    Some(Patch { old, text, runs })
}

fn reply(id: u64, packet: Packet) -> Reply {
    let bytes = read(lay(id, &packet.0.0));
    let mut r = Input(&bytes);
    r.some(Input::frame).unwrap();
    r.frame().unwrap();
    r.number().unwrap();
    assert_eq!(r.count(), Some(0));
    let underlined = r.flag().unwrap();
    let lines = r.list(|i| Some((i.range()?, i.flag()?))).unwrap();
    assert_eq!(underlined, !lines.is_empty());
    r.list(Input::id).unwrap();
    let selection = (r.count().unwrap(), r.count().unwrap());
    assert_eq!(r.flag(), Some(false));
    assert_eq!(r.some(Input::point), Some(None));
    let marked = r.some(Input::range).unwrap();
    r.id().unwrap();
    let undo = r.flag().unwrap();
    let redo = r.flag().unwrap();
    let typing = r.some(Input::flag).unwrap();
    assert_eq!(r.count(), Some(0));
    assert_eq!(r.flag(), Some(false));
    assert_eq!(r.count(), Some(0));
    let patch = r.some(patch).unwrap();
    let question = match r.take().unwrap() {
        [1] => None,
        [4] => Some((
            u64::from_le_bytes(r.take().unwrap()),
            self::patch(&mut r).unwrap(),
        )),
        other => panic!("unexpected editor result {other:?}"),
    };
    r.end(Reply {
        selection,
        marked,
        lines,
        undo,
        redo,
        typing,
        patch,
        question,
    })
    .unwrap()
}

#[test]
fn the_host_edit_and_its_undo_survive_an_interrupted_marked_commit_in_the_layout_packet() {
    let id = open(0, &[]).id;
    released(id, &with_numbers(0..0, "a🦆", true, 1));
    let selected = reply(id, packet(7, "").counts(&[1, 3]).flags(&[false, false]));
    assert_eq!(selected.selection, (1, 3));
    let marked = reply(
        id,
        packet(8, "にほん")
            .flags(&[false])
            .counts(&[1, 3])
            .flags(&[true]),
    );
    assert_eq!(marked.selection, (2, 4));
    assert_eq!(marked.marked, Some(1..4));
    assert_eq!(marked.lines, [(1..2, false), (2..4, true)]);
    assert!(!marked.undo && !marked.redo);
    assert_eq!(text(id), "aにほん");
    let provisional = reply(id, packet(9, "日本").flags(&[false, true]));
    assert_eq!(text(id), "a日本");
    assert_eq!(provisional.selection, (3, 3));
    assert_eq!(provisional.marked, Some(1..3));
    assert!(provisional.question.is_none() && !provisional.undo);
    let commit = reply(id, packet(10, "").flags(&[true]));
    let (ticket, proposal) = commit.question.unwrap();
    assert_eq!(proposal.old, 1..3);
    assert_eq!(proposal.text, "日本");
    assert_eq!(commit.patch.unwrap().text, "🦆");
    assert!(commit.marked.is_none() && commit.lines.is_empty());
    assert_eq!(text(id), "a🦆");
    released(id, &with_numbers(1..3, "host", false, 2));
    let answer = || {
        let mut p = packet(12, "");
        p.0.0.extend(ticket.to_le_bytes());
        p.flags(&[true])
    };
    let dropped = reply(id, answer());
    assert_eq!(text(id), "ahost");
    assert_eq!(dropped.selection, (5, 5));
    assert!(dropped.patch.is_none() && dropped.question.is_none());
    assert!(dropped.undo && !dropped.redo);
    let undo = reply(id, packet(13, ""));
    assert_eq!(text(id), "a🦆");
    assert_eq!(undo.selection, (1, 3));
    assert!(!undo.undo && undo.redo);
    assert_eq!(
        undo.patch.unwrap(),
        Patch {
            old: 1..5,
            text: "🦆".into(),
            runs: vec![(2, 0)]
        }
    );
    assert!(reply(id, answer()).patch.is_none());
    let redo = reply(id, packet(14, ""));
    assert_eq!(redo.selection, (5, 5));
    assert_eq!(text(id), "ahost");
    assert!(redo.undo && !redo.redo);
    assert!(free(id));
}

#[test]
fn truncated_and_trailing_mark_steps_leave_composition_and_undo_intact() {
    let id = open(0, &[]).id;
    released(id, &with_numbers(0..0, "x", true, 1));
    let mark = packet(8, "한")
        .flags(&[false])
        .counts(&[1, 1])
        .flags(&[false])
        .0
        .0;
    for end in 0..mark.len() {
        assert_eq!(lay(id, &mark[..end]).state, REFUSED);
    }
    assert_eq!(lay(id, &[mark.as_slice(), &[0]].concat()).state, REFUSED);
    assert_eq!(text(id), "x");
    assert!(edit(id, |e| e.layout.marked()).is_none());
    let shown = reply(id, Packet(Output(mark)));
    assert_eq!(shown.marked, Some(1..2));
    assert!(!shown.undo);
    let cancelled = reply(id, packet(11, ""));
    assert_eq!(text(id), "x");
    assert_eq!(cancelled.selection, (1, 1));
    assert_eq!(cancelled.marked, None);
    assert!(!cancelled.undo);
    assert!(free(id));
}

#[test]
fn the_finished_word_uses_the_numbered_caret_and_rechecks_after_an_edit() {
    let id = open(0, &[]).id;
    let checker = speller();
    released(id, &with_numbers(0..0, "🦆\nteh, ", true, 1));
    let mut request = packet(25, "").flags(&[true]);
    request.0.0.extend(checker.to_le_bytes());
    let bytes = read(lay(id, &request.0.0));
    let mut answer = Input(&bytes[bytes.len() - 17..]);
    assert_eq!(answer.flag(), Some(false));
    assert_eq!(answer.range(), Some(3..6));
    let token = u64::from_le_bytes(answer.take().unwrap());
    assert_ne!(token, 0);
    assert!(stands(id, token, 8, 3..6));
    released(id, &with_numbers(3..6, "the", false, 1));
    assert!(!stands(id, token, 8, 3..6));
    for handle in [token, id, checker] {
        assert!(free(handle))
    }
}

fn key(code: usize) -> Packet {
    keyboard(code, 0, false)
}

fn keyboard(code: usize, modifiers: u32, windows: bool) -> Packet {
    let mut event = packet(27, "").counts(&[code]);
    event.0.0.push(0);
    event
        .counts(&[modifiers as usize])
        .flags(&[false])
        .numbers(&[100.])
        .flags(&[windows, false, false])
}

fn click(x: f64, y: f64, count: u8) -> Packet {
    let mut event = packet(30, "").numbers(&[x, y]);
    event.0.0.push(count);
    event.flags(&[false, false, false])
}

#[test]
fn the_numbered_editor_keeps_its_own_caret_when_clicked_again_after_another_field() {
    let a = open(0, &[]).id;
    let b = open(0, &[]).id;
    released(a, &with_numbers(0..0, "abc", true, 1));
    released(b, &with_numbers(0..0, "xyz", true, 1));
    assert_eq!(reply(a, key(123)).selection, (2, 2));
    assert_eq!(reply(b, click(0., 1., 1)).selection, (0, 0));
    assert_eq!(
        reply(b, packet(9, "B").flags(&[false, false])).selection,
        (1, 1)
    );
    assert_eq!(reply(a, click(0., 1., 1)).selection, (0, 0));
    assert_eq!(reply(a, key(124)).selection, (1, 1));
    assert_eq!(
        reply(a, packet(9, "A").flags(&[false, false])).selection,
        (2, 2)
    );
    assert_eq!(text(a), "aAbc");
    assert_eq!(text(b), "Bxyz");
    assert_eq!(reply(a, key(51)).selection, (1, 1));
    assert_eq!(text(a), "abc");
    assert_eq!(reply(a, packet(13, "")).selection, (2, 2));
    assert_eq!(text(a), "aAbc");
    assert_eq!(reply(b, packet(13, "")).selection, (0, 0));
    assert_eq!(text(b), "xyz");
    for id in [a, b] {
        assert!(free(id));
    }
}

#[test]
fn click_and_delete_packets_refuse_other_operations() {
    let id = open(0, &[]).id;
    released(id, &with_numbers(0..0, "abc", true, 1));
    assert_eq!(lay(id, &click(0., 1., 5).0.0).state, REFUSED);
    let mut event = packet(28, "").counts(&[5]);
    event.0.0.extend_from_slice(b"undo:");
    let event = event.numbers(&[100.]).flags(&[false, false]);
    assert_eq!(lay(id, &event.0.0).state, REFUSED);
    assert_eq!(text(id), "abc");
    assert!(free(id));
}

#[test]
fn the_host_observes_the_group_chosen_for_typing_and_key_deletion() {
    let id = open(0, &[]).id;
    released(id, &with_numbers(0..0, "a", true, 1));
    let typed = reply(id, packet(9, "b").flags(&[false, false]));
    assert_eq!(typed.typing, Some(true));
    let deleted = reply(id, key(51));
    assert_eq!(deleted.typing, Some(false));
    assert_eq!(reply(id, packet(15, "")).typing, None);
    assert_eq!(reply(id, packet(13, "")).typing, None);
    assert_eq!(text(id), "ab");
    assert!(free(id));
}

#[test]
fn a_spelling_result_must_still_match_the_sentence_when_the_step_arrives() {
    let id = open(0, &[]).id;
    let checker = speller();
    released(id, &with_numbers(0..0, "🦆\nteh, ", true, 1));
    let mut request = packet(25, "").flags(&[true]);
    request.0.0.extend(checker.to_le_bytes());
    let bytes = read(lay(id, &request.0.0));
    let token = u64::from_le_bytes(bytes[bytes.len() - 8..].try_into().unwrap());
    assert_ne!(token, 0);
    assert!(stands(id, token, 8, 3..6));
    let mut correction = Packet(Output(typed(state_runs(3..6, "the", 160., &[]))));
    correction.0.0[0] = 23;
    correction.0.0.extend(token.to_le_bytes());
    let correction = || Packet(Output(correction.0.0.clone())).flags(&[false, false]);
    let change = reply(id, correction());
    assert_eq!(change.selection, (8, 8));
    assert_eq!(change.patch.unwrap().old, 3..6);
    assert_eq!(text(id), "🦆\nthe, ");
    assert_eq!(lay(id, &correction().0.0).state, REFUSED);
    assert_eq!(text(id), "🦆\nthe, ");
    reply(id, packet(13, ""));
    assert_eq!(text(id), "🦆\nteh, ");
    assert!(!stands(id, token, 8, 3..6));
    for handle in [token, id, checker] {
        assert!(free(handle));
    }
}

fn position(id: u64, index: usize) {
    let reply = reply(
        id,
        packet(7, "").counts(&[index, index]).flags(&[false, false]),
    );
    assert_eq!(reply.selection, (index, index));
}

#[test]
fn word_deletion_stops_at_the_line_break_in_the_live_packet() {
    use loom_runtime::controls::keyboard::COMMAND;
    for (before, caret, code, after) in [
        ("one\r\ntwo", 5, 51, "onetwo"),
        ("one\ntwo", 3, 117, "onetwo"),
        ("one\n\ntwo", 5, 51, "one\ntwo"),
        ("one\n  two", 6, 51, "one\ntwo"),
        ("one\r\ntwo", 4, 117, "one\rtwo"),
    ] {
        let id = open(0, &[]).id;
        released(id, &with_numbers(0..0, before, true, 1));
        position(id, caret);
        let erased = reply(id, keyboard(code, COMMAND, false));
        assert!(erased.undo);
        assert_eq!(text(id), after);
        assert_eq!(reply(id, packet(13, "")).selection, (caret, caret));
        assert_eq!(text(id), before);
        assert!(free(id));
    }
}

#[test]
fn only_windows_takes_the_following_space_on_word_move_and_erase() {
    use loom_runtime::controls::keyboard::{COMMAND, SHIFT};
    for windows in [false, true] {
        let id = open(0, &[]).id;
        let words = "one two three";
        released(id, &with_numbers(0..0, words, true, 1));
        let word = |key| keyboard(key, COMMAND, windows);
        let extend = |key| keyboard(key, COMMAND | SHIFT, windows);
        let undo = || reply(id, packet(13, ""));
        assert!(reply(id, word(51)).undo);
        assert_eq!(text(id), "one two ");
        assert_eq!(undo().selection, (13, 13));
        assert_eq!(text(id), words);
        position(id, 4);
        reply(id, word(117));
        assert_eq!(text(id), if windows { "one three" } else { "one  three" });
        assert_eq!(reply(id, extend(123)).selection, (4, 0));
        undo();
        position(id, 0);
        let at = if windows { 4 } else { 3 };
        assert_eq!(reply(id, word(124)).selection, (at, at));
        let (a, b) = reply(id, extend(124)).selection;
        assert_eq!(&words[a..b], if windows { "two " } else { " two" });
        assert_eq!(reply(id, extend(123)).selection, (at, 4));
        position(id, 0);
        assert!(reply(id, word(117)).undo);
        assert_eq!(text(id), if windows { "two three" } else { " two three" });
        undo();
        assert_eq!(text(id), words);
        assert!(free(id));
    }
}

#[test]
fn a_restyle_inside_a_marked_question_does_not_repeat_or_lose_the_question() {
    let id = open(0, &[]).id;
    released(id, &with_numbers(0..0, "a", true, 1));
    let marked = packet(8, "ni")
        .flags(&[false])
        .counts(&[2, 2])
        .flags(&[true]);
    assert_eq!(reply(id, marked).marked, Some(1..3));
    let provisional = reply(id, packet(9, "你").flags(&[false, true]));
    assert_eq!(provisional.marked, Some(1..2));
    assert!(provisional.question.is_none() && !provisional.undo);
    let (ticket, proposal) = reply(id, packet(10, "").flags(&[true])).question.unwrap();
    assert_eq!(proposal.text, "你");
    let style = packet(17, "").flags(&[false]).counts(&[0]).flags(&[false]);
    assert!(reply(id, style).question.is_none());
    assert!(reply(id, packet(15, "")).question.is_none());
    let mut answer = packet(12, "");
    answer.0.0.extend(ticket.to_le_bytes());
    let accepted = reply(id, answer.flags(&[true]));
    assert_eq!(accepted.patch.unwrap().text, "你");
    assert_eq!(text(id), "a你");
    assert!(accepted.undo);
    reply(id, packet(13, ""));
    assert_eq!(text(id), "a");
    assert!(free(id));
}

#[test]
fn a_native_layout_and_a_numbered_layout_return_the_same_drop_and_filter_ranges_without_editing() {
    for numbered in [false, true] {
        let id = if numbered {
            let id = open(0, &[]).id;
            released(id, &with_numbers(0..0, "abCDefgh", true, 1));
            id
        } else {
            opened("abCDefgh", 160.)
        };
        let query = |packet: Packet| {
            let bytes = read(lay(id, &packet.0.0));
            let mut input = Input(&bytes);
            let range = input.range().unwrap();
            assert!(input.0.is_empty());
            assert_eq!(text(id), "abCDefgh");
            range
        };
        for (target, moving, expected) in [
            (1, true, 1..3),
            (2, true, 2..4),
            (4, true, 2..4),
            (7, true, 5..7),
            (7, false, 7..9),
        ] {
            let drop = Packet(Output(with_numbers(2..4, "", false, 26)))
                .counts(&[target])
                .flags(&[moving]);
            assert_eq!(query(drop), expected);
        }
        let inside = Packet(Output(with_numbers(2..4, "", false, 26)))
            .counts(&[3])
            .flags(&[true]);
        assert_ne!(lay(id, &inside.0.0).state, DONE);
        for (start, length, expected) in [
            (1i64, 2i64, 1..3),
            (-1, 4, 0..4),
            (6, -1, 6..6),
            (i64::MAX, 0, 8..8),
            (6, i64::MAX, 6..8),
        ] {
            let mut filtered = packet(31, "").flags(&[false]);
            filtered.0.0.extend(start.to_le_bytes());
            filtered.0.0.extend(length.to_le_bytes());
            assert_eq!(query(filtered), expected);
        }
        assert!(free(id));
    }
}

#[test]
fn a_picture_keeps_the_old_letters_while_marked_text_and_history_follow_the_editor() {
    let frozen = open(0, &[]).id;
    released(frozen, &with_numbers(0..0, "a", true, 1));
    reply(frozen, packet(9, "b").flags(&[false, false]));
    reply(
        frozen,
        packet(8, "ni")
            .flags(&[false])
            .counts(&[2, 2])
            .flags(&[false]),
    );
    let live = open(frozen, &[]).id;
    assert_eq!(text(frozen), "abni");
    assert_eq!(text(live), "abni");
    let committed = reply(live, packet(9, "你").flags(&[false, false]));
    assert_eq!(committed.marked, Some(2..3));
    reply(live, packet(10, "").flags(&[false]));
    assert_eq!(text(live), "ab你");
    reply(live, packet(13, ""));
    assert_eq!(text(live), "ab");
    reply(live, packet(13, ""));
    assert_eq!(text(live), "a");
    assert_eq!(text(frozen), "abni");
    assert!(free(frozen) && free(live));
}
