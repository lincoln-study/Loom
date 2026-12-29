use super::{LivePage, Output, PageHandle, frame::Writer, host, library, motion_tests::compiled, open_hosted, queries::query, step};
use crate::find;
use loom_motion::{Curve, CurveKind};
use loom_runtime::{display::Affine, layout::tree::Kind, model::Frame, session::Input};
use std::collections::BTreeMap;

pub(super) fn numbers(items: impl IntoIterator<Item = i64>) -> Vec<Input<'static>> {
    items.into_iter().map(Input::Int).collect()
}

pub(super) fn ease(duration: f64) -> Curve {
    Curve::named("easeOut", duration, 0.)
}

pub(super) fn eased(progress: f64) -> f64 {
    ease(1.).progress(progress)
}

#[track_caller]
pub(super) fn near(value: f64, wanted: f64) {
    within(value, wanted, 1e-6);
}

#[track_caller]
pub(super) fn within(value: f64, wanted: f64, accuracy: f64) {
    assert!((value - wanted).abs() <= accuracy, "{value} is not {wanted}");
}

pub(super) fn packet(head: &[u8], values: &[Input<'_>]) -> Vec<u8> {
    let mut w = Writer(head.to_vec());
    library::input(&mut w, Input::List(values)).unwrap();
    w.0
}

pub(super) struct Reply<'a>(pub(super) &'a [u8]);

impl Reply<'_> {
    pub(super) fn byte(&mut self) -> u8 {
        *self.0.split_off_first().unwrap()
    }

    pub(super) fn count(&mut self) -> usize {
        u32::from_le_bytes(*self.0.split_off(..4).unwrap().first_chunk().unwrap()) as usize
    }

    pub(super) fn number(&mut self) -> f64 {
        f64::from_le_bytes(*self.0.split_off(..8).unwrap().first_chunk().unwrap())
    }

    pub(super) fn numbers<const N: usize>(&mut self) -> [f64; N] {
        std::array::from_fn(|_| self.number())
    }

    fn text(&mut self) -> String {
        let count = self.count();
        str::from_utf8(self.0.split_off(..count).unwrap()).unwrap().to_owned()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Picture {
    pub(super) name: String,
    pub(super) alpha: f64,
    pub(super) frame: Frame,
}

pub(super) struct Stage {
    pub(super) id: u64,
    pub(super) size: [f64; 2],
    pub(super) reduces_motion: bool,
    pub(super) time: f64,
    pub(super) slots: Vec<String>,
    asked: Option<Curve>,
    scrolls: Vec<(String, f64)>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        crate::free(self.id);
    }
}

impl Stage {
    pub(super) fn open(source: &str) -> Self {
        extern "C" fn measure(_: u64, kind: u32, request: u64, _: usize) {
            if matches!(kind, host::TEXT | host::PICTURE) {
                let size = packet(b"LPI1", &[Input::Double(40.), Input::Double(16.)]);
                assert!(host::answer(request, Some(&size)));
            }
        }
        let document = compiled(source);
        let slots = document.state.iter().map(|slot| slot.name.to_string()).collect();
        let bytes = document.encoded().unwrap();
        let settings = numbers([0, 0, 0, 1, 1, 0, 0, 0]);
        let config = packet(b"LPI1", &[
            Input::List(&settings), Input::List(&[]), Input::List(&[]), Input::Record(&[]), Input::Null, Input::Bool(true), Input::Text("drawsPins"),
        ]);
        let page = open_hosted(Some(&bytes), 2, Some(&config), host::Asker::new(0, measure));
        assert_eq!(page.state, crate::DONE, "{source}");
        Self { id: page.id, size: [200.; 2], reduces_motion: false, time: 0., slots, asked: None, scrolls: Vec::new() }
    }

    pub(super) fn ready(source: &str) -> Self {
        let mut stage = Self::open(source);
        assert_eq!(stage.draw(0., &[]), None, "{source}");
        stage
    }

    pub(super) fn page<T>(&self, work: impl FnOnce(&mut LivePage) -> T) -> T {
        work(find::<PageHandle>(self.id).unwrap().lock().unwrap().as_mut().unwrap())
    }

