//! Practice view: choose a source, type, see results.

use std::time::Duration;

use leptos::prelude::*;
use leptos::{ev, html};
use typing_core::analysis::{analyze, SessionAnalysis};
use typing_core::api::RecordSession;
use typing_core::code::{self, Language};
use typing_core::engine::{CharState, Session, Update as KeyUpdate};
use typing_core::excel::ExcelLevel;
use typing_core::keyboard::key_label;
use typing_core::numbers::NumberStyle;
use typing_core::paragraphs::{documents, ParagraphStyle};
use typing_core::pricing::{model_info, Provider};
use typing_core::profile::SessionSummary;
use typing_core::prompt::CATEGORIES;
use typing_core::settings::{Difficulty, Length};
use typing_core::text::TextStyle;
use wasm_bindgen::JsCast;

use crate::charts::{LineChart, XKind};
use crate::endless_view::{EndlessArea, EndlessSource, EndurancePanel};
use crate::state::{
    category_label, fmt_duration, now_ms, perf_now, AppState, DrillKind, EndlessResult,
    PracticeText, SessionResult, SourceTab, TextKind, View,
};

#[component]
pub fn PracticeView() -> impl IntoView {
    let state = expect_context::<AppState>();

    // Esc restarts the current text (also from the results screen). During
    // endless practice it stops instead (the endless typing area handles that).
    let handle = window_event_listener(ev::keydown, move |ev| {
        let endless_running = state.result.with_untracked(Option::is_none)
            && state.current.with_untracked(|c| {
                c.as_ref()
                    .is_some_and(|t| matches!(t.kind, TextKind::Endless(_)))
            });
        if ev.key() == "Escape"
            && !ev.default_prevented()
            && !endless_running
            && state.view.get_untracked() == View::Practice
            && state.current.with_untracked(Option::is_some)
            && !is_form_field(&ev)
        {
            ev.prevent_default();
            state.restart();
        }
    });
    on_cleanup(move || handle.remove());

    let stage = move || {
        state.run.track();
        match (state.current.get(), state.result.get()) {
            (_, Some(r)) => view! { <ResultsPanel result=r/> }.into_any(),
            (Some(t), None) if matches!(t.kind, TextKind::Endless(_)) => {
                view! { <EndlessArea text=t/> }.into_any()
            }
            (Some(t), None) => view! { <TypingArea text=t/> }.into_any(),
            (None, None) => view! { <Welcome/> }.into_any(),
        }
    };

    view! {
        <section class="practice">
            <SourcePanel/>
            <div class="stage">{stage}</div>
        </section>
    }
}

pub(crate) fn is_form_field(ev: &web_sys::KeyboardEvent) -> bool {
    ev.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .map(|el| {
            let tag = el.tag_name().to_ascii_lowercase();
            tag == "input"
                || tag == "textarea"
                || tag == "select"
                || el.has_attribute("contenteditable")
        })
        .unwrap_or(false)
}

pub(crate) fn blur_active_element() {
    if let Some(el) = document()
        .active_element()
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = el.blur();
    }
}

// ---------------------------------------------------------------- source panel

#[component]
fn SourcePanel() -> impl IntoView {
    let state = expect_context::<AppState>();
    let tab = move |t: SourceTab, label: Signal<String>| {
        view! {
            <button
                class=move || if state.source_tab.get() == t { "tab active" } else { "tab" }
                on:click=move |_| state.source_tab.set(t)
            >
                {move || label.get()}
            </button>
        }
    };
    let fixed = |s: &'static str| Signal::derive(move || s.to_string());
    view! {
        <div class="card source">
            <div class="tabs" role="tablist">
                {tab(SourceTab::Ai, Signal::derive(move || format!("✨ {} passage", state.provider().label())))}
                {tab(SourceTab::Drills, fixed("🎯 Smart drills"))}
                {tab(SourceTab::Saved, fixed("📚 Saved"))}
                {tab(SourceTab::Custom, fixed("✏️ Your text"))}
                <span class="tab-sep" aria-hidden="true"></span>
                {tab(SourceTab::Excel, fixed("📊 Excel"))}
                {tab(SourceTab::Code, fixed("💻 Code"))}
                {tab(SourceTab::Numbers, fixed("🔢 Numbers"))}
                {tab(SourceTab::Paragraphs, fixed("📄 Paragraphs"))}
                {tab(SourceTab::Endless, fixed("♾️ Endless"))}
            </div>
            {move || match state.source_tab.get() {
                SourceTab::Ai => view! { <AiSource/> }.into_any(),
                SourceTab::Drills => view! { <DrillSource/> }.into_any(),
                SourceTab::Saved => view! { <SavedSource/> }.into_any(),
                SourceTab::Custom => view! { <CustomSource/> }.into_any(),
                SourceTab::Excel => view! { <ExcelSource/> }.into_any(),
                SourceTab::Code => view! { <CodeSource/> }.into_any(),
                SourceTab::Numbers => view! { <NumbersSource/> }.into_any(),
                SourceTab::Paragraphs => view! { <ParagraphSource/> }.into_any(),
                SourceTab::Endless => view! { <EndlessSource/> }.into_any(),
            }}
        </div>
    }
}

