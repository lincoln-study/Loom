use super::{HistoryItem, Layout, Numbered, NumberedStep, Replacement, Run, Selection, Text};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Group {
    Typing,
    Deleting,
    Separate,
}

pub(super) enum Follow {
    Apply(Group),
    AskDestination(usize),
    Move(Range<usize>),
    Correct(u64),
}

pub(super) struct Composition {
    pub(super) original: Replacement,
    marked: Range<usize>,
}

pub(super) fn caret(at: usize) -> Selection {
    Selection {
        anchor: at,
        head: at,
        ..Selection::default()
    }
}

fn bounded(range: Range<usize>, length: usize) -> Range<usize> {
    let start = range.start.min(length);
    start..range.end.clamp(start, length)
}

impl Layout {
    pub fn last_edit(&self) -> Option<(Range<usize>, Range<usize>)> {
        let (old, length) = self.changed.as_ref()?;
        Some((old.clone(), old.start..old.start + length))
    }

    pub fn take_correction(&mut self) -> Option<(u64, Range<usize>)> {
        self.corrected.take()
    }

    pub fn history_action(&self) -> Option<u64> {
        self.numbered.as_ref()?.action
    }

    pub fn held_actions(&self) -> impl Iterator<Item = u64> + '_ {
        self.numbered
            .iter()
            .flat_map(|s| s.history.values())
            .filter_map(|value| match value {
                HistoryItem::Action(id) => Some(*id),
                HistoryItem::Edit(_) => None,
            })
    }

    pub fn grouping_level(&self) -> usize {
        self.numbered
            .as_ref()
            .map_or(0, |s| s.history.level() - usize::from(s.group.is_some()))
    }

    pub fn typing_group(&self) -> Option<bool> {
        self.numbered
            .as_ref()?
            .group
            .map(|(kind, _)| kind == Group::Typing)
    }

    pub fn can_undo(&self) -> bool {
        self.numbered
            .as_ref()
            .is_some_and(|s| s.history.can_undo(true, s.group.is_some()))
    }

    pub fn can_redo(&self) -> bool {
        self.numbered
            .as_ref()
            .is_some_and(|s| s.history.can_redo(true))
    }

    pub fn selection(&self) -> Selection {
        self.numbered
            .as_ref()
            .map_or_else(Selection::default, |state| state.selection)
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        Some(self.numbered.as_ref()?.composition.as_ref()?.marked.clone())
    }

    pub fn selection_question(&self) -> Option<(u64, Selection)> {
        let state = self.numbered.as_ref()?;
        Some((state.question, state.offered?))
    }

    pub fn change_question(&self) -> Option<(u64, Range<usize>, &[u16], &[Run<usize>])> {
        let state = self.numbered.as_ref()?;
        let (edit, _) = state.pending.as_ref()?;
        Some((state.question, edit.range.clone(), &edit.units, &edit.runs))
    }
}

impl Replacement {
    fn extend(&mut self, text: &Text, edit: &Range<usize>, inserted: usize) {
        let start = self.range.start.min(edit.start);
        let end = self.range.end.max(edit.end);
        if start < self.range.start {
            let prefix = start..self.range.start;
            self.units
                .splice(..0, text.units()[prefix.clone()].iter().copied());
            self.runs.splice(..0, text.numbers(prefix));
        }
        if end > self.range.end {
            let suffix = self.range.end..end;
            self.units.extend_from_slice(&text.units()[suffix.clone()]);
            self.runs.extend(text.numbers(suffix));
        }
        self.range = start..end - edit.len() + inserted;
    }

    fn unchanged(&self, text: &Text) -> bool {
        self.units == text.units()[self.range.clone()]
            && self
                .runs
                .iter()
                .flat_map(|run| std::iter::repeat_n(run.number, run.text))
                .eq(self.range.clone().filter_map(|at| text.number(at)))
    }
}

impl Numbered {
    pub(super) fn close_group(&mut self) {
        if self.group.take().is_some() {
            self.history.end();
        }
    }

    pub(super) fn advance(&mut self, layout: &mut Layout) {
        self.action = None;
        while let Some(item) = self.history.next_action() {
            match item.value {
                HistoryItem::Action(id) => {
                    self.action = Some(id);
                    return;
                }
                HistoryItem::Edit(edit) => self.perform(layout, edit, Group::Separate),
            }
        }
    }

