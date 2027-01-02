use super::{motion_tests::test_document, sticky_neighbour::Screen};
use loom_runtime::{
    layout::box_model::Size,
    model::{SlotId, Trust},
    session::{
        Input::{self, Bool, Double, List, Record, Text},
        ListOp,
    },
};

struct Random(u64);

impl Random {
    fn pick(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 % bound as u64) as usize
    }
}

#[derive(Clone, PartialEq)]
struct Item {
    id: String,
    title: String,
    badge: String,
    height: f64,
    sticky: bool,
}

impl Item {
    fn fields(&self) -> [(&'static str, Input<'_>); 6] {
        [
            ("badge", Text(&self.badge)),
            ("height", Double(self.height)),
            ("id", Text(&self.id)),
            ("next", Text("")),
            ("sticky", Bool(self.sticky)),
            ("title", Text(&self.title)),
        ]
    }
}

fn render(view: &mut Screen) {
    view.0.surface.now += 0.01;
    let surface = view.0.surface;
    view.0.page.step(&[], &[], surface, &mut super::pointer_tests::Host).unwrap();
}

#[test]
fn list_ops_and_a_replaced_list_agree_on_heights_offsets_and_headers() {
    for (anchor, spacing) in [("", 0), ("", 4), ("bottom", 0)] {
        let source = include_str!("../../../../Tests/Fixtures/list-ops-anchored.loom")
            .replace("__anchorMod__", if anchor.is_empty() { "" } else { ".anchor(.bottom)" })
            .replace("__spacing__", &spacing.to_string());
        let document = test_document(&source);
        let mut rng = Random(0x1234abcd ^ (spacing * 17 + anchor.len()) as u64);
        let mut id = 0;
        let mut make = |rng: &mut Random| {
            id += 1;
            Item {
                id: format!("k{id}"),
                title: format!("Row {id}"),
                badge: if rng.pick(100) < 40 {
                    rng.pick(20).to_string()
                } else {
                    String::new()
                },
                height: [36., 44., 60., 70., 92.][rng.pick(5)],
                sticky: anchor.is_empty() && rng.pick(100) < 10,
            }
        };
        let mut items: Vec<_> = (0..80).map(|_| make(&mut rng)).collect();
        let [mut edited, mut replaced] = [(); 2].map(|_| {
            let fields: Vec<_> = items.iter().map(Item::fields).collect();
            let rows: Vec<_> = fields.iter().map(|row| Record(row)).collect();
            let mut view = Screen::host(&document, Trust::Untrusted, &[(SlotId(0), List(&rows))]);
            view.0.surface.viewport = Size {
                width: 400.,
                height: 600.,
            };
            render(&mut view);
            view
        });
        for step in 0..180 {
            if rng.pick(100) < 35 {
                let dy = rng.pick(600) as f64 - 250.;
                for view in [&mut edited, &mut replaced] {
                    let page = &mut view.0.page;
                    let scroll = page.scroll_instance(None).unwrap();
                    let owner = page.session().instances()[scroll as usize].identity;
                    page.scroll_by_key(owner, dy, false).unwrap();
                    render(view);
                }
            }
            let mut next = items.clone();
            let mut ops = vec![];
            let mut inserted = vec![];
            let mut removed = vec![];
            let patch;
            let count = items.len();
            let kind = rng.pick(6);
            match kind {
                0 | 4 => {
                    if kind == 4 {
                        for _ in 0..count.min(4) {
                            let index = rng.pick(next.len());
                            removed.push((index, next.remove(index)));
                        }
                        for (index, row) in &removed {
                            ops.push(ListOp::Remove {
                                key: Text(&row.id),
                                at: Some(*index),
                            });
                        }
                    }
                    for _ in 0..if kind == 0 { 1 } else { 3 } {
                        let at = (kind == 0).then(|| rng.pick(next.len() + 1));
                        rng.pick(1200);
                        let item = make(&mut rng);
                        let at = at.unwrap_or_else(|| rng.pick(next.len() + 1));
                        next.insert(at, item.clone());
                        inserted.push((at, item));
                    }
                }
                1 if count > 1 => {
                    let i = rng.pick(count);
                    next.remove(i);
                    ops.push(ListOp::Remove {
                        key: Text(&items[i].id),
                        at: Some(i),
                    });
                }
                2 if count > 0 => {
                    let i = rng.pick(count);
                    let item = &mut next[i];
                    item.badge = if rng.pick(100) < 50 {
                        rng.pick(99).to_string()
                    } else {
                        String::new()
                    };
                    if rng.pick(100) < 30 {
                        item.height = [44., 70., 96.][rng.pick(3)];
                    }
                    let item = &next[i];
                    patch = item.fields();
                    ops.push(ListOp::Patch {
                        key: Text(&item.id),
                        fields: &patch[..2],
                        at: Some(i),
                    });
                }
                3 if count > 2 => {
                    let from = rng.pick(count);
                    let to = rng.pick(count);
                    let mut item = next.remove(from);
                    item.badge = step.to_string();
                    next.insert(to, item);
                    let key = Text(&next[to].id);
                    ops.push(ListOp::Move {
                        key,
                        to: to as i64,
                        from: Some(from),
                    });
                    patch = next[to].fields();
                    ops.push(ListOp::Patch {
                        key,
                        fields: &patch[..1],
                        at: Some(to),
                    });
                }
                _ if count > 0 => {
                    let i = rng.pick(count);
                    next[i].title = format!("Edited {step}");
                    patch = next[i].fields();
                    ops.push(ListOp::Patch {
                        key: Text(&next[i].id),
                        fields: &patch[5..],
                        at: Some(i),
                    });
                }
                _ => {}
            }
            let additions: Vec<_> = inserted.iter().map(|(_, row)| row.fields()).collect();
            for ((at, _), fields) in inserted.iter().zip(&additions) {
                ops.push(ListOp::Insert {
                    at: *at as i64,
                    record: Record(fields),
                });
            }
            if next != items {
                assert!(
                    edited
                        .0
                        .page
                        .with_session(|s| s.apply_list_ops(SlotId(0), None, &ops))
                        .unwrap()
                );
            }
            let fields: Vec<_> = next.iter().map(Item::fields).collect();
            let rows: Vec<_> = fields.iter().map(|row| Record(row)).collect();
            replaced.set(SlotId(0), List(&rows));
            render(&mut edited);
            render(&mut replaced);
            if anchor.is_empty() {
                let expected: Vec<_> = next
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| row.sticky.then_some(i))
                    .collect();
                let headers = edited.current();
                assert_eq!(headers.sticky, expected);
                assert_eq!(headers.sections, expected);
            }
            let offset = |view: &Screen| {
                let page = &view.0.page;
                let index = page.scroll_instance(None).unwrap();
                page.scroll_offsets(page.session().instances()[index as usize].identity)
                    .unwrap()
                    .0
                    .y
            };
            assert!((offset(&edited) - offset(&replaced)).abs() <= 0.5);
            let total = |view: &Screen| {
                let page = view.0.page.snapshot().unwrap();
                let index = page
                    .session
                    .instances()
                    .iter()
                    .position(|node| node.identity == view.list())
                    .unwrap();
                page.layout.layout.tree.rows(page.layout.element(index).unwrap()).total
            };
            let (a, b) = (total(&edited), total(&replaced));
            assert!(
                (a - b).abs() <= 0.5,
                "{anchor} spacing {spacing} step {step} total height {a} vs {b}"
            );
            items = next;
        }
    }
}