#[component]
fn AiSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;

    let chips = CATEGORIES
        .iter()
        .map(|c| {
            let id = c.id;
            view! {
                <button
                    class=move || if settings.with(|s| s.category == id) { "chip active" } else { "chip" }
                    title=c.blurb
                    on:click=move |_| settings.update(|s| s.category = id.to_string())
                >
                    <span class="chip-icon" aria-hidden="true">{c.icon}</span>
                    {c.label}
                </button>
            }
        })
        .collect_view();

    let length_seg = Length::ALL
        .iter()
        .map(|&l| {
            view! {
                <button
                    class=move || if settings.with(|s| s.length == l) { "seg active" } else { "seg" }
                    on:click=move |_| settings.update(|s| s.length = l)
                >
                    {format!("{} · ~{} words", l.label(), l.words())}
                </button>
            }
        })
        .collect_view();

    let difficulty_seg = Difficulty::ALL
        .iter()
        .map(|&d| {
            view! {
                <button
                    class=move || if settings.with(|s| s.difficulty == d) { "seg active" } else { "seg" }
                    on:click=move |_| settings.update(|s| s.difficulty = d)
                >
                    {d.label()}
                </button>
            }
        })
        .collect_view();

    let weak_summary = move || {
        state.profile.with(|p| {
            let keys = p.weak_keys(4);
            if keys.is_empty() {
                "Not enough data yet - type a few passages first.".to_string()
            } else {
                let k: Vec<String> = keys.iter().map(|k| key_label(k.key)).collect();
                let pairs: Vec<String> = p.weak_bigrams(3).into_iter().map(|b| b.bigram).collect();
                let mut s = format!("Weak keys: {}", k.join(" "));
                if !pairs.is_empty() {
                    s.push_str(&format!(" · pairs: {}", pairs.join(" ")));
                }
                let words = p.problem_words(6).len();
                if words > 0 {
                    s.push_str(&format!(" · {words} problem words"));
                }
                s
            }
        })
    };

    let ai_ready = move || state.ai_ready();
    let model_note = move || {
        settings.with(|s| {
            let label = model_info(s.active_model())
                .map(|m| m.label)
                .unwrap_or(s.provider.label());
            match s.provider {
                Provider::Claude => {
                    let ttl = match s.cache_ttl {
                        typing_core::settings::CacheTtl::FiveMinutes => "5-min",
                        typing_core::settings::CacheTtl::OneHour => "1-hour",
                    };
                    format!("{label} · {} effort · {ttl} prompt cache", s.effort)
                }
                Provider::Gemini => format!("{label} · {} thinking · automatic caching", s.effort),
            }
        })
    };

    view! {
        <div class="source-body">
            <div class="chips">{chips}</div>
            <Show when=move || settings.with(|s| s.category == "custom")>
                <input
                    class="input topic"
                    type="text"
                    placeholder="Your topic, e.g. the history of coffee, learning Japanese, chess openings"
                    prop:value=move || settings.with(|s| s.custom_topic.clone())
                    on:input=move |ev| settings.update(|s| s.custom_topic = event_target_value(&ev))
                />
            </Show>
            <div class="row wrap">
                <div class="segmented" aria-label="Length">{length_seg}</div>
                <div class="segmented" aria-label="Difficulty">{difficulty_seg}</div>
            </div>
            <label class="check">
                <input
                    type="checkbox"
                    prop:checked=move || settings.with(|s| s.target_weak)
                    on:change=move |ev| settings.update(|s| s.target_weak = event_target_checked(&ev))
                />
                <span>
                    <strong>"Target my weak spots"</strong>
                    <span class="muted">
                        {move || format!(
                            " - {} weaves your weak keys, letter pairs, problem words and word-bank words into the passage.",
                            state.provider().label()
                        )}
                    </span>
                    <br/>
                    <span class="muted small">{weak_summary}</span>
                </span>
            </label>
            <div class="row">
                <Show
                    when=ai_ready
                    fallback=move || view! {
                        <button class="btn primary" on:click=move |_| state.view.set(View::Settings)>
                            {move || format!("Set up {} on the server", state.provider().label())}
                        </button>
                    }
                >
                    <button
                        class="btn primary"
                        disabled=move || state.generating.get()
                        on:click=move |_| state.generate()
                    >
                        {move || if state.generating.get() { "Writing your passage…" } else { "Generate passage" }}
                    </button>
                </Show>
                <span class="muted small">{model_note}</span>
            </div>
            <Show when=move || state.generating.get()>
                <div class="progress-indeterminate" aria-hidden="true"></div>
            </Show>
            {move || state.gen_error.get().map(|e| view! { <div class="callout error">{e}</div> })}
        </div>
    }
}

