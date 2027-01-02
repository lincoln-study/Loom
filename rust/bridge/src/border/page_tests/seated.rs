use super::{key_entry::{FRAMES, Page}, *};
use loom_runtime::session::Input;
use std::cell::RefCell;

thread_local! { static TOLD: RefCell<Vec<(u64, Vec<u8>)>> = RefCell::default(); }

extern "C" fn hear(host: u64, kind: u32, request: u64, length: usize) {
    if kind == 32 {
        let mut bytes = vec![0; length];
        assert!(loom_bridge_read(request, bytes.as_mut_ptr(), length));
        TOLD.with_borrow_mut(|told| told.push((host, bytes)));
    }
}

const COUNTS: &str = "state count = 0\non add { count = count + 1; emit(\"counted\", count) }\nRect().fillWidth().fillHeight()";

fn add(page: &Page) {
    let event = [Input::Int(crate::commands::HANDLE), Input::Text("add"), Input::List(&[])];
    assert!(crate::command_page(page.0, &[Input::Text("send"), Input::Double(0.1), Input::List(&event), Input::Bool(false)]).is_some());
}

#[test]
fn a_host_hears_only_what_the_window_did_to_its_page() {
    let page = Page::measured(COUNTS, FRAMES, hear, &[]);
    TOLD.take();
    add(&page);
    crate::tell_page_host(page.0);
    assert!(TOLD.take().is_empty(), "a page without a window of its own answers only its caller");
    assert_eq!(crate::seat_page(page.0), Some(vec!["count".to_owned()]));
    assert_eq!(crate::seat_page(page.0), None, "a page stands in one window");
    page.set(0, int(2));
    crate::tell_page_host(page.0);
    assert!(TOLD.take().is_empty(), "the host has the answer to its own command");
    add(&page);
    assert!(TOLD.with_borrow(Vec::is_empty), "nothing is told while the page is at work");
    crate::tell_page_host(page.0);
    let told = TOLD.take();
    assert_eq!(told.len(), 1);
    let (host, outcome) = &told[0];
    assert_eq!(*host, 1);
    assert_eq!(outcome[12..20], [1, 0, 0, 0, 0, 0, 0, 0], "one changed slot, the first");
    assert!(outcome.windows(7).any(|part| part == b"counted"));
    crate::tell_page_host(page.0);
    assert!(TOLD.take().is_empty(), "an outcome is told once");
    crate::unseat_page(page.0);
    add(&page);
    crate::tell_page_host(page.0);
    assert!(TOLD.take().is_empty());
    assert!(crate::seat_page(page.0).is_some());
}

#[test]
fn the_window_leaves_the_fields_of_its_host_without_a_ground() {
    use loom_runtime::{display::{Op, Step}, layout::tree::Kind};
    const HOSTS_FIELDS: i64 = 128;
    let page = Page::measured("VStack { TextField(\"Server\").frame(width: 200, height: 30) }", FRAMES | HOSTS_FIELDS, hear, &[]);
    let grounds = || crate::with_page_snapshot(page.0, |shown| {
        let at = shown.session.instances().iter().position(|item| item.kind == Kind::TextField as u8).unwrap();
        let element = shown.layout.element(at).unwrap();
        shown.display.drawing().unwrap().commands.iter().filter(|command| command.element == element).filter_map(|command| match command.step {
            Step::Fill { color, .. } | Step::Content(Op::Fill { color, .. } | Op::Corners { color, .. }) => Some(color),
            _ => None,
        }).filter(|color| color[3] > 0.).count()
    }).unwrap();
    assert_eq!(grounds(), 0, "the host hosts its fields");
    assert!(crate::seat_page(page.0).is_some());
    let view = crate::View {
        size: [300., 480.], scale: 1., now: 0.2, is_dark: false, is_right_to_left: false, is_fixture: false, is_capturing: false,
        is_active: true, is_key: true, reduces_transparency: false, blurs: true, is_spoken: false, reduces_motion: false, forbids_selection: false,
    };
    assert!(view.with(|settings| crate::command_page(page.0, &[Input::Text("render"), settings, Input::List(&[])])).is_some());
    assert_eq!(grounds(), 0, "after the window drew the page");
    let place = [Input::Double(250.), Input::Double(450.), Input::Int(0), Input::Bool(true)];
    let told = [Input::Int(crate::commands::control::OVERHEARD), Input::Bool(false)];
    assert!(view.with(|settings| crate::input_page(page.0, &[settings, Input::List(&[]), Input::List(&place), Input::List(&[Input::List(&told)])])).is_some());
    assert!(view.with(|settings| crate::command_page(page.0, &[Input::Text("render"), settings, Input::List(&[])])).is_some());
    assert_eq!(grounds(), 0, "after the window gave the page its input");
}
