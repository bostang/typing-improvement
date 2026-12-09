//! Settings: who writes passages (Claude or Gemini), with model, effort and
//! caching (the API keys live on the server); usage and cache savings; typing
//! options; backup and reset; account.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use typing_core::api::{AppData, Backup, CheckKey, KeyStatus, BACKUP_APP};
use typing_core::engine::ErrorMode;
use typing_core::gemini;
use typing_core::library::Library;
use typing_core::pricing::{self, format_usd, models_for, Ledger, Provider, Usage};
use typing_core::profile::Profile;
use typing_core::prompt::SYSTEM_PROMPT;
use typing_core::settings::{CacheTtl, Settings};
use typing_core::text::approx_tokens;

use crate::account::AccountCard;
use crate::api;
use crate::state::{fmt_date, fmt_int, AppState, ToastKind};
use crate::storage;

#[component]
pub fn SettingsView() -> impl IntoView {
    view! {
        <section class="settings">
            <WriterCard/>
            <UsageCard/>
            <TypingCard/>
            <DataCard/>
            <AccountCard/>
        </section>
    }
}

/// A price per million tokens: `$4`, `$1.50`, `$0.075`.
fn fmt_price(x: f64) -> String {
    if x >= 1.0 && (x - x.round()).abs() < 1e-9 {
        format!("${x:.0}")
    } else if ((x * 100.0) - (x * 100.0).round()).abs() < 1e-9 {
        format!("${x:.2}")
    } else {
        format!("${x:.3}")
    }
}

/// Rough cost of one passage: `(without a cache hit, with one)`. For Claude the
/// first call writes the cache; for Gemini a miss reads everything at full price.
fn estimate(s: &Settings) -> (f64, f64) {
    let user = 90;
    let thinking = match s.effort.as_str() {
        "low" => 200,
        "medium" => 700,
        _ => 1600,
    };
    let output = (s.length.words() as f64 * 1.4) as u64 + 120 + thinking;
    let (cold, warm) = match s.provider {
        Provider::Claude => {
            let system = approx_tokens(SYSTEM_PROMPT) as u64;
            (
                Usage {
                    input_tokens: user,
                    output_tokens: output,
                    cache_creation_input_tokens: system,
                    ..Default::default()
                },
                Usage {
                    input_tokens: user,
                    output_tokens: output,
                    cache_read_input_tokens: system,
                    ..Default::default()
                },
            )
        }
        Provider::Gemini => {
            let system = approx_tokens(gemini::system_instruction()) as u64;
            (
                Usage {
                    input_tokens: user + system,
                    output_tokens: output,
                    ..Default::default()
                },
                Usage {
                    input_tokens: user,
                    output_tokens: output,
                    cache_read_input_tokens: system,
                    ..Default::default()
                },
            )
        }
    };
    let model = s.active_model();
    (
        pricing::cost(&cold, model, s.cache_ttl).total,
        pricing::cost(&warm, model, s.cache_ttl).total,
    )
}

/// Where to create a key for this provider.
fn key_source(p: Provider) -> &'static str {
    match p {
        Provider::Claude => "Create a key in the Claude Console (Settings → API keys).",
        Provider::Gemini => "Create a key in Google AI Studio (Get API key).",
    }
}

/// How the free key check works for this provider.
fn check_note(p: Provider) -> String {
    let how = match p {
        Provider::Claude => {
            "it asks the Models API about the selected model, which bills no tokens"
        }
        Provider::Gemini => "it reads the selected model's details, which generates nothing",
    };
    format!(
        "Checking is free: {how}. To change the key, edit {} in the server's .env file and restart it.",
        p.key_var()
    )
}

