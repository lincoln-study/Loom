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
    assert_eq!(r.flag(), Some(false));
    assert_eq!(r.count(), Some(0));
    let patch = r.some(patch).unwrap();
    assert_eq!(r.flag(), Some(false));
    let question = r
        .some(|i| Some((u64::from_le_bytes(i.take()?), self::patch(i)?)))
        .unwrap();
    if matches!(packet.0.0[0], 27..=30) {
        assert_eq!(r.take(), Some([1]))
    }
    r.end(Reply {
        selection,
        marked,
        lines,
        undo,
        redo,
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
    let marked = reply(id, packet(8, "にほん").flags(&[false]).counts(&[1, 3]));
    assert_eq!(marked.selection, (2, 4));
    assert_eq!(marked.marked, Some(1..4));
    assert_eq!(marked.lines, [(1..2, false), (2..4, true)]);
    assert!(!marked.undo && !marked.redo);
    assert_eq!(text(id), "aにほん");
    let commit = reply(id, packet(9, "日本").flags(&[false, true]));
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
    let mark = packet(8, "한").flags(&[false]).counts(&[1, 1]).0.0;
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
    let mut event = packet(27, "").counts(&[code]);
    event.0.0.push(0);
    event
        .counts(&[0])
        .flags(&[false])
        .numbers(&[100.])
        .flags(&[false, false, false])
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