    fn perform(&mut self, layout: &mut Layout, edit: Replacement, group: Group) {
        let continues = self.group.is_some_and(|(kind, end)| {
            kind == group
                && match group {
                    Group::Typing => edit.range.is_empty() && edit.range.start == end,
                    Group::Deleting => edit.range.start == end || edit.range.end == end,
                    Group::Separate => false,
                }
        });
        if !continues {
            self.close_group();
            if group != Group::Separate {
                self.history.begin();
            }
        }
        self.group = (group != Group::Separate).then_some((group, edit.selection.head));
        self.history.add(
            Some(0),
            HistoryItem::Edit(layout.inverse(
                edit.range.clone(),
                edit.units.len(),
                self.typing,
                self.selection,
            )),
        );
        self.restore(layout, edit);
    }

    fn ask(&mut self, edit: Replacement, group: Group) {
        self.propose(edit, Follow::Apply(group));
    }

    fn propose(&mut self, edit: Replacement, then: Follow) {
        self.question = self.question.wrapping_add(1);
        self.pending = Some((edit, then));
    }

    fn correct(&mut self, layout: &mut Layout, edit: Replacement, token: u64) {
        layout.corrected = Some((token, edit.range.clone()));
        self.perform(layout, edit, Group::Separate);
    }

    fn removal(&self, range: Range<usize>) -> Replacement {
        Replacement {
            selection: caret(range.start),
            range,
            units: Vec::new(),
            runs: Vec::new(),
            typing: self.typing,
        }
    }

    fn dropped_text(&self, layout: &Layout, source: Range<usize>, target: usize) -> Replacement {
        let mut selection = caret(target);
        selection.head += source.len();
        Replacement {
            range: target..target,
            units: layout.text.units()[source.clone()].to_vec(),
            runs: layout.text.numbers(source).collect(),
            selection,
            typing: self.typing,
        }
    }

    fn move_text(&mut self, layout: &mut Layout, source: Range<usize>, insertion: Replacement) {
        self.close_group();
        self.history.begin();
        self.perform(layout, self.removal(source), Group::Separate);
        self.perform(layout, insertion, Group::Separate);
        self.history.end();
    }

    fn range(&self, layout: &Layout, replacing: Option<Range<usize>>) -> Range<usize> {
        let Selection { anchor, head, .. } = self.selection;
        replacing
            .map(|r| bounded(r, layout.text.len()))
            .or_else(|| self.composition.as_ref().map(|mark| mark.marked.clone()))
            .unwrap_or(anchor.min(head)..anchor.max(head))
    }

    fn restore(&mut self, layout: &mut Layout, edit: Replacement) {
        layout.install(&self.table, edit.range, &edit.units, edit.runs);
        self.selection = edit.selection;
        self.typing = edit.typing;
    }

    pub(super) fn cancel(&mut self, layout: &mut Layout) {
        if let Some(mark) = self.composition.take() {
            self.restore(layout, mark.original);
        }
    }

    fn replace_mark(
        &mut self,
        layout: &mut Layout,
        replacing: Option<Range<usize>>,
        units: Vec<u16>,
        clause: Range<usize>,
    ) {
        let range = self.range(layout, replacing);
        let marked = range.start..range.start + units.len();
        let original = match self.composition.take() {
            Some(mut mark) => {
                mark.original.extend(&layout.text, &range, units.len());
                mark.original
            }
            None => layout.inverse(range.clone(), units.len(), self.typing, self.selection),
        };
        let clause = bounded(clause, units.len());
        let runs = if units.is_empty() {
            vec![]
        } else {
            vec![Run {
                text: units.len(),
                number: original.typing,
            }]
        };
        layout.install(&self.table, range, &units, runs);
        self.selection = Selection {
            anchor: marked.start + clause.start,
            head: marked.start + clause.end,
            ..Selection::default()
        };
        self.composition = Some(Composition { original, marked });
    }

    fn commit(&mut self, layout: &mut Layout, ask: bool) {
        let Some(Composition { original, .. }) = self.composition.take() else {
            return;
        };
        if original.unchanged(&layout.text) {
            return;
        }
        if ask {
            let proposed = layout.inverse(
                original.range.clone(),
                original.units.len(),
                self.typing,
                self.selection,
            );
            self.restore(layout, original);
            self.ask(proposed, Group::Separate);
        } else {
            self.history.add(Some(0), HistoryItem::Edit(original));
        }
    }

