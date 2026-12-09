//! The typing session state machine.
//!
//! The UI feeds it key presses with a timestamp (milliseconds from any monotonic
//! clock, e.g. `performance.now()`); the engine tracks per-character state and records
//! every keystroke for later analysis. It never touches the DOM, so it is fully
//! unit-testable.
//!
//! Texts may contain line breaks (`'\n'`, typed with Enter). Like a code editor, the
//! engine fills in each line's indentation by itself, so after Enter the cursor jumps
//! to the first character to type. Those filled-in spaces never count as typed.
//!
//! An endless session ([`Session::endless`]) has no end: the app adds text as you
//! go ([`Session::extend`]) until you stop ([`Session::stop`]). Its clock runs on
//! your key presses, and a gap of more than [`ENDLESS_IDLE_MS`] between them is a
//! break that is left out, so its times and speeds are about the time you spent
//! typing.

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

/// In an endless session, a gap longer than this between key presses is a break:
/// none of it counts as typing time.
pub const ENDLESS_IDLE_MS: f64 = 5000.0;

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
    /// Milliseconds since the first keystroke of the session (not counting
    /// breaks, in an endless session).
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

/// Positions filled in automatically: the leading spaces of each line in a text
/// with line breaks (only when something follows them on that line).
fn auto_indent(target: &[char]) -> Vec<bool> {
    let mut auto = vec![false; target.len()];
    if !target.contains(&'\n') {
        return auto;
    }
    let mut line_start = 0;
    while line_start < target.len() {
        let mut j = line_start;
        while j < target.len() && (target[j] == ' ' || target[j] == '\t') {
            j += 1;
        }
        if j > line_start && j < target.len() && target[j] != '\n' {
            auto[line_start..j].fill(true);
        }
        match target[j.min(target.len())..]
            .iter()
            .position(|&c| c == '\n')
        {
            Some(k) => line_start = j + k + 1,
            None => break,
        }
    }
    auto
}

#[derive(Clone, Debug)]
pub struct Session {
    target: Vec<char>,
    mode: ErrorMode,
    /// Indentation the engine types for you (see [`auto_indent`]).
    auto: Vec<bool>,
    auto_count: usize,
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
    /// Endless practice: reaching the end of the text doesn't finish the session.
    open_ended: bool,
    /// A gap between key presses longer than this is a break.
    idle_ms: Option<f64>,
    /// Time spent in breaks.
    paused_ms: f64,
}

impl Session {
    pub fn new(text: &str, mode: ErrorMode) -> Self {
        let target: Vec<char> = text.chars().collect();
        let n = target.len();
        let auto = auto_indent(&target);
        let auto_count = auto.iter().filter(|a| **a).count();
        let mut s = Session {
            target,
            mode,
            auto,
            auto_count,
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
            open_ended: false,
            idle_ms: None,
            paused_ms: 0.0,
        };
        // A first line that starts indented begins after its indentation.
        s.skip_auto(&mut Vec::new());
        s
    }

    /// A session that goes on until you stop it. Add text with [`Session::extend`]
    /// before the cursor reaches the end; key presses past the end are ignored.
    pub fn endless(text: &str, mode: ErrorMode) -> Self {
        Session {
            open_ended: true,
            idle_ms: Some(ENDLESS_IDLE_MS),
            ..Session::new(text, mode)
        }
    }

    pub fn is_endless(&self) -> bool {
        self.open_ended
    }

    /// Characters left after the cursor.
    pub fn remaining(&self) -> usize {
        self.target.len() - self.cursor
    }

    /// Add text at the end of an endless session. Text that continues a line
    /// should start with its separator (a space, or a line break).
    pub fn extend(&mut self, more: &str) {
        if !self.open_ended || self.is_finished() || more.is_empty() {
            return;
        }
        let old_len = self.target.len();
        self.target.extend(more.chars());
        let n = self.target.len();
        self.states.resize(n, CharState::Pending);
        self.typed.resize(n, None);
        self.ever_wrong.resize(n, false);
        self.attempted.resize(n, false);
        // Indentation in the new text; the old text keeps what it had.
        let auto = auto_indent(&self.target);
        self.auto.extend_from_slice(&auto[old_len..]);
        self.auto_count += auto[old_len..].iter().filter(|a| **a).count();
        if self.cursor >= old_len {
            self.skip_auto(&mut Vec::new());
        }
    }

