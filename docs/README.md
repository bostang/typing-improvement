# Typing Coach documentation

Typing Coach is a personal typing trainer. The app runs in your browser (Rust compiled to WebAssembly); a small Rust server on your own computer stores your data in SQLite, handles sign-in, and asks Claude or Gemini for practice passages.

## Quick start

From the project folder (`~/Documents/typing-improvement`):

```bash
cargo run -p typing-server --release -- serve
```

Open http://127.0.0.1:8080 and sign in. Stop the server with **Ctrl+C**.

Setting up on a new computer, or something not working? See [running.md](running.md).

## Guides

| Document | Read it when you want to… |
|---|---|
| [running.md](running.md) | Install, start, stop and update the app; manage accounts; configure it; start it automatically; fix common problems |
| [user-guide.md](user-guide.md) | Learn what each page does and how to practise effectively |
| [ai-providers.md](ai-providers.md) | Set up Claude or Gemini, choose a model, understand costs and caching |
| [data-and-security.md](data-and-security.md) | Back up or move your data, and understand how it's protected |
| [architecture.md](architecture.md) | Understand how the code is organised: crates, data flow, HTTP API, database tables |
| [development.md](development.md) | Change the code: live reload, tests, testing without real API calls, adding models, database changes |
| [ci-cd.md](ci-cd.md) | Understand the GitHub Actions pipeline (tests, coverage, SAST, dependency and secret scanning), set up the GitHub repository, publish a release, or fix a failing check |

## The short version of everything

- **Start:** `cargo run -p typing-server --release -- serve`, then http://127.0.0.1:8080.
- **After editing the web app:** `trunk build --release`, then reload the page.
- **After editing the server or `.env`:** restart the server.
- **API keys:** `ANTHROPIC_API_KEY` and/or `GEMINI_API_KEY` in `.env`; restart after changing them.
- **Your data:** `data/typing-coach.db`. Back up with **Settings → Your data → Export backup**, or copy `data/` while the server is stopped.
- **Forgot your password:** `cargo run -p typing-server --release -- user passwd yourname`.
- **Tests:** `cargo test -p typing-core -p typing-server`, or `scripts/ci-local.sh` for the same checks CI runs first.
- **Release:** bump the three `Cargo.toml` versions, then push a tag like `v0.2.0` (see [ci-cd.md](ci-cd.md)).
