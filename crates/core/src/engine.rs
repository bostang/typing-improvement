//! The typing session state machine.
//!
//! The UI feeds it key presses with a timestamp (milliseconds from any monotonic
//! clock, e.g. `performance.now()`); the engine tracks per-character state and records
//! every keystroke for later analysis. It never touches the DOM, so it is fully
//! unit-testable.

use serde::{Deserialize, Serialize};

/// How mistakes are handled while typing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorMode {
    /// The cursor only advances on the correct key; every wrong press is recorded.
    /// Builds accuracy-first habits and gives the cleanest per-key data.
    #[default]
    StopOnError,
    /// Wrong characters are accepted (shown in red) and can be fixed with Backspace.
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharState {
    Pending,
    Correct,
    /// Correct now, but a mistake was made at this position first.
    Corrected,
    Wrong,
}

impl CharState {
    pub fn is_ok(self) -> bool {
        matches!(self, CharState::Correct | CharState::Corrected)
    }
}

/// One character key press.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keystroke {
    /// Position in the target text.
    pub pos: usize,
    pub expected: char,
    pub typed: char,
    /// Milliseconds since the first keystroke of the session.
    pub t_ms: f64,
    /// Milliseconds since the previous key press (`None` for the very first).
    pub dt_ms: Option<f64>,
    /// First attempt at this position (later attempts are corrections).
    pub first: bool,
    pub correct: bool,
    /// The previous key press was a mistake or a Backspace, so `dt_ms` includes
    /// recovery time and should not count as this key's speed.
    pub after_error: bool,
}

/// Which positions need re-rendering after an input event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Update {
    pub changed: Vec<usize>,
    pub finished: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LiveStats {
    pub wpm: f64,
    pub accuracy: f64,
    pub progress: f64,
    pub elapsed_ms: f64,
    pub errors: u32,
}

#[derive(Clone, Debug)]
pub struct Session {
    target: Vec<char>,
    mode: ErrorMode,
    states: Vec<CharState>,
    typed: Vec<Option<char>>,
    ever_wrong: Vec<bool>,
    attempted: Vec<bool>,
    cursor: usize,
    correct_in_place: usize,
    error_count: u32,
    start_ms: Option<f64>,
    end_ms: Option<f64>,
    last_ms: Option<f64>,
    last_was_error: bool,
    keystrokes: Vec<Keystroke>,
    backspaces: u32,
}

impl Session {
    pub fn new(text: &str, mode: ErrorMode) -> Self {
        let target: Vec<char> = text.chars().collect();
        let n = target.len();
        Session {
            target,
            mode,
            states: vec![CharState::Pending; n],
            typed: vec![None; n],
            ever_wrong: vec![false; n],
            attempted: vec![false; n],
            cursor: 0,
            correct_in_place: 0,
            error_count: 0,
            start_ms: None,
            end_ms: None,
            last_ms: None,
            last_was_error: false,
            keystrokes: Vec::new(),
            backspaces: 0,
        }
    }

