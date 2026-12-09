//! Endless practice: the source picker, the typing area that keeps adding text
//! until you stop, and the endurance card on the results.
//!
//! An endless session can run for hours, so its text is put on the page a piece
//! at a time, and text far behind the cursor is taken off again (the session
//! keeps it). Cells are updated directly rather than through one signal each.

use std::collections::VecDeque;
use std::time::Duration;

use leptos::prelude::*;
use leptos::{ev, html};
use typing_core::analysis::analyze;
use typing_core::endless::{EndlessSource as Source, Feed};
use typing_core::endurance::{self, MIN_DURATION_MS};
use typing_core::engine::{ErrorMode, Session, Update as KeyUpdate, ENDLESS_IDLE_MS};

use crate::charts::{LineChart, XKind};
use crate::practice::{
    blur_active_element, cell_class, cell_code, is_form_field, keep_caret_visible, show_result,
    word_groups,
};
use crate::state::{
    fmt_duration, perf_now, AppState, EndlessResult, PracticeText, TextKind, ToastKind, View,
};

/// Characters kept ready after the cursor.
const AHEAD: usize = 400;
/// Text this far behind the cursor is taken off the page.
const BEHIND: usize = 1500;
/// "Now" speed is over this much typing time.
const RECENT_MS: f64 = 60_000.0;

// ---------------------------------------------------------------- source picker

#[component]
pub fn EndlessSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;
    let sources = Source::ALL
        .iter()
        .map(|&src| {
            view! {
                <button
                    class=move || if settings.with(|s| s.endless_source == src) { "seg active" } else { "seg" }
                    on:click=move |_| settings.update(|s| s.endless_source = src)
                >
                    {src.label()}
                </button>
            }
        })
        .collect_view();
    let idle_s = (ENDLESS_IDLE_MS / 1000.0).round();
    view! {
        <div class="source-body">
            <div class="row wrap">
                <div class="segmented" aria-label="Endless text">{sources}</div>
            </div>
            <p class="muted small">{move || settings.with(|s| s.endless_source.blurb())}</p>
            <div class="row wrap">
                <button class="btn primary" on:click=move |_| state.start_endless()>"Start endless practice"</button>
            </div>
            <p class="muted small">
                "The text never runs out: type for as long as you like, for example while you listen to a podcast. "
                {format!("The clock pauses after {idle_s} seconds without typing, so breaks don't count. ")}
                "Press Esc or Stop when you're done to see how your speed held up."
            </p>
        </div>
    }
}

// ---------------------------------------------------------------- typing area

/// What the live numbers show.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Live {
    /// Typing time (breaks left out).
    elapsed_ms: f64,
    /// Time in breaks, including one going on now.
    break_ms: f64,
    wpm_now: Option<f64>,
    avg_wpm: f64,
    accuracy: f64,
    words: usize,
    errors: u32,
    idle: bool,
}

fn extra_class(c: char) -> &'static str {
    match c {
        ' ' => " sp",
        '\n' => " nl",
        _ => "",
    }
}

/// Put the text from `start` to `end` on the page, after what's there.
fn render_piece(container: &web_sys::HtmlElement, s: &Session, start: usize, end: usize) {
    let doc = document();
    let target = s.target();
    let Ok(piece) = doc.create_element("span") else {
        return;
    };
    piece.set_class_name("piece");
    for (a, b) in word_groups(&target[start..end]) {
        let Ok(word) = doc.create_element("span") else {
            return;
        };
        word.set_class_name("word");
        for (i, &c) in target.iter().enumerate().take(start + b).skip(start + a) {
            let Ok(cell) = doc.create_element("span") else {
                return;
            };
            cell.set_id(&format!("c{i}"));
            cell.set_class_name(&cell_class(cell_code(s, i), extra_class(c)));
            let shown = match c {
                '\n' => "↵".to_string(),
                c => c.to_string(),
            };
            cell.set_text_content(Some(&shown));
            let _ = word.append_child(&cell);
        }
        let _ = piece.append_child(&word);
        if target[start + b - 1] == '\n' {
            if let Ok(br) = doc.create_element("br") {
                let _ = piece.append_child(&br);
            }
        }
    }
    let _ = container.append_child(&piece);
}

