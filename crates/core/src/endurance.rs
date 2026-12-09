//! Endurance: how your speed holds up over a long (endless) session. Typing time
//! is cut into equal windows; the speed in each shows whether you slow down as you
//! tire, and the first and last fifth of the session give the overall change.

use serde::{Deserialize, Serialize};

use crate::engine::Keystroke;

/// Sessions shorter than this have no endurance profile.
pub const MIN_DURATION_MS: f64 = 60_000.0;

/// Window lengths to choose from, in seconds.
const WINDOW_SIZES_S: [f64; 6] = [15.0, 30.0, 60.0, 120.0, 300.0, 600.0];

/// Most windows in a profile.
const MAX_WINDOWS: f64 = 30.0;

/// Share of your opening pace that counts as keeping it.
const HELD: f64 = 0.9;

/// One window of typing time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// Seconds of typing time at the end of the window.
    pub t: f64,
    /// Net words per minute in the window.
    pub wpm: f64,
    /// Percent of key presses in the window that were correct.
    pub accuracy: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Endurance {
    /// Length of each window, in seconds (the last may be a little longer or shorter).
    pub window_s: f64,
    pub windows: Vec<Window>,
    /// Speed and accuracy over the first fifth of the session.
    pub start_wpm: f64,
    pub start_accuracy: f64,
    /// Speed and accuracy over the last fifth.
    pub end_wpm: f64,
    pub end_accuracy: f64,
    /// How much faster (+) or slower (-) the last fifth was than the first, in percent.
    pub change_pct: f64,
    /// The fastest window, and when it ended (seconds).
    pub peak_wpm: f64,
    pub peak_t: f64,
    /// Trend of the window speeds (least squares), in WPM per 10 minutes.
    pub trend_per_10min: f64,
    /// Typing time (seconds) up to the end of the last window in which you were
    /// still at 90% of your opening pace or more. Each window counts as the median
    /// of itself and its neighbours, so a single burst or stumble doesn't decide
    /// it. `None` if you held the pace to the end.
    pub pace_held_s: Option<f64>,
}

impl Endurance {
    /// One line on how your speed held up.
    pub fn verdict(&self) -> String {
        let c = self.change_pct;
        if c.abs() < 5.0 {
            "Steady: your last fifth was as fast as your first.".into()
        } else if c < 0.0 {
            format!(
                "You slowed down {:.0}% from the first fifth to the last.",
                -c
            )
        } else {
            format!("You sped up {c:.0}% from the first fifth to the last.")
        }
    }
}

/// The window length for a session: the shortest that gives at most 30 windows.
pub fn window_for(duration_ms: f64) -> f64 {
    let secs = duration_ms / 1000.0;
    WINDOW_SIZES_S
        .iter()
        .copied()
        .find(|w| secs / w <= MAX_WINDOWS)
        .unwrap_or(WINDOW_SIZES_S[WINDOW_SIZES_S.len() - 1])
}

/// Speed and accuracy in consecutive windows of `window_s` seconds of typing time.
/// A last stretch shorter than half a window joins the window before it.
pub fn windows(keys: &[Keystroke], duration_ms: f64, window_s: f64) -> Vec<Window> {
    let w_ms = window_s * 1000.0;
    if duration_ms <= 0.0 || w_ms <= 0.0 {
        return Vec::new();
    }
    let full = (duration_ms / w_ms).floor() as usize;
    let rest = duration_ms - full as f64 * w_ms;
    let n = if rest >= w_ms / 2.0 || full == 0 {
        full + 1
    } else {
        full
    };
    let mut correct = vec![0u32; n];
    let mut all = vec![0u32; n];
    for k in keys {
        let i = ((k.t_ms.max(0.0) / w_ms) as usize).min(n - 1);
        all[i] += 1;
        if k.correct {
            correct[i] += 1;
        }
    }
    (0..n)
        .map(|i| {
            let from = i as f64 * w_ms;
            let to = if i + 1 == n { duration_ms } else { from + w_ms };
            Window {
                t: to / 1000.0,
                wpm: correct[i] as f64 / 5.0 / ((to - from).max(1.0) / 60_000.0),
                accuracy: accuracy(correct[i], all[i]),
            }
        })
        .collect()
}

fn accuracy(correct: u32, all: u32) -> f64 {
    if all == 0 {
        100.0
    } else {
        correct as f64 * 100.0 / all as f64
    }
}

