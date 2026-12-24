//! Undo as a list of whole pages. Blocks are shared between them, so a step
//! costs a pointer per block and the text of the ones it changed.

use std::time::{Duration, Instant};

use super::page::Page;

/// Typing closer together than this is one step.
const TYPING_PAUSE: Duration = Duration::from_millis(500);
/// How far back undo goes; past this the oldest steps are dropped.
const MOST_STEPS: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Characters put in or taken out one after another.
    Typing,
    Erasing,
    /// Anything else, always undone by itself.
    Whole,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Page>,
    redo: Vec<Page>,
    last: Option<(Step, Instant)>,
}

impl History {
    /// Notes an edit that has just been made, given the page before it.
    pub fn record(&mut self, before: Page, step: Step, now: Instant) {
        self.redo.clear();
        let joins = step != Step::Whole
            && self.last.is_some_and(|(last, at)| last == step && now - at < TYPING_PAUSE);
        self.last = Some((step, now));
        if joins {
            return;
        }
        if self.undo.len() == MOST_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(before);
    }

    /// Ends the current run of typing, as moving the caret does.
    pub fn pause(&mut self) {
        self.last = None;
    }

    pub fn undo(&mut self, page: &mut Page) -> bool {
        Self::step(&mut self.undo, &mut self.redo, page, &mut self.last)
    }

    pub fn redo(&mut self, page: &mut Page) -> bool {
        Self::step(&mut self.redo, &mut self.undo, page, &mut self.last)
    }

    fn step(
        from: &mut Vec<Page>,
        to: &mut Vec<Page>,
        page: &mut Page,
        last: &mut Option<(Step, Instant)>,
    ) -> bool {
        *last = None;
        let Some(earlier) = from.pop() else {
            return false;
        };
        to.push(page.clone());
        page.restore(earlier);
        true
    }
}