#[component]
fn DrillSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let card = move |kind: DrillKind, title: &'static str, desc: Signal<String>| {
        view! {
            <button class="drill-card" on:click=move |_| state.start_drill(kind)>
                <span class="drill-title">{title}</span>
                <span class="drill-desc">{desc}</span>
            </button>
        }
    };
    let weak_desc = Signal::derive(move || {
        state.profile.with(|p| {
            let k = p.weak_keys(5);
            if k.is_empty() {
                "Built from your weakest keys once the coach has enough data. Starts as a warm-up."
                    .into()
            } else {
                let keys: Vec<String> = k.iter().map(|k| key_label(k.key)).collect();
                format!(
                    "Real words packed with your weakest keys: {}",
                    keys.join(" ")
                )
            }
        })
    });
    let problem_desc = Signal::derive(move || {
        state.profile.with(|p| match p.words.len() {
            0 => "Words you miss or hesitate on will collect here.".to_string(),
            n => format!("{n} words you recently missed or slowed down on"),
        })
    });
    let bank_desc = Signal::derive(move || {
        state.library.with(|l| match l.words.len() {
            0 => "Save words from your results to practise them here.".to_string(),
            n => format!("{n} saved words, shuffled"),
        })
    });
    let common_desc =
        Signal::derive(|| "The 200 most common English words. A good warm-up.".to_string());
    view! {
        <div class="source-body">
            <div class="drill-grid">
                {card(DrillKind::WeakKeys, "Weak keys", weak_desc)}
                {card(DrillKind::ProblemWords, "Problem words", problem_desc)}
                {card(DrillKind::WordBank, "Word bank", bank_desc)}
                {card(DrillKind::CommonWords, "Common words", common_desc)}
            </div>
            <DrillLength label="Words per drill"/>
            <p class="muted small">"Drills are generated on your device - free and instant."</p>
        </div>
    }
}

/// The "words per drill" setting, which also sets the length of number and
/// line-break practice.
#[component]
fn DrillLength(label: &'static str) -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <label class="inline-field">
            {label}
            <input
                class="input narrow"
                type="number"
                min="10"
                max="200"
                step="5"
                prop:value=move || state.settings.with(|s| s.drill_words.to_string())
                on:change=move |ev| {
                    if let Ok(n) = event_target_value(&ev).parse::<usize>() {
                        state.settings.update(|s| s.drill_words = n.clamp(10, 200));
                    }
                }
            />
        </label>
    }
}

#[component]
fn ExcelSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;
    let levels = ExcelLevel::ALL
        .iter()
        .map(|&l| {
            view! {
                <button
                    class=move || if settings.with(|s| s.excel_level == l) { "seg active" } else { "seg" }
                    on:click=move |_| settings.update(|s| s.excel_level = l)
                >
                    {l.label()}
                </button>
            }
        })
        .collect_view();
    view! {
        <div class="source-body">
            <p class="muted">
                "Type real spreadsheet formulas - cell references, ranges, quotes and brackets - "
                "and press Enter after each one, as you would to confirm a cell."
            </p>
            <div class="row wrap">
                <div class="segmented" aria-label="Level">{levels}</div>
            </div>
            <p class="muted small">
                {move || settings.with(|s| format!(
                    "{} {} formulas per set, new ones every time.",
                    s.excel_level.blurb(),
                    s.excel_level.formulas()
                ))}
            </p>
            <div class="row">
                <button class="btn primary" on:click=move |_| state.start_excel()>"Start formulas"</button>
            </div>
        </div>
    }
}

#[component]
fn CodeSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;
    let pasted = RwSignal::new(String::new());
    let save = RwSignal::new(false);
    let langs = Language::ALL
        .iter()
        .map(|&lang| {
            view! {
                <button
                    class=move || if settings.with(|s| s.code_language == lang) { "chip active" } else { "chip" }
                    on:click=move |_| settings.update(|s| s.code_language = lang)
                >
                    {lang.label()}
                </button>
            }
        })
        .collect_view();
    let topics = move || {
        settings.with(|s| {
            let list = code::snippets(s.code_language);
            let names: Vec<&str> = list.iter().map(|x| x.title.as_str()).collect();
            format!("{} snippets: {}.", list.len(), names.join(", "))
        })
    };
    view! {
        <div class="source-body">
            <div class="chips" role="group" aria-label="Language">{langs}</div>
            <p class="muted small">{topics}</p>
            <div class="row">
                <button class="btn primary" on:click=move |_| state.start_code()>"Start a snippet"</button>
            </div>
            <p class="muted small">
                "Press Enter at the end of each line (shown as ↵). Indentation is filled in for you, as in an editor."
            </p>
            <details class="advanced paste-own">
                <summary>"Paste your own code"</summary>
                <div class="source-body">
                    <textarea
                        class="input textarea mono"
                        rows="6"
                        spellcheck="false"
                        placeholder="Paste a function, a config file, a query…"
                        prop:value=move || pasted.get()
                        on:input=move |ev| pasted.set(event_target_value(&ev))
                    ></textarea>
                    <div class="row">
                        <button
                            class="btn"
                            on:click=move |_| {
                                if state.practice_code(&pasted.get_untracked(), save.get_untracked()) {
                                    pasted.set(String::new());
                                }
                            }
                        >
                            "Practise this code"
                        </button>
                        <label class="check inline">
                            <input type="checkbox" prop:checked=move || save.get() on:change=move |ev| save.set(event_target_checked(&ev))/>
                            <span>"Save to library"</span>
                        </label>
                    </div>
                </div>
            </details>
        </div>
    }
}

