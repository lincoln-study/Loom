use std::ops::Range;

#[derive(Clone, Debug)]
pub struct Marks<T> {
    runs: Vec<(Range<usize>, T)>,
}

impl<T> Default for Marks<T> {
    fn default() -> Self {
        Self { runs: Vec::new() }
    }
}

impl<T: Copy + PartialEq> Marks<T> {
    pub fn runs(&self) -> &[(Range<usize>, T)] {
        &self.runs
    }

    pub fn at(&self, index: usize) -> Option<&(Range<usize>, T)> {
        self.runs
            .get(self.runs.partition_point(|run| run.0.end <= index))
            .filter(|run| run.0.start <= index)
    }

    pub fn within(&self, range: Range<usize>) -> &[(Range<usize>, T)] {
        let first = self.runs.partition_point(|run| run.0.end <= range.start);
        let end = self.runs.partition_point(|run| run.0.start < range.end);
        self.runs.get(first..end).unwrap_or_default()
    }

    pub fn set(&mut self, range: Range<usize>, value: Option<T>) {
        if range.is_empty() {
            return;
        }
        self.clear(&range);
        if let Some(value) = value {
            let at = self.runs.partition_point(|run| run.0.start <= range.start);
            self.insert((range, value), at);
        }
    }

    fn clear(&mut self, range: &Range<usize>) {
        let first = self.runs.partition_point(|run| run.0.end <= range.start);
        let end = self.runs.partition_point(|run| run.0.start < range.end);
        if first >= end {
            return;
        }
        let kept: Vec<_> = self.runs[first..end]
            .iter()
            .flat_map(|(run, value)| {
                [run.start..range.start, range.end..run.end].map(|part| (part, *value))
            })
            .filter(|(part, _)| !part.is_empty())
            .collect();
        self.runs.splice(first..end, kept);
    }

    pub fn edit(&mut self, range: Range<usize>, length: usize) {
        if self.runs.is_empty() {
            return;
        }
        if !range.is_empty() {
            self.clear(&range);
        }
        let moved = |at: usize| at - range.end + range.start + length;
        for (run, value) in std::mem::take(&mut self.runs) {
            let parts = if run.end <= range.start {
                [run, 0..0]
            } else if run.start >= range.end {
                [moved(run.start)..moved(run.end), 0..0]
            } else {
                [run.start..range.start, moved(range.end)..moved(run.end)]
            };
            for part in parts.into_iter().filter(|part| !part.is_empty()) {
                self.insert((part, value), self.runs.len());
            }
        }
    }

    fn insert(&mut self, mut run: (Range<usize>, T), mut at: usize) {
        if self
            .runs
            .get(at)
            .is_some_and(|next| next.1 == run.1 && next.0.start == run.0.end)
        {
            run.0.end = self.runs.remove(at).0.end;
        }
        if at > 0 && self.runs[at - 1].1 == run.1 && self.runs[at - 1].0.end == run.0.start {
            at -= 1;
            run.0.start = self.runs.remove(at).0.start;
        }
        self.runs.insert(at, run);
    }
}
