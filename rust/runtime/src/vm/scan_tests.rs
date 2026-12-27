use super::*;
use crate::{
    binary::Constants,
    document::{Instruction::*, Program},
    host::Hosts,
    model::{NodeId, NodeTable, StringId, TableRange},
};

const NAMES: [&str; 3] = ["name", "value", "count"];
const VALUE: Option<StringId> = Some(StringId(1));
const COUNT: Option<StringId> = Some(StringId(2));
const ONE_BY_ONE: u8 = 0;
const WALKS: [u8; 6] = [1, 4, 5, 6, 7, 8];

type Test = (Option<StringId>, u8);

fn walk(
    arena: &mut Arena,
    walk: u8,
    (field, op): Test,
    slots: [Value; 2],
    budget: &mut Budget,
) -> (Result<Value>, Vec<SlotId>) {
    let range = |start, count| TableRange { start, count };
    let mut instructions = vec![Slot(SlotId(0)), Each(walk, ExprId(1), 2), Local(2)];
    instructions.extend(field.map(Field));
    instructions.extend([Slot(SlotId(1)), Binary(op)]);
    let body = range(2, instructions.len() as u32 - 2);
    let doc = Document {
        title: StringId(0),
        constants: Constants::from_strings(NAMES.to_vec()),
        slots: vec![],
        functions: vec![],
        program: Program {
            instructions,
            expressions: vec![range(0, 2), body],
            ..Default::default()
        },
        tree: NodeTable::default(),
        root: NodeId(0),
        handlers: vec![],
        sources: vec![],
        meta: None,
    };
    let mut reads = vec![];
    let value = Machine {
        document: &doc,
        arena,
        trust: Trust::App,
        hosts: &Hosts::resolve(&doc, &[]).unwrap(),
        slots: &slots,
        budget,
        reads: &mut reads,
        stack: &mut vec![],
    }
    .run(ExprId(0), &[Value::Int(1), Value::Int(2)], 0);
    (value, reads)
}

fn whole() -> Budget {
    Budget {
        expression: 100_000,
        ..Budget::frame()
    }
}

fn values(arena: &mut Arena) -> Vec<Value> {
    let long = "ma".repeat(40);
    let texts = [
        "",
        "ma",
        "Ma",
        "\u{e9}",
        "e\u{301}",
        "K",
        "\u{212a}",
        "\u{43c}\u{430}",
        &long,
    ];
    let mut values = texts.map(|text| arena.push_text(text).unwrap()).to_vec();
    values.extend([1, 40].map(|count| arena.list(&vec![Value::Int(1); count]).unwrap()));
    values.extend([
        Value::Null,
        Value::Bool(true),
        Value::Int(0),
        Value::Int(1),
        Value::Int(2),
    ]);
    values.extend([1.0, 1.5, f64::NAN].map(Value::Double));
    values
}

fn records(arena: &mut Arena, values: &[Value]) -> Vec<Value> {
    let constants = Constants::from_strings(NAMES.to_vec());
    let mut record = |name, value| {
        arena
            .record(&constants, &[StringId(name)], &[value])
            .unwrap()
    };
    let mut records: Vec<_> = values.iter().map(|&value| record(1, value)).collect();
    records.push(record(0, Value::Int(1)));
    records
}

fn items(arena: &Arena, list: Value) -> Vec<Value> {
    let constants = &Constants::default();
    let Value::List(range) = list else {
        panic!("{list:?}")
    };
    Values { constants, arena }.list(range).unwrap().to_vec()
}

fn truths(arena: &mut Arena, test: Test, slots: [Value; 2]) -> Vec<bool> {
    let met = walk(arena, ONE_BY_ONE, test, slots, &mut whole())
        .0
        .unwrap();
    items(arena, met)
        .iter()
        .map(|&met| met == Value::Bool(true))
        .collect()
}

#[test]
fn only_a_comparison_of_the_item_with_a_state_value_takes_the_short_way() {
    let is_short = |each, body: &[Instruction]| scan::Comparison::of(each, body, 2).is_some();
    let field = |item, op| [Local(item), Field(StringId(1)), Slot(SlotId(1)), Binary(op)];
    let item = |item, op| [Local(item), Slot(SlotId(1)), Binary(op)];
    for op in 0..20 {
        let is_known = (5..=10).contains(&op);
        for each in 0..=12 {
            let is_expected = is_known && WALKS.contains(&each);
            assert_eq!(is_short(each, &field(2, op)), is_expected, "{each} {op}");
            assert_eq!(is_short(each, &item(2, op)), is_expected, "{each} {op}");
        }
        assert!(!is_short(1, &field(1, op)) && !is_short(1, &item(3, op)));
    }
    assert!(!is_short(1, &[Local(2), Push(Value::Int(1)), Binary(5)]));
    assert!(!is_short(1, &[Slot(SlotId(1)), Local(2), Binary(5)]));
}

