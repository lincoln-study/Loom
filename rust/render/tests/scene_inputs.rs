#![forbid(unsafe_code)]
use loom_compiler::{Options, libraries::Libraries};
use loom_render::scene_pictures::{FillPicture, ScenePictures, ShownTexture};
use loom_runtime::{
    layout::{
        box_model::Size,
        engine::TextAnswer,
        page::{TextHost, TextItem},
    },
    model::{SlotId, Trust},
    page::{Page, Surface},
    session::{Event, Input},
};
use std::sync::Arc;

struct Room;
impl loom_runtime::access::AccessHost for Room {}
impl TextHost for Room {
    fn text(&mut self, _: TextItem<'_>, _: f64) -> TextAnswer {
        TextAnswer { size: Size::default(), reusable: true }
    }
    fn image(&mut self, _: &str) -> Size {
        Size::default()
    }
}

const SHADERS: &str = r#"
shader channels """
LOOM_MATERIAL(channels) {
    half4 a = inputs.sample0(float2(0.375 + u.args[0].x, 0.5));
    half4 b = inputs.sample1(float2(0.625, 0.75));
    return half4(a.r, a.g + b.r, a.b, 1);
}
"""
shader scaled """
LOOM_MATERIAL(scaled) { return half4(u.scale / 4, 0, 0, 1); }
"""
shader placed """
LOOM_MATERIAL(placed) { return half4(inputs.sample0(surface.local.xy + 0.5).rgb, 1); }
"""
shader probed """
LOOM_MATERIAL(probed) {
    float2 uv = u.args[0].xy;
    half4 c = inputs.sample0(uv);
    if (u.args[0].z >= 0) { c = inputs.sample0(uv, u.args[0].z); }
    if (u.args[0].w > 0) { c = inputs.sample1(uv); }
    return half4(c.r, c.b, c.a, 1);
}
"""
shader far """
LOOM_MATERIAL(far) { half4 c = inputs.sample0(float2(-3.4e38, 0)); return half4(c.r, c.b, c.a, 1); }
"""
shader lost """
LOOM_MATERIAL(lost) { half4 c = inputs.sample0(float2(sqrt(-1.0), 0)); return half4(c.r, c.b, c.a, 1); }
"""
shader heavy """
LOOM_MATERIAL(heavy) {
    float sum = 0;
    for (int i = 0; i < 400; i++) { sum += sin(surface.local.x * float(i)); }
    return half4(inputs.sample0(float2(0.5, 0.5)).rgb + half3(half(sum) * 0.000001h), 1);
}
"""
"#;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];

fn picture(colors: &[[u8; 4]], is_reduced: bool) -> Option<FillPicture> {
    Some(FillPicture::new(colors.len(), 1, &colors.concat(), is_reduced).unwrap())
}

struct Stage {
    page: Page<'static>,
    surface: Surface,
    pictures: ScenePictures,
    asset: Option<FillPicture>,
    view: Option<FillPicture>,
    asked: Vec<(String, Option<[f64; 2]>, bool)>,
    is_awaited: bool,
    side: usize,
    pixels: Arc<[u8]>,
}

impl Stage {
    fn new(nodes: &str) -> Self {
        Self::open(nodes, "true", 64., Trust::App)
    }

