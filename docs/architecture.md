# How the app is built

Typing Coach is one Rust workspace with three crates:

| Crate | Folder | Runs in | Job |
|---|---|---|---|
| `typing-core` | `crates/core/` | both | Pure Rust shared by the browser and the server: the typing engine, analysis, skill profile, drills, AI request building and parsing, pricing, settings, and the API's request and response types. No I/O, so it's tested natively. |
| `typing-coach` | `src/`, `style/`, `index.html` | the browser | The web app, written with [Leptos](https://leptos.dev) (client-side rendering) and compiled to WebAssembly by [Trunk](https://trunkrs.dev) into `dist/`. |
| `typing-server` | `crates/server/` | your computer | An [Axum](https://github.com/tokio-rs/axum) server: serves `dist/`, stores data in SQLite, handles sign-in, and makes the Claude and Gemini calls. |

```
browser (Leptos + WebAssembly)  ──cookie──▶  typing-server (Axum)  ──▶  data/typing-coach.db (SQLite)
                                                    │
                                                    ├──x-api-key──────▶  api.anthropic.com (Claude)
                                                    └──x-goog-api-key──▶  generativelanguage.googleapis.com (Gemini)
```

## What happens where

- **Typing, timing and analysis happen in the browser**, so typing never waits on the network. Each keystroke goes through the engine (`engine.rs`); when a text is finished, `analysis.rs` turns the keystrokes into a session summary (speed, accuracy, consistency, per-key and per-letter-pair errors and timing, mix-ups, problem words).
- **Endless practice** runs the same engine with an open end: `endless.rs` makes the text a piece at a time, `Session::extend` adds it ahead of the cursor, and gaps of more than 5 seconds between key presses are left out of the time. `Session::stop` ends the session at the last whole word, and `endurance.rs` cuts its typing time into windows to show how speed held up. The browser puts the text on the page a piece at a time and takes text far behind the cursor off again, so hours of typing stay light.
- **Practice content** (word lists, documents, code snippets, Excel formula and number templates) is JSON in `crates/core/templates/`, built into the app with `include_str!`. `template.rs` fills in the templates: `{int(1, 6)}`, `{pick(months)}`, arithmetic, shared `let` values, and each generator's own functions such as `cell()` or `money()`. The tests read every file and fill in every template.
- **The server stores it.** The browser sends the session to `POST /api/sessions`. The server merges it into your long-term profile with the same `profile.rs` code the browser uses, so both always agree.
- **Loading the app** calls `GET /api/session` (are you signed in, which AI keys exist) and then `GET /api/data` (settings, skill profile with recent sessions, library with the word bank, and usage totals, in one response).
- **Settings changes** are saved with `PUT /api/settings` shortly after you change something.
- **A new passage**: the browser sends the request (category, length, difficulty, focus keys and words) to `POST /api/generate`. The server picks the provider from the chosen model (`ai.rs`), builds the request with `typing-core` (`prompt.rs` for Claude, `gemini.rs` for Gemini), calls the API with retries, checks the answer, records the call and its cost in the database, and returns the passage with the updated usage totals.

## The HTTP API

Everything is under `/api`, returns JSON, and is sent with `Cache-Control: no-store`. Requests that change data must come from the app's own page (same-origin check). All routes except the first three need a signed-in session cookie (`tc_session`).

| Method and path | What it does |
|---|---|
| `GET /api/session` | Who is signed in, and whether the server has a Claude key and a Gemini key |
| `POST /api/login` | Sign in with username and password; sets the session cookie |
| `POST /api/logout` | Sign out this browser |
| `GET /api/data` | Everything the app needs for the signed-in user |
| `PUT /api/settings` | Save settings (the server checks and clamps them) |
| `POST /api/sessions` | Record a finished typing session and update the profile |
| `DELETE /api/stats` | Reset statistics |
| `POST /api/passages`, `DELETE /api/passages/{id}` | Save or delete a library passage |
| `POST /api/words`, `DELETE /api/words`, `DELETE /api/words/{word}` | Add to, clear, or remove from the word bank |
| `DELETE /api/library` | Clear the library |
| `POST /api/generate` | Write a passage with Claude or Gemini |
| `POST /api/check-key` | Check the key of the provider that serves the given model (free) |
| `POST /api/usage/reset` | Reset the usage counters |
| `GET /api/export`, `POST /api/import` | Download or restore a JSON backup (imports up to 32 MiB) |
| `POST /api/password` | Change your password (ends your other sessions) |
| `POST /api/logout-all` | Sign out everywhere |

Anything else is served from `dist/`; `/` and `/index.html` get the app page with its Content Security Policy (`web.rs`).

## The database

One SQLite file, `data/typing-coach.db` by default, in WAL mode. The schema is in `crates/server/src/db.rs`; its version is kept in `PRAGMA user_version`, and the server upgrades an older file when it opens it.

| Table | Holds |
|---|---|
| `users` | Accounts: username (case-insensitive) and Argon2id password hash |
| `auth_sessions` | Sign-in sessions: a SHA-256 hash of each token, and when it expires |
| `settings` | Each user's settings, as JSON |
| `typing_sessions` | One row per finished text: time, speed, accuracy, consistency, duration, characters, mistakes, kind |
| `stats_totals` | Running totals for the profile |
| `key_stats`, `bigram_stats` | Decayed attempts, errors and timing per key and per letter pair |
| `confusions` | Mix-ups such as `e→r`, with a decayed weight |
| `problem_words` | Words you missed or slowed down on |
| `passages` | Your library, with practice counts and best results |
| `words` | Your word bank |
| `generations` | Every AI passage: requested and actual model, effort, cache mode (`5m`, `1h`, or `implicit` for Gemini), the passage, token counts, cost, savings, latency, whether a fallback model wrote it |
| `usage_carryover` | Usage totals brought in from an imported backup |

You can look inside with the `sqlite3` tool if you have it (read-only is safest while the server runs):

```bash
sqlite3 -readonly data/typing-coach.db "SELECT ts, model, cost FROM generations ORDER BY ts DESC LIMIT 5;"
```

## Project layout

```
crates/core/src/
  engine.rs       keystroke state machine (stop on mistakes / keep going, endless sessions)
  analysis.rs     per-session statistics
  endurance.rs    how speed holds up over a long session
  endless.rs      endless practice text, a piece at a time
  profile.rs      long-term weighted skill profile and weakness ranking
  drills.rs       offline drill generator
  excel.rs        Excel formula practice (random cells, ranges and criteria)
  code.rs         code snippets in Java, C++, Python, Rust and HTML/XML
  numbers.rs      number practice: sentences, digit groups, data-entry records
  paragraphs.rs   multi-line documents and the line-break drill
  template.rs     fills in the formula and number templates
  prompt.rs       shared instructions, Claude request (cache-friendly layout) and response parsing
  gemini.rs       Gemini request (with the extra examples for caching) and response parsing
  pricing.rs      providers, model prices, token cost and cache savings
  library.rs      saved passages and word bank
  settings.rs     settings and their limits
  text.rs         text helpers (normalising, keeping line breaks, token estimates)
  keyboard.rs     US QWERTY layout and finger assignment
  words.rs        built-in English word list for drills
  rng.rs          small deterministic random numbers for drills
  api.rs          request and response types shared by the browser and the server
crates/core/templates/   practice content as JSON (see its README.md)
crates/server/src/
  main.rs         command line: serve, user add / passwd / list
  lib.rs          shared server state
  routes.rs       the /api endpoints and security headers
  auth.rs         passwords, session cookies, sign-in throttling, same-origin check
  db.rs           SQLite schema, migrations and queries
  ai.rs           picks Claude or Gemini; shared HTTP setup, retry and backoff
  claude.rs       Claude API calls
  gemini.rs       Gemini API calls
  web.rs          serves the app page with its Content Security Policy
  error.rs        error responses
crates/server/tests/api.rs   end-to-end tests against fake Claude and Gemini APIs
src/              the web app
  main.rs, app.rs header, pages and toasts
  api.rs          calls to the server
  account.rs      sign-in page, account settings, moving old browser data
  state.rs        app state and actions
  practice.rs     typing view and results
  endless_view.rs endless typing area and the endurance card
  insights.rs     progress, focus list, heatmap
  charts.rs       line chart, bars, keyboard heatmap
  library_view.rs, settings_view.rs, storage.rs
style/main.css    light and dark themes
index.html        Trunk's entry page
Trunk.toml        web build settings (and the dev proxy to the server)
.env.example      template for .env
data/             the database (created on first run; not part of the code)
dist/             the built web app (created by trunk build)
target/           Rust build output
```