#[component]
fn WriterCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;
    let checking = RwSignal::new(false);
    let provider = move || settings.with(|s| s.provider);

    let check = move |_| {
        let model = settings.with_untracked(|s| s.active_model().to_string());
        checking.set(true);
        spawn_local(async move {
            let result = api::post::<_, KeyStatus>("/api/check-key", &CheckKey { model }).await;
            checking.try_set(false);
            match result {
                Ok(k) => state.toast(
                    ToastKind::Success,
                    format!("The server's key works - {} is ready.", k.display_name),
                ),
                Err(e) => state.report(&e, "Key check failed"),
            }
        });
    };

    let provider_cards = Provider::ALL
        .into_iter()
        .map(|p| {
            let blurb = match p {
                Provider::Claude => "Anthropic's models. You choose how long the prompt cache lasts.",
                Provider::Gemini => "Google's models. Caching is automatic, and free-tier keys work.",
            };
            view! {
                <label class=move || if provider() == p { "option-card active" } else { "option-card" }>
                    <input
                        type="radio"
                        name="provider"
                        prop:checked=move || provider() == p
                        on:change=move |_| settings.update(|s| s.provider = p)
                    />
                    <span class="option-body">
                        <span class="option-title">{p.label()}</span>
                        <span class="muted small">{blurb}</span>
                        {move || if state.provider_ready(p) {
                            view! { <span class="status-ok small">"✓ Key on the server"</span> }.into_any()
                        } else {
                            view! { <span class="muted small">"No key on the server yet"</span> }.into_any()
                        }}
                    </span>
                </label>
            }
        })
        .collect_view();

    let key_field = move || {
        let p = provider();
        if state.provider_ready(p) {
            view! {
                <div class="row wrap">
                    <span class="status-ok">{format!("✓ The server has a {} API key", p.label())}</span>
                    <button class="btn" disabled=move || checking.get() on:click=check>
                        {move || if checking.get() { "Checking…" } else { "Check key" }}
                    </button>
                </div>
                <p class="note">{check_note(p)}</p>
            }
            .into_any()
        } else {
            view! {
                <div class="callout">
                    <p><strong>{format!("The server has no {} API key yet.", p.label())}</strong></p>
                    <p>
                        {key_source(p)}
                        " In the project folder, put it in the "<code>".env"</code>" file next to the server:"
                    </p>
                    <pre class="code"><code>{format!("{}=your-key-here", p.key_var())}</code></pre>
                    <p>"Then restart the server and reload this page."</p>
                </div>
            }
            .into_any()
        }
    };

    let models = move || {
        let p = provider();
        models_for(p)
            .map(|m| {
                let id = m.id;
                let prices = format!(
                    "{} input · {} output · {} cached input, per million tokens",
                    fmt_price(m.input),
                    fmt_price(m.output),
                    fmt_price(m.cache_read)
                );
                view! {
                    <label class=move || if settings.with(|s| s.active_model() == id) { "option-card active" } else { "option-card" }>
                        <input
                            type="radio"
                            name="model"
                            prop:checked=move || settings.with(|s| s.active_model() == id)
                            on:change=move |_| settings.update(|s| match p {
                                Provider::Claude => s.model = id.to_string(),
                                Provider::Gemini => s.gemini_model = id.to_string(),
                            })
                        />
                        <span class="option-body">
                            <span class="option-title">{m.label}</span>
                            <span class="muted small">{m.blurb}</span>
                            <span class="muted small">{prices}</span>
                        </span>
                    </label>
                }
            })
            .collect_view()
    };

    let effort_seg = [("low", "Low"), ("medium", "Medium"), ("high", "High")]
        .into_iter()
        .map(|(id, label)| {
            view! {
                <button
                    class=move || if settings.with(|s| s.effort == id) { "seg active" } else { "seg" }
                    on:click=move |_| settings.update(|s| s.effort = id.to_string())
                >
                    {label}
                </button>
            }
        })
        .collect_view();
    let effort_note = move || {
        match provider() {
        Provider::Claude => "How much Claude thinks before writing. Low is quick, cheap and plenty for short passages; \
                             higher effort can polish the writing but costs more output tokens.",
        Provider::Gemini => "Gemini's thinking level. Low is quick, cheap and plenty for short passages; \
                             higher levels can polish the writing, and thinking tokens bill as output.",
    }
    };

    let ttl_card = move |ttl: CacheTtl, title: &'static str, body: &'static str| {
        view! {
            <label class=move || if settings.with(|s| s.cache_ttl == ttl) { "option-card active" } else { "option-card" }>
                <input
                    type="radio"
                    name="cache-ttl"
                    prop:checked=move || settings.with(|s| s.cache_ttl == ttl)
                    on:change=move |_| settings.update(|s| s.cache_ttl = ttl)
                />
                <span class="option-body">
                    <span class="option-title">{title}</span>
                    <span class="muted small">{body}</span>
                </span>
            </label>
        }
    };

    let estimate_line = move || {
        let s = settings.get();
        let (cold, warm) = estimate(&s);
        let length = s.length.label().to_lowercase();
        match s.provider {
            Provider::Claude => format!(
                "Rough cost of one {length} passage with these settings: about {} for the first one, then about {} each while the cache is warm.",
                format_usd(cold),
                format_usd(warm)
            ),
            Provider::Gemini => format!(
                "Rough cost of one {length} passage with these settings on a paid key: about {} when Gemini misses its cache, and about {} when it hits.",
                format_usd(cold),
                format_usd(warm)
            ),
        }
    };

    let claude_cache = move || {
        view! {
            <div class="option-grid two">
                {ttl_card(
                    CacheTtl::FiveMinutes,
                    "5 minutes",
                    "Writing the cache costs 1.25× normal input once; every passage within 5 minutes reads it at a tenth of the price or less and keeps it alive. Best for back-to-back practice.",
                )}
                {ttl_card(
                    CacheTtl::OneHour,
                    "1 hour",
                    "Writing costs 2× normal input, but the cache survives breaks of up to an hour. Better if you type a passage every 10-30 minutes.",
                )}
            </div>
            <p class="note">
                "The app's long instructions (about "
                {fmt_int(approx_tokens(SYSTEM_PROMPT) as u64)}
                " tokens) are identical in every request and marked for caching; only the short request - category, "
                "length, your weak keys - changes. Changing the model or effort starts a fresh cache."
            </p>
        }
    };

    let gemini_cache = move || {
        view! {
            <p class="note">
                "Gemini caches on its own; there is nothing to set. The app's instructions for Gemini (about "
                {fmt_int(approx_tokens(gemini::system_instruction()) as u64)}
                " tokens) are identical in every request. They include extra example passages so they're over the "
                {fmt_int(gemini::MIN_CACHED_TOKENS as u64)}
                "-token minimum Gemini needs before it caches anything. When Google finds them in its cache, they're "
                "billed at a 95% discount (90% on Flash-Lite). Hits are best effort: Google doesn't promise one, so "
                "a passage now and then is billed at full price."
            </p>
            <p class="note">
                "With a free-tier key Gemini costs nothing, but Google may use your requests and the passages to "
                "improve its products. Gemini 4 Neon needs a paid key. The app counts list prices either way."
            </p>
        }
    };

    view! {
        <div class="card">
            <h3>"Passage writer"</h3>
            <p class="muted small">
                "Claude or Gemini writes your practice passages. The server makes the calls with its own API keys, "
                "so the keys never reach this browser. Drills, analysis and everything else work without them."
            </p>

            <div class="field">
                <span class="field-label">"Who writes"</span>
                <div class="option-grid two">{provider_cards}</div>
            </div>

            <div class="field">
                <span class="field-label">"API key"</span>
                {key_field}
            </div>

            <div class="field">
                <span class="field-label">"Model"</span>
                <div class="option-grid">{models}</div>
            </div>

            <div class="field">
                <span class="field-label">{move || match provider() {
                    Provider::Claude => "Effort",
                    Provider::Gemini => "Thinking",
                }}</span>
                <div class="segmented">{effort_seg}</div>
                <p class="note">{effort_note}</p>
            </div>

            <div class="field">
                <span class="field-label">"Caching"</span>
                {move || match provider() {
                    Provider::Claude => claude_cache().into_any(),
                    Provider::Gemini => gemini_cache().into_any(),
                }}
                <p class="note strong">{estimate_line}</p>
            </div>
        </div>
    }
}

