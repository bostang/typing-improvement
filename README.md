# Typing Coach

A typing trainer written in Rust. The app runs in the browser as WebAssembly, and a small Rust server stores your data in SQLite, handles sign-in and makes the calls to Claude or Gemini. It does one job: make you a better typist.

- **Analyses every keystroke.** It tracks speed, accuracy and consistency, plus per-key and per-letter-pair mistakes and hesitation, the keys you hit by mistake (for example `r` when you meant `e`), and the words you miss or slow down on.
- **Trains your weak spots.** Free drills are built from your weakest keys, letter pairs and problem words, and a "Practise my mistakes" drill appears after every run.
- **Gives you something worth reading.** Claude or Gemini (your choice) writes short passages in 15 categories (self-improvement, book insights, stoicism, history, science and more) or on your own topic. Each passage ends with a one-line takeaway, and it can weave your weak keys and word-bank words into the text.
- **Practises more than prose.** Excel formulas typed one per line, code snippets in Java, C++, Python, Rust and HTML/XML (indentation filled in after Enter, like an editor), numbers in sentences, digit groups and data-entry records, and multi-line documents where you press Enter at every line break. All of this content lives in editable JSON files in [`crates/core/templates/`](crates/core/templates/README.md).
- **Builds endurance.** Endless practice keeps the text coming until you stop, so you can type for as long as you like, for example while you listen to a podcast. It shows how long you've been typing (breaks don't count), and afterwards how your speed held up: your opening and closing pace, your fastest stretch and how long you kept up your opening pace.
- **Lets you keep what you like.** Save passages and individual words to a library to practise later.
- **Shows your progress.** The Insights page has speed and accuracy over time, a keyboard heatmap, mistakes per finger and per character type, and recent sessions.

## Documentation

Detailed guides are in [`docs/`](docs/README.md): [running the app](docs/running.md) (setup, start and stop, troubleshooting), the [user guide](docs/user-guide.md), [Claude and Gemini](docs/ai-providers.md), [data and security](docs/data-and-security.md), [architecture](docs/architecture.md), [development](docs/development.md) and [CI/CD and security checks](docs/ci-cd.md).

## How it fits together

```
browser (Leptos + WebAssembly)  ──cookie──▶  typing-server (Axum)  ──▶  data/typing-coach.db (SQLite)
                                                    │
                                                    ├──x-api-key──────▶  api.anthropic.com (Claude)
                                                    └──x-goog-api-key──▶  generativelanguage.googleapis.com (Gemini)
```

- The browser does the typing, timing and analysis, so the typing itself never waits on the network.
- The server keeps your statistics, library, settings and usage totals in one SQLite file. It also serves the web app.
- Your API keys live only in the server's `.env` file. The browser never sees them.

## First-time setup

