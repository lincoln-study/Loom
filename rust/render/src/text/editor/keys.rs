use super::{layout::Layout, selection::Shown};
use loom_runtime::controls::{
    Point,
    characters::WordMap,
    editing::{Caret, Editing, Motion, MotionKind, TextGeometry, direction},
    field::TextEdit,
    typing::Segmented,
};
use std::{cell::RefCell, ops::Range};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Selection {
    pub anchor: usize,
    pub head: usize,
    pub upstream: bool,
    pub goal: Option<Point>,
}

pub struct Editor {
    pub layout: Layout,
    pub editing: Editing,
    rules: Segmented,
}

fn letters(text: &str) -> Vec<usize> {
    let mut end = 0;
    loom_strings::characters(text)
        .map(|letter| {
            end += letter.len();
            end
        })
        .collect()
}

impl Editor {
    pub fn new(layout: Layout, words: fn(&str) -> Vec<usize>) -> Self {
        Self {
            layout,
            editing: Editing::default(),
            rules: Segmented {
                clusters: letters,
                words,
            },
        }
    }

    fn begin(
        &mut self,
        selection: &Selection,
        height: f64,
    ) -> (TextEdit, Shown<'_>, &mut Editing, &Segmented) {
        let text = self.layout.text();
        let mut edit = TextEdit::new(&text.string(0..text.len()), 0, true);
        edit.select(selection.anchor, selection.head);
        self.editing.upstream = selection.upstream.then_some(edit.caret());
        self.editing.goal = selection.goal;
        (
            edit,
            Shown {
                layout: RefCell::new(&mut self.layout),
                height,
            },
            &mut self.editing,
            &self.rules,
        )
    }

    pub fn moved(
        &mut self,
        selection: &Selection,
        name: &str,
        height: f64,
        words: Option<Range<usize>>,
    ) -> Option<Selection> {
        let motion = Motion::selector(name)?;
        let (mut edit, shown, editing, rules) = self.begin(selection, height);
        if let Some(words) = words.filter(|_| motion.kind == MotionKind::Word) {
            let rtl = motion.visual && shown.right_to_left(selection.head);
            let forward = direction(
                selection.anchor,
                selection.head,
                motion.forward,
                rtl,
                motion.extending,
            )
            .forward;
            let head = if forward { words.end } else { words.start };
            return Some(Selection {
                anchor: if motion.extending {
                    selection.anchor
                } else {
                    head
                },
                head,
                ..Selection::default()
            });
        }
        editing.moved(&mut edit, rules, &shown, motion).ok()?;
        let Caret { index, upstream } = editing.caret(&edit);
        Some(Selection {
            anchor: edit.anchor(),
            head: index,
            upstream,
            goal: editing.goal,
        })
    }

    pub fn erased(
        &mut self,
        selection: &Selection,
        name: &str,
        words: Option<Range<usize>>,
    ) -> Option<Range<usize>> {
        let (edit, shown, editing, rules) = self.begin(selection, 0.);
        let range = editing.erased(&edit, rules, &shown, name).ok()??;
        let Some(words) =
            words.filter(|_| edit.selection().is_empty() && name.starts_with("deleteWord"))
        else {
            return Some(range);
        };
        Some(if name == "deleteWordForward:" {
            edit.caret()..words.end
        } else {
            words.start..edit.caret()
        })
    }

    pub fn word(&self, index: usize) -> Range<usize> {
        let paragraph = self.layout.paragraph_at(index);
        let start = paragraph.start;
        let edit = TextEdit::new(&self.layout.text().string(paragraph), 0, true);
        let mut words = WordMap::default();
        _ = words.update_dictionary(&self.rules, edit.text());
        let word = words.dictionary_word(edit.snapped(index - start));
        word.start + start..word.end + start
    }
}
