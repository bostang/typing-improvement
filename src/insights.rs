//! Insights: progress over time, what to work on, keyboard heatmap, recent sessions.

use std::collections::BTreeMap;

use leptos::prelude::*;
use typing_core::keyboard::{self, key_label};
use typing_core::profile::{Agg, SessionSummary};

use crate::charts::{Bar, BarList, KeyStat, KeyboardHeatmap, LineChart, XKind};
use crate::state::{
    fmt_date, fmt_duration, fmt_int, kind_label, AppState, DrillKind, SourceTab, View,
};

#[component]
pub fn InsightsView() -> impl IntoView {
    let state = expect_context::<AppState>();
    let has_history = move || state.profile.with(|p| !p.history.is_empty());
    view! {
        <section class="insights">
            <Show when=has_history fallback=|| view! { <InsightsEmpty/> }>
                <Overview/>
                <FocusPanel/>
                <ProgressPanel/>
                <KeyboardPanel/>
                <RecentSessions/>
            </Show>
        </section>
    }
}

#[component]
fn InsightsEmpty() -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <div class="card welcome">
            <h2>"No sessions yet"</h2>
            <p class="muted">
                "Finish a passage or a drill and your speed, accuracy and weak spots will show up here. "
                "The more you type, the sharper the coaching gets."
            </p>
            <div class="row">
                <button class="btn primary" on:click=move |_| state.start_drill(DrillKind::CommonWords)>
                    "Start a warm-up drill"
                </button>
            </div>
        </div>
    }
}

// ---------------------------------------------------------------- overview tiles

fn mean(s: &[SessionSummary], f: fn(&SessionSummary) -> f64) -> Option<f64> {
    (!s.is_empty()).then(|| s.iter().map(f).sum::<f64>() / s.len() as f64)
}

fn delta_view(delta: Option<f64>, unit: &'static str) -> impl IntoView {
    delta.filter(|d| d.abs() >= 0.05).map(|d| {
        let up = d > 0.0;
        view! {
            <span class=if up { "delta up" } else { "delta down" }>
                {if up { "▲ " } else { "▼ " }}
                {format!("{:.1}{unit}", d.abs())}
                <span class="muted">" vs the sessions before"</span>
            </span>
        }
    })
}

#[component]
fn Overview() -> impl IntoView {
    let state = expect_context::<AppState>();
    move || {
        let (history, best, total_ms, total_chars) = state.profile.with(|p| {
            let start = p.history.len().saturating_sub(20);
            (
                p.history[start..].to_vec(),
                p.best_wpm(),
                p.total_ms,
                p.total_chars,
            )
        });
        let sessions = state.profile.with(|p| p.total_sessions);
        let n = history.len();
        let k = (n / 2).clamp(1, 10).min(n);
        let recent = &history[n - k..];
        let previous = if n >= 2 * k {
            &history[n - 2 * k..n - k]
        } else {
            &[][..]
        };
        let wpm = mean(recent, |h| h.wpm).unwrap_or(0.0);
        let acc = mean(recent, |h| h.accuracy).unwrap_or(0.0);
        let wpm_delta = mean(previous, |h| h.wpm).map(|p| wpm - p);
        let acc_delta = mean(previous, |h| h.accuracy).map(|p| acc - p);
        let span = if k == 1 {
            "Last session".to_string()
        } else {
            format!("Average of your last {k} sessions")
        };
        view! {
            <div class="tiles">
                <div class="tile">
                    <span class="tile-label">"Speed"</span>
                    <span class="tile-value">{format!("{wpm:.0}")}<span class="tile-unit">" wpm"</span></span>
                    <span class="tile-sub">{span.clone()}</span>
                    {delta_view(wpm_delta, " wpm")}
                </div>
                <div class="tile">
                    <span class="tile-label">"Accuracy"</span>
                    <span class="tile-value">{format!("{acc:.1}")}<span class="tile-unit">"%"</span></span>
                    <span class="tile-sub">{span}</span>
                    {delta_view(acc_delta, " pts")}
                </div>
                <div class="tile">
                    <span class="tile-label">"Best speed"</span>
                    <span class="tile-value">{format!("{best:.0}")}<span class="tile-unit">" wpm"</span></span>
                    <span class="tile-sub">"Personal record"</span>
                </div>
                <div class="tile">
                    <span class="tile-label">"Practice"</span>
                    <span class="tile-value">{fmt_duration(total_ms)}</span>
                    <span class="tile-sub">{format!("{} sessions · {} characters", fmt_int(sessions as u64), fmt_int(total_chars))}</span>
                </div>
            </div>
        }
    }
}