fn stat(label: &'static str, value: impl Fn() -> String + Send + Sync + 'static) -> impl IntoView {
    view! {
        <div class="stat">
            <span class="stat-value">{value}</span>
            <span class="stat-label">{label}</span>
        </div>
    }
}

fn row(label: &'static str, value: impl Fn() -> String + Send + Sync + 'static) -> impl IntoView {
    view! {
        <tr>
            <td>{label}</td>
            <td class="num">{value}</td>
        </tr>
    }
}

#[component]
fn UsageCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let ledger = state.ledger;
    let last = move || {
        ledger.with(|l| l.last.clone()).map(|c| {
            let cache = if c.usage.cache_read_input_tokens > 0 {
                format!(
                    "read {} cached tokens",
                    fmt_int(c.usage.cache_read_input_tokens)
                )
            } else if c.usage.cache_creation_input_tokens > 0 {
                format!(
                    "wrote {} tokens to the cache",
                    fmt_int(c.usage.cache_creation_input_tokens)
                )
            } else {
                "no cache activity".to_string()
            };
            let model = pricing::model_info(&c.model)
                .map(|m| m.label.to_string())
                .unwrap_or(c.model.clone());
            format!(
                "Last passage: {} · {} · {} in, {} out · {} · {:.1} s{}",
                fmt_date(c.ts),
                model,
                fmt_int(c.usage.input_tokens),
                fmt_int(c.usage.output_tokens),
                cache,
                c.latency_ms / 1000.0,
                if c.fell_back {
                    " · written by the fallback model"
                } else {
                    ""
                }
            )
        })
    };
    let reset = move |_| {
        if !window()
            .confirm_with_message(
                "Reset the usage counters? The server keeps its log of past calls, and nothing changes on your Claude or Google account.",
            )
            .unwrap_or(false)
        {
            return;
        }
        spawn_local(async move {
            match api::post_for::<Ledger>("/api/usage/reset").await {
                Ok(l) => ledger.set(l),
                Err(e) => state.report(&e, "Couldn't reset the counters"),
            }
        });
    };
    view! {
        <div class="card">
            <h3>"Usage and cache savings"</h3>
            <p class="muted small">
                "Counted by the server from the token usage each response reports, at list prices. "
                "The Claude Console and Google AI Studio show what you're actually billed."
            </p>
            <div class="stat-row">
                {stat("Passages generated", move || ledger.with(|l| l.requests.to_string()))}
                {stat("Served from cache", move || ledger.with(|l| {
                    if l.requests == 0 { "-".to_string() } else { format!("{} of {}", l.cache_hits, l.requests) }
                }))}
                {stat("Spent", move || ledger.with(|l| format_usd(l.cost)))}
                {stat("Saved by caching", move || ledger.with(|l| format_usd(l.saved.max(0.0))))}
            </div>
            <table class="table compact">
                <tbody>
                    {row("Input tokens at full price", move || ledger.with(|l| fmt_int(l.usage.input_tokens)))}
                    {row("Tokens written to the cache", move || ledger.with(|l| fmt_int(l.usage.cache_creation_input_tokens)))}
                    {row("Tokens read from the cache", move || ledger.with(|l| fmt_int(l.usage.cache_read_input_tokens)))}
                    {row("Output tokens", move || ledger.with(|l| fmt_int(l.usage.output_tokens)))}
                </tbody>
            </table>
            {move || last().map(|t| view! { <p class="note">{t}</p> })}
            <button class="btn ghost small" on:click=reset>"Reset counters"</button>
        </div>
    }
}

