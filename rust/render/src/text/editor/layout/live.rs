use super::{Layout, Numbered, NumberedStep, Replacement, Run, Selection, Text};
use std::ops::Range;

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

    pub fn can_undo(&self) -> bool {
        self.numbered
            .as_ref()
            .is_some_and(|s| s.history.can_undo(true, s.typing_end.is_some()))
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

    pub fn change_question(&self) -> Option<(u64, Range<usize>, &[u16], &[Run<usize>])> {
        let state = self.numbered.as_ref()?;
        let edit = state.pending.as_ref()?;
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
        if self.typing_end.take().is_some() {
            self.history.end();
        }
    }

    fn perform(&mut self, layout: &mut Layout, edit: Replacement, typing: bool) {
        if typing {
            if self.typing_end != Some(edit.range.start) || !edit.range.is_empty() {
                self.close_group();
                self.history.begin();
            }
            self.typing_end = Some(edit.selection.head);
        } else {
            self.close_group();
        }
        self.history.add(
            None,
            layout.inverse(
                edit.range.clone(),
                edit.units.len(),
                self.typing,
                self.selection,
            ),
        );
        self.restore(layout, edit);
    }

    fn ask(&mut self, edit: Replacement, typing: bool) {
        self.question = self.question.wrapping_add(1);
        self.pending = Some(edit);
        self.pending_typing = typing;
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
            self.ask(proposed, false);
        } else {
            self.history.add(None, original);
        }
    }

    pub(super) fn live(&mut self, layout: &mut Layout, step: NumberedStep) -> Option<()> {
        if let NumberedStep::Answer { question, accept } = step {
            if question == self.question
                && let Some(edit) = self.pending.take()
                && accept
            {
                self.perform(layout, edit, self.pending_typing);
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
        self.pending = None;
        match step {
            NumberedStep::BreakGroup => self.close_group(),
            NumberedStep::ClearHistory => {
                self.close_group();
                self.history.clear();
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
                replacing,
                units,
                clause,
            } => {
                self.close_group();
                if units.is_empty() && self.composition.is_some() {
                    self.cancel(layout);
                } else {
                    let empty = units.is_empty();
                    self.replace_mark(layout, replacing, units, clause);
                    if empty {
                        self.commit(layout, false)
                    }
                }
            }
            NumberedStep::Insert {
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
                            self.ask(edit, true)
                        } else {
                            self.perform(layout, edit, true)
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