// ---------------------------------------------------------------- what to work on

#[component]
fn FocusPanel() -> impl IntoView {
    let state = expect_context::<AppState>();

    let targeted_passage = move |_| {
        state.settings.update(|s| s.target_weak = true);
        state.source_tab.set(SourceTab::Ai);
        state.view.set(View::Practice);
        if state.ai_ready() {
            state.generate();
        }
    };

    let content = move || {
        let (enough, keys, pairs, words, confusions) = state.profile.with(|p| {
            (
                p.has_enough_data(),
                p.weak_keys(6),
                p.weak_bigrams(6),
                p.problem_words(16),
                p.top_confusions(6),
            )
        });
        if !enough {
            return view! {
                <p class="muted">
                    "Keep typing - key-level coaching starts after about 150 characters. "
                    "Problem words are collected from your very first session."
                </p>
                <WordChips words=words/>
            }
            .into_any();
        }
        let key_rows = keys
            .into_iter()
            .map(|k| {
                let ms = k
                    .avg_ms
                    .map(|m| format!("{m:.0} ms"))
                    .unwrap_or_else(|| "-".into());
                let mistyped = (!k.mistypes.is_empty()).then(|| {
                    let m: Vec<String> = k.mistypes.iter().map(|c| key_label(*c)).collect();
                    format!("often hit {} instead", m.join(", "))
                });
                let finger = keyboard::finger(k.key).map(|f| f.label()).unwrap_or("");
                view! {
                    <li class="rank-row">
                        <kbd class="rank-key">{key_label(k.key)}</kbd>
                        <span class="rank-main">
                            {format!("{:.1}% mistakes · {ms}", k.raw_error_rate * 100.0)}
                            <span class="muted small">
                                {finger}
                                {mistyped.map(|m| format!(" · {m}"))}
                            </span>
                        </span>
                    </li>
                }
            })
            .collect_view();
        let pair_rows = if pairs.is_empty() {
            view! { <li class="muted small">"No letter pair stands out yet."</li> }.into_any()
        } else {
            pairs
                .into_iter()
                .map(|b| {
                    let ms = b.avg_ms.map(|m| format!("{m:.0} ms")).unwrap_or_else(|| "-".into());
                    view! {
                        <li class="rank-row">
                            <kbd class="rank-key">{b.bigram.clone()}</kbd>
                            <span class="rank-main">
                                {format!("{:.1}% mistakes · {ms}", b.raw_error_rate * 100.0)}
                                <span class="muted small">{format!("{:.1}× your usual time", b.slowness)}</span>
                            </span>
                        </li>
                    }
                })
                .collect_view()
                .into_any()
        };
        let conf = confusions
            .into_iter()
            .map(|(e, t, _)| {
                view! {
                    <span class="conf">
                        <kbd>{key_label(t)}</kbd>" for "<kbd>{key_label(e)}</kbd>
                    </span>
                }
            })
            .collect_view();
        view! {
            <div class="focus-grid">
                <div>
                    <h4>"Weakest keys"</h4>
                    <ul class="rank-list">{key_rows}</ul>
                </div>
                <div>
                    <h4>"Tricky letter pairs"</h4>
                    <ul class="rank-list">{pair_rows}</ul>
                </div>
            </div>
            <h4>"Words that trip you up"</h4>
            <WordChips words=words/>
            <h4>"Common mix-ups"</h4>
            <div class="conf-list">{conf}</div>
        }
        .into_any()
    };

    view! {
        <div class="card">
            <div class="card-head">
                <div>
                    <h3>"What to work on"</h3>
                    <p class="muted small">"Ranked by mistakes and hesitation, weighted towards your recent typing."</p>
                </div>
                <div class="row wrap">
                    <button class="btn primary" on:click=move |_| state.start_drill(DrillKind::WeakKeys)>"Drill weak keys"</button>
                    <button class="btn" on:click=move |_| state.start_drill(DrillKind::ProblemWords)>"Drill problem words"</button>
                    <button class="btn" on:click=targeted_passage>"Targeted passage"</button>
                </div>
            </div>
            {content}
        </div>
    }
}