/// Speed and accuracy between two times (ms of typing time).
fn span(keys: &[Keystroke], from: f64, to: f64, last: bool) -> (f64, f64) {
    let inside = |k: &&Keystroke| k.t_ms >= from && (k.t_ms < to || last);
    let all = keys.iter().filter(inside).count() as u32;
    let correct = keys.iter().filter(inside).filter(|k| k.correct).count() as u32;
    let wpm = correct as f64 / 5.0 / ((to - from).max(1.0) / 60_000.0);
    (wpm, accuracy(correct, all))
}

/// The endurance profile of a session `duration_ms` long (typing time), or `None`
/// if it's shorter than [`MIN_DURATION_MS`].
pub fn profile(keys: &[Keystroke], duration_ms: f64) -> Option<Endurance> {
    if duration_ms < MIN_DURATION_MS || keys.is_empty() {
        return None;
    }
    let window_s = window_for(duration_ms);
    let windows = windows(keys, duration_ms, window_s);
    let fifth = duration_ms / 5.0;
    let (start_wpm, start_accuracy) = span(keys, 0.0, fifth, false);
    let (end_wpm, end_accuracy) = span(keys, duration_ms - fifth, duration_ms, true);
    let change_pct = if start_wpm > 0.0 {
        (end_wpm - start_wpm) / start_wpm * 100.0
    } else {
        0.0
    };
    let peak = windows
        .iter()
        .max_by(|a, b| a.wpm.total_cmp(&b.wpm))
        .cloned()
        .unwrap_or_default();

    // Trend: least-squares slope of speed against each window's middle.
    let mids: Vec<f64> = windows
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let from = if i == 0 { 0.0 } else { windows[i - 1].t };
            (from + w.t) / 2.0 / 60.0
        })
        .collect();
    let n = windows.len() as f64;
    let mx = mids.iter().sum::<f64>() / n;
    let my = windows.iter().map(|w| w.wpm).sum::<f64>() / n;
    let sxx: f64 = mids.iter().map(|x| (x - mx).powi(2)).sum();
    let sxy: f64 = mids
        .iter()
        .zip(&windows)
        .map(|(x, w)| (x - mx) * (w.wpm - my))
        .sum();
    let trend_per_10min = if sxx > 0.0 { sxy / sxx * 10.0 } else { 0.0 };

    // Pace held: each window's speed as the median of it and its neighbours,
    // against 90% of the opening pace. Unlike an average, the median ignores a
    // single burst or stumble and still puts a sharp drop in the right window.
    let typical: Vec<f64> = (0..windows.len())
        .map(|i| {
            let lo = i.saturating_sub(1);
            let hi = (i + 1).min(windows.len() - 1);
            let mut v: Vec<f64> = windows[lo..=hi].iter().map(|w| w.wpm).collect();
            v.sort_by(f64::total_cmp);
            if v.len() == 3 {
                v[1]
            } else {
                v.iter().sum::<f64>() / v.len() as f64
            }
        })
        .collect();
    let last_held = typical.iter().rposition(|&v| v >= start_wpm * HELD);
    let pace_held_s = match last_held {
        Some(i) if i + 1 == windows.len() => None,
        Some(i) => Some(windows[i].t),
        None => Some(0.0),
    };

    Some(Endurance {
        window_s,
        windows,
        start_wpm,
        start_accuracy,
        end_wpm,
        end_accuracy,
        change_pct,
        peak_wpm: peak.wpm,
        peak_t: peak.t,
        trend_per_10min,
        pace_held_s,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Key presses at `wpm` (all correct) for `secs` seconds from `from_s`.
    fn steady(from_s: f64, secs: f64, wpm: f64) -> Vec<Keystroke> {
        let gap_ms = 60_000.0 / (wpm * 5.0);
        let n = (secs * 1000.0 / gap_ms).round() as usize;
        (0..n)
            .map(|i| Keystroke {
                pos: 0,
                expected: 'a',
                typed: 'a',
                t_ms: from_s * 1000.0 + i as f64 * gap_ms,
                dt_ms: Some(gap_ms),
                first: true,
                correct: true,
                after_error: false,
            })
            .collect()
    }

    #[test]
    fn window_length_grows_with_the_session() {
        assert_eq!(window_for(60_000.0), 15.0);
        assert_eq!(window_for(7.5 * 60_000.0), 15.0);
        assert_eq!(window_for(10.0 * 60_000.0), 30.0);
        assert_eq!(window_for(30.0 * 60_000.0), 60.0);
        assert_eq!(window_for(60.0 * 60_000.0), 120.0);
        assert_eq!(window_for(10.0 * 3_600_000.0), 600.0);
    }

    #[test]
    fn windows_measure_each_stretch_and_absorb_a_short_tail() {
        // 60 wpm for 30 s, then 30 wpm for 35 s: 65 s in 15 s windows. The last
        // 5 s joins the window before it.
        let mut keys = steady(0.0, 30.0, 60.0);
        keys.extend(steady(30.0, 35.0, 30.0));
        let w = windows(&keys, 65_000.0, 15.0);
        assert_eq!(w.len(), 4);
        assert!((w[0].wpm - 60.0).abs() < 1.0, "{w:?}");
        assert!((w[2].wpm - 30.0).abs() < 1.0, "{w:?}");
        assert!((w[3].wpm - 30.0).abs() < 1.0, "{w:?}");
        assert_eq!(w[3].t, 65.0);
        // A tail of half a window or more is a window of its own.
        assert_eq!(windows(&keys, 70_000.0, 15.0).len(), 5);
        // Mistakes lower a window's accuracy.
        keys[0].correct = false;
        assert!(windows(&keys, 65_000.0, 15.0)[0].accuracy < 100.0);
    }

    #[test]
    fn a_tiring_typist_slows_down() {
        // Ten minutes: 70 wpm for four, then 65, then 50 for the last three.
        let mut keys = steady(0.0, 240.0, 70.0);
        keys.extend(steady(240.0, 180.0, 65.0));
        keys.extend(steady(420.0, 180.0, 50.0));
        let e = profile(&keys, 600_000.0).unwrap();
        assert_eq!(e.window_s, 30.0);
        assert_eq!(e.windows.len(), 20);
        assert!((e.start_wpm - 70.0).abs() < 1.0, "{e:?}");
        assert!((e.end_wpm - 50.0).abs() < 1.0, "{e:?}");
        assert!((e.change_pct + 28.6).abs() < 1.5, "{e:?}");
        assert!(e.trend_per_10min < -15.0, "{e:?}");
        assert!((e.peak_wpm - 70.0).abs() < 1.0);
        // 65 is over 90% of 70; the pace is lost when it drops to 50 at 7 minutes.
        assert_eq!(e.pace_held_s, Some(420.0));
        assert!(e.verdict().contains("slowed down 29%"), "{}", e.verdict());
    }

    #[test]
    fn one_stumble_or_burst_does_not_decide_the_pace_held() {
        // Seven minutes in 15 s windows: 60 wpm with one slow window at 2:00, down
        // to 40 from 4:00, with one fast window at 5:30.
        let mut keys = steady(0.0, 120.0, 60.0);
        keys.extend(steady(120.0, 15.0, 30.0));
        keys.extend(steady(135.0, 105.0, 60.0));
        keys.extend(steady(240.0, 90.0, 40.0));
        keys.extend(steady(330.0, 15.0, 60.0));
        keys.extend(steady(345.0, 75.0, 40.0));
        let e = profile(&keys, 420_000.0).unwrap();
        assert_eq!(e.window_s, 15.0);
        assert!((e.start_wpm - 60.0).abs() < 1.0, "{e:?}");
        assert_eq!(e.pace_held_s, Some(240.0));
    }

    #[test]
    fn a_steady_typist_holds_the_pace() {
        let keys = steady(0.0, 300.0, 55.0);
        let e = profile(&keys, 300_000.0).unwrap();
        assert!(e.change_pct.abs() < 2.0, "{e:?}");
        assert!(e.trend_per_10min.abs() < 1.0, "{e:?}");
        assert_eq!(e.pace_held_s, None);
        assert!(e.verdict().starts_with("Steady"));
    }

    #[test]
    fn short_sessions_have_no_profile() {
        assert!(profile(&steady(0.0, 50.0, 60.0), 50_000.0).is_none());
        assert!(profile(&[], 120_000.0).is_none());
        assert!(windows(&[], 0.0, 15.0).is_empty());
    }
}
