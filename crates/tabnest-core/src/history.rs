//! The last things that happened, to explain a rare failure. Holds event names and window numbers,
//! never folder names, and is kept in memory only.

use std::collections::VecDeque;
use std::fmt;
use std::time::Instant;

const KEPT: usize = 200;

#[derive(Debug)]
pub struct History {
    started: Instant,
    /// Milliseconds since the start, what happened, and a window number or 0.
    events: VecDeque<(u128, &'static str, isize)>,
}

impl Default for History {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            events: VecDeque::with_capacity(KEPT),
        }
    }
}

impl History {
    /// `event` is fixed text, so nothing read from the screen can get in here. Repeats are left out.
    pub fn note(&mut self, event: &'static str, number: isize) {
        let last = self.events.back();
        if last.is_some_and(|(_, e, n)| (*e, *n) == (event, number)) {
            return;
        }
        if self.events.len() == KEPT {
            self.events.pop_front();
        }
        let time = self.started.elapsed().as_millis();
        self.events.push_back((time, event, number));
    }
}

impl fmt::Display for History {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (time, event, number) in &self.events {
            writeln!(f, "{time:>8} ms  {event}  {number}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_events_are_kept_in_order() {
        let mut history = History::default();
        for number in 0..500 {
            history.note("moved", number);
        }
        let text = history.to_string();
        let numbers: Vec<_> = text
            .lines()
            .map(|l| l.rsplit(' ').next().unwrap())
            .collect();
        assert_eq!(numbers.len(), KEPT);
        assert_eq!((numbers[0], numbers[KEPT - 1]), ("300", "499"));
    }

    #[test]
    fn repeats_are_noted_once() {
        let mut history = History::default();
        for event in ["shown", "shown", "hidden", "shown"] {
            history.note(event, 7);
        }
        assert_eq!(history.to_string().lines().count(), 3);
    }
}