/// Show the new state of the cells at `changed`.
fn paint(s: &Session, changed: &[usize]) {
    let doc = document();
    for &i in changed.iter().filter(|&&i| i < s.len()) {
        if let Some(el) = doc.get_element_by_id(&format!("c{i}")) {
            el.set_class_name(&cell_class(cell_code(s, i), extra_class(s.target()[i])));
        }
    }
}

/// Scroll to the caret at once (after text above it was taken off the page, so
/// the text doesn't jump and then glide back).
fn jump_to_caret(container: NodeRef<html::Div>, cursor: usize, context: i32) {
    let Some(el) = container.get_untracked() else {
        return;
    };
    let style = web_sys::HtmlElement::style(&el);
    let _ = style.set_property("scroll-behavior", "auto");
    keep_caret_visible(container, cursor, context);
    let _ = style.remove_property("scroll-behavior");
}

#[component]
pub fn EndlessArea(text: PracticeText) -> impl IntoView {
    let state = expect_context::<AppState>();
    let source = match text.kind {
        TextKind::Endless(s) => s,
        _ => Source::default(),
    };
    let mode = state.settings.with_untracked(|s| s.error_mode);
    let mut feed = state
        .profile
        .with_untracked(|p| Feed::new(source, p, state.seed()));
    let mut first = String::new();
    while first.chars().count() < AHEAD {
        first.push_str(&feed.next_piece());
    }
    let focus = feed.focus();
    let multiline = first.contains('\n');
    let context = if multiline { 2 } else { 1 };

    let session = StoredValue::new(Session::endless(&first, mode));
    let feed = StoredValue::new(feed);
    let text_sv = StoredValue::new(text.clone());
    // The pieces of text on the page, oldest first: (start, end).
    let shown = StoredValue::new(VecDeque::<(usize, usize)>::new());
    let finished = StoredValue::new(false);
    let first_key = StoredValue::new(None::<f64>);
    let last_key = StoredValue::new(0.0f64);
    let started = RwSignal::new(false);
    let tick = RwSignal::new(0.0f64);
    let container = NodeRef::<html::Div>::new();

    // The first text, once the passage is on the page.
    Effect::new(move |_| {
        if let Some(el) = container.get() {
            if shown.with_value(VecDeque::is_empty) {
                // When one endless session replaces another, Leptos keeps the
                // passage element, with the old text in it: start afresh.
                web_sys::Node::set_text_content(&el, None);
                el.set_scroll_top(0);
                let end = session.with_value(|s| {
                    render_piece(&el, s, 0, s.len());
                    s.len()
                });
                shown.update_value(|v| v.push_back((0, end)));
            }
        }
    });

    // Keep text ready ahead of the cursor, and take text far behind it off the page.
    let top_up = move || {
        let Some(el) = container.get_untracked() else {
            return;
        };
        if session.with_value(|s| s.remaining() < AHEAD) {
            let mut more = String::new();
            feed.update_value(|f| {
                while more.chars().count() < AHEAD {
                    more.push_str(&f.next_piece());
                }
            });
            let mut range = (0, 0);
            session.update_value(|s| {
                let start = s.len();
                s.extend(&more);
                range = (start, s.len());
            });
            session.with_value(|s| render_piece(&el, s, range.0, range.1));
            shown.update_value(|v| v.push_back(range));
        }
        let cursor = session.with_value(Session::cursor);
        let mut dropped = false;
        shown.update_value(|v| {
            while v.len() > 1 && v[0].1 + BEHIND < cursor {
                v.pop_front();
                if let Some(oldest) = el.first_element_child() {
                    oldest.remove();
                }
                dropped = true;
            }
        });
        if dropped {
            jump_to_caret(container, cursor, context);
        }
    };

    let stop = move || {
        if finished.get_value() || !started.get_untracked() {
            return;
        }
        let mut kept = false;
        session.update_value(|s| kept = s.stop());
        if !kept {
            state.toast(ToastKind::Info, "Type at least one whole word, then stop.");
            return;
        }
        finished.set_value(true);
        let (analysis, endurance, typed) = session.with_value(|s| {
            (
                analyze(s),
                endurance::profile(s.keystrokes(), s.duration_ms()),
                s.target().iter().collect::<String>(),
            )
        });
        let total_ms = first_key
            .get_value()
            .map_or(0.0, |f| last_key.get_value() - f)
            .max(analysis.duration_ms);
        let mut t = text_sv.get_value();
        t.text = typed;
        show_result(
            state,
            t,
            analysis,
            Some(EndlessResult {
                endurance,
                total_ms,
            }),
        );
    };

    let apply = move |u: KeyUpdate, now: f64| {
        let cursor = session.with_value(|s| {
            paint(s, &u.changed);
            s.cursor()
        });
        if first_key.get_value().is_none() {
            first_key.set_value(Some(now));
        }
        last_key.set_value(now);
        if !started.get_untracked() {
            started.set(true);
        }
        tick.set(now);
        top_up();
        keep_caret_visible(container, cursor, context);
    };

    let handle = window_event_listener(ev::keydown, move |ev| {
        if state.view.get_untracked() != View::Practice
            || finished.get_value()
            || is_form_field(&ev)
            || ev.is_composing()
        {
            return;
        }
        let key = ev.key();
        let now = perf_now();
        let mut update = None;
        if key == "Escape" {
            // Handled here: the practice view leaves Esc alone once it's taken.
            ev.prevent_default();
            stop();
            return;
        } else if key == "Backspace" {
            ev.prevent_default();
            let whole_word = ev.ctrl_key() || ev.alt_key() || ev.meta_key();
            session.update_value(|s| update = Some(s.backspace(whole_word, now)));
        } else if ev.ctrl_key() || ev.meta_key() || ev.alt_key() {
            return; // leave browser shortcuts alone
        } else if multiline && key == "Enter" {
            ev.prevent_default();
            blur_active_element();
            session.update_value(|s| update = Some(s.type_char('\n', now)));
        } else if multiline && key == "Tab" {
            ev.prevent_default();
            return;
        } else if key.chars().count() == 1 {
            ev.prevent_default();
            blur_active_element();
            let c = key.chars().next().unwrap_or(' ');
            session.update_value(|s| update = Some(s.type_char(c, now)));
        }
        if let Some(u) = update {
            if !u.changed.is_empty() {
                apply(u, now);
            }
        }
    });
    on_cleanup(move || handle.remove());

    if let Ok(h) = set_interval_with_handle(
        move || {
            if started.try_get_untracked() == Some(true) && finished.try_get_value() == Some(false)
            {
                tick.set(perf_now());
            }
        },
        Duration::from_millis(500),
    ) {
        on_cleanup(move || h.clear());
    }
    request_animation_frame(blur_active_element);

    let live = Memo::new(move |_| {
        tick.track();
        let now = perf_now();
        session.with_value(|s| {
            let l = s.live(now);
            Live {
                elapsed_ms: l.elapsed_ms,
                break_ms: s.break_ms(now),
                wpm_now: s.recent_wpm(now, RECENT_MS),
                avg_wpm: l.wpm,
                accuracy: l.accuracy,
                words: s.correct_chars() / 5,
                errors: l.errors,
                idle: s.is_idle(now),
            }
        })
    });

    // Speed per finished window so far (changes once per window).
    let profile = Memo::new(move |_| {
        tick.track();
        session.with_value(|s| {
            let elapsed = s.elapsed_ms(perf_now());
            let w = endurance::window_for(elapsed);
            let w_ms = w * 1000.0;
            let full = (elapsed / w_ms).floor() * w_ms;
            if full < 2.0 * w_ms {
                return Vec::new();
            }
            let keys = s.keystrokes();
            let n = keys.partition_point(|k| k.t_ms < full);
            endurance::windows(&keys[..n], full, w)
                .into_iter()
                .map(|x| (x.t, x.wpm))
                .collect::<Vec<_>>()
        })
    });
    let chart = move || {
        let points = profile.get();
        if points.len() < 2 {
            return view! {
                <p class="muted small endless-chart-hint">
                    "Your speed profile builds up here as you type: one point for every stretch of typing."
                </p>
            }
            .into_any();
        }
        let floor = (lowest(&points) * 0.75).floor();
        view! {
            <LineChart points=points x_kind=XKind::Seconds y_unit="wpm" label="Speed so far" y_floor=floor height=120.0/>
        }
        .into_any()
    };

    let show_wpm = move || state.settings.with(|s| s.show_live_wpm);
    let breaks = move || {
        let b = live.get().break_ms;
        (b >= 1000.0).then(|| format!("+ {} of breaks", fmt_duration(b)))
    };
    let mode_hint = match mode {
        ErrorMode::StopOnError => "Mistakes must be fixed before moving on",
        ErrorMode::Free => "Backspace fixes mistakes · Ctrl+Backspace deletes a word",
    };
    let passage_class = if multiline {
        "passage multiline"
    } else {
        "passage"
    };

    view! {
        <div class=move || if live.get().idle { "card typing endless idle" } else { "card typing endless" }>
            <div class="typing-head">
                <div class="typing-title">
                    <span class="badge">"Endless"</span>
                    <h2>{text.title.clone()}</h2>
                </div>
                <button class="btn small primary" disabled=move || !started.get() on:click=move |_| stop()>
                    "Stop"
                </button>
            </div>
            <p class="focus-line">{focus}</p>
            <div class="endless-clock" aria-live="off">
                <span class="endless-time">{move || fmt_duration(live.get().elapsed_ms)}</span>
                <span class="live-label">{move || if live.get().idle { "paused" } else { "typing time" }}</span>
                {move || breaks().map(|b| view! { <span class="muted small">{b}</span> })}
            </div>
            <div class="live">
                <Show when=show_wpm>
                    <div class="live-stat">
                        <span class="live-value">{move || live.get().wpm_now.map_or("–".to_string(), |w| format!("{w:.0}"))}</span>
                        <span class="live-label">"wpm now"</span>
                    </div>
                    <div class="live-stat">
                        <span class="live-value">{move || format!("{:.0}", live.get().avg_wpm)}</span>
                        <span class="live-label">"average"</span>
                    </div>
                </Show>
                <div class="live-stat"><span class="live-value">{move || format!("{:.0}%", live.get().accuracy)}</span><span class="live-label">"accuracy"</span></div>
                <div class="live-stat"><span class="live-value">{move || live.get().words}</span><span class="live-label">"words"</span></div>
                <div class="live-stat"><span class="live-value">{move || live.get().errors}</span><span class="live-label">"mistakes"</span></div>
            </div>
            <div class=passage_class node_ref=container></div>
            <div class="endless-profile">{chart}</div>
            <div class="typing-foot muted small">
                {move || if started.get() { mode_hint.to_string() } else { "Start typing - the clock starts with your first key.".to_string() }}
                <span class="foot-keys">
                    {multiline.then(|| view! { <span class="kbd-hint">"↵ = Enter"</span> })}
                    <span class="kbd-hint">"Esc stops"</span>
                </span>
            </div>
        </div>
    }
}