#[component]
fn NumbersSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;
    let styles = NumberStyle::ALL
        .iter()
        .map(|&n| {
            view! {
                <button
                    class=move || if settings.with(|s| s.number_style == n) { "seg active" } else { "seg" }
                    on:click=move |_| settings.update(|s| s.number_style = n)
                >
                    {n.label()}
                </button>
            }
        })
        .collect_view();
    view! {
        <div class="source-body">
            <div class="row wrap">
                <div class="segmented" aria-label="Kind of number practice">{styles}</div>
            </div>
            <p class="muted small">{move || settings.with(|s| s.number_style.blurb())}</p>
            <div class="row wrap">
                <button class="btn primary" on:click=move |_| state.start_numbers()>"Start numbers"</button>
                <DrillLength label="Length in words"/>
            </div>
            <p class="muted small">"The numpad works too. Number practice is generated on your device - free and instant."</p>
        </div>
    }
}

#[component]
fn ParagraphSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;
    let styles = ParagraphStyle::ALL
        .iter()
        .map(|&p| {
            view! {
                <button
                    class=move || if settings.with(|s| s.paragraph_style == p) { "seg active" } else { "seg" }
                    on:click=move |_| settings.update(|s| s.paragraph_style = p)
                >
                    {p.label()}
                </button>
            }
        })
        .collect_view();
    let blurb = move || {
        settings.with(|s| match s.paragraph_style {
            ParagraphStyle::Documents => format!(
                "{} {} documents to type.",
                s.paragraph_style.blurb(),
                documents().len()
            ),
            ParagraphStyle::Lines => s.paragraph_style.blurb().to_string(),
        })
    };
    view! {
        <div class="source-body">
            <div class="row wrap">
                <div class="segmented" aria-label="Kind of text">{styles}</div>
            </div>
            <p class="muted small">{blurb}</p>
            <div class="row wrap">
                <button class="btn primary" on:click=move |_| state.start_paragraphs()>"Start typing"</button>
                <Show when=move || settings.with(|s| s.paragraph_style == ParagraphStyle::Lines)>
                    <DrillLength label="Length in words"/>
                </Show>
            </div>
            <p class="muted small">
                "Press Enter wherever you see ↵ - twice between paragraphs. "
                "To use your own text, paste it in ✏️ Your text and tick Keep line breaks."
            </p>
        </div>
    }
}

#[component]
fn SavedSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let list = move || {
        state.library.with(|l| {
            l.passages
                .iter()
                .take(8)
                .map(|p| {
                    let id = p.id.clone();
                    let best = if p.best_wpm > 0.0 { format!("best {:.0} wpm", p.best_wpm) } else { "not practised yet".into() };
                    view! {
                        <button class="saved-row" on:click=move |_| state.practice_saved(&id)>
                            <span class="saved-title">{p.title.clone()}</span>
                            <span class="muted small">{format!("{} · {}", category_label(&p.category), best)}</span>
                        </button>
                    }
                })
                .collect_view()
        })
    };
    let random = move |_| {
        let ids: Vec<String> = state
            .library
            .with_untracked(|l| l.passages.iter().map(|p| p.id.clone()).collect());
        if !ids.is_empty() {
            let i = (js_sys::Math::random() * ids.len() as f64) as usize;
            state.practice_saved(&ids[i.min(ids.len() - 1)]);
        }
    };
    view! {
        <div class="source-body">
            <Show
                when=move || state.library.with(|l| !l.passages.is_empty())
                fallback=|| view! {
                    <p class="muted">"No saved passages yet. Use ☆ Save on any passage to keep it for later practice."</p>
                }
            >
                <div class="saved-list">{list}</div>
                <div class="row">
                    <button class="btn" on:click=random>"Random saved passage"</button>
                    <button class="btn ghost" on:click=move |_| state.view.set(View::Library)>"Open library"</button>
                </div>
            </Show>
        </div>
    }
}

