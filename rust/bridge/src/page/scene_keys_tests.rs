use super::{
    pointer_tests::Pointer,
    scene_keys::{command, named},
};
use loom_render::scene_pictures::ScenePictures;
use loom_runtime::{
    controls::held_keys::REPEAT,
    session::{Event, Input},
};

struct Game(Pointer, ScenePictures);

impl Game {
    fn open(hero: &str, handler: &str) -> Self {
        let mut view = Pointer::open(&format!(
            r#"
import p2d
import g3d
state flat = ""
state deep = ""
on check() {{ flat = join(p2d.keys(), " "); deep = join(g3d.keys(), " ") }}
{handler}
VStack {{
    Physics(gravity: [0, 900]) {{
        Rect().frame(width: 10, height: 10).body(.platformer, keys: {hero}).id("hero")
    }}.frame(width: 100, height: 100)
    Scene3D(shadows: false) {{ Mesh(.box) }}.frame(width: 64, height: 64)
}}
"#
        ));
        view.send(&[]);
        let mut scenes = ScenePictures::default();
        scenes.prepare_frame(&view.page.snapshot().unwrap(), 1., true).unwrap();
        Self(view, scenes)
    }

    fn ask(&mut self, args: &[Input<'_>]) -> Vec<u8> {
        named(self.0.page.snapshot().unwrap(), args).unwrap()
    }

    fn show(&mut self, shown: bool) {
        self.0.set(0, Input::Bool(shown));
        self.1
            .prepare_frame(&self.0.page.snapshot().unwrap(), 1., true)
            .unwrap();
    }

    fn hear(&mut self, key: &str) {
        let event = Event::Handler("key", &[Input::Text(key), Input::Bool(true)]);
        let surface = self.0.surface;
        self.0
            .page
            .step(&[event], &[], surface, &mut super::pointer_tests::Host)
            .unwrap();
    }

    fn press(&self, mac: bool, (code, key): (i64, &str), again: bool) -> &'static str {
        use Input::{Bool, Int, Text};
        let page = self.0.page.snapshot().unwrap();
        let answer = if mac {
            command(
                page,
                "g3d.keys",
                &[Int(code), Text(key), Bool(again), Bool(true)],
            )
            .unwrap()
        } else {
            let flags = if again { REPEAT.into() } else { 0 };
            named(page, &[Text(key), Int(flags)]).unwrap_or_default()
        };
        match (mac, &answer[..]) {
            (true, [2]) | (false, [1, _]) => "taken",
            (true, [1]) if !again => "offered to the page",
            (false, [0, 1]) => "offered to the page",
            _ => "left to the app",
        }
    }

    fn pass(&self, mac: bool, (code, key): (i64, &str)) {
        use Input::{Bool, Int, Text};
        let page = self.0.page.snapshot().unwrap();
        if mac {
            command(page, "g3d.keys", &[Int(code), Bool(false)]).unwrap();
        } else {
            named(page, &[Text(key), Bool(false)]).unwrap();
        }
    }

    fn held(&mut self) -> [String; 2] {
        let surface = self.0.surface;
        self.0.page.step(&[Event::Handler("check", &[])], &[], surface, &mut super::pointer_tests::Host).unwrap();
        self.1.prepare_frame(&self.0.page.snapshot().unwrap(), 1., true).unwrap();
        let state = self.0.state();
        [state[0].clone(), state[1].clone()]
    }
}

#[test]
fn a_key_that_the_2d_game_leaves_reaches_the_3d_scene() {
    use Input::{Bool, Int, Text};
    let mut game = Game::open("false", "");
    assert!(game.ask(&[Text("right"), Int(0)]).is_empty());
    assert_eq!(game.held(), ["right", "right"]);
    game.ask(&[Text("right")]);
    assert_eq!(game.held(), ["", ""]);

    let mut game = Game::open("true", "");
    assert_eq!(game.ask(&[Text("right"), Int(0)]), [1, 0]);
    assert_eq!(game.held(), ["right", ""]);

    let mut game = Game::open("false", "on key(name) { }");
    for name in ["up", "right"] {
        assert_eq!(game.ask(&[Text(name), Int(0)]), [0, 1]);
    }
    assert_eq!(game.held(), ["right up", ""]);
    game.ask(&[Text("right"), Bool(false)]);
    assert_eq!(game.held(), ["right up", "right"]);
    assert_eq!(game.ask(&[Text("right")]), [0]);
    assert_eq!(game.held(), ["up", ""]);
}

