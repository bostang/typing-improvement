//! Root component: sign-in gate, header, navigation, the four views and toasts.

use leptos::prelude::*;
use typing_core::pricing::format_usd;

use crate::account::{LegacyDataBanner, Loading, Login, Offline};
use crate::insights::InsightsView;
use crate::library_view::LibraryView;
use crate::practice::PracticeView;
use crate::settings_view::SettingsView;
use crate::state::{AppState, Auth, ToastKind, View};
use crate::storage::{self, KEY_THEME};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Loading,
    Offline,
    SignIn,
    App,
}

#[component]
pub fn App() -> impl IntoView {
    let state = AppState::new();
    provide_context(state);
    apply_theme(&storage::load_raw(KEY_THEME).unwrap_or_else(|| "auto".into()));

    // Only changes when the screen does, so the app isn't rebuilt needlessly.
    let screen = Memo::new(move |_| match (state.auth.get(), state.loaded.get()) {
        (Auth::Checking, _) | (Auth::SignedIn { .. }, false) => Screen::Loading,
        (Auth::Offline, _) => Screen::Offline,
        (Auth::SignedOut { .. }, _) => Screen::SignIn,
        (Auth::SignedIn { .. }, true) => Screen::App,
    });

    view! {
        {move || match screen.get() {
            Screen::Loading => view! { <Loading/> }.into_any(),
            Screen::Offline => view! { <Offline/> }.into_any(),
            Screen::SignIn => view! { <Login/> }.into_any(),
            Screen::App => view! { <MainApp/> }.into_any(),
        }}
        <Toasts/>
    }
}

#[component]
fn MainApp() -> impl IntoView {
    let state = expect_context::<AppState>();

    // Start each view at the top.
    Effect::new(move |prev: Option<View>| {
        let v = state.view.get();
        if prev.is_some_and(|p| p != v) {
            window().scroll_to_with_x_and_y(0.0, 0.0);
        }
        v
    });

    // All views stay mounted so a typing session survives a quick look at Insights.
    let shown = move |v: View| {
        move || {
            if state.view.get() == v {
                "view"
            } else {
                "view hidden"
            }
        }
    };

    view! {
        <div class="app">
            <Header/>
            <main class="main">
                <LegacyDataBanner/>
                <div class=shown(View::Practice)><PracticeView/></div>
                <div class=shown(View::Insights)><InsightsView/></div>
                <div class=shown(View::Library)><LibraryView/></div>
                <div class=shown(View::Settings)><SettingsView/></div>
            </main>
        </div>
    }
}

fn apply_theme(theme: &str) {
    if let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        if theme == "auto" {
            let _ = root.remove_attribute("data-theme");
        } else {
            let _ = root.set_attribute("data-theme", theme);
        }
    }
}

#[component]
fn Header() -> impl IntoView {
    let state = expect_context::<AppState>();
    let theme = RwSignal::new(storage::load_raw(KEY_THEME).unwrap_or_else(|| "auto".into()));
    let cycle_theme = move |_| {
        let next = match theme.get_untracked().as_str() {
            "auto" => "light",
            "light" => "dark",
            _ => "auto",
        };
        theme.set(next.to_string());
        storage::save_raw(KEY_THEME, next);
        apply_theme(next);
    };
    let tab = move |v: View, label: &'static str| {
        view! {
            <button
                class=move || if state.view.get() == v { "nav-tab active" } else { "nav-tab" }
                on:click=move |_| state.view.set(v)
            >
                {label}
            </button>
        }
    };
    let spend = move || {
        state.ledger.with(|l| {
            if l.requests == 0 {
                "No API spend yet".to_string()
            } else {
                format!(
                    "{} spent · {} saved by cache",
                    format_usd(l.cost),
                    format_usd(l.saved.max(0.0))
                )
            }
        })
    };
    view! {
        <header class="header">
            <div class="brand">
                <span class="brand-mark" aria-hidden="true">"⌨"</span>
                <span class="brand-name">"Typing Coach"</span>
            </div>
            <nav class="nav">
                {tab(View::Practice, "Practice")}
                {tab(View::Insights, "Insights")}
                {tab(View::Library, "Library")}
                {tab(View::Settings, "Settings")}
            </nav>
            <div class="header-right">
                <button class="spend-pill" title="AI usage (estimated)" on:click=move |_| state.view.set(View::Settings)>
                    {spend}
                </button>
                <button class="icon-btn" title="Theme: auto / light / dark" on:click=cycle_theme>
                    {move || match theme.get().as_str() {
                        "light" => "☀ Light",
                        "dark" => "☾ Dark",
                        _ => "◐ Auto",
                    }}
                </button>
                <button
                    class="icon-btn"
                    title=move || format!("Signed in as {}", state.username())
                    on:click=move |_| state.sign_out()
                >
                    "Sign out"
                </button>
            </div>
        </header>
    }
}

#[component]
fn Toasts() -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <div class="toasts" role="status" aria-live="polite">
            {move || {
                state
                    .toasts
                    .get()
                    .into_iter()
                    .map(|t| {
                        let class = match t.kind {
                            ToastKind::Info => "toast",
                            ToastKind::Success => "toast success",
                            ToastKind::Error => "toast error",
                        };
                        let id = t.id;
                        view! {
                            <div class=class on:click=move |_| state.toasts.update(|v| v.retain(|x| x.id != id))>
                                {t.message}
                            </div>
                        }
                    })
                    .collect_view()
            }}
        </div>
    }
}