#[component]
fn TypingCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let settings = state.settings;
    let mode_card = move |mode: ErrorMode, title: &'static str, body: &'static str| {
        view! {
            <label class=move || if settings.with(|s| s.error_mode == mode) { "option-card active" } else { "option-card" }>
                <input
                    type="radio"
                    name="error-mode"
                    prop:checked=move || settings.with(|s| s.error_mode == mode)
                    on:change=move |_| settings.update(|s| s.error_mode = mode)
                />
                <span class="option-body">
                    <span class="option-title">{title}</span>
                    <span class="muted small">{body}</span>
                </span>
            </label>
        }
    };
    view! {
        <div class="card">
            <h3>"Typing"</h3>
            <div class="field">
                <span class="field-label">"Mistakes"</span>
                <div class="option-grid two">
                    {mode_card(
                        ErrorMode::StopOnError,
                        "Stop on mistakes (recommended)",
                        "The cursor waits until you press the right key. Builds accuracy first and gives the cleanest per-key data.",
                    )}
                    {mode_card(
                        ErrorMode::Free,
                        "Keep going",
                        "Wrong characters are accepted and shown in red; fix them with Backspace (Ctrl+Backspace deletes a word).",
                    )}
                </div>
                <p class="note">"Applies from the next text you start."</p>
            </div>
            <div class="field">
                <label class="check">
                    <input
                        type="checkbox"
                        prop:checked=move || settings.with(|s| s.show_live_wpm)
                        on:change=move |ev| settings.update(|s| s.show_live_wpm = event_target_checked(&ev))
                    />
                    <span>"Show live speed while typing"</span>
                </label>
            </div>
            <div class="field">
                <label class="inline-field">
                    "Words per drill"
                    <input
                        class="input narrow"
                        type="number"
                        min="10"
                        max="200"
                        step="5"
                        prop:value=move || settings.with(|s| s.drill_words.to_string())
                        on:change=move |ev| {
                            if let Ok(n) = event_target_value(&ev).parse::<usize>() {
                                settings.update(|s| s.drill_words = n.clamp(10, 200));
                            }
                        }
                    />
                </label>
            </div>
        </div>
    }
}