#[component]
fn CustomSource() -> impl IntoView {
    let state = expect_context::<AppState>();
    let text = RwSignal::new(String::new());
    let save = RwSignal::new(true);
    let keep_lines = RwSignal::new(false);
    view! {
        <div class="source-body">
            <textarea
                class="input textarea"
                rows="4"
                placeholder="Paste an article, a quote, notes you want to memorise…"
                prop:value=move || text.get()
                on:input=move |ev| text.set(event_target_value(&ev))
            ></textarea>
            <div class="row wrap">
                <button
                    class="btn primary"
                    on:click=move |_| {
                        let raw = text.get_untracked();
                        if state.practice_custom(&raw, save.get_untracked(), keep_lines.get_untracked()) {
                            text.set(String::new());
                        }
                    }
                >
                    "Practise this text"
                </button>
                <label class="check inline">
                    <input type="checkbox" prop:checked=move || save.get() on:change=move |ev| save.set(event_target_checked(&ev))/>
                    <span>"Save to library"</span>
                </label>
                <label class="check inline" title="Type each line break with Enter">
                    <input type="checkbox" prop:checked=move || keep_lines.get() on:change=move |ev| keep_lines.set(event_target_checked(&ev))/>
                    <span>"Keep line breaks (press Enter)"</span>
                </label>
            </div>
        </div>
    }
}

#[component]
fn Welcome() -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <div class="card welcome">
            <h2>"Type something worth remembering."</h2>
            <p class="muted">
                "Pick a category and let Claude or Gemini write a passage, start a free drill, or practise "
                "Excel formulas, code, numbers and multi-line text with Enter. "
                "Every keystroke is analysed: the coach finds the keys, letter pairs and words that slow you down "
                "and builds your next practice around them."
            </p>
            <div class="row">
                <button class="btn" on:click=move |_| state.start_drill(DrillKind::CommonWords)>"Start a warm-up drill"</button>
                <button class="btn ghost" on:click=move |_| state.view.set(View::Settings)>"Settings"</button>
            </div>
        </div>
    }
}

// ---------------------------------------------------------------- typing area

/// Record a finished session (profile, library, server) and show its results.
pub(crate) fn show_result(
    state: AppState,
    t: PracticeText,
    mut analysis: SessionAnalysis,
    endless: Option<EndlessResult>,
) {
    // Code tokens, formulas and bare numbers don't become problem words.
    analysis.retain_words(|w| t.style.keeps_word(w));
    let ts = now_ms();
    let (prev_best, has_history) = state
        .profile
        .with_untracked(|p| (p.best_wpm(), !p.history.is_empty()));
    let summary = SessionSummary {
        ts,
        wpm: analysis.wpm,
        raw_wpm: analysis.raw_wpm,
        accuracy: analysis.accuracy,
        consistency: analysis.consistency,
        duration_ms: analysis.duration_ms,
        chars: analysis.chars,
        errors: analysis.errors,
        kind: t.kind.label().to_string(),
        title: t.title.clone(),
    };
    // Update the screen at once; the server applies the same calculation.
    state
        .profile
        .update(|p| p.record(&analysis, summary.clone()));
    let saved_id = match &t.kind {
        TextKind::Saved { id } => Some(id.clone()),
        TextKind::Endless(_) => None,
        _ => state
            .library
            .with_untracked(|l| l.find_by_text(&t.text).map(|p| p.id.clone())),
    };
    if let Some(id) = &saved_id {
        state
            .library
            .update(|l| l.record_practice(id, analysis.wpm, analysis.accuracy, ts));
    }
    state.record_session(RecordSession {
        analysis: analysis.clone(),
        summary,
        passage_id: saved_id,
    });
    let new_best = has_history && analysis.wpm > prev_best && analysis.accuracy >= 90.0;
    state.result.set(Some(SessionResult {
        text: t,
        analysis,
        new_best,
        endless,
    }));
}

const CUR: u8 = 8;

pub(crate) fn cell_code(s: &Session, i: usize) -> u8 {
    let base = match s.state(i) {
        CharState::Pending => 0,
        CharState::Correct => 1,
        CharState::Corrected => 2,
        CharState::Wrong => 3,
    };
    base | if s.cursor() == i { CUR } else { 0 }
}

/// `extra` adds " sp" for spaces or " nl" for line breaks.
pub(crate) fn cell_class(code: u8, extra: &'static str) -> String {
    let mut c = String::from("ch");
    c.push_str(match code & 7 {
        1 => " ok",
        2 => " fixed",
        3 => " bad",
        _ => "",
    });
    if code & CUR != 0 {
        c.push_str(" cur");
    }
    c.push_str(extra);
    c
}