#[test]
fn every_system_leaves_the_keys_to_the_app_while_no_scene_is_on_screen() {
    let (a, escape, other) = ((0, "a"), (53, "escape"), (1, "s"));
    for scene in [
        "if shown { SCENE.frame(height: 120) }",
        "SCENE.frame(height: 120).hidden(!shown)",
    ] {
        for mac in [false, true] {
            let source = r#"
state shown = false
state keys = ""
on key(name, down) { keys = keys + "[" + name + "]" }
VStack {
    Text("terminal")
    SHOWN
}
"#
            .replace("SHOWN", scene)
            .replace("SCENE", "Scene3D(camera: .ortho(size: 8)) { Mesh(.box) }");
            let mut game = Game(Pointer::open(&source), ScenePictures::default());
            game.show(false);
            assert_eq!(
                game.press(mac, a, false),
                "left to the app",
                "{mac} {scene}"
            );
            game.show(true);
            assert_eq!(
                game.press(mac, a, false),
                "offered to the page",
                "{mac} {scene}"
            );
            game.hear("a");
            assert_eq!(game.0.state()[1], "[a]");
            assert_eq!(game.press(mac, a, true), "taken", "{mac} {scene}");
            assert_eq!(
                game.press(mac, escape, false),
                "offered to the page",
                "{mac} {scene}"
            );
            game.hear("escape");
            assert_eq!(game.0.state()[1], "[a][escape]");
            game.pass(mac, escape);
            assert_eq!(
                game.press(mac, escape, true),
                "left to the app",
                "{mac} {scene}"
            );
            game.show(false);
            assert_eq!(
                game.press(mac, other, false),
                "left to the app",
                "{mac} {scene}"
            );
        }
    }
}

#[test]
fn a_hidden_world_answers_queries_but_only_a_visible_world_gets_new_presses() {
    let source = r#"
import g3d
state shown = false
state place = 0
on key(name, down) { }
on query() { place = g3d.position("box")[0] }
VStack {
    Spinner()
    Scene3D(gravity: [0, 0, 0]) {
        Mesh(.box).position([1, 2, 3]).body3d(.custom, mass: 2).id("box")
    }.frame(width: 60, height: 40).hidden(!shown)
}
"#;
    for mac in [false, true] {
        let mut game = Game(Pointer::open(source), ScenePictures::default());
        let key = (0, "a");
        for shown in [false, true, false, true] {
            game.show(shown);
            let surface = game.0.surface;
            game.0
                .page
                .step(
                    &[Event::Handler("query", &[])],
                    &[],
                    surface,
                    &mut super::pointer_tests::Host,
                )
                .unwrap();
            assert_eq!(game.0.state()[1], "1");
            assert!(game.0.page.snapshot().unwrap().display.drawing().is_some());
            let answer = game.press(mac, key, false);
            assert_eq!(
                answer,
                if shown {
                    "offered to the page"
                } else {
                    "left to the app"
                }
            );
            let page = game.0.page.snapshot().unwrap();
            assert_eq!(
                page.session.scene_keys().unwrap()[1].names().contains("a"),
                shown
            );
            if mac {
                command(page, "g3d.keys", &[Input::Int(0)]).unwrap();
            } else {
                named(page, &[Input::Text("a")]).unwrap();
            }
            assert!(
                game.0
                    .page
                    .snapshot()
                    .unwrap()
                    .session
                    .scene_keys()
                    .unwrap()[1]
                    .names()
                    .is_empty()
            );
        }
    }
}

#[test]
fn a_removed_scene_leaves_new_presses_alone_even_while_an_owner_keeps_it_alive() {
    let source = r#"
state shown = false
on key(name, down) { }
VStack {
    Spinner()
    if shown { Scene3D(shadows: false) { Mesh(.box) }.frame(height: 80).id("world") }
}
"#;
    for restart in [false, true] {
        let mut game = Game(Pointer::open(source), ScenePictures::default());
        game.show(true);
        let at = game.0.named("world") as usize;
        let page = game.0.page.snapshot().unwrap();
        let id = page.session.instances()[at].identity.0;
        let kept = page.session.mounted_scene(id).unwrap();
        if restart {
            game.1 = ScenePictures::default();
        }
        game.show(false);
        assert!(game.0.page.named_instance("world").is_none());
        for mac in [false, true] {
            assert_eq!(game.press(mac, (0, "a"), false), "left to the app");
        }
        let page = game.0.page.snapshot().unwrap();
        assert!(page.session.mounted_scene(id).is_none());
        assert!(!page.session.has_visible_scene());
        assert!(page.session.scene_keys().unwrap()[1].names().is_empty());
        drop(kept);
        game.show(true);
        assert_eq!(game.press(false, (0, "a"), false), "offered to the page");
    }
}

