//! Sign-in page, account settings, and moving data left in this browser by the
//! browser-only version over to the server.

use leptos::ev::SubmitEvent;
use leptos::prelude::*;
use leptos::task::spawn_local;
use typing_core::api::{
    AppData, Backup, ChangePassword, LoginRequest, UserInfo, MIN_PASSWORD_CHARS,
};

use crate::api::{self, ApiError};
use crate::state::{fmt_int, AppState, Auth, ToastKind};
use crate::storage;

#[component]
pub fn Login() -> impl IntoView {
    let state = expect_context::<AppState>();
    let username = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let setup_required = move || {
        state.auth.with(|a| {
            matches!(
                a,
                Auth::SignedOut {
                    setup_required: true
                }
            )
        })
    };

    let submit = move |ev: SubmitEvent| {
        ev.prevent_default();
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        error.set(None);
        let body = LoginRequest {
            username: username.get_untracked(),
            password: password.get_untracked(),
        };
        spawn_local(async move {
            match api::post::<_, UserInfo>("/api/login", &body).await {
                Ok(user) => {
                    password.try_set(String::new());
                    state.signed_in(user).await;
                }
                Err(e) => {
                    error.try_set(Some(e.to_string()));
                    busy.try_set(false);
                }
            }
        });
    };

    view! {
        <main class="auth-page">
            <form class="card auth-card" on:submit=submit>
                <div class="brand">
                    <span class="brand-mark" aria-hidden="true">"⌨"</span>
                    <span class="brand-name">"Typing Coach"</span>
                </div>
                <h2>"Sign in"</h2>
                <Show when=setup_required>
                    <div class="callout">
                        <p>"There's no account yet. On the computer running the server, create yours:"</p>
                        <pre class="code"><code>"cargo run -p typing-server --release -- user add yourname"</code></pre>
                        <p>"Then sign in here."</p>
                    </div>
                </Show>
                <div class="field">
                    <label class="field-label" for="login-user">"Username"</label>
                    <input
                        id="login-user"
                        class="input"
                        type="text"
                        autocomplete="username"
                        autocapitalize="none"
                        spellcheck="false"
                        required
                        autofocus
                        prop:value=move || username.get()
                        on:input=move |ev| username.set(event_target_value(&ev))
                    />
                </div>
                <div class="field">
                    <label class="field-label" for="login-password">"Password"</label>
                    <input
                        id="login-password"
                        class="input"
                        type="password"
                        autocomplete="current-password"
                        required
                        prop:value=move || password.get()
                        on:input=move |ev| password.set(event_target_value(&ev))
                    />
                </div>
                {move || error.get().map(|e| view! { <div class="callout error" role="alert">{e}</div> })}
                <button class="btn primary" type="submit" disabled=move || busy.get()>
                    {move || if busy.get() { "Signing in…" } else { "Sign in" }}
                </button>
                <div class="muted small">
                    <p>"Forgot your password? Set a new one on the server:"</p>
                    <pre class="code"><code>"cargo run -p typing-server --release -- user passwd yourname"</code></pre>
                </div>
            </form>
        </main>
    }
}

/// The server couldn't be reached when the page loaded.
#[component]
pub fn Offline() -> impl IntoView {
    let state = expect_context::<AppState>();
    view! {
        <main class="auth-page">
            <div class="card auth-card">
                <h2>"Can't reach the server"</h2>
                <p class="muted">
                    "Typing Coach keeps your data on its server, and it isn't answering. "
                    "Check that the server is still running, then try again:"
                </p>
                <pre class="code"><code>"cargo run -p typing-server --release -- serve"</code></pre>
                <button class="btn primary" on:click=move |_| state.bootstrap()>"Try again"</button>
            </div>
        </main>
    }
}

#[component]
pub fn Loading() -> impl IntoView {
    view! {
        <main class="auth-page" aria-busy="true">
            <p class="muted">"Loading…"</p>
        </main>
    }
}

