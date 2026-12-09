//! Library: saved passages (with their takeaways) and the word bank.

use leptos::prelude::*;
use typing_core::library::SavedPassage;
use typing_core::text::{word_count, TextStyle};

use crate::state::{category_label, fmt_date, AppState, DrillKind, SourceTab, ToastKind, View};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibTab {
    Passages,
    Words,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortBy {
    Newest,
    LeastPractised,
    MostPractised,
    Fastest,
}

fn confirm(message: &str) -> bool {
    window().confirm_with_message(message).unwrap_or(false)
}

#[component]
pub fn LibraryView() -> impl IntoView {
    let state = expect_context::<AppState>();
    let tab = RwSignal::new(LibTab::Passages);
    let counts = move || state.library.with(|l| (l.passages.len(), l.words.len()));
    let tab_button = move |t: LibTab| {
        view! {
            <button
                class=move || if tab.get() == t { "tab active" } else { "tab" }
                on:click=move |_| tab.set(t)
            >
                {move || match t {
                    LibTab::Passages => format!("📚 Passages ({})", counts().0),
                    LibTab::Words => format!("🔤 Word bank ({})", counts().1),
                }}
            </button>
        }
    };
    view! {
        <section class="library">
            <div class="card">
                <div class="tabs" role="tablist">
                    {tab_button(LibTab::Passages)}
                    {tab_button(LibTab::Words)}
                </div>
                {move || match tab.get() {
                    LibTab::Passages => view! { <PassageList/> }.into_any(),
                    LibTab::Words => view! { <WordBank/> }.into_any(),
                }}
            </div>
        </section>
    }
}

#[component]
fn PassageList() -> impl IntoView {
    let state = expect_context::<AppState>();
    let query = RwSignal::new(String::new());
    let category = RwSignal::new(String::new());
    let sort = RwSignal::new(SortBy::Newest);
    let expanded = RwSignal::new(None::<String>);

    let categories = move || {
        state.library.with(|l| {
            let mut v: Vec<String> = l.passages.iter().map(|p| p.category.clone()).collect();
            v.sort();
            v.dedup();
            v
        })
    };
    let filtered = move || {
        let q = query.get().trim().to_lowercase();
        let c = category.get();
        let mut v: Vec<SavedPassage> = state.library.with(|l| {
            l.passages
                .iter()
                .filter(|p| c.is_empty() || p.category == c)
                .filter(|p| {
                    q.is_empty()
                        || p.title.to_lowercase().contains(&q)
                        || p.text.to_lowercase().contains(&q)
                        || p.takeaway.to_lowercase().contains(&q)
                })
                .cloned()
                .collect()
        });
        match sort.get() {
            SortBy::Newest => v.sort_by(|a, b| b.created_ts.total_cmp(&a.created_ts)),
            SortBy::LeastPractised => v.sort_by(|a, b| {
                a.practiced
                    .cmp(&b.practiced)
                    .then(b.created_ts.total_cmp(&a.created_ts))
            }),
            SortBy::MostPractised => v.sort_by_key(|p| std::cmp::Reverse(p.practiced)),
            SortBy::Fastest => v.sort_by(|a, b| b.best_wpm.total_cmp(&a.best_wpm)),
        }
        v
    };

    let list = move || {
        let items = filtered();
        if items.is_empty() {
            let empty = state.library.with(|l| l.passages.is_empty());
            let msg = if empty {
                "Nothing saved yet. Press ☆ Save on any passage - AI-written or your own - to keep it here for later practice."
            } else {
                "No passages match your search."
            };
            return view! { <p class="muted empty">{msg}</p> }.into_any();
        }
        items
            .into_iter()
            .map(|p| view! { <PassageCard passage=p expanded=expanded/> })
            .collect_view()
            .into_any()
    };

    view! {
        <div class="lib-toolbar">
            <input
                class="input grow"
                type="search"
                placeholder="Search titles, text and takeaways"
                aria-label="Search passages"
                prop:value=move || query.get()
                on:input=move |ev| query.set(event_target_value(&ev))
            />
            <select
                class="input"
                aria-label="Category"
                on:change=move |ev| category.set(event_target_value(&ev))
            >
                <option value="">"All categories"</option>
                {move || {
                    categories()
                        .into_iter()
                        .map(|c| {
                            let selected = category.get_untracked() == c;
                            view! { <option value=c.clone() selected=selected>{category_label(&c)}</option> }
                        })
                        .collect_view()
                }}
            </select>
            <select
                class="input"
                aria-label="Sort"
                on:change=move |ev| {
                    sort.set(match event_target_value(&ev).as_str() {
                        "least" => SortBy::LeastPractised,
                        "most" => SortBy::MostPractised,
                        "fastest" => SortBy::Fastest,
                        _ => SortBy::Newest,
                    })
                }
            >
                <option value="newest">"Newest first"</option>
                <option value="least">"Least practised"</option>
                <option value="most">"Most practised"</option>
                <option value="fastest">"Best speed"</option>
            </select>
        </div>
        <div class="passage-list">{list}</div>
    }
}

#[component]
fn PassageCard(passage: SavedPassage, expanded: RwSignal<Option<String>>) -> impl IntoView {
    let state = expect_context::<AppState>();
    let p = passage;
    let id_open = p.id.clone();
    let is_open = move || expanded.with(|e| e.as_deref() == Some(id_open.as_str()));
    let is_open_aria = is_open.clone();
    let is_open_label = is_open.clone();
    let id_toggle = p.id.clone();
    let toggle = move |_| {
        expanded.update(|e| {
            *e = if e.as_deref() == Some(id_toggle.as_str()) {
                None
            } else {
                Some(id_toggle.clone())
            };
        })
    };
    let id_practice = p.id.clone();
    let id_delete = p.id.clone();
    let title_delete = p.title.clone();
    let delete = move |_| {
        if confirm(&format!("Delete \"{title_delete}\" from your library?")) {
            state.delete_passage(&id_delete);
            state.toast(ToastKind::Info, "Passage deleted");
        }
    };
    let text_words = p.text.clone();
    let add_words = move |_| {
        let n = state.add_words(long_words(&text_words));
        state.toast(
            ToastKind::Success,
            match n {
                0 => "Its longer words are already in your word bank".to_string(),
                1 => "Added 1 word to your word bank".to_string(),
                n => format!("Added {n} words to your word bank"),
            },
        );
    };
    let stats = if p.practiced == 0 {
        "Not practised yet".to_string()
    } else {
        format!(
            "Practised {}× · best {:.0} wpm · {:.0}% accuracy · last {}",
            p.practiced,
            p.best_wpm,
            p.best_accuracy,
            fmt_date(p.last_ts)
        )
    };
    let meta = format!(
        "{} words · saved {}",
        word_count(&p.text),
        fmt_date(p.created_ts)
    );
    let source =
        (!p.source.is_empty() && p.source != "Original").then(|| format!("— {}", p.source));
    // Code and formulas have no words worth banking.
    let has_words = !TextStyle::of_category(&p.category).is_code_like();
    let takeaway = (!p.takeaway.is_empty()).then(|| p.takeaway.clone());
    let text = p.text.clone();

    view! {
        <article class="passage-card">
            <div class="passage-card-head">
                <div class="passage-card-title">
                    <h3>{p.title.clone()}</h3>
                    <p class="muted small">
                        <span class="badge">{category_label(&p.category)}</span>
                        " "
                        {meta}
                    </p>
                </div>
                <div class="row wrap">
                    <button class="btn primary small" on:click=move |_| state.practice_saved(&id_practice)>"Practise"</button>
                    <button class="btn small" on:click=toggle aria-expanded=move || is_open_aria().to_string()>
                        {move || if is_open_label() { "Hide text" } else { "Read" }}
                    </button>
                </div>
            </div>
            {takeaway.map(|t| view! { <blockquote class="takeaway">{t}</blockquote> })}
            {source.map(|s| view! { <p class="muted small source">{s}</p> })}
            <Show when=is_open>
                <p class="passage-full">{text.clone()}</p>
                <div class="row wrap">
                    {has_words.then(|| view! {
                        <button class="btn small ghost" on:click=add_words.clone()>"Add its long words to word bank"</button>
                    })}
                    <button class="btn small ghost danger" on:click=delete.clone()>"Delete passage"</button>
                </div>
            </Show>
            <p class="muted small">{stats}</p>
        </article>
    }
}

/// The words of at least 6 letters in a passage.
fn long_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() >= 6)
        .map(str::to_string)
        .collect()
}