#[test]
fn a_list_that_is_compared_with_a_state_value_answers_as_item_by_item() {
    let arena = &mut Arena::default();
    let values = values(arena);
    let records = records(arena, &values);
    let mixed = [&records[..2], &values, &records].concat();
    let lists = [
        (None, &values),
        (None, &records),
        (VALUE, &records),
        (VALUE, &mixed),
        (COUNT, &mixed),
        (COUNT, &values),
    ];
    for (field, all) in lists {
        let list = arena.list(all).unwrap();
        for (&key, op) in values
            .iter()
            .flat_map(|key| (5..=10).map(move |op| (key, op)))
        {
            let test = (field, op);
            let met = truths(arena, test, [list, key]);
            let kept: Vec<_> = all
                .iter()
                .zip(&met)
                .filter(|(_, met)| **met)
                .map(|(item, _)| *item)
                .collect();
            let first = met.iter().position(|&met| met);
            let answers = WALKS.map(|each| {
                walk(arena, each, test, [list, key], &mut whole())
                    .0
                    .unwrap()
            });
            assert_eq!(
                format!("{:?}", items(arena, answers[0])),
                format!("{kept:?}"),
                "{test:?} {key:?}"
            );
            let others = [
                Value::Bool(first.is_some()),
                Value::Bool(!met.contains(&false)),
                Value::Int(kept.len() as i64),
                first.map_or(Value::Null, |at| all[at]),
                Value::Int(first.map_or(-1, |at| at as i64)),
            ];
            assert_eq!(
                format!("{:?}", &answers[1..]),
                format!("{others:?}"),
                "{test:?} {key:?}"
            );
        }
    }
}

#[test]
fn a_list_that_is_compared_with_a_state_value_ends_at_the_same_instruction() {
    let arena = &mut Arena::default();
    let values = values(arena);
    let [short, long, many, null, one] = [1, 8, 10, 11, 14].map(|at| values[at]);
    let mut all = records(arena, &[one, short, long, many, null]);
    all.extend([long, null, all[0]]);
    let list = arena.list(&all).unwrap();
    let Value::List(range) = list else {
        panic!("{list:?}")
    };
    let budgets = |limit| {
        let late = Instant::now() - Duration::from_secs(1);
        [
            Budget {
                work: limit,
                ..whole()
            },
            Budget {
                expression: limit,
                ..whole()
            },
            Budget {
                work: 1000,
                action_floor: Some(1000 - limit),
                ..whole()
            },
            Budget {
                work: 2560 + limit,
                deadline: Some(late),
                ..whole()
            },
            Budget {
                expression: limit,
                enforced: false,
                ..whole()
            },
        ]
    };
    for (field, key) in [None, VALUE, COUNT]
        .iter()
        .flat_map(|field| [short, long, one, null].map(|key| (*field, key)))
    {
        for (op, each) in [5, 6, 9]
            .iter()
            .flat_map(|&op| WALKS.map(|each| (op, each)))
        {
            let test = (field, op);
            let met = truths(arena, test, [list, key]);
            let last = match each {
                1 | 6 => None,
                _ => met.iter().position(|&met| met == (each != 5)),
            };
            let count = last.map_or(range.count, |at| at as u32 + 1);
            let walked = Value::List(TableRange { count, ..range });
            for limit in 0..90 {
                for (mut one, mut all) in budgets(limit).into_iter().zip(budgets(limit)) {
                    let (by_item, item_reads) =
                        walk(arena, ONE_BY_ONE, test, [walked, key], &mut one);
                    let (answer, reads) = walk(arena, each, test, [list, key], &mut all);
                    let case = format!("{each} {test:?} {key:?} {limit}");
                    assert_eq!(answer.err(), by_item.err(), "{case}");
                    assert_eq!(
                        (all.work, all.expression),
                        (one.work, one.expression),
                        "{case}"
                    );
                    assert_eq!(reads, item_reads, "{case}");
                }
            }
        }
    }
}