    /// End an endless session where you are. A word you are in the middle of is
    /// left out, with the text after it, so the session ends with your last whole
    /// word, at the time you typed it. Returns `false` (and changes nothing) when
    /// there's nothing to keep, e.g. if you stop during the first word.
    pub fn stop(&mut self) -> bool {
        if !self.open_ended || self.is_finished() {
            return false;
        }
        let mut end = self.cursor;
        let mid_word = |i: usize| {
            i > 0
                && i < self.target.len()
                && !self.target[i - 1].is_whitespace()
                && !self.target[i].is_whitespace()
        };
        if mid_word(end) {
            while end > 0 && !self.target[end - 1].is_whitespace() {
                end -= 1;
            }
        }
        let last_kept = self.keystrokes.iter().rev().find(|k| k.pos < end);
        let (Some(start), Some(last_t)) = (self.start_ms, last_kept.map(|k| k.t_ms)) else {
            return false;
        };
        self.keystrokes.retain(|k| k.pos < end);
        for v in [&mut self.ever_wrong, &mut self.attempted] {
            v.truncate(end);
        }
        self.target.truncate(end);
        self.states.truncate(end);
        self.typed.truncate(end);
        self.auto.truncate(end);
        self.auto_count = self.auto.iter().filter(|a| **a).count();
        self.correct_in_place = (0..end)
            .filter(|&i| !self.auto[i] && self.states[i].is_ok())
            .count();
        self.error_count = self.keystrokes.iter().filter(|k| !k.correct).count() as u32;
        self.cursor = end;
        // Key press times already leave out breaks, so the session now runs from
        // its first key press to the last one kept.
        self.paused_ms = 0.0;
        self.end_ms = Some(start + last_t);
        self.last_ms = self.end_ms;
        true
    }

    /// You're taking a break: an endless session with no key press for a while.
    pub fn is_idle(&self, now: f64) -> bool {
        self.end_ms.is_none()
            && matches!((self.idle_ms, self.last_ms), (Some(idle), Some(last)) if now - last > idle)
    }

    /// Net words per minute over the last `window_ms` of typing time (or all of
    /// it, if shorter). `None` before the first few seconds.
    pub fn recent_wpm(&self, now: f64, window_ms: f64) -> Option<f64> {
        let elapsed = self.elapsed_ms(now);
        if elapsed < 5000.0 {
            return None;
        }
        let from = (elapsed - window_ms).max(0.0);
        let correct = self
            .keystrokes
            .iter()
            .rev()
            .take_while(|k| k.t_ms > from)
            .filter(|k| k.correct)
            .count();
        Some(correct as f64 / 5.0 / ((elapsed - from) / 60_000.0))
    }