    fn open(nodes: &str, options: &str, side: f64, trust: Trust) -> Self {
        let source = format!(
            "state effect = false state custom = false state shows = true {SHADERS}
            Scene3D(camera: .ortho(size: 4, position: [0, 0, 10], target: [0, 0, 0]), shadows: false, paused: {options}) {{
                {nodes}
            }}.ascii(effect, cell: [8, 8], ramp: \"#\").frame(width: {side}, height: {side})"
        );
        let trusts = match trust {
            Trust::App => loom_compiler::Trust::App,
            Trust::User => loom_compiler::Trust::User,
            Trust::Untrusted => loom_compiler::Trust::Untrusted,
        };
        let libraries = Libraries::standard();
        let options = Options {
            trust: trusts,
            prelude: None,
            libraries: &libraries,
            resolver: None,
            source_id: None,
            lints: false,
            pixels: false,
        };
        let bytes = loom_compiler::compile(&source, &options).unwrap().document.encoded().unwrap();
        let surface = Surface { viewport: Size { width: side, height: side }, ..Surface::default() };
        let mut pictures = ScenePictures::default();
        pictures.glyph_mask = Some(|_, [width, height], _| Some(vec![255; width * height]));
        Self {
            page: Page::open_bytes(bytes.leak(), trust, &[], &[], surface, &mut Room).unwrap(),
            surface,
            pictures,
            asset: None,
            view: None,
            asked: Vec::new(),
            is_awaited: false,
            side: 0,
            pixels: Arc::from([]),
        }
    }

    fn set(&mut self, slot: u32, value: bool) {
        self.page.step(&[Event::Set(SlotId(slot), Input::Bool(value))], &[], self.surface, &mut Room).unwrap();
    }

    fn draw(&mut self) -> bool {
        self.draw_at(1.)
    }

    fn draw_at(&mut self, scale: f64) -> bool {
        self.asked.clear();
        self.pictures.await_sprite();
        let snap = self.page.snapshot().unwrap();
        self.pictures
            .prepare_with_sprites(&snap, scale, true, |_, _| Ok(None), |_| None, |texture| {
                self.asked.push((texture.id.to_owned(), texture.asset, texture.is_reduced));
                let picture = if texture.asset.is_some() { &self.asset } else { &self.view };
                Ok(Some(ShownTexture { picture: picture.clone(), is_awaited: self.is_awaited, ..Default::default() }))
            })
            .unwrap();
        let image = self.pictures.images().first().unwrap();
        assert_eq!(image.width, image.height);
        self.side = image.width;
        let is_new = !Arc::ptr_eq(&self.pixels, &image.pixels);
        self.pixels = image.pixels.clone();
        is_new
    }

    fn pixel(&self, x: usize) -> [u8; 4] {
        self.pixels.as_chunks::<4>().0[self.side / 2 * self.side + x]
    }

    fn middle(&self) -> [u8; 4] {
        self.pixel(self.side / 2)
    }
}

fn asset(name: &str, is_reduced: bool) -> (String, Option<[f64; 2]>, bool) {
    (name.to_owned(), Some([0.; 2]), is_reduced)
}

const PAIR: &str = r#"Mesh(.box).material(.shader("channels", textures: [
    ["asset": "pair"], ["values": [1], "width": 1, "height": 1]
]))"#;

#[test]
fn values_are_read_exactly_and_noise_by_its_seed() {
    let mut stage = Stage::new(
        r#"Mesh(.box).material(.shader("channels", textures: [
            ["values": [0.25, 1], "width": 2, "height": 1], ["noise": 7, "width": 4, "height": 2]
        ]))"#,
    );
    assert!(stage.draw());
    assert_eq!(stage.middle(), [64, 92, 0, 255]);
    assert!(!stage.draw());
    assert!(stage.asked.is_empty());
    let mut large = Stage::new(
        r#"Mesh(.box).material(.shader("channels", textures: [["noise": 7, "width": 1024, "height": 1024, "filter": "nearest"]]))"#,
    );
    assert!(large.draw());
    assert_eq!(large.middle(), [163, 0, 0, 255]);
}

#[test]
fn voxels_read_their_pictures_too() {
    let mut stage = Stage::new(
        r##"Voxels(palette: ["w": "#ffffff"], size: [1, 1, 1], data: "w", scale: 1).position([0, -0.5, 0])
            .material(.shader("channels", textures: [["asset": "pair"]]))"##,
    );
    stage.asset = picture(&[BLUE], false);
    assert!(stage.draw());
    assert_eq!((stage.middle(), &stage.asked), (BLUE, &vec![asset("pair", false)]));
}