/// Each word together with the space or line break that follows it.
pub(crate) fn word_groups(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for i in 0..chars.len() {
        if chars[i] == ' ' || chars[i] == '\n' || i + 1 == chars.len() {
            out.push((start, i + 1));
            start = i + 1;
        }
    }
    out
}

/// Scroll the text so the caret's line stays in view, with about `context` lines
/// of what you've typed above it.
pub(crate) fn keep_caret_visible(container: NodeRef<html::Div>, cursor: usize, context: i32) {
    let Some(box_el) = container.get_untracked() else {
        return;
    };
    let Some(el) = document()
        .get_element_by_id(&format!("c{cursor}"))
        .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let line = el.offset_height().max(1);
    let target = (el.offset_top() - line * context).max(0);
    if (box_el.scroll_top() - target).abs() >= line / 2 {
        box_el.set_scroll_top(target);
    }
}

#[component]
fn TypingArea(text: PracticeText) -> impl IntoView {
    let state = expect_context::<AppState>();
    let mode = state.settings.with_untracked(|s| s.error_mode);
    let chars: Vec<char> = text.text.chars().collect();
    let first = Session::new(&text.text, mode);
    let multiline = first.is_multiline();
    // An indented first line starts after its indentation.
    let cells: Vec<RwSignal<u8>> = (0..chars.len())
        .map(|i| RwSignal::new(cell_code(&first, i)))
        .collect();
    let session = StoredValue::new(first);
    let code_like = text.style.is_code_like();
    let context = if code_like {
        4
    } else if multiline {
        2
    } else {
        1
    };
    let cells_sv = StoredValue::new(cells.clone());
    let text_sv = StoredValue::new(text.clone());
    let finished = StoredValue::new(false);
    let started = RwSignal::new(false);
    let tick = RwSignal::new(0.0f64);
    let container = NodeRef::<html::Div>::new();

    let finish = move || {
        finished.set_value(true);
        let analysis = session.with_value(analyze);
        show_result(state, text_sv.get_value(), analysis, None);
    };

    let apply = move |u: KeyUpdate, now: f64| {
        let cursor = session.with_value(|s| {
            cells_sv.with_value(|cs| {
                for &i in &u.changed {
                    if let Some(sig) = cs.get(i) {
                        sig.set(cell_code(s, i));
                    }
                }
            });
            s.cursor()
        });
        if !started.get_untracked() {
            started.set(true);
        }
        tick.set(now);
        keep_caret_visible(container, cursor, context);
        if u.finished {
            finish();
        }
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
        if key == "Backspace" {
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
            // Indentation is filled in after Enter; keep the focus on the text.
            ev.prevent_default();
            return;
        } else if key.chars().count() == 1 {
            ev.prevent_default();
            blur_active_element();
            let c = key.chars().next().unwrap_or(' ');
            session.update_value(|s| update = Some(s.type_char(c, now)));
        }
        if let Some(u) = update {
            if !u.changed.is_empty() || u.finished {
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
        Duration::from_millis(250),
    ) {
        on_cleanup(move || h.clear());
    }
    request_animation_frame(blur_active_element);

    let live = Memo::new(move |_| {
        tick.track();
        session.with_value(|s| s.live(perf_now()))
    });
    let show_wpm = move || state.settings.with(|s| s.show_live_wpm);

    let passage = word_groups(&chars)
        .into_iter()
        .map(|(a, b)| {
            let spans = (a..b)
                .map(|i| {
                    let sig = cells[i];
                    let (shown, extra) = match chars[i] {
                        ' ' => (" ".to_string(), " sp"),
                        '\n' => ("↵".to_string(), " nl"),
                        c => (c.to_string(), ""),
                    };
                    view! {
                        <span id=format!("c{i}") class=move || cell_class(sig.get(), extra)>
                            {shown}
                        </span>
                    }
                })
                .collect_view();
            let line_end = chars[b - 1] == '\n';
            view! {
                <span class="word">{spans}</span>
                {line_end.then(|| view! { <br/> })}
            }
        })
        .collect_view();
    let passage_class = if code_like {
        "passage code"
    } else if multiline {
        "passage multiline"
    } else {
        "passage"
    };

    let kind_badge = match &text.kind {
        TextKind::Ai { category } => category_label(category),
        TextKind::Drill(_) => "Drill".into(),
        TextKind::Saved { .. } => "Saved".into(),
        TextKind::Custom if text.style == TextStyle::Code => "Your code".into(),
        TextKind::Custom => "Your text".into(),
        TextKind::Excel(_) => "Excel".into(),
        TextKind::Code(_) => "Code".into(),
        TextKind::Numbers(_) => "Numbers".into(),
        TextKind::Paragraphs(_) => "Paragraphs".into(),
        TextKind::Endless(_) => "Endless".into(),
    };
    let t_for_save = text.clone();
    let text_for_check = text.text.clone();
    let is_saved = move || state.saved_id_for(&text_for_check).is_some();
    let is_saved_label = is_saved.clone();
    let focus = text.focus.clone();
    let mode_hint = match mode {
        typing_core::engine::ErrorMode::StopOnError => "Mistakes must be fixed before moving on",
        typing_core::engine::ErrorMode::Free => {
            "Backspace fixes mistakes · Ctrl+Backspace deletes a word"
        }
    };
    let enter_hint = if text.style == TextStyle::Code {
        "↵ = Enter · indentation is automatic"
    } else if multiline {
        "↵ = Enter"
    } else {
        ""
    };

    view! {
        <div class="card typing">
            <div class="typing-head">
                <div class="typing-title">
                    <span class="badge">{kind_badge}</span>
                    <h2>{text.title.clone()}</h2>
                </div>
                <button
                    class=move || if is_saved() { "btn small saved" } else { "btn small" }
                    on:click=move |_| { state.save_text(&t_for_save); }
                >
                    {move || if is_saved_label() { "★ Saved" } else { "☆ Save" }}
                </button>
            </div>
            {(!focus.is_empty()).then(|| view! { <p class="focus-line">{focus}</p> })}
            <div class="live">
                <Show when=show_wpm>
                    <div class="live-stat"><span class="live-value">{move || format!("{:.0}", live.get().wpm)}</span><span class="live-label">"wpm"</span></div>
                </Show>
                <div class="live-stat"><span class="live-value">{move || format!("{:.0}%", live.get().accuracy)}</span><span class="live-label">"accuracy"</span></div>
                <div class="live-stat"><span class="live-value">{move || fmt_duration(live.get().elapsed_ms)}</span><span class="live-label">"time"</span></div>
                <div class="live-stat"><span class="live-value">{move || live.get().errors}</span><span class="live-label">"mistakes"</span></div>
            </div>
            <div class=passage_class node_ref=container>{passage}</div>
            <div class="progress"><div class="progress-fill" style:width=move || format!("{:.1}%", live.get().progress * 100.0)></div></div>
            <div class="typing-foot muted small">
                {move || if started.get() { mode_hint.to_string() } else { "Start typing - the timer starts with your first key.".to_string() }}
                <span class="foot-keys">
                    {(!enter_hint.is_empty()).then(|| view! { <span class="kbd-hint">{enter_hint}</span> })}
                    <span class="kbd-hint">"Esc restarts"</span>
                </span>
            </div>
        </div>
    }
}

// ---------------------------------------------------------------- results

#[component]
fn ResultsPanel(result: SessionResult) -> impl IntoView {
    let state = expect_context::<AppState>();
    let a = result.analysis.clone();
    let t = result.text.clone();

    let points: Vec<(f64, f64)> = a.series.iter().map(|p| (p.t, p.wpm)).collect();
    let error_marks: Vec<f64> = a
        .series
        .iter()
        .filter(|p| p.errors > 0)
        .map(|p| p.t)
        .collect();

    let trouble = a.error_keys();
    let confusions = a.confusion_list();
    let trouble_view = if trouble.is_empty() {
        view! { <p class="muted">"No mistakes. Clean run!"</p> }.into_any()
    } else {
        let keys = trouble
            .iter()
            .take(10)
            .map(|(c, errors, attempts)| {
                view! {
                    <span class="key-chip" title=format!("{errors} of {attempts} first attempts wrong")>
                        <kbd>{key_label(*c)}</kbd>
                        <span class="muted">{format!("×{errors}")}</span>
                    </span>
                }
            })
            .collect_view();
        let conf = confusions
            .iter()
            .take(6)
            .map(|(e, typed, n)| {
                view! {
                    <span class="conf">
                        "typed " <kbd>{key_label(*typed)}</kbd> " for " <kbd>{key_label(*e)}</kbd>
                        <span class="muted">{format!(" ×{n}")}</span>
                    </span>
                }
            })
            .collect_view();
        view! {
            <div class="key-chips">{keys}</div>
            <div class="conf-list">{conf}</div>
        }
        .into_any()
    };

    let mut words: Vec<(String, bool)> = a.missed_words.iter().map(|w| (w.clone(), true)).collect();
    words.extend(a.slow_words.iter().map(|w| (w.clone(), false)));
    let has_words = !words.is_empty();
    let word_chips = words
        .into_iter()
        .map(|(w, missed)| {
            let w2 = w.clone();
            let w3 = w.clone();
            let in_bank = move || state.library.with(|l| l.has_word(&w3));
            let in_bank_label = in_bank.clone();
            view! {
                <span class=if missed { "word-chip missed" } else { "word-chip slow" }>
                    {w.clone()}
                    <button
                        class="chip-add"
                        title="Add to word bank"
                        disabled=in_bank
                        on:click=move |_| state.add_word(&w2)
                    >
                        {move || if in_bank_label() { "✓" } else { "+" }}
                    </button>
                </span>
            }
        })
        .collect_view();

    let next_label = match &t.kind {
        TextKind::Ai { .. } => "Next passage ✨",
        TextKind::Drill(_) => "New drill",
        TextKind::Saved { .. } => "Next saved passage",
        TextKind::Custom => "Type it again",
        TextKind::Excel(_) => "New formulas",
        TextKind::Code(_) => "Next snippet",
        TextKind::Numbers(_) => "New numbers",
        TextKind::Paragraphs(ParagraphStyle::Documents) => "Next document",
        TextKind::Paragraphs(ParagraphStyle::Lines) => "New line drill",
        TextKind::Endless(_) => "New endless session",
    };
    let endless = result.endless.clone();
    let is_endless = endless.is_some();
    let is_ai = matches!(t.kind, TextKind::Ai { .. });
    let text_for_check = t.text.clone();
    let is_saved = move || state.saved_id_for(&text_for_check).is_some();
    let is_saved_label = is_saved.clone();
    let t_save = t.clone();
    let has_inspiration = !t.takeaway.is_empty();
    let source_line = if t.source.is_empty() || t.source == "Original" {
        String::new()
    } else {
        format!("— {}", t.source)
    };

    view! {
        <div class="results">
            <div class="card results-hero">
                <div class="hero">
                    <span class="hero-value">{format!("{:.0}", a.wpm)}</span>
                    <span class="hero-label">"words per minute"</span>
                    {result.new_best.then(|| view! { <span class="badge best">"New personal best"</span> })}
                </div>
                <div class="stat-row">
                    <div class="stat"><span class="stat-value">{format!("{:.1}%", a.accuracy)}</span><span class="stat-label">"Accuracy"</span></div>
                    <div class="stat"><span class="stat-value">{format!("{:.0}", a.raw_wpm)}</span><span class="stat-label">"Raw wpm"</span></div>
                    <div class="stat"><span class="stat-value">{format!("{:.0}%", a.consistency)}</span><span class="stat-label">"Consistency"</span></div>
                    <div class="stat"><span class="stat-value">{fmt_duration(a.duration_ms)}</span><span class="stat-label">"Time"</span></div>
                    <div class="stat"><span class="stat-value">{a.errors}</span><span class="stat-label">"Mistakes"</span></div>
                    <div class="stat"><span class="stat-value">{a.chars}</span><span class="stat-label">"Characters"</span></div>
                </div>
            </div>

            <div class="results-actions">
                <button class="btn primary" disabled=move || is_ai && state.generating.get() on:click=move |_| state.next_text()>
                    {move || if is_ai && state.generating.get() { "Writing…" } else { next_label }}
                </button>
                {(!is_endless).then(|| view! {
                    <button class="btn" on:click=move |_| state.restart()>"Retry (Esc)"</button>
                })}
                <button class="btn" on:click=move |_| state.start_drill(DrillKind::Mistakes)>"Practise my mistakes"</button>
                {(!is_endless).then(|| view! {
                    <button class=move || if is_saved() { "btn saved" } else { "btn" } on:click=move |_| { state.save_text(&t_save); }>
                        {move || if is_saved_label() { "★ Saved" } else { "☆ Save passage" }}
                    </button>
                })}
            </div>
            {move || state.gen_error.get().map(|e| view! { <div class="callout error">{e}</div> })}

            {has_inspiration.then(|| view! {
                <div class="card inspiration">
                    <span class="eyebrow">"Takeaway"</span>
                    <blockquote>{t.takeaway.clone()}</blockquote>
                    <p class="muted">{t.title.clone()} " " {source_line.clone()}</p>
                </div>
            })}

            {match endless {
                Some(e) => view! {
                    <EndurancePanel result=e duration_ms=a.duration_ms/>
                    <div class="card">
                        <h3>"Trouble spots"</h3>
                        {trouble_view}
                    </div>
                }
                .into_any(),
                None => view! {
                    <div class="grid-2">
                        <div class="card">
                            <h3>"Speed over time"</h3>
                            <p class="muted small">"Net words per minute from the start; ticks mark seconds with mistakes."</p>
                            <LineChart points=points markers=error_marks x_kind=XKind::Seconds y_unit="wpm" height=170.0 label="Speed over time"/>
                        </div>
                        <div class="card">
                            <h3>"Trouble spots"</h3>
                            {trouble_view}
                        </div>
                    </div>
                }
                .into_any(),
            }}

            {has_words.then(|| view! {
                <div class="card">
                    <h3>"Words to work on"</h3>
                    <p class="muted small">"✗ words you mistyped · ◷ words you typed correctly but slowly. Press + to keep one in your word bank."</p>
                    <div class="word-chips">{word_chips}</div>
                </div>
            })}
        </div>
    }
}