/// Settings → Account.
#[component]
pub fn AccountCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let current = RwSignal::new(String::new());
    let new = RwSignal::new(String::new());
    let repeat = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);

    let change = move |ev: SubmitEvent| {
        ev.prevent_default();
        let (c, n, r) = (
            current.get_untracked(),
            new.get_untracked(),
            repeat.get_untracked(),
        );
        if n.chars().count() < MIN_PASSWORD_CHARS {
            error.set(Some(format!(
                "Use at least {MIN_PASSWORD_CHARS} characters for the new password."
            )));
            return;
        }
        if n != r {
            error.set(Some("The new passwords don't match.".into()));
            return;
        }
        error.set(None);
        busy.set(true);
        spawn_local(async move {
            let result =
                api::post_unit("/api/password", &ChangePassword { current: c, new: n }).await;
            busy.try_set(false);
            match result {
                Ok(()) => {
                    for s in [current, new, repeat] {
                        s.try_set(String::new());
                    }
                    state.toast(
                        ToastKind::Success,
                        "Password changed. Your other devices were signed out.",
                    );
                }
                Err(e @ ApiError::SignedOut(_)) => state.report(&e, "Couldn't change the password"),
                Err(e) => {
                    error.try_set(Some(e.to_string()));
                }
            }
        });
    };

    let sign_out_everywhere = move |_| {
        if !window()
            .confirm_with_message("Sign out on every device, including this one?")
            .unwrap_or(false)
        {
            return;
        }
        spawn_local(async move {
            match api::post_empty("/api/logout-all").await {
                Ok(()) => {
                    state.current.set(None);
                    state.signed_out(Some("Signed out on every device"));
                }
                Err(e) => state.report(&e, "Couldn't sign out everywhere"),
            }
        });
    };

    let field = move |id: &'static str,
                      label: &'static str,
                      autocomplete: &'static str,
                      value: RwSignal<String>| {
        view! {
            <div class="field">
                <label class="field-label" for=id>{label}</label>
                <input
                    id=id
                    class="input"
                    type="password"
                    autocomplete=autocomplete
                    required
                    prop:value=move || value.get()
                    on:input=move |ev| value.set(event_target_value(&ev))
                />
            </div>
        }
    };

    view! {
        <div class="card">
            <h3>"Account"</h3>
            <p class="muted small">
                "Signed in as " <strong>{move || state.username()}</strong>
                ". Your statistics, library and settings are stored in the server's SQLite database."
            </p>
            <div class="row wrap">
                <button class="btn" on:click=move |_| state.sign_out()>"Sign out"</button>
                <button class="btn ghost danger" on:click=sign_out_everywhere>"Sign out everywhere"</button>
            </div>
            <form class="password-form" on:submit=change>
                <span class="field-label">"Change password"</span>
                <input type="text" autocomplete="username" hidden readonly prop:value=move || state.username()/>
                {field("pw-current", "Current password", "current-password", current)}
                {field("pw-new", "New password", "new-password", new)}
                {field("pw-repeat", "Repeat the new password", "new-password", repeat)}
                {move || error.get().map(|e| view! { <div class="callout error" role="alert">{e}</div> })}
                <div class="row">
                    <button class="btn" type="submit" disabled=move || busy.get()>
                        {move || if busy.get() { "Changing…" } else { "Change password" }}
                    </button>
                    <span class="muted small">"Other devices are signed out when you change it."</span>
                </div>
            </form>
        </div>
    }
}

fn describe(b: &Backup) -> String {
    let sessions = b.profile.as_ref().map_or(0, |p| p.history.len());
    let passages = b.library.as_ref().map_or(0, |l| l.passages.len());
    let words = b.library.as_ref().map_or(0, |l| l.words.len());
    let plural = |n: usize, one: &str, many: &str| {
        format!("{} {}", fmt_int(n as u64), if n == 1 { one } else { many })
    };
    format!(
        "{}, {} and {}",
        plural(sessions, "typing session", "typing sessions"),
        plural(passages, "saved passage", "saved passages"),
        plural(words, "word-bank word", "word-bank words")
    )
}

/// Shown while this browser still holds data from the browser-only version.
#[component]
pub fn LegacyDataBanner() -> impl IntoView {
    let state = expect_context::<AppState>();
    let legacy = RwSignal::new(storage::legacy_backup());
    let busy = RwSignal::new(false);

    let move_it = move |_| {
        let Some(backup) = legacy.get_untracked() else {
            return;
        };
        let server_has_data = state.profile.with_untracked(|p| !p.history.is_empty())
            || state
                .library
                .with_untracked(|l| !l.passages.is_empty() || !l.words.is_empty())
            || state.ledger.with_untracked(|l| l.requests > 0);
        if server_has_data
            && !window()
                .confirm_with_message(
                    "Your account on the server already has statistics, a library or usage totals. \
                     Replace them with this browser's copy?",
                )
                .unwrap_or(false)
        {
            return;
        }
        busy.set(true);
        spawn_local(async move {
            let result = api::post::<_, AppData>("/api/import", &backup).await;
            busy.try_set(false);
            match result {
                Ok(data) => {
                    state.apply_data(data);
                    storage::clear_legacy();
                    legacy.try_set(None);
                    state.toast(
                        ToastKind::Success,
                        "Moved this browser's data to the server",
                    );
                }
                Err(e) => state.report(&e, "Couldn't move the data"),
            }
        });
    };
    let download = move |_| {
        let Some(backup) = legacy.get_untracked() else {
            return;
        };
        let json = serde_json::to_string_pretty(&backup).unwrap_or_default();
        if let Err(e) =
            storage::download("typing-coach-browser-data.json", &json, "application/json")
        {
            state.toast(ToastKind::Error, format!("Download failed: {e}"));
        }
    };
    let discard = move |_| {
        if window()
            .confirm_with_message("Delete the copy kept in this browser? This can't be undone.")
            .unwrap_or(false)
        {
            storage::clear_legacy();
            legacy.set(None);
            state.toast(ToastKind::Info, "Removed the browser copy");
        }
    };

    view! {
        <Show when=move || legacy.with(Option::is_some)>
            <section class="card banner" aria-label="Data from the earlier version">
                <div>
                    <strong>"This browser still has data from the browser-only version"</strong>
                    <p class="muted small">
                        {move || legacy.with(|b| b.as_ref().map(describe).unwrap_or_default())}
                        ". Move it to the server so it stays with your account."
                    </p>
                </div>
                <div class="row wrap">
                    <button class="btn primary" disabled=move || busy.get() on:click=move_it>
                        {move || if busy.get() { "Moving…" } else { "Move it to the server" }}
                    </button>
                    <button class="btn" on:click=download>"Download a copy"</button>
                    <button class="btn ghost danger" on:click=discard>"Discard"</button>
                </div>
            </section>
        </Show>
    }
}