#[test]
fn keys_released_on_a_flat_page_stay_up_when_the_scene_returns() {
    let source = r#"
import g3d
state shown = false
state held = ""
on key(name, down) { }
on query() { held = join(g3d.keys(), " ") }
VStack {
    Text("terminal")
    Scene3D(shadows: false) { Mesh(.box) }.frame(height: 80).hidden(!shown)
}
"#;
    let mut game = Game(Pointer::open(source), ScenePictures::default());
    let keys = |game: &mut Game| {
        let surface = game.0.surface;
        game.0
            .page
            .step(
                &[Event::Handler("query", &[])],
                &[],
                surface,
                &mut super::pointer_tests::Host,
            )
            .unwrap();
        game.0.state()[1].clone()
    };
    let (a, s) = ((0, "a"), (1, "s"));
    game.show(true);
    for key in [a, s] {
        assert_eq!(game.press(false, key, false), "offered to the page");
    }
    game.show(false);
    assert!(game.0.page.snapshot().unwrap().display.drawing().is_none());
    assert_eq!(
        game.ask(&[Input::Text("a")]),
        b"\x01\x03\0\0\0key\x02\0\0\0\x05\x01\0\0\0a\x01"
    );
    assert_eq!(game.ask(&[Input::Text("a")]), [0]);
    game.show(true);
    assert_eq!(keys(&mut game), "s");
    assert_eq!(game.press(false, a, true), "left to the app");
    assert_eq!(game.press(false, s, true), "taken");
    game.show(false);
    assert!(game.0.page.snapshot().unwrap().display.drawing().is_none());
    assert_eq!(
        game.ask(&[Input::Null]),
        b"\x01\x03\0\0\0key\x02\0\0\0\x05\x01\0\0\0s\x01"
    );
    assert_eq!(game.ask(&[Input::Null]), [0]);
    game.show(true);
    assert_eq!(keys(&mut game), "");
    for key in [a, s] {
        assert_eq!(game.press(false, key, true), "left to the app");
        assert_eq!(game.press(false, key, false), "offered to the page");
    }
}

#[test]
fn retrying_a_restarted_renderer_unmounts_the_removed_scene() {
    use loom_render::{
        list::Error,
        scene_pictures::{FillPicture, ShownTexture},
    };

    let source = r##"
state shown = false
on key(name, down) { }
VStack {
    Rect().fill("#ffffff").frame(width: 8, height: 8).id("art")
    MetalView("paint", textures: [["element": "art"]]).frame(width: 8, height: 8)
    if shown { Scene3D(shadows: false) { Mesh(.box) }.frame(height: 80).id("world") }
}
shader paint """
LOOM_FILL(paint) { return half4(inputs.sample0(position / u.size)); }
"""
"##;
    let mut game = Game(Pointer::open(source), ScenePictures::default());
    game.show(true);
    let at = game.0.named("world") as usize;
    let page = game.0.page.snapshot().unwrap();
    let id = page.session.instances()[at].identity.0;
    let kept = page.session.mounted_scene(id).unwrap();
    game.0.set(0, Input::Bool(false));
    game.1 = ScenePictures::default();
    let page = game.0.page.snapshot().unwrap();
    let mut attempts = 0;
    let mut prepare = || {
        game.1.prepare_with_sprites(
            &page,
            1.,
            true,
            |_, _| Ok(None),
            |_| None,
            |texture| {
                assert_eq!(texture.id, "art");
                attempts += 1;
                if attempts == 1 {
                    return Err(Error::Resource);
                }
                Ok(Some(ShownTexture {
                    picture: Some(FillPicture::new(1, 1, &[255; 4], false).unwrap()),
                    ..Default::default()
                }))
            },
        )
    };
    assert!(matches!(prepare(), Err(Error::Resource)));
    assert!(prepare().unwrap());
    assert_eq!(attempts, 2);
    assert!(page.session.mounted_scene(id).is_none());
    assert!(!page.session.has_visible_scene());
    for mac in [false, true] {
        assert_eq!(game.press(mac, (0, "a"), false), "left to the app");
    }
    drop(kept);
}