    pub(super) fn live(&mut self, layout: &mut Layout, step: NumberedStep) -> Option<()> {
        if matches!(step, NumberedStep::Inspect) {
            return Some(());
        }
        if let NumberedStep::Answer { question, accept } = step {
            if question == self.question
                && let Some((edit, then)) = self.pending.take()
                && accept
            {
                match then {
                    Follow::Apply(group) => self.perform(layout, edit, group),
                    Follow::Correct(token) => self.correct(layout, edit, token),
                    Follow::AskDestination(target) => {
                        let source = edit.range;
                        let insertion = self.dropped_text(layout, source.clone(), target);
                        self.propose(insertion, Follow::Move(source));
                    }
                    Follow::Move(source) => self.move_text(layout, source, edit),
                }
            }
            return Some(());
        }
        if let NumberedStep::Restyle {
            range,
            runs,
            typing,
        } = step
        {
            let length = runs.iter().try_fold(0usize, |length, run| {
                self.table.look(run.number)?;
                (run.text > 0).then_some(())?;
                length.checked_add(run.text)
            })?;
            if range.start > range.end
                || range.end > layout.text.len()
                || length != range.len()
                || typing.is_some_and(|number| self.table.look(number).is_none())
            {
                return None;
            }
            if !range.is_empty() {
                let units = layout.text.units()[range.clone()].to_vec();
                layout.install(&self.table, range, &units, runs);
            }
            if let Some(number) = typing {
                self.typing = number;
            }
            return Some(());
        }
        if let NumberedStep::Filtered { question, range } = step {
            if question == self.question
                && let Some(mut selection) = self.offered.take()
            {
                let range = bounded(range, layout.text.len());
                (selection.anchor, selection.head) = if selection.head < selection.anchor {
                    (range.end, range.start)
                } else {
                    (range.start, range.end)
                };
                return self.live(layout, NumberedStep::Select(selection));
            }
            return Some(());
        }
        if let NumberedStep::Mark {
            typing: Some(number),
            ..
        }
        | NumberedStep::Insert {
            typing: Some(number),
            ..
        } = &step
        {
            self.table.look(*number)?;
            if self.composition.is_none() {
                self.typing = *number;
            }
        }
        match step {
            NumberedStep::BreakGroup => self.close_group(),
            NumberedStep::Register { owner, action } => {
                self.close_group();
                self.history.add(owner, HistoryItem::Action(action));
            }
            NumberedStep::BeginGroup => {
                self.close_group();
                self.history.begin();
            }
            NumberedStep::EndGroup => {
                self.close_group();
                self.history.end();
            }
            NumberedStep::ClearHistory(owner) => {
                self.close_group();
                if let Some(owner) = owner {
                    self.history.remove(owner);
                } else {
                    self.history.clear();
                }
            }
            _ => return self.change(layout, step),
        }
        Some(())
    }