#[test]
fn meshes_of_one_shader_keep_their_own_filters_and_slots() {
    let mut stage = Stage::new(
        r#"Mesh(.box).position([-1, 0, 0]).material(.shader("channels", textures: [
            ["asset": "pair", "filter": "nearest"], ["values": [1], "width": 1, "height": 1]
        ]))
        Mesh(.box).position([1, 0, 0]).material(.shader("channels", textures: [["asset": "pair"]]))"#,
    );
    stage.asset = picture(&[RED, BLUE], false);
    assert!(stage.draw());
    assert_eq!((stage.pixel(16), stage.pixel(48)), ([255, 255, 0, 255], [191, 0, 64, 255]));
    assert_eq!(stage.asked, [asset("pair", false)]);
}

#[test]
fn a_material_knows_the_scale_of_its_picture() {
    let mut stage = Stage::new(r#"Mesh(.box).material(.shader("scaled"))"#);
    for (scale, side, red) in [(1., 64, 64), (2., 128, 128)] {
        assert!(stage.draw_at(scale));
        assert_eq!((stage.side, stage.middle()[0]), (side, red));
    }
}

#[test]
fn a_view_of_the_page_is_read_and_followed() {
    let mut stage = Stage::new(
        r#"Mesh(.box).material(.shader("channels", textures: [["element": "label"], ["values": [1], "width": 1, "height": 1]]))"#,
    );
    let steps = [(None, GREEN), (Some(RED), [255, 255, 0, 255]), (Some(BLUE), [0, 255, 255, 255]), (None, GREEN)];
    for (color, shown) in steps {
        stage.view = color.and_then(|color| picture(&[color], false));
        assert!(stage.draw());
        assert_eq!((stage.middle(), &stage.asked), (shown, &vec![("label".to_owned(), None, false)]));
        assert!(!stage.draw());
    }
}

#[test]
fn a_paused_scene_follows_the_picture_of_the_app_and_lets_it_go() {
    let mut stage = Stage::new(PAIR);
    stage.is_awaited = true;
    assert!(stage.draw());
    assert_eq!((stage.middle(), stage.pictures.awaits()), (GREEN, true));
    stage.is_awaited = false;
    for (color, shown) in [(Some(RED), [255, 255, 0, 255]), (Some(BLUE), [0, 255, 255, 255]), (None, GREEN)] {
        stage.asset = color.and_then(|color| picture(&[color], false));
        assert!(stage.draw());
        assert_eq!((stage.middle(), stage.pictures.awaits()), (shown, false));
        assert!(!stage.draw());
    }
}

#[test]
fn letters_ask_for_no_picture_until_the_scene_is_drawn_again() {
    let mut stage = Stage::new(PAIR);
    stage.asset = picture(&[RED], false);
    assert!(stage.draw());
    assert_eq!(stage.middle(), [255, 255, 0, 255]);
    stage.set(0, true);
    assert!(stage.draw());
    assert!(stage.asked.is_empty());
    stage.set(0, false);
    stage.asset = None;
    assert!(stage.draw());
    assert_eq!(stage.middle(), GREEN);
    stage.asset = picture(&[BLUE], false);
    assert!(stage.draw());
    assert_eq!((stage.middle(), &stage.asked), ([0, 255, 255, 255], &vec![asset("pair", false)]));
}

#[test]
fn a_mesh_changes_between_gloss_and_a_shader_with_one_picture() {
    let mut stage = Stage::new(
        r##"Mesh(.box).material(custom ? .shader("channels", textures: [
            ["asset": "pair", "wrap": "clamp", "filter": "trilinear"]
        ]) : .gloss("#ffffff", texture: "pair"))"##,
    );
    stage.asset = picture(&[RED], true);
    assert!(stage.draw());
    let gloss = stage.middle();
    assert!(stage.asked.is_empty());
    stage.set(1, true);
    assert!(stage.draw());
    assert_eq!((stage.middle(), &stage.asked), (RED, &vec![asset("pair", true)]));
    stage.set(1, false);
    assert!(stage.draw());
    assert_eq!(stage.middle(), gloss);
    assert!(stage.asked.is_empty());
}