/// Word chips with a "+" that adds the word to the word bank.
#[component]
pub fn WordChips(words: Vec<String>) -> impl IntoView {
    let state = expect_context::<AppState>();
    if words.is_empty() {
        return view! { <p class="muted small">"No problem words yet."</p> }.into_any();
    }
    let chips = words
        .into_iter()
        .map(|w| {
            let w2 = w.clone();
            let w3 = w.clone();
            let in_bank = move || state.library.with(|l| l.has_word(&w3));
            let in_bank_label = in_bank.clone();
            view! {
                <span class="word-chip">
                    {w}
                    <button
                        class="chip-add"
                        title="Add to word bank"
                        aria-label="Add to word bank"
                        disabled=in_bank
                        on:click=move |_| state.add_word(&w2)
                    >
                        {move || if in_bank_label() { "✓" } else { "+" }}
                    </button>
                </span>
            }
        })
        .collect_view();
    view! { <div class="word-chips">{chips}</div> }.into_any()
}

// ---------------------------------------------------------------- progress charts

fn short(title: &str) -> String {
    let t: String = title.chars().take(36).collect();
    if title.chars().count() > 36 {
        format!("{}…", t.trim_end())
    } else {
        t
    }
}

#[component]
fn ProgressPanel() -> impl IntoView {
    let state = expect_context::<AppState>();
    move || {
        let (start, history) = state.profile.with(|p| {
            let start = p.history.len().saturating_sub(100);
            (start, p.history[start..].to_vec())
        });
        let wpm: Vec<(f64, f64)> = history
            .iter()
            .enumerate()
            .map(|(i, h)| ((start + i + 1) as f64, h.wpm))
            .collect();
        let acc: Vec<(f64, f64)> = history
            .iter()
            .enumerate()
            .map(|(i, h)| ((start + i + 1) as f64, h.accuracy))
            .collect();
        let notes: Vec<String> = history
            .iter()
            .map(|h| format!("{} · {}", fmt_date(h.ts), short(&h.title)))
            .collect();
        let acc_floor = history
            .iter()
            .map(|h| h.accuracy)
            .fold(100.0, f64::min)
            .min(90.0);
        view! {
            <div class="grid-2">
                <div class="card">
                    <h3>"Speed per session"</h3>
                    <p class="muted small">"Net words per minute (correct characters ÷ 5 per minute)."</p>
                    <LineChart points=wpm x_kind=XKind::Session y_unit="wpm" label="Speed per session" notes=notes.clone()/>
                </div>
                <div class="card">
                    <h3>"Accuracy per session"</h3>
                    <p class="muted small">"Correct key presses out of all key presses."</p>
                    <LineChart
                        points=acc
                        x_kind=XKind::Session
                        y_unit="%"
                        label="Accuracy per session"
                        notes=notes
                        y_floor=acc_floor
                        y_cap=100.0
                        decimals=1
                    />
                </div>
            </div>
        }
    }
}

// ---------------------------------------------------------------- keyboard, fingers, character types

fn char_group(c: char) -> Option<usize> {
    match c {
        'a'..='z' => Some(0),
        'A'..='Z' => Some(1),
        '0'..='9' => Some(2),
        ' ' => Some(4),
        '\n' => Some(5),
        c if c.is_ascii_punctuation() => Some(3),
        _ => None,
    }
}

const GROUP_NAMES: [&str; 6] = [
    "Lowercase letters",
    "Capital letters",
    "Digits",
    "Punctuation and symbols",
    "Space bar",
    "Enter",
];