    fn change(&mut self, layout: &mut Layout, step: NumberedStep) -> Option<()> {
        self.offered = None;
        if let NumberedStep::Drop {
            source,
            target,
            moving,
            ask,
        } = step
        {
            if source.is_empty()
                || source.end > layout.text.len()
                || target > layout.text.len()
                || (source.start < target && target < source.end)
                || self.composition.is_some()
            {
                return None;
            }
            self.pending = None;
            let at = if moving && target >= source.end {
                target - source.len()
            } else {
                target
            };
            if moving && ask {
                self.propose(self.removal(source), Follow::AskDestination(at));
            } else {
                let edit = self.dropped_text(layout, source.clone(), at);
                if moving {
                    self.move_text(layout, source, edit);
                } else if ask {
                    self.ask(edit, Group::Separate);
                } else {
                    self.perform(layout, edit, Group::Separate);
                }
            }
            return Some(());
        }
        if let NumberedStep::Propose { range, units, runs } = step {
            let length = runs.iter().try_fold(0usize, |length, run| {
                self.table.look(run.number)?;
                (run.text > 0).then_some(())?;
                length.checked_add(run.text)
            })?;
            if range.start > range.end || range.end > layout.text.len() || length != units.len() {
                return None;
            }
            let at = range.start + length;
            let typing = self
                .table
                .typing(at, layout.text.len() - range.len() + length, |i| {
                    if i < range.start {
                        layout.text.number(i)
                    } else if i >= at {
                        layout.text.number(i - at + range.end)
                    } else {
                        runs.last().map(|r| r.number)
                    }
                })
                .unwrap_or(self.table.empty.paragraph);
            self.ask(
                Replacement {
                    range,
                    units,
                    runs,
                    selection: caret(at),
                    typing,
                },
                Group::Separate,
            );
            return Some(());
        }
        if let NumberedStep::Correct {
            range,
            mut units,
            token,
            quotes,
            ask,
        } = step
        {
            let at = self.selection.head;
            if self.composition.is_some()
                || self.selection.anchor != at
                || range.is_empty()
                || range.end > at
                || units.is_empty()
                || token == 0
            {
                return None;
            }
            if quotes {
                for letter in &mut units {
                    if *letter == u16::from(b'\'') {
                        *letter = 0x2019;
                    }
                }
            }
            let number = layout.text.number(range.start)?;
            let edit = Replacement {
                selection: caret(at - range.len() + units.len()),
                typing: self.typing,
                runs: vec![Run {
                    text: units.len(),
                    number,
                }],
                range,
                units,
            };
            self.pending = None;
            if ask {
                self.propose(edit, Follow::Correct(token));
            } else {
                self.correct(layout, edit, token);
            }
            return Some(());
        }
        if let NumberedStep::Erase { range, ask } = step {
            if range.is_empty() || range.end > layout.text.len() || self.composition.is_some() {
                return None;
            }
            let edit = self.removal(range);
            self.pending = None;
            if ask {
                self.ask(edit, Group::Deleting);
            } else {
                self.perform(layout, edit, Group::Deleting);
            }
            return Some(());
        }
        self.pending = None;
        match step {
            NumberedStep::ContinueHistory => {
                self.action?;
                self.advance(layout);
            }
            NumberedStep::OfferSelection(mut selection) => {
                selection.anchor = selection.anchor.min(layout.text.len());
                selection.head = selection.head.min(layout.text.len());
                self.question = self.question.wrapping_add(1);
                self.offered = Some(selection);
            }
            NumberedStep::Select(mut selection) => {
                self.close_group();
                selection.anchor = selection.anchor.min(layout.text.len());
                selection.head = selection.head.min(layout.text.len());
                self.selection = selection;
                self.typing = self
                    .table
                    .typing(
                        selection.anchor.min(selection.head),
                        layout.text.len(),
                        |at| layout.text.number(at),
                    )
                    .unwrap_or(self.table.empty.paragraph);
            }
            NumberedStep::Mark {
                typing: _,
                replacing,
                units,
                clause,
                ask,
            } => {
                if !units.is_empty() {
                    self.close_group();
                    self.replace_mark(layout, replacing, units, clause);
                } else if self.composition.is_some() {
                    self.cancel(layout);
                } else {
                    let range = self.range(layout, replacing);
                    if !range.is_empty() {
                        return self.live(layout, NumberedStep::Erase { range, ask });
                    }
                }
            }
            NumberedStep::Insert {
                typing: _,
                replacing,
                units,
                ask,
            } => {
                let end = units.len();
                if self.composition.is_some() {
                    self.replace_mark(layout, replacing, units, end..end);
                    self.commit(layout, ask);
                } else {
                    let range = self.range(layout, replacing);
                    if !range.is_empty() || end > 0 {
                        let edit = Replacement {
                            selection: caret(range.start + end),
                            typing: self.typing,
                            range,
                            runs: if end == 0 {
                                vec![]
                            } else {
                                vec![Run {
                                    text: end,
                                    number: self.typing,
                                }]
                            },
                            units,
                        };
                        if ask {
                            self.ask(edit, Group::Typing)
                        } else {
                            self.perform(layout, edit, Group::Typing)
                        }
                    }
                }
            }
            NumberedStep::Unmark { ask } => self.commit(layout, ask),
            NumberedStep::Cancel => self.cancel(layout),
            _ => unreachable!(),
        }
        Some(())
    }
}
