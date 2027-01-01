use super::*;

impl Input<'_> {
    pub(super) fn live_step(
        &mut self,
        tag: u8,
        range: Range<usize>,
        units: Vec<u16>,
        runs: Vec<Run<usize>>,
        styles: &[Arc<Style>],
    ) -> Option<Change> {
        let mut registrations = Vec::new();
        let mut empty = None;
        let blank = range == (0..0) && units.is_empty() && runs.is_empty();
        let step = match tag {
            7 if blank => NumberedStep::Select(Selection {
                anchor: self.count()?,
                head: self.count()?,
                upstream: self.flag()?,
                goal: self.some(Input::point)?,
            }),
            8 | 9 if runs.is_empty() => {
                let replacing = match self.take()? {
                    [0] if range == (0..0) => None,
                    [1] => Some(range),
                    _ => return None,
                };
                if tag == 8 {
                    NumberedStep::Mark {
                        replacing,
                        units,
                        clause: self.range()?,
                    }
                } else {
                    NumberedStep::Insert {
                        replacing,
                        units,
                        ask: self.flag()?,
                    }
                }
            }
            10 if blank => NumberedStep::Unmark { ask: self.flag()? },
            11 if blank => NumberedStep::Cancel,
            12 if blank => NumberedStep::Answer {
                question: u64::from_le_bytes(self.take()?),
                accept: self.flag()?,
            },
            13 if blank => NumberedStep::Undo,
            14 if blank => NumberedStep::Redo,
            15 if blank => NumberedStep::BreakGroup,
            16 if blank => NumberedStep::ClearHistory,
            17 | 18 => {
                empty = self.some(Input::empty_texts)?;
                registrations = self.list(|input| input.registration(styles))?;
                let typing = self.some(Input::id)?;
                if tag == 17 {
                    if !units.is_empty() {
                        return None;
                    }
                    NumberedStep::Restyle {
                        range,
                        runs,
                        typing,
                    }
                } else {
                    NumberedStep::Replace {
                        range,
                        units,
                        runs,
                        typing,
                        remember: self.flag()?,
                    }
                }
            }
            _ => return None,
        };
        Some(Change::Numbered {
            registrations,
            empty,
            step,
        })
    }
}

impl Output {
    fn replacement(&mut self, range: &Range<usize>, units: &[u16], runs: &[Run<usize>]) {
        self.range(range);
        self.list(units.iter(), |out, unit| out.0.extend(unit.to_le_bytes()));
        self.list(runs.iter(), |out, run| {
            out.count(run.text);
            out.count(run.number as usize);
        });
    }

    pub(super) fn live(&mut self, layout: &Layout) {
        let selection = layout.selection();
        self.count(selection.anchor);
        self.count(selection.head);
        self.flag(selection.upstream);
        self.some(selection.goal, Output::point);
        self.some(layout.marked().as_ref(), Output::range);
        self.count(layout.typing_number().unwrap() as usize);
        self.flag(layout.can_undo());
        self.flag(layout.can_redo());
        self.some(layout.last_edit(), |out, (old, new)| {
            let text = layout.text();
            let runs: Vec<_> = text.numbers(new.clone()).collect();
            out.replacement(&old, &text.units()[new], &runs);
        });
        self.some(layout.change_question(), |out, (id, range, units, runs)| {
            out.0.extend(id.to_le_bytes());
            out.replacement(&range, units, runs);
        });
    }
}
