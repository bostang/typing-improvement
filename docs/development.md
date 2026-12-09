# Working on the code

How to change the app safely. [architecture.md](architecture.md) explains how the pieces fit.

## Live reload while you work on the web app

Run the server in one terminal (a debug build compiles faster):

```bash
cargo run -p typing-server -- serve
```

Run Trunk's dev server in another:

```bash
trunk serve
```

Open http://127.0.0.1:8081. Trunk rebuilds the app when you save a file in `src/` or `style/`, reloads the page, and forwards `/api` requests to the server on port 8080, so sign-in works there too.

`trunk serve` writes a development build into `dist/`. When you're done, run `trunk build --release` before you go back to using port 8080 directly.

Server changes need a restart of the first terminal.

## Tests and checks

Run all the tests:

```bash
cargo test -p typing-core -p typing-server
```

- `typing-core` tests cover the typing engine, analysis, profile, drills, both AI request formats, response parsing, pricing and settings.
- `typing-server` tests cover the database and sign-in, plus end-to-end tests of the HTTP API (`crates/server/tests/api.rs`) against fake Claude and Gemini APIs started inside the test. **They never call the real APIs** and need no keys.

Lint all three crates (the web app is checked for WebAssembly):

```bash
cargo clippy -p typing-core -p typing-server --all-targets
```

```bash
cargo clippy --target wasm32-unknown-unknown -p typing-coach
```

Before you push, `scripts/ci-local.sh` runs what CI checks first: formatting, both clippy runs with warnings as errors, the tests, and `cargo deny check` if cargo-deny is installed. GitHub Actions then runs these again, plus a coverage gate, Semgrep, gitleaks, zizmor, CodeQL, the release builds and a smoke test of them; [ci-cd.md](ci-cd.md) explains each check and what to do when one fails.

## Trying the app without spending money

Point the server at a local stand-in instead of the real APIs:

```bash
ANTHROPIC_API_KEY=test GEMINI_API_KEY=test \
ANTHROPIC_BASE_URL=http://127.0.0.1:8765 GEMINI_BASE_URL=http://127.0.0.1:8766 \
TYPING_COACH_DB=/tmp/typing-test.db \
cargo run -p typing-server -- serve --addr 127.0.0.1:8090
```

The stand-in only needs to answer the two calls the app makes, in each API's format:

- Claude: `POST /v1/messages` and `GET /v1/models/{model}`
- Gemini: `POST /v1beta/models/{model}:generateContent` and `GET /v1beta/models/{model}`

The fakes in `crates/server/tests/api.rs` show the exact response shapes. Use a separate database (as above) so test passages don't land in your real statistics, and create a test account in it with `user add`. The server prints a warning at start-up whenever a base URL is overridden, so you can't forget it's on.

## Common changes

### Adding or changing a model

Models and prices live in one table, `MODELS` in `crates/core/src/pricing.rs`. Each entry has:

- `id`: the exact model id the API expects
- `label` and `blurb`: shown in Settings
- `provider`: `Provider::Claude` or `Provider::Gemini`
- `input`, `output`, `cache_read`: US dollars per million tokens
- `selectable`: shown in Settings (otherwise it's only used to price fallback replies)
- `server_fallback`: Claude models that support the server-side refusal fallback

The Settings page, the server's model check and the cost figures all read this table, so a new entry is all it takes. To change a provider's default, edit `Provider::default_model` in the same file. Saved settings that name a model no longer in the table are reset to that provider's default when loaded.

Check the provider's documentation for the exact id, prices and any request changes, then run the tests.

### Changing the instructions or adding a category

- The shared instructions and Claude's request are in `crates/core/src/prompt.rs` (`SYSTEM_PROMPT`, the category list, `request_body`).
- Gemini's extra examples and request are in `crates/core/src/gemini.rs` (`MORE_EXAMPLES`, `request_body`).
- Keep the instructions free of anything that changes per request (dates, your name, counts), or caching stops working. Anything per request goes in the short user message.
- A test in `gemini.rs` checks that Gemini's instructions stay over the 4,096-token caching minimum and that every example follows the typing rules (plain ASCII, word counts, title and takeaway length). Run the tests after editing examples.
- Any change to the instructions starts a fresh cache on the next call; that's expected.

### Changing the database

The schema is a list of scripts, `MIGRATIONS` in `crates/server/src/db.rs`. To change it, add a new script to the end (for example `SCHEMA_V2` with `ALTER TABLE …`); never edit an existing one. The server runs any missing scripts when it opens a database and refuses a database made by a newer version. Back up `data/` before running a new migration on your real data.

### Adding an API endpoint

1. Add request and response types to `crates/core/src/api.rs`, so the browser and server share them.
2. Add the route and handler in `crates/server/src/routes.rs`. Put it in the `protected` router unless it must work signed out.
3. Call it from the browser through `src/api.rs`.
4. Add a test to `crates/server/tests/api.rs`.

## Conventions

- Shared logic goes in `typing-core`, not in the browser or the server, so it's tested once and behaves the same in both.
- API keys only ever live in the server process. Never send one to the browser, put one in a URL, log one, or store one in the database.
- Every AI call is priced from the usage the API reports and recorded in `generations`.
- The typing text is plain ASCII, so every character can be typed on a US keyboard.