    pub(super) fn ask(&self, command: &[Input<'_>]) -> Vec<u8> {
        let answer = step(self.id, Some(&packet(b"LPS1LPI1", command)), Output::Advance);
        assert_eq!(answer.state, crate::DONE, "{command:?} {}", answer.reason);
        let data = find::<Vec<u8>>(answer.id).unwrap().to_vec();
        assert!(crate::free(answer.id));
        data
    }

    pub(super) fn surface(&self) -> [Input<'static>; 8] {
        let flags = 16 | 512 | 4096 | if self.reduces_motion { 4 } else { 0 };
        let [width, height] = self.size.map(Input::Double);
        [width, height, Input::Double(self.time), Input::Int(1), Input::Int(1), Input::Int(flags), Input::Null, Input::Int(0)]
    }

    pub(super) fn animate(&mut self, curve: Curve) {
        self.asked = Some(curve);
    }

    pub(super) fn set(&self, name: &str, value: Input<'_>) {
        let slot = self.slots.iter().position(|slot| slot == name).unwrap_or_else(|| panic!("no state {name}"));
        let mut event = vec![Input::Int(0), Input::Int(slot as i64), value];
        let shape;
        if let Some(curve) = self.asked {
            let (kind, shape) = if let CurveKind::Spring { mass, stiffness, damping, spring_duration } = curve.kind {
                shape = [mass, stiffness, damping, spring_duration].map(Input::Double);
                ("spring", &shape[..])
            } else {
                ("easeOut", &[][..])
            };
            event.extend([Input::Int(11), Input::Double(curve.duration), Input::Double(curve.delay), Input::Text(kind), Input::List(shape)]);
        }
        self.ask(&[Input::Text("send"), Input::Double(self.time), Input::List(&event)]);
    }

    pub(super) fn place(&mut self) {
        use Input::{Bool, Int, List, Null, Text};
        self.asked = None;
        let options = [Bool(true), Bool(true), Bool(true), Int(250), Int(16384), Int(64), Bool(true), List(&[])];
        self.ask(&[Text("place"), List(&self.surface()), List(&options), List(&[]), List(&[]), Bool(true), Int(0), Null]);
    }

    pub(super) fn draw(&mut self, time: f64, changes: &[(&str, Input<'_>)]) -> Option<f64> {
        self.time = time;
        for &(name, value) in changes {
            self.set(name, value);
        }
        self.asked = None;
        let scrolls: Vec<_> = std::mem::take(&mut self.scrolls).into_iter().map(|(name, target)| {
            [Input::Int(self.instance(&name).into()), Input::Double(target - self.offset(&name))]
        }).collect();
        let scrolls: Vec<_> = scrolls.iter().map(|scroll| Input::List(scroll)).collect();
        self.ask(&[Input::Text("render"), Input::List(&self.surface()), Input::List(&scrolls)]);
        self.wake()
    }

    pub(super) fn wake(&self) -> Option<f64> {
        let wake = query(self.id, &[Input::Text("frameWake"), Input::Double(self.time)]).unwrap();
        (!wake.is_empty()).then(|| Reply(&wake).number())
    }

    pub(super) fn instance(&self, name: &str) -> u32 {
        self.page(|live| live.page.named_instance(name)).unwrap_or_else(|| panic!("no view {name}"))
    }

    pub(super) fn offset(&self, name: &str) -> f64 {
        let at = self.instance(name) as usize;
        self.page(|live| {
            let layout = live.page.snapshot().unwrap().layout;
            let (e, tree) = (layout.element(at).unwrap(), &layout.layout.tree);
            if tree.n(e).kind == Kind::HScroll { tree.offset(e).x } else { tree.offset(e).y }
        })
    }

    pub(super) fn scroll(&mut self, name: &str, target: f64) {
        self.scrolls.push((name.to_owned(), target));
    }

    pub(super) fn art(&self) -> Vec<Picture> {
        let data = query(self.id, &[Input::Text("presentedArt")]).unwrap();
        let (mut r, mut pictures) = (Reply(&data), Vec::new());
        while !r.0.is_empty() {
            let name = r.text();
            let [a, b, c, d, tx, ty, width, height, opacity] = r.numbers();
            r.byte();
            let frame = Affine { a, b, c, d, tx, ty }.bounds(Frame { x: 0., y: 0., width, height });
            pictures.push(Picture { name, alpha: (opacity * 1000.).round() / 1000., frame });
        }
        pictures
    }

    pub(super) fn pictures(&self) -> BTreeMap<String, Frame> {
        self.art().into_iter().map(|picture| (picture.name, picture.frame)).collect()
    }
}
