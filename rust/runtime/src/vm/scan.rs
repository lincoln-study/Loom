use super::*;
use crate::model::{StringId, TableRange};

#[derive(Clone, Copy)]
pub(super) struct Comparison {
    field: Option<StringId>,
    slot: SlotId,
    op: u8,
}

impl Comparison {
    pub(super) fn of(each: u8, body: &[Instruction], item: usize) -> Option<Self> {
        use Instruction::*;
        let (local, field, slot, op) = match *body {
            [Local(local), Field(field), Slot(slot), Binary(op)] => (local, Some(field), slot, op),
            [Local(local), Slot(slot), Binary(op)] => (local, None, slot, op),
            _ => return None,
        };
        let is_known = matches!(each, 1 | 4..=8) && matches!(op, 5..=10);
        (is_known && usize::from(local) == item).then_some(Self { field, slot, op })
    }
}

struct Work {
    slice: usize,
    left: usize,
}

impl Work {
    fn of(budget: &Budget) -> Self {
        let slice = budget.slice();
        Self { slice, left: slice }
    }

    #[inline(always)]
    fn spend(&mut self, budget: &mut Budget, n: usize) -> Result<()> {
        if n <= self.left {
            self.left -= n;
            return Ok(());
        }
        self.slice = budget.step_slow(self.slice - self.left, n)?;
        self.left = self.slice;
        Ok(())
    }

    #[inline(always)]
    fn instructions(&mut self, budget: &mut Budget, n: usize) -> Result<()> {
        if n <= self.left {
            self.left -= n;
            return Ok(());
        }
        (0..n).try_for_each(|_| self.spend(budget, 1))
    }

    fn end(&self, budget: &mut Budget) {
        budget.consume(self.slice - self.left);
    }
}

impl Machine<'_, '_> {
    #[inline(never)]
    pub(super) fn walk(
        &mut self,
        op: u8,
        f: ExprId,
        source: Value,
        initial: Value,
        locals: std::ops::Range<usize>,
        outer: &[Value],
        offset: usize,
        depth: usize,
    ) -> Result<Value> {
        let program = &self.document.program;
        let body = program.expressions.get(f.0 as usize);
        if let Value::List(items) = source
            && items.count > 0
            && let Some(body) = body.and_then(|r| r.slice(&program.instructions))
            && let Some(comparison) = Comparison::of(op, body, offset)
            && let Some(answer) = self.compare_items(op, comparison, items, f, offset, depth)?
        {
            return Ok(answer);
        }
        self.each(op, f, source, initial, locals, outer, offset, depth)
    }

    #[inline(never)]
    fn compare_items(
        &mut self,
        each: u8,
        comparison: Comparison,
        items: TableRange,
        body: ExprId,
        locals: usize,
        depth: usize,
    ) -> Result<Option<Value>> {
        let Comparison { field, slot, op } = comparison;
        let Some(&key) = self.slots.get(slot.0 as usize) else {
            return Ok(None);
        };
        if field.is_some() && !matches!(self.values().list(items)?, [Value::Record(_), ..]) {
            return Ok(None);
        }
        let text = match key {
            Value::String(id) if op <= 6 && self.arena.forms.is_none() => {
                self.values().string(id).ok().map(str::to_owned)
            }
            _ => None,
        };
        let mut kept = Vec::new();
        let mut hits = 0;
        let mut work = Work::of(self.budget);
        for at in 0..items.count as usize {
            let item = self.values().list(items)?[at];
            let is_met = if field.is_none() || matches!(item, Value::Record(_)) {
                let value = if let (Some(field), Value::Record(id)) = (field, item) {
                    work.instructions(self.budget, 3)?;
                    let constants = &self.document.constants;
                    self.arena.lookup_record_field(constants, id, field)?
                } else {
                    work.instructions(self.budget, 2)?;
                    item
                };
                work.spend(self.budget, 1)?;
                self.reads.push(slot);
                work.spend(self.budget, 1)?;
                if let (Value::String(id), Some(text)) = (value, &text) {
                    let value = self.values().string(id)?;
                    let is_equal = loom_strings::equal(value, text);
                    let extra = (value.len() >> 5) + (text.len() >> 5);
                    work.spend(self.budget, extra)?;
                    is_equal == (op == 5)
                } else if let (Value::Int(a), Value::Int(b), 5 | 6) = (value, key, op) {
                    (a == b) == (op == 5)
                } else if let Some(answer) = numbers(op, value, key) {
                    answer == Value::Bool(true)
                } else {
                    let extra = self.value_cost(value, false)? + self.value_cost(key, false)?;
                    work.spend(self.budget, extra)?;
                    let constants = &self.document.constants;
                    binary(constants, self.arena, op, value, key)? == Value::Bool(true)
                }
            } else {
                work.spend(self.budget, 1)?;
                work.end(self.budget);
                let mut outer = vec![Value::Null; locals + 1];
                outer[locals] = item;
                let answer = self.run(body, &outer, depth)?;
                work = Work::of(self.budget);
                self.values().truth(answer)?
            };
            let answer = match each {
                1 if is_met => {
                    kept.push(item);
                    continue;
                }
                4 if is_met => Value::Bool(true),
                5 if !is_met => Value::Bool(false),
                6 => {
                    hits += i64::from(is_met);
                    continue;
                }
                7 if is_met => item,
                8 if is_met => Value::Int(at as i64),
                _ => continue,
            };
            work.end(self.budget);
            return Ok(Some(answer));
        }
        work.end(self.budget);
        Ok(Some(match each {
            1 => self.arena.list(&kept)?,
            4 => Value::Bool(false),
            5 => Value::Bool(true),
            6 => Value::Int(hits),
            7 => Value::Null,
            _ => Value::Int(-1),
        }))
    }
}