#[test]
fn a_place_outside_a_picture_and_a_level_are_read_as_asked() {
    let probe = |name: &str, args: &str, texture: &str| {
        let mut stage = Stage::new(&format!(
            r#"Mesh(.box).material(.shader("{name}", args: [{args}], textures: [["asset": "pair", {texture}]]))"#
        ));
        stage.asset = picture(&[RED, BLUE], texture.contains("trilinear"));
        assert!(stage.draw());
        let [red, blue, alpha, _] = stage.middle();
        [red, blue, alpha]
    };
    let (red, blue, nothing) = ([255, 0, 255], [0, 255, 255], [0; 3]);
    for (args, texture, expected) in [
        ("[-0.25, 0.5, -1]", r#""filter": "nearest", "wrap": "clamp""#, red),
        ("[-0.25, 0.5, -1]", r#""filter": "nearest", "wrap": "repeat""#, blue),
        ("[-0.25, 0.5, -1]", r#""filter": "nearest", "wrap": "mirror""#, red),
        ("[-0.25, 0.5, -1]", r#""filter": "nearest", "wrap": "zero""#, nothing),
        ("[0, 0.5, -1]", r#""wrap": "zero""#, [128, 0, 128]),
        ("[0, 0.5, -1]", r#""wrap": "repeat""#, [128, 128, 255]),
        ("[0, 0.5, -1]", r#""filter": "trilinear""#, red),
        ("[0, 0.5, 0.5]", r#""filter": "trilinear""#, [192, 64, 255]),
        ("[0, 0.5, 30]", r#""filter": "trilinear""#, [128, 128, 255]),
        ("[0, 0.5, 30]", r#""filter": "linear""#, red),
        ("[0, 0.5, -1, 1]", r#""filter": "trilinear""#, nothing),
    ] {
        assert_eq!(probe("probed", args, texture), expected, "{args} {texture}");
    }
    assert_eq!(probe("far", "", r#""filter": "trilinear""#), red);
    assert_eq!(probe("lost", "", r#""filter": "trilinear""#), nothing);
}

#[test]
fn numbers_are_opaque_black_outside_their_edge() {
    for (args, expected) in [
        ("[-1, 0.5, -1]", [0, 0, 255, 255]),
        ("[0, 0.5, -1]", [31, 0, 255, 255]),
        ("[-1, 0.5, -1, 1]", [0, 0, 255, 255]),
        ("[0.5, 0.5, -1, 1]", [128, 0, 255, 255]),
    ] {
        let mut stage = Stage::new(&format!(
            r#"Mesh(.box).material(.shader("probed", args: [{args}], textures: [
                ["noise": 7, "width": 1, "height": 1, "wrap": "zero"], ["values": [0.5], "width": 1, "height": 1, "wrap": "zero"]
            ]))"#
        ));
        assert!(stage.draw());
        assert_eq!(stage.middle(), expected, "{args}");
    }
}

#[test]
fn a_second_mesh_starts_with_its_own_arguments() {
    let mut stage = Stage::new(
        r#"Mesh(.box).position([-1, 0, 0]).material(.shader("channels", args: [0.5], textures: [
            ["asset": "pair", "filter": "nearest"]
        ]))
        Mesh(.box).position([1, 0, 0]).material(.shader("channels", textures: [["asset": "pair", "filter": "nearest"]]))"#,
    );
    stage.asset = picture(&[RED, BLUE], false);
    assert!(stage.draw());
    assert_eq!((stage.pixel(16), stage.pixel(48)), (BLUE, RED));
}

#[test]
fn every_pixel_reads_its_own_place() {
    let mut stage = Stage::new(
        r#"Mesh(.box).scale([2, 2, 1]).material(.shader("placed", textures: [["asset": "pair", "filter": "nearest", "wrap": "clamp"]]))
        Mesh(.box).position([1.5, 0, 0]).material(.shader("placed", textures: [["values": [1], "width": 1, "height": 1]]))"#,
    );
    stage.asset = picture(&[RED, BLUE], false);
    assert!(stage.draw());
    assert_eq!([18, 24, 30].map(|x| stage.pixel(x)), [RED; 3]);
    assert_eq!([33, 38, 45].map(|x| stage.pixel(x)), [BLUE; 3]);
    assert_eq!(stage.pixel(56), RED);
    stage.asset = None;
    assert!(stage.draw());
    assert_eq!([18, 45, 56].map(|x| stage.pixel(x)), [BLACK, BLACK, RED]);
}

#[test]
fn a_reduced_picture_is_whole_until_the_shader_asks_for_a_level() {
    let mut stage = Stage::new(
        r#"Mesh(.box).material(.shader("placed", textures: [["asset": "pair", "filter": "trilinear", "wrap": "clamp"]]))"#,
    );
    stage.asset = picture(&[RED, RED, RED, BLUE].repeat(16), true);
    assert!(stage.draw());
    assert_eq!([25, 30, 33, 38].map(|x| stage.pixel(x)), [RED; 4]);
}

#[test]
fn a_list_with_an_unreadable_record_gives_nothing() {
    let mut stage = Stage::new(
        r#"Mesh(.box).material(.shader("channels", textures: [["asset": "pair"], ["asset": "pair", "wrap": custom ? "zero" : "unknown"]]))"#,
    );
    stage.asset = picture(&[RED], false);
    for (is_readable, shown) in [(false, BLACK), (true, [255, 255, 0, 255])] {
        stage.set(1, is_readable);
        assert!(stage.draw());
        assert_eq!((stage.middle(), stage.asked.len()), (shown, usize::from(is_readable)));
    }
}

#[test]
fn only_a_shown_mesh_with_a_known_shader_asks_for_its_picture() {
    let mut unknown = Stage::new(r#"Mesh(.box).material(.shader("unknown", textures: [["asset": "pair"]]))"#);
    assert!(unknown.draw());
    assert!(unknown.asked.is_empty());
    let mut linear = Stage::open(PAIR, "true, linear: true", 64., Trust::App);
    assert!(linear.draw());
    assert!(linear.asked.is_empty());
    let mut stage = Stage::new(&format!("{PAIR}.visible(shows)"));
    stage.asset = picture(&[RED], false);
    for shows in [true, false, true] {
        stage.set(2, shows);
        assert!(stage.draw());
        assert_eq!(stage.asked.len(), usize::from(shows));
        assert_eq!(stage.middle() == [255, 255, 0, 255], shows);
    }
}

#[test]
fn only_materials_of_the_app_read_pictures() {
    for trust in [Trust::User, Trust::Untrusted] {
        let mut stage = Stage::open(PAIR, "true", 64., trust);
        stage.asset = picture(&[RED], false);
        assert!(stage.draw());
        assert_eq!(stage.middle(), BLACK);
        assert!(stage.asked.is_empty());
    }
}

#[test]
fn a_moving_scene_with_a_picture_is_drawn_with_its_page() {
    for (texture, is_alone) in [(r#"["noise": 7, "width": 4, "height": 2]"#, true), (r#"["asset": "pair"]"#, false)] {
        let mesh = format!(r#"Mesh(.box).spin([0, 90, 0]).material(.shader("channels", textures: [{texture}]))"#);
        let mut stage = Stage::open(&mesh, "false", 64., Trust::App);
        assert!(stage.draw());
        let snap = stage.page.snapshot().unwrap();
        assert_eq!(stage.pictures.independent(&snap, 0).is_some(), is_alone, "{texture}");
    }
}

#[test]
fn a_picture_that_comes_while_a_heavy_scene_is_refined_is_shown() {
    let mut stage = Stage::open(
        r#"Mesh(.box).size(4).material(.shader("heavy", textures: [["asset": "pair"]]))"#,
        "true",
        800.,
        Trust::App,
    );
    assert!(stage.draw());
    assert_eq!((stage.middle(), stage.pictures.refining()), (BLACK, true));
    stage.asset = picture(&[RED], false);
    assert!(stage.draw());
    assert_eq!(stage.middle(), RED);
}