#[component]
fn DataCard() -> impl IntoView {
    let state = expect_context::<AppState>();
    let file_input = NodeRef::<html::Input>::new();

    let import = move |_| {
        let Some(input) = file_input.get_untracked() else {
            return;
        };
        spawn_local(async move {
            let result = storage::read_selected_file(&input).await;
            input.set_value("");
            let text = match result {
                Ok(t) => t,
                Err(e) => {
                    state.toast(ToastKind::Error, format!("Import failed: {e}"));
                    return;
                }
            };
            let backup = match serde_json::from_str::<Backup>(&text) {
                Ok(b) if b.app == BACKUP_APP => b,
                _ => {
                    state.toast(ToastKind::Error, "That file is not a Typing Coach backup.");
                    return;
                }
            };
            if !window()
                .confirm_with_message(
                    "Replace your statistics, library, usage and settings with this backup?",
                )
                .unwrap_or(false)
            {
                return;
            }
            match api::post::<_, AppData>("/api/import", &backup).await {
                Ok(data) => {
                    state.apply_data(data);
                    state.result.set(None);
                    state.toast(ToastKind::Success, "Backup restored");
                }
                Err(e) => state.report(&e, "Import failed"),
            }
        });
    };

    let reset_stats = move |_| {
        if !window()
            .confirm_with_message(
                "Delete all your typing statistics and session history? Your library is kept.",
            )
            .unwrap_or(false)
        {
            return;
        }
        spawn_local(async move {
            match api::delete("/api/stats").await {
                Ok(()) => {
                    state.profile.set(Profile::default());
                    state.result.set(None);
                    state.toast(ToastKind::Info, "Statistics reset");
                }
                Err(e) => state.report(&e, "Couldn't reset the statistics"),
            }
        });
    };
    let clear_library = move |_| {
        if !window()
            .confirm_with_message("Delete every saved passage and word in your library?")
            .unwrap_or(false)
        {
            return;
        }
        spawn_local(async move {
            match api::delete("/api/library").await {
                Ok(()) => {
                    state.library.update(|l| {
                        *l = Library {
                            recent_titles: l.recent_titles.clone(),
                            ..Library::default()
                        }
                    });
                    state.toast(ToastKind::Info, "Library cleared");
                }
                Err(e) => state.report(&e, "Couldn't clear the library"),
            }
        });
    };

    view! {
        <div class="card">
            <h3>"Your data"</h3>
            <p class="muted small">
                "Statistics, library, usage and settings are stored on the server, so every browser you sign in from sees "
                "the same data. A backup is a JSON file with all of it, including your full session history. "
                "The API key and your password are never in it."
            </p>
            <div class="row wrap">
                <a class="btn" href="/api/export" download>"Export backup"</a>
                <label class="btn file-btn">
                    "Import backup"
                    <input type="file" accept="application/json,.json" node_ref=file_input on:change=import/>
                </label>
                <button class="btn ghost danger" on:click=reset_stats>"Reset statistics"</button>
                <button class="btn ghost danger" on:click=clear_library>"Clear library"</button>
            </div>
        </div>
    }
}
