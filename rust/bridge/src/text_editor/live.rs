use super::*;

impl Input<'_> {
    pub(super) fn event(&mut self, tag: u8) -> Option<Event> {
        Some(match tag {
            27 => Event::Key {
                code: self.count()?.try_into().ok()?,
                letter: self.take::<1>()?[0],
                flags: self.id()?,
                host: self.flag()?,
                height: self.number()?,
                windows: self.flag()?,
                ask: self.flag()?,
                filter: self.flag()?,
            },
            28 => Event::Move {
                selector: self.text()?,
                height: self.number()?,
                windows: self.flag()?,
                filter: self.flag()?,
            },
            29 => Event::Delete {
                selector: self.text()?,
                windows: self.flag()?,
                ask: self.flag()?,
            },
            30 => Event::Click {
                point: self.point()?,
                clicks: self.take::<1>()?[0],
                extend: self.flag()?,
                origin: self.some(Input::range)?,
                filter: self.flag()?,
            },
            _ => return None,
        })
    }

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
            7 | 32 if blank => Event::selection(
                Selection {
                    anchor: self.count()?,
                    head: self.count()?,
                    upstream: self.flag()?,
                    goal: self.some(Input::point)?,
                },
                tag == 32,
            ),
            8 | 9 if runs.is_empty() => {
                if self.flag()? {
                    return None;
                }
                registrations = self.list(|input| input.registration(styles))?;
                let typing = self.some(Input::id)?;
                let replacing = match self.take()? {
                    [0] if range == (0..0) => None,
                    [1] => Some(range),
                    _ => return None,
                };
                if tag == 8 {
                    NumberedStep::Mark {
                        typing,
                        replacing,
                        units,
                        clause: self.range()?,
                        ask: self.flag()?,
                    }
                } else {
                    NumberedStep::Insert {
                        typing,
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
            16 if blank => {
                NumberedStep::ClearHistory(self.some(|i| Some(u64::from_le_bytes(i.take()?)))?)
            }
            19 if blank => NumberedStep::BeginGroup,
            20 if blank => NumberedStep::EndGroup,
            21 if blank => NumberedStep::Register {
                owner: self.some(|i| Some(u64::from_le_bytes(i.take()?)))?,
                action: u64::from_le_bytes(self.take()?),
            },
            22 if blank => NumberedStep::ContinueHistory,
            31 if units.is_empty() && runs.is_empty() => NumberedStep::Filtered {
                range,
                question: u64::from_le_bytes(self.take()?),
            },
            23 if runs.is_empty() => NumberedStep::Correct {
                range,
                units,
                token: u64::from_le_bytes(self.take()?),
                quotes: self.flag()?,
                ask: self.flag()?,
            },
            26 if units.is_empty() && runs.is_empty() => NumberedStep::Drop {
                source: range,
                target: self.count()?,
                moving: self.flag()?,
                ask: self.flag()?,
            },
            17 | 18 | 24 | 33 => {
                empty = self.some(Input::empty_texts)?;
                registrations = self.list(|input| input.registration(styles))?;
                let typing = self.some(Input::id)?;
                if tag == 33 {
                    if empty.is_some() || typing.is_some() || range.start != 0 {
                        return None;
                    }
                    NumberedStep::Reset { range, units, runs }
                } else if tag == 24 {
                    if empty.is_some() || typing.is_some() {
                        return None;
                    }
                    NumberedStep::Propose { range, units, runs }
                } else if tag == 17 {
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
                        remember: true,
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
        self.some(layout.typing_group(), Output::flag);
        self.count(layout.grouping_level());
        self.some(layout.history_action(), |out, id| {
            out.0.extend(id.to_le_bytes())
        });
        let held: Vec<_> = layout.held_actions().collect();
        self.list(held.into_iter(), |out, id| out.0.extend(id.to_le_bytes()));
        self.some(layout.last_edit(), |out, (old, new)| {
            let text = layout.text();
            let runs: Vec<_> = text.numbers(new.clone()).collect();
            out.replacement(&old, &text.units()[new], &runs);
        });
    }

    pub(super) fn disposition(
        &mut self,
        layout: &Layout,
        key: Option<KeyResult>,
        outstanding: Option<u64>,
    ) {
        match key {
            Some(KeyResult::Ignored) => self.0.push(0),
            Some(KeyResult::Command(name)) => {
                self.0.push(2);
                self.count(name.len());
                self.0.extend_from_slice(name.as_bytes());
            }
            _ => {
                if let Some((id, pose)) = layout
                    .selection_question()
                    .filter(|q| Some(q.0) != outstanding)
                {
                    self.0.push(3);
                    self.0.extend(id.to_le_bytes());
                    self.range(&(pose.anchor.min(pose.head)..pose.anchor.max(pose.head)));
                } else if let Some((id, range, units, runs)) = layout
                    .change_question()
                    .filter(|q| Some(q.0) != outstanding)
                {
                    self.0.push(4);
                    self.0.extend(id.to_le_bytes());
                    self.replacement(&range, units, runs);
                } else {
                    self.0.push(1);
                }
            }
        }
    }
}

use loom_runtime::controls::input_keys::{self, System};

pub(super) enum Event {
    Key {
        code: u16,
        letter: u8,
        flags: u32,
        host: bool,
        height: f64,
        windows: bool,
        ask: bool,
        filter: bool,
    },
    Move {
        selector: String,
        height: f64,
        windows: bool,
        filter: bool,
    },
    Delete {
        selector: String,
        windows: bool,
        ask: bool,
    },
    Click {
        point: Point,
        clicks: u8,
        extend: bool,
        origin: Option<Range<usize>>,
        filter: bool,
    },
}

pub(super) enum KeyResult {
    Ignored,
    Handled,
    Command(&'static str),
}

impl Event {
    fn selection(pose: Selection, filter: bool) -> NumberedStep {
        if filter {
            NumberedStep::OfferSelection(pose)
        } else {
            NumberedStep::Select(pose)
        }
    }

    fn movement(
        editor: &mut Editor,
        selector: &str,
        windows: bool,
        height: f64,
        filter: bool,
    ) -> Option<NumberedStep> {
        editor.editing.windows = windows;
        editor.editing.mac = false;
        let words = Words::Dictionary(crate::page::interaction::field_rules(None).words);
        let pose = editor.moved(&editor.layout.selection(), selector, height, &words)?;
        Some(Self::selection(pose, filter))
    }

    fn erase(editor: &mut Editor, selector: &str, windows: bool, ask: bool) -> NumberedStep {
        editor.editing.windows = windows;
        editor.editing.mac = false;
        let words = Words::Dictionary(crate::page::interaction::field_rules(None).words);
        let selection = editor.layout.selection();
        match editor.erased(&selection, selector, &words) {
            Some(range) if !range.is_empty() => NumberedStep::Erase { range, ask },
            _ => NumberedStep::Inspect,
        }
    }

    pub(super) fn resolve(self, editor: &mut Editor) -> Option<(NumberedStep, KeyResult)> {
        let old = editor.layout.selection();
        let step = match self {
            Self::Key {
                code,
                letter,
                flags,
                host,
                height,
                windows,
                ask,
                filter,
            } => {
                let system = if windows {
                    System::Windows
                } else {
                    System::Linux
                };
                let bytes = [letter];
                let Some(command) = input_keys::editor_command(
                    system,
                    code,
                    std::str::from_utf8(&bytes).ok(),
                    flags,
                ) else {
                    return Some((NumberedStep::Inspect, KeyResult::Ignored));
                };
                if host || editor.layout.marked().is_some() {
                    return Some((NumberedStep::Inspect, KeyResult::Command(command)));
                }
                if command.starts_with("move") || command.starts_with("page") {
                    Self::movement(editor, command, windows, height, filter)?
                } else if command.starts_with("delete") {
                    Self::erase(editor, command, windows, ask)
                } else if command == "selectAll:" {
                    Self::selection(
                        Selection {
                            head: editor.layout.text().len(),
                            ..Selection::default()
                        },
                        filter,
                    )
                } else {
                    return Some((NumberedStep::Inspect, KeyResult::Command(command)));
                }
            }
            Self::Move {
                selector,
                height,
                windows,
                filter,
            } => Self::movement(editor, &selector, windows, height, filter)?,
            Self::Delete {
                selector,
                windows,
                ask,
            } => Self::erase(editor, &selector, windows, ask),
            Self::Click {
                point,
                clicks,
                extend,
                origin,
                filter,
            } => {
                let hit = editor.layout.pick(point);
                let length = editor.layout.text().len();
                let target = match clicks {
                    1 => hit.index..hit.index,
                    2 if length > 0 => {
                        let words =
                            Words::Dictionary(crate::page::interaction::field_rules(None).words);
                        let at = hit.character.min(length - 1);
                        let word = editor.moved(
                            &Selection {
                                anchor: at,
                                head: at,
                                ..Selection::default()
                            },
                            "selectWord:",
                            0.,
                            &words,
                        )?;
                        word.anchor..word.head
                    }
                    2 => 0..0,
                    3 => editor.layout.paragraph_at(hit.index),
                    _ => return None,
                };
                let pose = if let Some(origin) = origin {
                    if origin.end > length {
                        return None;
                    }
                    let start = origin.start.min(target.start);
                    let end = origin.end.max(target.end);
                    let (anchor, head) = if target.start < origin.start {
                        (end, start)
                    } else {
                        (start, end)
                    };
                    Selection {
                        anchor,
                        head,
                        ..Selection::default()
                    }
                } else {
                    Selection {
                        anchor: if extend && clicks == 1 {
                            old.anchor
                        } else {
                            target.start
                        },
                        head: target.end,
                        upstream: clicks == 1 && !extend && hit.upstream,
                        goal: None,
                    }
                };
                Self::selection(pose, filter)
            }
        };
        Some((step, KeyResult::Handled))
    }
}