fn lowest(points: &[(f64, f64)]) -> f64 {
    points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min)
}

// ---------------------------------------------------------------- results

/// `15 seconds`, `minute`, `2 minutes`
fn window_name(secs: f64) -> String {
    match secs.round() as u64 {
        60 => "minute".into(),
        s if s % 60 == 0 => format!("{} minutes", s / 60),
        s => format!("{s} seconds"),
    }
}

/// How speed held up over an endless session.
#[component]
pub fn EndurancePanel(result: EndlessResult, duration_ms: f64) -> impl IntoView {
    let breaks = (result.total_ms - duration_ms).max(0.0);
    let length = if breaks >= 1000.0 {
        format!(
            "{} of typing over {} ({} of breaks).",
            fmt_duration(duration_ms),
            fmt_duration(result.total_ms),
            fmt_duration(breaks)
        )
    } else {
        format!("{} of typing without a break.", fmt_duration(duration_ms))
    };
    let Some(e) = result.endurance else {
        return view! {
            <div class="card endurance">
                <h3>"Endurance"</h3>
                <p>{length}</p>
                <p class="muted small">
                    {format!(
                        "Type for at least {} to see how your speed holds up over time.",
                        fmt_duration(MIN_DURATION_MS)
                    )}
                </p>
            </div>
        }
        .into_any();
    };

    let points: Vec<(f64, f64)> = e.windows.iter().map(|w| (w.t, w.wpm)).collect();
    let notes: Vec<String> = e
        .windows
        .iter()
        .map(|w| format!("{:.0}% accuracy", w.accuracy))
        .collect();
    let floor = (lowest(&points).min(e.start_wpm) * 0.75).floor();
    let (delta_class, delta_icon) = if e.change_pct <= -5.0 {
        ("tile-delta down", "▼")
    } else if e.change_pct >= 5.0 {
        ("tile-delta up", "▲")
    } else {
        ("tile-delta", "●")
    };
    let peak_at = (e.peak_t - e.window_s / 2.0).max(0.0) * 1000.0;
    let (held_value, held_sub) = match e.pace_held_s {
        None => (
            "To the end".to_string(),
            "still at 90% of your opening pace or more when you stopped".to_string(),
        ),
        Some(t) => (
            fmt_duration(t * 1000.0),
            "at 90% of your opening pace or more".to_string(),
        ),
    };
    // The trend per 10 minutes, or per minute in a shorter session.
    let trend = if duration_ms >= 600_000.0 {
        format!("{:+.1} wpm per 10 minutes", e.trend_per_10min)
    } else {
        format!("{:+.1} wpm per minute", e.trend_per_10min / 10.0)
    };
    let caption = format!(
        "Net words per minute in each {} of typing; the dashed line is your opening pace (the first fifth). Trend: {trend}.",
        window_name(e.window_s),
    );

    view! {
        <div class="card endurance">
            <h3>"Endurance"</h3>
            <p class="endurance-verdict">{e.verdict()}</p>
            <p class="muted small">{length}</p>
            <div class="tiles">
                <div class="tile">
                    <span class="tile-label">"First fifth"</span>
                    <span class="tile-value">{format!("{:.0} wpm", e.start_wpm)}</span>
                    <span class="tile-sub">{format!("{:.1}% accuracy", e.start_accuracy)}</span>
                </div>
                <div class="tile">
                    <span class="tile-label">"Last fifth"</span>
                    <span class="tile-value">{format!("{:.0} wpm", e.end_wpm)}</span>
                    <span class=delta_class>
                        <span aria-hidden="true">{delta_icon}" "</span>
                        {format!("{:+.0}% vs the first fifth", e.change_pct)}
                    </span>
                    <span class="tile-sub">{format!("{:.1}% accuracy", e.end_accuracy)}</span>
                </div>
                <div class="tile">
                    <span class="tile-label">"Fastest stretch"</span>
                    <span class="tile-value">{format!("{:.0} wpm", e.peak_wpm)}</span>
                    <span class="tile-sub">{format!("around {}", fmt_duration(peak_at))}</span>
                </div>
                <div class="tile">
                    <span class="tile-label">"Opening pace held"</span>
                    <span class="tile-value">{held_value}</span>
                    <span class="tile-sub">{held_sub}</span>
                </div>
            </div>
            <LineChart
                points=points
                notes=notes
                x_kind=XKind::Seconds
                y_unit="wpm"
                label="Speed through the session"
                y_floor=floor
                reference=(e.start_wpm, "opening pace")
                height=200.0
            />
            <p class="muted small">{caption}</p>
        </div>
    }
    .into_any()
}
