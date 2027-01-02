#![forbid(unsafe_code)]

mod player;
#[path = "../recording/mod.rs"]
mod recording;
mod rows;
mod sheet;

use std::mem;

use loom_motion::{Point as Spot, Rect};
use loom_runtime::{layout::box_model::Size, page::Surface};
use loom_tools::Value;
use player::{Player, Style};
use recording::{Event, State, compile, number, quoted, replay, unexpected};

fn perform(player: &mut Player, event: &Event) {
    let text = |name| event.text(name).unwrap();
    let place = || Spot {
        x: event.number("x").unwrap(),
        y: event.number("y").unwrap(),
    };
    match event.kind.as_str() {
        "wait" => (),
        "menu" => {
            player.page.set("kind", event.value("rows").unwrap());
            player.style = Style::named(text("style"));
        }
        "move" => player.move_to(place()),
        "drag" => player.drag_to(place()),
        "down" => {
            player.move_to(place());
            player.press();
        }
        "up" => {
            player.pointer = place();
            player.release();
        }
        "secondary" => {
            player.move_to(place());
            player.secondary();
        }
        "scroll" => {
            player.pointer = place();
            player.wheel(-event.number("dy").unwrap());
        }
        "key" => player.key(text("key"), |name| event.has("modifiers", name)),
        "type" => loom_strings::characters(text("text")).for_each(|letter| player.letter(letter)),
        "focus" => player.focus_on(text("id")),
        "update" | "loaded" => {
            let handler = if event.kind == "update" {
                "renew"
            } else {
                "bring"
            };
            player.page.tell(handler, event.value("rows").unwrap());
            player.hear();
        }
        kind => panic!("an unknown kind of event: {kind}"),
    }
}

fn state(player: &mut Player) -> State {
    player.page.settle();
    let mut state = State {
        happened: mem::take(&mut player.happened),
        ..State::default()
    };
    let mut add = |key: String, value: String| state.values.push((key, value));
    if let Some(field) = player.focused() {
        add("focus".into(), quoted(&field));
    }
    let note = player.page.state("note").text();
    if !note.is_empty() {
        add("note".into(), quoted(&note));
    }
    if player.page.offset("list") != 0. {
        add("list".into(), number(player.page.offset("list")));
    }
    for (k, level) in player.levels.iter_mut().enumerate() {
        level.page.settle();
        let panel = level.panel();
        add(format!("menu.{k}"), written(panel));
        let lit = level.page.lit();
        if !lit.is_empty() {
            add(format!("menu.{k}.lit"), lit.join(" "));
        }
        for row in 0..level.rows.len() {
            let id = if level.rows[row].is_separator() {
                format!("line.{row}")
            } else {
                format!("menu.{row}")
            };
            let frame = level
                .page
                .frame(&id)
                .map(|frame| frame.moved(panel.min_x(), panel.min_y()));
            if let Some(frame) = frame.and_then(|frame| shared(frame, panel)) {
                add(format!("menu.{k}.row.{row}"), written(frame));
            }
        }
    }
    state
}

fn shared(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.min_x().max(b.min_x()), a.min_y().max(b.min_y()));
    let (width, height) = (a.max_x().min(b.max_x()) - x, a.max_y().min(b.max_y()) - y);
    (width > 0. && height > 0.).then(|| Rect::new(x, y, width, height))
}

fn written(r: Rect) -> String {
    [r.min_x(), r.min_y(), r.width(), r.height()]
        .map(number)
        .join(" ")
}

fn open(event: &Event) -> Player {
    let [page, rows] = ["loom", "menu"].map(|part| compile(event.list(part)));
    let [width, height] = ["width", "height"].map(|side| event.number(side).unwrap());
    let surface = Surface {
        viewport: Size { width, height },
        right_to_left: event.value("rightToLeft") == Some(&Value::Bool(true)),
        now: event.at,
        ..Surface::default()
    };
    Player::open(&page, rows, surface)
}

#[test]
fn a_menu_press_does_not_pick_the_item_that_took_its_place() {
    use loom_runtime::controls::{Point, batch::Input};
    use loom_tools::{
        json,
        runner::menus::{self, Menu},
    };

    let chrome = menus::chrome().unwrap();
    let press = |initial, update| {
        let initial = json::parse(initial).unwrap();
        let menu = Menu::read(initial.as_list().unwrap(), &|_| false);
        let surface = Surface {
            viewport: Size { width: 240., height: 140. },
            ..Surface::default()
        };
        let mut screen = sheet::Screen::open(&chrome, surface);
        screen.set("items", &menu.shown(0));
        let frame = screen.frame("menu.0").unwrap();
        let point = Point { x: frame.mid_x(), y: frame.mid_y() };
        screen.input(Input::ClickPress { point, clicks: 1 });
        let update = json::parse(update).unwrap();
        let next = menu.updated(update.as_list().unwrap(), &|_| false);
        screen.set("items", &next.shown(0));
        for _ in 0..2 {
            screen.input(Input::Release { point, window_local: None, cancelled: false });
        }
        screen.calls
    };
    let mute = r#"[{"title":"Mute","id":"mute"}]"#;
    assert_eq!(
        press(mute, r#"[{"title":"Mute","id":"mute","checked":true}]"#),
        [("menuPick".to_owned(), vec![Value::Int(0)])]
    );
    for update in [
        r#"[{"title":"Delete","id":"delete"}]"#,
        r#"[{"title":"Mute","id":"another"}]"#,
        r#"[{"title":"Pin","id":"pin"},{"title":"Mute","id":"mute"}]"#,
        "[]",
    ] {
        assert!(press(mute, update).is_empty(), "{update}");
    }
    assert!(press(r#"["Mute"]"#, r#"["Delete"]"#).is_empty());
    let strip = r#"[{"strip":[{"id":1}]}]"#;
    assert_eq!(press(strip, strip), [("tile".to_owned(), vec![Value::Int(1)])]);
    assert!(press(strip, r#"[{"strip":[{"id":2}]}]"#).is_empty());
}

#[test]
fn menus_follow_the_recording() {
    let mut player = None;
    let result = replay("menus", |event| {
        if event.kind == "open" {
            player = Some(open(event));
        }
        let player = player.as_mut().unwrap();
        if event.kind != "open" {
            player.wait(event.at);
            perform(player, event);
            player.wait(event.at);
        }
        state(player)
    });
    println!("{} sequences, {} states", result.sequences, result.states);
    let unexpected = unexpected("menus", &result.differences, include_str!("known.txt"));
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n\n"));
}