    pub fn target(&self) -> &[char] {
        &self.target
    }
    pub fn len(&self) -> usize {
        self.target.len()
    }
    pub fn is_empty(&self) -> bool {
        self.target.is_empty()
    }
    pub fn mode(&self) -> ErrorMode {
        self.mode
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn state(&self, i: usize) -> CharState {
        self.states[i]
    }
    pub fn typed_at(&self, i: usize) -> Option<char> {
        self.typed[i]
    }
    pub fn ever_wrong(&self, i: usize) -> bool {
        self.ever_wrong[i]
    }
    pub fn keystrokes(&self) -> &[Keystroke] {
        &self.keystrokes
    }
    pub fn backspaces(&self) -> u32 {
        self.backspaces
    }
    pub fn correct_chars(&self) -> usize {
        self.correct_in_place
    }
    pub fn is_started(&self) -> bool {
        self.start_ms.is_some()
    }
    pub fn is_finished(&self) -> bool {
        self.end_ms.is_some()
    }

    /// Duration from the first keystroke to the last (or to the finish).
    pub fn duration_ms(&self) -> f64 {
        match (self.start_ms, self.end_ms.or(self.last_ms)) {
            (Some(s), Some(e)) => (e - s).max(1.0),
            _ => 0.0,
        }
    }

    pub fn elapsed_ms(&self, now: f64) -> f64 {
        match self.start_ms {
            None => 0.0,
            Some(s) => (self.end_ms.unwrap_or(now) - s).max(0.0),
        }
    }

    fn set_state(&mut self, i: usize, s: CharState) {
        let was = self.states[i].is_ok();
        let is = s.is_ok();
        if was && !is {
            self.correct_in_place -= 1;
        } else if !was && is {
            self.correct_in_place += 1;
        }
        self.states[i] = s;
    }

    /// Feed one printable character.
    pub fn type_char(&mut self, c: char, now: f64) -> Update {
        if self.is_finished() || self.target.is_empty() {
            return Update::default();
        }
        let start = *self.start_ms.get_or_insert(now);
        let i = self.cursor;
        let expected = self.target[i];
        let first = !self.attempted[i];
        self.attempted[i] = true;
        let correct = c == expected;
        let dt_ms = self.last_ms.map(|l| (now - l).max(0.0));
        self.keystrokes.push(Keystroke {
            pos: i,
            expected,
            typed: c,
            t_ms: now - start,
            dt_ms,
            first,
            correct,
            after_error: self.last_was_error,
        });
        self.last_ms = Some(now);
        self.last_was_error = !correct;
        if !correct {
            self.ever_wrong[i] = true;
            self.error_count += 1;
        }
        let ok_state = if self.ever_wrong[i] {
            CharState::Corrected
        } else {
            CharState::Correct
        };
        match self.mode {
            ErrorMode::StopOnError => {
                if correct {
                    self.set_state(i, ok_state);
                    self.cursor += 1;
                } else {
                    self.set_state(i, CharState::Wrong);
                }
            }
            ErrorMode::Free => {
                self.typed[i] = Some(c);
                self.set_state(i, if correct { ok_state } else { CharState::Wrong });
                self.cursor += 1;
            }
        }
        let mut changed = vec![i];
        if self.cursor != i && self.cursor < self.target.len() {
            changed.push(self.cursor);
        }
        let finished = self.cursor >= self.target.len();
        if finished {
            self.end_ms = Some(now);
        }
        Update { changed, finished }
    }

    /// Backspace (only in [`ErrorMode::Free`]). `whole_word` deletes back to the start
    /// of the current word, like Ctrl+Backspace in an editor.
    pub fn backspace(&mut self, whole_word: bool, now: f64) -> Update {
        if self.mode != ErrorMode::Free || self.is_finished() || self.cursor == 0 {
            return Update::default();
        }
        let old = self.cursor;
        let mut j = old;
        if whole_word {
            while j > 0 && self.target[j - 1] == ' ' {
                j -= 1;
            }
            while j > 0 && self.target[j - 1] != ' ' {
                j -= 1;
            }
        } else {
            j -= 1;
        }
        let mut changed = Vec::with_capacity(old - j + 1);
        for p in j..old {
            self.typed[p] = None;
            self.set_state(p, CharState::Pending);
            changed.push(p);
        }
        if old < self.target.len() {
            changed.push(old);
        }
        self.cursor = j;
        self.backspaces += 1;
        self.last_ms = Some(now);
        self.last_was_error = true;
        Update {
            changed,
            finished: false,
        }
    }

    pub fn live(&self, now: f64) -> LiveStats {
        let elapsed_ms = self.elapsed_ms(now);
        let minutes = elapsed_ms / 60_000.0;
        let wpm = if elapsed_ms >= 1000.0 {
            self.correct_in_place as f64 / 5.0 / minutes
        } else {
            0.0
        };
        let total = self.keystrokes.len() as f64;
        let accuracy = if total == 0.0 {
            100.0
        } else {
            (total - self.error_count as f64) * 100.0 / total
        };
        let progress = if self.target.is_empty() {
            0.0
        } else {
            self.cursor as f64 / self.target.len() as f64
        };
        LiveStats {
            wpm,
            accuracy,
            progress,
            elapsed_ms,
            errors: self.error_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type_str(s: &mut Session, text: &str, t0: f64, step: f64) -> f64 {
        let mut t = t0;
        for c in text.chars() {
            s.type_char(c, t);
            t += step;
        }
        t
    }

    #[test]
    fn stop_on_error_only_advances_on_correct_key() {
        let mut s = Session::new("ab", ErrorMode::StopOnError);
        let u = s.type_char('x', 0.0);
        assert_eq!(u.changed, vec![0]);
        assert_eq!(s.cursor(), 0);
        assert_eq!(s.state(0), CharState::Wrong);
        s.type_char('a', 100.0);
        assert_eq!(s.cursor(), 1);
        assert_eq!(s.state(0), CharState::Corrected);
        let u = s.type_char('b', 200.0);
        assert!(u.finished);
        assert_eq!(s.state(1), CharState::Correct);
        let ks = s.keystrokes();
        assert_eq!(ks.len(), 3);
        assert!(ks[0].first && !ks[0].correct);
        assert!(!ks[1].first && ks[1].correct && ks[1].after_error);
        assert_eq!(ks[2].dt_ms, Some(100.0));
        assert_eq!(s.duration_ms(), 200.0);
    }

    #[test]
    fn free_mode_accepts_errors_and_backspace_fixes_them() {
        let mut s = Session::new("cat", ErrorMode::Free);
        s.type_char('c', 0.0);
        s.type_char('o', 100.0);
        assert_eq!(s.cursor(), 2);
        assert_eq!(s.state(1), CharState::Wrong);
        assert_eq!(s.correct_chars(), 1);
        let u = s.backspace(false, 200.0);
        assert_eq!(u.changed, vec![1, 2]);
        assert_eq!(s.state(1), CharState::Pending);
        s.type_char('a', 300.0);
        assert_eq!(s.state(1), CharState::Corrected);
        let u = s.type_char('t', 400.0);
        assert!(u.finished);
        assert_eq!(s.correct_chars(), 3);
    }

    #[test]
    fn ctrl_backspace_deletes_whole_word() {
        let mut s = Session::new("one two", ErrorMode::Free);
        type_str(&mut s, "one tw", 0.0, 50.0);
        assert_eq!(s.cursor(), 6);
        s.backspace(true, 400.0);
        assert_eq!(s.cursor(), 4);
        s.backspace(true, 450.0);
        assert_eq!(s.cursor(), 0);
    }

    #[test]
    fn live_stats_wpm_and_accuracy() {
        let mut s = Session::new("hello world", ErrorMode::StopOnError);
        // 11 chars over 6 seconds -> (11 / 5) / 0.1 min = 22 wpm
        type_str(&mut s, "hello world", 0.0, 600.0);
        let live = s.live(10_000.0);
        assert!(s.is_finished());
        assert!((live.wpm - 22.0).abs() < 1e-9, "{}", live.wpm);
        assert_eq!(live.accuracy, 100.0);
        assert_eq!(live.progress, 1.0);
    }
}