#[component]
fn WordBank() -> impl IntoView {
    let state = expect_context::<AppState>();
    let input = RwSignal::new(String::new());
    let add = move || {
        let text = input.get_untracked();
        if text.trim().is_empty() {
            return;
        }
        let n = state.add_words(vec![text]);
        if n == 0 {
            state.toast(ToastKind::Info, "Those words are already in your word bank");
        } else {
            state.toast(
                ToastKind::Success,
                format!("Added {n} word{}", if n == 1 { "" } else { "s" }),
            );
        }
        input.set(String::new());
    };
    let has_words = move || state.library.with(|l| !l.words.is_empty());
    let chips = move || {
        let words = state.library.with(|l| l.word_strings());
        words
            .into_iter()
            .map(|w| {
                let w2 = w.clone();
                view! {
                    <span class="word-chip">
                        {w.clone()}
                        <button
                            class="chip-add"
                            title="Remove"
                            aria-label=format!("Remove {w}")
                            on:click=move |_| state.remove_word(&w2)
                        >
                            "×"
                        </button>
                    </span>
                }
            })
            .collect_view()
    };
    let use_in_passages = move |_| {
        state.settings.update(|s| s.target_weak = true);
        state.source_tab.set(SourceTab::Ai);
        state.view.set(View::Practice);
        let writer = state.settings.with_untracked(|s| s.provider).label();
        state.toast(
            ToastKind::Info,
            format!("\"Target my weak spots\" is on: {writer} will weave a few word-bank words into each passage."),
        );
    };
    let clear = move |_| {
        if confirm("Remove every word from your word bank?") {
            state.clear_words();
        }
    };
    view! {
        <p class="muted small">
            "Words you want to master. Add them here, from your results, or from Insights. "
            "Practise them as a drill, or let Claude or Gemini use them in passages."
        </p>
        <div class="row">
            <input
                class="input grow"
                type="text"
                placeholder="Add words, separated by spaces or commas"
                aria-label="Add words"
                prop:value=move || input.get()
                on:input=move |ev| input.set(event_target_value(&ev))
                on:keydown=move |ev| {
                    if ev.key() == "Enter" {
                        add();
                    }
                }
            />
            <button class="btn" on:click=move |_| add()>"Add"</button>
        </div>
        <Show
            when=has_words
            fallback=|| view! { <p class="muted empty">"Your word bank is empty."</p> }
        >
            <div class="word-chips">{chips}</div>
            <div class="row wrap">
                <button class="btn primary" on:click=move |_| state.start_drill(DrillKind::WordBank)>"Practise word bank"</button>
                <button class="btn" on:click=use_in_passages>"Use in AI passages"</button>
                <button class="btn ghost danger" on:click=clear>"Clear all"</button>
            </div>
        </Show>
    }
}