You need Rust (via [rustup](https://rustup.rs)), the WebAssembly target and [Trunk](https://trunkrs.dev):

```bash
rustup target add wasm32-unknown-unknown
```

```bash
cargo install trunk --locked
```

Run everything below from the project folder.

1. **Add an API key.** You need at least one; with both, you choose in Settings who writes passages.

   - **Claude:** create a key in the [Claude Console](https://platform.claude.com) under Settings → API keys. It goes after `ANTHROPIC_API_KEY=`.
   - **Gemini:** create a key in [Google AI Studio](https://aistudio.google.com) with **Get API key**. It goes after `GEMINI_API_KEY=`. A free-tier key works (see [Gemini models and cost](#gemini)).

   Copy the example file, put your key or keys in `.env`, and make the file private:

   ```bash
   cp .env.example .env
   ```

   ```bash
   chmod 600 .env
   ```

2. **Build the web app** into `dist/`:

   ```bash
   trunk build --release
   ```

3. **Create your account.** You're asked for a password twice (at least 10 characters):

   ```bash
   cargo run -p typing-server --release -- user add yourname
   ```

## Start and stop

Start the server, then open http://127.0.0.1:8080 and sign in:

```bash
cargo run -p typing-server --release -- serve
```

Stop it with **Ctrl+C** in that terminal. It finishes any request in progress, then exits. Your data stays in `data/typing-coach.db`.

After you change the code, rebuild whichever half changed: `trunk build --release` for the web app (the server picks up the new files on the next page load), or restart the server for server changes.

`trunk serve` on its own no longer runs the app, because the app needs the server for sign-in and data.

### Account commands

| Task | Command |
|---|---|
| Forgot your password | `cargo run -p typing-server --release -- user passwd yourname` (also signs you out everywhere) |
| List accounts | `cargo run -p typing-server --release -- user list` |
| Use another database file | add `--db path/to/file.db`, or set `TYPING_COACH_DB` |
| Listen on another address | `serve --addr 127.0.0.1:9000`, or set `TYPING_COACH_ADDR` |

The optional settings can also go in `.env`; see `.env.example`.

## Moving data from the browser-only version

The first version kept everything in the browser's local storage. If that browser still has data, a banner appears after you sign in:

- **Move it to the server** imports your statistics, library, settings and usage totals into your account, then removes them from the browser. If the server already has data for your account, you're asked before it's replaced.
- **Download a copy** saves it as a JSON file first, if you want a backup.
- **Discard** deletes the browser copy.

The old API key that the browser-only version could remember is deleted from local storage the first time the new version loads.

## Your data and backups

Everything is in `data/typing-coach.db`. The folder is created readable only by you.

To back up, use either of these:

- **Settings → Your data → Export backup** downloads a JSON file with your full history, library, settings and usage. **Import backup** in the same place restores it.
- Stop the server and copy the `data/` folder. While the server runs, SQLite keeps recent changes in `typing-coach.db-wal` next to the database, so copy the folder only when the server is stopped. If you have the `sqlite3` tool, `sqlite3 data/typing-coach.db ".backup backup.db"` makes a consistent copy while it runs.

## Security

- **Passwords** are hashed with Argon2id. The server never stores or logs a password.
- **Sessions** use a random 256-bit token in an `HttpOnly`, `SameSite=Strict` cookie that lasts 30 days and renews as you use the app. The database stores only a SHA-256 hash of the token, so a copy of the database can't be used to sign in. **Sign out everywhere** and changing your password end your other sessions.
- **Guessing passwords** is slowed down: after 5 failed sign-ins for one username, or 30 in total, within 15 minutes, the server refuses sign-ins for a while.
- **Cross-site requests** are refused. Any request that changes data must come from the app's own page.
- **The page** is served with a strict Content Security Policy: only the app's own scripts run, it talks only to its own server, and it can't be framed by other sites.
- **The API keys** are read from `.env` by the server. Each is sent only to its own API: the Claude key in the `x-api-key` header to Anthropic, the Gemini key in the `x-goog-api-key` header to Google (never in a URL). They never reach the browser, the database or the logs.
- **The server listens on 127.0.0.1 only** by default, so only your own computer can reach it.

### Using it from other devices

Put the server behind a reverse proxy that serves HTTPS (for example Caddy or nginx), and keep the server itself on 127.0.0.1. The proxy must forward the `Host` header and set `X-Forwarded-Proto: https`. The server then marks the session cookie `Secure`. Don't expose port 8080 directly on a network, since passwords and cookies would travel unencrypted.

## Developing

For live reload while you work on the web app, run the server in one terminal:

```bash
cargo run -p typing-server -- serve
```

Then run Trunk's dev server in another:

```bash
trunk serve
```

Open http://127.0.0.1:8081. Trunk rebuilds the app when you save, and forwards `/api` requests to the server on port 8080, so sign-in works there too. `trunk serve` writes a development build with a live-reload script into `dist/`. Run `trunk build --release` again before you go back to using port 8080 directly.

To run the tests (typing engine, analysis, profile, drills, both request formats and pricing in `typing-core`; database, sign-in and the HTTP API against fake Claude and Gemini APIs in `typing-server`):

```bash
cargo test -p typing-core -p typing-server
```

The server tests never call the real APIs.

## Models and cost

Pick who writes passages in **Settings → Passage writer**. It shows which keys the server has, and **Check key** confirms the selected provider's key works. The check is free for both: for Claude it calls the Models API, which bills no tokens; for Gemini it reads the model's details, which generates nothing. If the server has only one key, the app uses that provider.

Settings shows a rough per-passage estimate for the current choice. The real figures come from the token usage that each response reports. The server records every call in the database, and the header pill and **Settings → Usage and cache savings** show the running total of what you've spent and what caching saved, at list prices.

### Claude

Defaults are **Claude Opus 5.5** at **effort `low`**, which is plenty for a 50-180 word passage. You can switch to Sonnet 5.5 or Haiku 5.5 and change the effort. With the defaults a passage costs about $0.02 for the first one and about $0.01 for each later one while the cache is warm.

For Opus 5.5 and Sonnet 5.5 the request enables the **server-side fallback** (`"fallbacks": "default"` plus the `server-side-fallback-2026-07-01` beta header). If the main model declines a request, a fallback model writes the passage in the same call. The app tells you when that happens and bills the call at the fallback model's prices. If a request is refused anyway, you get a clear message instead of a broken passage.

### Gemini

| Model | Input | Output | Cached input | Free-tier key |
|---|---|---|---|---|
| **Gemini 4 Hydrogen** (default) | $1.50 | $7.50 | $0.075 | Works |
| Gemini 4 Neon | $3 | $15 | $0.15 | Paid key needed |
| Gemini 3.5 Flash-Lite | $0.30 | $2.50 | $0.03 | Works |

Prices are per million tokens, and thinking tokens bill as output. The **Thinking** setting (low, medium, high) maps to Gemini's thinking level; low is the default. With Hydrogen and the defaults, a passage costs about $0.013 when Gemini misses its cache and about $0.004 when it hits.

With a **free-tier key** Gemini costs nothing, but Google may use your requests and the passages to improve its products, and the rate limits are lower. The app still counts list prices, so on the free tier its spend figures are what you would have paid. When Google's rate limit is hit, the server retries twice after a short pause. If Google asks for a wait longer than 20 seconds, you get Google's message right away instead.

## How caching saves money

### Claude: prompt caching

Every request has the same shape:

| Part | Contents | Cached? |
|---|---|---|
| `system` | About 2,200 tokens of instructions: the writing rules, the ASCII-only typing rules, the guide to all 16 category ids and the JSON format. The text is byte-identical on every call. | Yes, with `cache_control: {type: "ephemeral"}` |
| `messages[0]` | The short request: category, length, difficulty, your weak keys and pairs, practice words, recent titles to avoid | No (it's after the breakpoint) |

The first passage writes the instructions to the cache, which costs 1.25× normal input for the 5-minute cache or 2× for the 1-hour cache. Every later passage while the cache is alive reads them at a small fraction of the input price, a tenth or less depending on the model, and each read extends the cache's life. The model, effort and output format never change between calls, because changing any of them would start a fresh cache.

Pick the **1 hour** cache in Settings if you usually take more than 5 minutes between passages.

### Gemini: implicit caching

Gemini caches on its own: there is nothing to set up and no charge for writing the cache. Two rules decide whether it helps:

- **It only caches a request whose opening is at least 4,096 tokens.** The instructions above are about 2,200 tokens, so Gemini's `systemInstruction` adds 18 more example passages (in `crates/core/src/gemini.rs`), which brings it to roughly 6,000 tokens. The text is byte-identical on every call, and the short request comes after it.
- **A hit is best effort.** When Google finds the instructions in its cache, they're billed at a 95% discount (90% on Flash-Lite). Google doesn't promise a hit, so some passages are billed at full price.

The trade-off: on a miss, the longer instructions cost more than the short ones would. On a paid key, the extra examples pay for themselves when roughly two passages in three hit the cache. Either way the difference is under a cent per passage with Hydrogen, and the extra examples also show Gemini more of what a good passage looks like. **Settings → Usage and cache savings** shows how many passages were served from cache, so you can see your own hit rate.

### Checking that caching works

Look at the toast after each generation. For Claude it says either "Prompt cached (N tokens)" or "Cache hit: N prompt tokens read at a discount". For Gemini it says "Cache hit: …" or "no cache hit this time". **Settings → Usage and cache savings** shows the cached-read token count and the dollars saved. These numbers come from the APIs' own fields: `cache_creation_input_tokens` and `cache_read_input_tokens` for Claude, and `cachedContentTokenCount` for Gemini.

## How the coaching works

- **Engine** (`crates/core/src/engine.rs`) has two modes. *Stop on mistakes* is the default: the cursor only moves on the right key, which gives the cleanest per-key data. *Keep going* accepts wrong characters and lets you fix them with Backspace.
- **Analysis** (`analysis.rs`) uses only first attempts for per-key error rates. It ignores the time to recover after a mistake, and pauses longer than 1.5 s, when measuring speed. Consistency comes from how steady your per-second speed is.
- **Profile** (`profile.rs`) merges sessions with exponential decay, so recent typing counts most: keys have a half-life of about 3,000 characters and words about 12,000. A key or letter pair counts as weak only when it is clearly worse than your own average, either a clearly higher mistake rate or more than 15-20% slower. Error rates are smoothed so a single slip on a rarely-typed key doesn't dominate. The server runs the same code when it saves a session, so the browser and the database always agree.
- **Drills** (`drills.rs`) pick real English words rich in your weak letters and pairs. They mix in your problem words, and add capitals, punctuation or digits when those are what trips you up.
- **Endless practice** (`endless.rs`, `endurance.rs`) adds text a piece at a time while you type. A gap of more than 5 seconds between key presses is a break and is left out of the time. When you stop, the session ends at your last whole word, and its typing time is cut into equal windows (15 seconds to 10 minutes, depending on the length) to show whether you slow down as you tire.

## Project layout

```
crates/core/     pure Rust shared by the browser and the server, unit-tested natively
  engine.rs       keystroke state machine (including endless sessions)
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
  templates/      word lists, documents, code snippets, and Excel and number templates (JSON)
  prompt.rs       shared instructions, Claude request (cache-friendly layout) and response parsing
  gemini.rs       Gemini request (with the extra examples for caching) and response parsing
  pricing.rs      providers, model prices, token cost and cache savings
  library.rs      saved passages and word bank
  settings.rs     settings and their limits
  api.rs          request and response types shared by the browser and the server
crates/server/   Axum server
  main.rs         command line: serve, user add / passwd / list
  routes.rs       the /api endpoints and security headers
  auth.rs         passwords, session cookies, sign-in throttling, same-origin check
  db.rs           SQLite schema, migrations and queries
  ai.rs           picks Claude or Gemini; shared retry and backoff
  claude.rs       Claude API calls
  gemini.rs       Gemini API calls
  web.rs          serves the app with its Content Security Policy
  tests/api.rs    end-to-end tests against fake Claude and Gemini APIs
src/             Leptos (client-side) web app
  api.rs          calls to the server
  account.rs      sign-in page, account settings, moving old browser data
  state.rs        app state and actions
  practice.rs     typing view and results
  endless_view.rs endless typing area and the endurance card
  insights.rs     progress, focus list, heatmap
  charts.rs       line chart, bars, keyboard heatmap
  library_view.rs, settings_view.rs, storage.rs
style/main.css   light and dark themes
.github/         GitHub Actions: CI, Security, CodeQL and Release workflows, Dependabot
scripts/         ci-local.sh (checks to run before pushing), smoke-test.sh (tests a release build)
deny.toml        dependency policy: advisories, licenses, sources (cargo-deny)
```

## Limitations

- It's built for one person: there's no sign-up page, and accounts are created on the server's command line.
- You need a physical keyboard. Phone on-screen keyboards aren't supported.
- The heatmap and finger map assume a US QWERTY layout.
- The app needs the server running. Typing works without an API key, but not without the server.
- Gemini's cache hits are best effort, so the cost of a Gemini passage varies.