fn agg_bar(label: &str, a: &Agg) -> Bar {
    let ms = a
        .avg_ms()
        .map(|m| format!(", {m:.0} ms per press"))
        .unwrap_or_default();
    Bar {
        label: label.to_string(),
        value: a.error_rate() * 100.0,
        display: format!("{:.1}%", a.error_rate() * 100.0),
        detail: format!(
            "{label}: about {:.0} recent presses, {:.1}% mistakes{ms}",
            a.attempts,
            a.error_rate() * 100.0
        ),
    }
}

#[component]
fn KeyboardPanel() -> impl IntoView {
    let state = expect_context::<AppState>();
    let stats = Memo::new(move |_| {
        state.profile.with(|p| {
            let mistypes: BTreeMap<char, Vec<char>> = p
                .key_insights()
                .into_iter()
                .map(|k| (k.key, k.mistypes))
                .collect();
            p.base_keys()
                .into_iter()
                .map(|(c, a)| {
                    (
                        c,
                        KeyStat {
                            attempts: a.attempts,
                            error_rate: a.error_rate(),
                            avg_ms: a.avg_ms(),
                            mistypes: mistypes.get(&c).cloned().unwrap_or_default(),
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>()
        })
    });
    let baseline = Memo::new(move |_| state.profile.with(|p| p.global().avg_ms().unwrap_or(250.0)));

    let fingers = move || {
        let bars: Vec<Bar> = state.profile.with(|p| {
            p.fingers()
                .into_iter()
                .filter(|(_, a)| a.attempts >= 1.0)
                .map(|(f, a)| agg_bar(f.label(), &a))
                .collect()
        });
        view! { <BarList bars=bars/> }
    };
    let groups = move || {
        let bars: Vec<Bar> = state.profile.with(|p| {
            let mut g: [Agg; 6] = Default::default();
            for (k, a) in &p.keys {
                if let Some(i) = k.chars().next().and_then(char_group) {
                    g[i].merge(a);
                }
            }
            g.iter()
                .enumerate()
                .filter(|(_, a)| a.attempts >= 1.0)
                .map(|(i, a)| agg_bar(GROUP_NAMES[i], a))
                .collect()
        });
        view! { <BarList bars=bars/> }
    };

    view! {
        <div class="card">
            <h3>"Keyboard heatmap"</h3>
            <p class="muted small">"Each key coloured by how often you miss it, or how long it takes you, recent typing weighted most."</p>
            <KeyboardHeatmap stats=stats baseline_ms=baseline/>
        </div>
        <div class="grid-2">
            <div class="card">
                <h3>"Mistakes by finger"</h3>
                <p class="muted small">"Mistake rate for the keys each finger covers in standard touch typing."</p>
                {fingers}
            </div>
            <div class="card">
                <h3>"Mistakes by character type"</h3>
                <p class="muted small">"Capitals and symbols need Shift - a common source of slips."</p>
                {groups}
            </div>
        </div>
    }
}

// ---------------------------------------------------------------- recent sessions

#[component]
fn RecentSessions() -> impl IntoView {
    let state = expect_context::<AppState>();
    let rows = move || {
        let recent: Vec<SessionSummary> = state
            .profile
            .with(|p| p.history.iter().rev().take(15).cloned().collect());
        recent
            .into_iter()
            .map(|h| {
                view! {
                    <tr>
                        <td class="nowrap">{fmt_date(h.ts)}</td>
                        <td><span class="badge">{kind_label(&h.kind)}</span>" "{short(&h.title)}</td>
                        <td class="num">{format!("{:.0}", h.wpm)}</td>
                        <td class="num">{format!("{:.1}%", h.accuracy)}</td>
                        <td class="num">{fmt_duration(h.duration_ms)}</td>
                    </tr>
                }
            })
            .collect_view()
    };
    view! {
        <div class="card">
            <h3>"Recent sessions"</h3>
            <div class="table-wrap">
                <table class="table">
                    <thead>
                        <tr>
                            <th>"When"</th>
                            <th>"Text"</th>
                            <th class="num">"WPM"</th>
                            <th class="num">"Accuracy"</th>
                            <th class="num">"Time"</th>
                        </tr>
                    </thead>
                    <tbody>{rows}</tbody>
                </table>
            </div>
        </div>
    }
}