    pub fn target(&self) -> &[char] {
        &self.target
    }
    pub fn len(&self) -> usize {
        self.target.len()
    }
    /// Characters you type yourself (the text minus filled-in indentation).
    pub fn typeable_len(&self) -> usize {
        self.target.len() - self.auto_count
    }
    /// This position is indentation the engine fills in.
    pub fn is_auto(&self, i: usize) -> bool {
        self.auto[i]
    }
    /// The text has line breaks, so Enter is one of its keys.
    pub fn is_multiline(&self) -> bool {
        self.target.contains(&'\n')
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

    /// Duration from the first keystroke to the last (or to the finish), not
    /// counting breaks.
    pub fn duration_ms(&self) -> f64 {
        match (self.start_ms, self.end_ms.or(self.last_ms)) {
            (Some(s), Some(e)) => (e - s - self.paused_ms).max(1.0),
            _ => 0.0,
        }
    }

    /// Time since the first keystroke. In an endless session it's typing time up
    /// to your last key press, without breaks: the clock moves as you type and
    /// stands still while you don't.
    pub fn elapsed_ms(&self, now: f64) -> f64 {
        let Some(s) = self.start_ms else {
            return 0.0;
        };
        let end = match (self.end_ms, self.idle_ms, self.last_ms) {
            (Some(e), _, _) => e,
            (None, Some(_), Some(last)) => last,
            _ => now,
        };
        (end - s - self.paused_ms).max(0.0)
    }

    /// Time spent in breaks so far, including the one you may be taking now
    /// (endless sessions).
    pub fn break_ms(&self, now: f64) -> f64 {
        let current = match self.last_ms {
            Some(last) if self.is_idle(now) => now - last,
            _ => 0.0,
        };
        self.paused_ms + current
    }

    /// Time since the first keystroke, breaks included (up to the last key press,
    /// once finished).
    pub fn since_start_ms(&self, now: f64) -> f64 {
        match self.start_ms {
            None => 0.0,
            Some(s) => (self.end_ms.unwrap_or(now) - s).max(0.0),
        }
    }

    /// A gap longer than the idle limit is a break, left out of the time
    /// (endless sessions).
    fn pause_for_break(&mut self, now: f64) {
        if let (Some(idle), Some(last)) = (self.idle_ms, self.last_ms) {
            if now - last > idle {
                self.paused_ms += now - last;
            }
        }
    }

    fn set_state(&mut self, i: usize, s: CharState) {
        // Filled-in indentation never counts as typed characters.
        if !self.auto[i] {
            let was = self.states[i].is_ok();
            let is = s.is_ok();
            if was && !is {
                self.correct_in_place -= 1;
            } else if !was && is {
                self.correct_in_place += 1;
            }
        }
        self.states[i] = s;
    }

    /// Move the cursor over indentation the engine fills in.
    fn skip_auto(&mut self, changed: &mut Vec<usize>) {
        while self.cursor < self.target.len() && self.auto[self.cursor] {
            self.set_state(self.cursor, CharState::Correct);
            changed.push(self.cursor);
            self.cursor += 1;
        }
    }

    /// Feed one printable character.
    pub fn type_char(&mut self, c: char, now: f64) -> Update {
        if self.is_finished() || self.cursor >= self.target.len() {
            return Update::default();
        }
        let start = *self.start_ms.get_or_insert(now);
        self.pause_for_break(now);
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
            t_ms: now - start - self.paused_ms,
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
        self.skip_auto(&mut changed);
        if self.cursor != i && self.cursor < self.target.len() {
            changed.push(self.cursor);
        }
        let finished = !self.open_ended && self.cursor >= self.target.len();
        if finished {
            self.end_ms = Some(now);
        }
        Update { changed, finished }
    }

    /// Backspace (only in [`ErrorMode::Free`]). `whole_word` deletes back to the start
    /// of the current word, like Ctrl+Backspace in an editor. A line's filled-in
    /// indentation is deleted together with the line break before it.
    pub fn backspace(&mut self, whole_word: bool, now: f64) -> Update {
        let first_typeable = self.auto.iter().position(|a| !a).unwrap_or(self.auto.len());
        if self.mode != ErrorMode::Free || self.is_finished() || self.cursor <= first_typeable {
            return Update::default();
        }
        self.pause_for_break(now);
        let old = self.cursor;
        let mut j = old;
        if whole_word {
            while j > 0 && self.target[j - 1].is_whitespace() {
                j -= 1;
            }
            while j > 0 && !self.target[j - 1].is_whitespace() {
                j -= 1;
            }
        } else {
            j -= 1;
            while j > 0 && self.auto[j] {
                j -= 1;
            }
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
        self.skip_auto(&mut changed);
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
    fn enter_types_line_breaks_and_indentation_is_filled_in() {
        // "if x:" + Enter, then "y" indented by four spaces, then "z".
        let mut s = Session::new("if x:\n    y\nz", ErrorMode::StopOnError);
        assert!(s.is_multiline());
        assert_eq!(s.typeable_len(), 9);
        type_str(&mut s, "if x:", 0.0, 100.0);
        assert_eq!(s.cursor(), 5);
        // Space where Enter belongs is a mistake, like any wrong key.
        s.type_char(' ', 500.0);
        assert_eq!(s.cursor(), 5);
        let u = s.type_char('\n', 600.0);
        assert_eq!(s.cursor(), 10);
        assert!((6..=10).all(|i| u.changed.contains(&i)), "{u:?}");
        assert!(s.is_auto(7) && s.state(7) == CharState::Correct);
        assert_eq!(s.state(5), CharState::Corrected);
        type_str(&mut s, "y\nz", 700.0, 100.0);
        assert!(s.is_finished());
        // Filled-in spaces don't count as typed or as key presses.
        assert_eq!(s.correct_chars(), 9);
        assert_eq!(s.keystrokes().len(), 10);
        assert!(s.keystrokes().iter().all(|k| !s.is_auto(k.pos)));
    }

    #[test]
    fn backspace_removes_indentation_with_its_line_break() {
        let mut s = Session::new("a\n  b", ErrorMode::Free);
        type_str(&mut s, "a\n", 0.0, 100.0);
        assert_eq!(s.cursor(), 4);
        let u = s.backspace(false, 300.0);
        assert_eq!(s.cursor(), 1);
        assert_eq!(u.changed, vec![1, 2, 3, 4]);
        assert_eq!(s.state(2), CharState::Pending);
        assert_eq!(s.correct_chars(), 1);
        type_str(&mut s, "\nb", 400.0, 100.0);
        assert!(s.is_finished());
        assert_eq!(s.correct_chars(), 3);
    }

    #[test]
    fn ctrl_backspace_crosses_line_breaks() {
        let mut s = Session::new("one\n  two", ErrorMode::Free);
        type_str(&mut s, "one\n", 0.0, 50.0);
        assert_eq!(s.cursor(), 6);
        s.backspace(true, 300.0);
        assert_eq!(s.cursor(), 0);
        assert_eq!(s.correct_chars(), 0);
    }

    #[test]
    fn an_indented_first_line_starts_after_its_indentation() {
        let mut s = Session::new("  a\nb", ErrorMode::Free);
        assert_eq!(s.cursor(), 2);
        assert_eq!(s.state(0), CharState::Correct);
        // Nothing typed yet, so there is nothing to delete.
        assert_eq!(s.backspace(false, 0.0), Update::default());
        assert_eq!(s.backspace(true, 0.0), Update::default());
        assert_eq!(s.backspaces(), 0);
        type_str(&mut s, "a\nb", 0.0, 100.0);
        assert!(s.is_finished());
        assert_eq!(s.typeable_len(), 3);
    }

    #[test]
    fn single_line_texts_keep_their_spaces() {
        let s = Session::new("  a b", ErrorMode::StopOnError);
        assert_eq!(s.cursor(), 0);
        assert_eq!(s.typeable_len(), 5);
        assert!(!s.is_multiline());
    }

    #[test]
    fn endless_sessions_grow_and_only_end_when_stopped() {
        let mut s = Session::endless("ab", ErrorMode::StopOnError);
        assert!(s.is_endless());
        let t = type_str(&mut s, "ab", 0.0, 100.0);
        assert!(!s.is_finished());
        assert_eq!(s.remaining(), 0);
        // Past the end, keys are ignored until there's more text.
        assert_eq!(s.type_char('x', t), Update::default());
        assert_eq!(s.keystrokes().len(), 2);
        s.extend(" cd");
        assert_eq!(s.len(), 5);
        type_str(&mut s, " cd", 300.0, 100.0);
        assert_eq!(s.correct_chars(), 5);
        assert!(!s.is_finished());
        // Other sessions can't grow.
        let mut plain = Session::new("ab", ErrorMode::StopOnError);
        plain.extend(" cd");
        assert_eq!(plain.len(), 2);
        assert!(!plain.stop());
    }

    #[test]
    fn added_text_gets_its_indentation_filled_in() {
        let mut s = Session::endless("a:\n", ErrorMode::StopOnError);
        type_str(&mut s, "a:\n", 0.0, 100.0);
        assert_eq!(s.cursor(), 3);
        s.extend("  b\n    c");
        // The cursor was at the end, so it moves over the new line's indentation.
        assert_eq!(s.cursor(), 5);
        assert!(s.is_auto(3) && s.is_auto(4) && !s.is_auto(5));
        type_str(&mut s, "b\nc", 300.0, 100.0);
        assert_eq!(s.typeable_len(), 6);
        assert_eq!(s.correct_chars(), 6);
    }

    #[test]
    fn breaks_are_left_out_of_endless_sessions() {
        let mut s = Session::endless("abcde", ErrorMode::Free);
        s.type_char('a', 0.0);
        s.type_char('b', 1000.0);
        // The clock moves with your key presses...
        assert_eq!(s.elapsed_ms(1000.0), 1000.0);
        assert_eq!(s.elapsed_ms(3000.0), 1000.0);
        assert!(!s.is_idle(4000.0));
        // ...so a short hesitation counts once you go on...
        s.type_char('c', 4000.0);
        assert_eq!(s.elapsed_ms(4000.0), 4000.0);
        // ...and a break doesn't count at all.
        assert!(s.is_idle(30_000.0));
        assert_eq!(s.elapsed_ms(30_000.0), 4000.0);
        assert_eq!(s.break_ms(30_000.0), 26_000.0);
        s.type_char('d', 64_000.0);
        assert!(!s.is_idle(64_000.0));
        assert_eq!(s.keystrokes()[3].t_ms, 4000.0);
        assert_eq!(s.keystrokes()[3].dt_ms, Some(60_000.0));
        assert_eq!(s.elapsed_ms(64_500.0), 4000.0);
        assert_eq!(s.break_ms(64_500.0), 60_000.0);
        assert_eq!(s.since_start_ms(64_500.0), 64_500.0);
        assert_eq!(s.duration_ms(), 4000.0);
        // A break before a Backspace is left out too.
        s.backspace(false, 100_000.0);
        assert_eq!(s.elapsed_ms(100_000.0), 4000.0);
        assert_eq!(s.break_ms(100_000.0), 96_000.0);
        // Other sessions count every second.
        let mut plain = Session::new("abc", ErrorMode::StopOnError);
        plain.type_char('a', 0.0);
        plain.type_char('b', 60_000.0);
        assert_eq!(plain.duration_ms(), 60_000.0);
        assert!(!plain.is_idle(120_000.0));
    }

    #[test]
    fn stopping_keeps_whole_words_only() {
        let mut s = Session::endless("one two three", ErrorMode::StopOnError);
        // Nothing to keep during the first word.
        type_str(&mut s, "on", 0.0, 100.0);
        assert!(!s.stop());
        assert!(!s.is_finished());
        type_str(&mut s, "e tw", 200.0, 100.0);
        s.type_char('x', 600.0); // a mistake on the "o" of "two"
        assert!(s.stop());
        assert!(s.is_finished());
        assert_eq!(s.target().iter().collect::<String>(), "one ");
        assert_eq!(s.keystrokes().len(), 4);
        assert_eq!(s.correct_chars(), 4);
        assert_eq!(s.live(10_000.0).errors, 0);
        // It ends at the last key kept: the space, at 300 ms.
        assert_eq!(s.duration_ms(), 300.0);
        assert!(!s.stop());
        // Stopping between words keeps the last word.
        let mut s = Session::endless("one two three", ErrorMode::Free);
        type_str(&mut s, "one two", 0.0, 100.0);
        assert!(s.stop());
        assert_eq!(s.len(), 7);
        let a = crate::analysis::analyze(&s);
        assert_eq!(a.words, vec!["one", "two"]);
        assert_eq!(a.chars, 7);
    }

    #[test]
    fn recent_speed_follows_the_last_stretch() {
        let mut s = Session::endless(&"a".repeat(200), ErrorMode::StopOnError);
        assert_eq!(s.recent_wpm(0.0, 30_000.0), None);
        // 50 keys over the first minute, then 50 in the next 30 seconds.
        for i in 0..50 {
            s.type_char('a', i as f64 * 1200.0);
        }
        for i in 0..50 {
            s.type_char('a', 60_000.0 + i as f64 * 600.0);
        }
        let now = 89_400.0;
        let recent = s.recent_wpm(now, 30_000.0).unwrap();
        assert!((recent - 20.0).abs() < 0.5, "{recent}");
        assert!(s.live(now).wpm < 15.0);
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
