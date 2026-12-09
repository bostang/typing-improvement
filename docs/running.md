# Running the app

Everything here is run from the project folder (`~/Documents/typing-improvement`). The server reads `.env` and finds the web app in `dist/` relative to the folder you start it from.

## Cheat sheet

| I want to… | Command |
|---|---|
| Start the app | `cargo run -p typing-server --release -- serve`, then open http://127.0.0.1:8080 |
| Stop the app | **Ctrl+C** in the terminal running it |
| Rebuild the web app after changing `src/` or `style/` | `trunk build --release`, then reload the page |
| Pick up server changes, or a changed `.env` | Stop the server and start it again |
| Reset a forgotten password | `cargo run -p typing-server --release -- user passwd yourname` |
| See the accounts | `cargo run -p typing-server --release -- user list` |
| Run the tests | `cargo test -p typing-core -p typing-server` |

Before you run any of these in a new terminal, make sure Rust is on your `PATH`. Rustup adds it to new shells; if `cargo` isn't found, load it by hand:

```bash
. "$HOME/.cargo/env"
```

## First-time setup (on a new computer)

You only do this once per computer.

1. **Install the tools**: Rust from [rustup.rs](https://rustup.rs), then the WebAssembly target and Trunk:

   ```bash
   rustup target add wasm32-unknown-unknown
   ```

   ```bash
   cargo install trunk --locked
   ```

2. **Add at least one API key.** Copy the example file and fill it in:

   ```bash
   cp .env.example .env
   ```

   - Claude: create a key in the [Claude Console](https://platform.claude.com) under Settings → API keys, and put it after `ANTHROPIC_API_KEY=`.
   - Gemini: create a key in [Google AI Studio](https://aistudio.google.com) with **Get API key**, and put it after `GEMINI_API_KEY=`.

   The app works without a key too: drills, analysis and your own texts need no AI. Only generated passages do.

3. **Make `.env` private**, since it holds secrets:

   ```bash
   chmod 600 .env
   ```

4. **Build the web app** into `dist/`:

   ```bash
   trunk build --release
   ```

5. **Create your account.** You're asked for the password twice (at least 10 characters):

   ```bash
   cargo run -p typing-server --release -- user add yourname
   ```

6. **Start the server** and open http://127.0.0.1:8080:

   ```bash
   cargo run -p typing-server --release -- serve
   ```

The first `cargo run --release` compiles the server, which takes a few minutes. Later starts take a second or two.

## Every day

Start:

```bash
cargo run -p typing-server --release -- serve
```

When it's ready, the terminal shows lines like these:

```
INFO Typing Coach is running at http://127.0.0.1:8080  (database: data/typing-coach.db)
INFO Passages can be written by: Claude and Gemini
```

Open http://127.0.0.1:8080. You stay signed in for 30 days, and each visit renews that.

Stop with **Ctrl+C**. The server finishes any request in progress, then prints `stopped`. Your data is already saved; there's nothing else to shut down.

### Starting without Cargo

`cargo run --release` leaves the compiled server at `target/release/typing-server`. You can run that file directly from the project folder, which skips Cargo's up-to-date check:

```bash
./target/release/typing-server serve
```

Use `cargo run` again after you change the server's code, so it gets rebuilt.

## After you change something

| What changed | What to do |
|---|---|
| The web app (`src/`, `style/`, `index.html`) | `trunk build --release`, then reload the page. No restart needed. |
| The server (`crates/server/`) | Stop the server and start it again with `cargo run … serve` (it rebuilds). |
| Shared code (`crates/core/`) | Both: `trunk build --release` and restart the server. |
| `.env` (a new or changed key) | Restart the server, then reload the page. |
| Rust or a dependency update | `cargo build -p typing-server --release` and `trunk build --release`. |

## Accounts

| Task | Command |
|---|---|
| Create an account | `cargo run -p typing-server --release -- user add yourname` |
| Change a password (signs that account out everywhere) | `cargo run -p typing-server --release -- user passwd yourname` |
| List accounts and their active sign-ins | `cargo run -p typing-server --release -- user list` |

You can also change your password while signed in, under **Settings → Account**. Usernames are 1-64 letters, digits or `. _ - @`, and sign-in ignores upper and lower case in usernames.

## Configuration

The server reads settings from command-line flags, environment variables, or `.env` in the current folder. A flag beats an environment variable, and a variable that's already set beats `.env`.

| Variable | Flag | Default | Meaning |
|---|---|---|---|
| `ANTHROPIC_API_KEY` | | (none) | Claude key. Without it, Claude is off. |
| `GEMINI_API_KEY` | | (none) | Gemini key. Without it, Gemini is off. |
| `TYPING_COACH_DB` | `--db` | `data/typing-coach.db` | The SQLite database file. Created if missing. |
| `TYPING_COACH_ADDR` | `serve --addr` | `127.0.0.1:8080` | Where the server listens. |
| `TYPING_COACH_DIST` | `serve --dist` | `dist` | The built web app. |
| `RUST_LOG` | | `typing_server=info,warn` | How much the server logs, for example `typing_server=debug`. |
| `ANTHROPIC_BASE_URL`, `GEMINI_BASE_URL` | | the real APIs | For testing only: send AI calls to a local stand-in. The server warns at start-up when these are set. |

Example: run on another port with a separate database:

```bash
cargo run -p typing-server --release -- serve --addr 127.0.0.1:9000 --db data/other.db
```

## Optional: start it automatically when you log in

On Linux with systemd you can run the server as a user service, so it's always there when you open the browser. First build the server once with `cargo build -p typing-server --release`. Then create `~/.config/systemd/user/typing-coach.service`:

```ini
[Unit]
Description=Typing Coach

[Service]
WorkingDirectory=%h/Documents/typing-improvement
ExecStart=%h/Documents/typing-improvement/target/release/typing-server serve
Restart=on-failure

[Install]
WantedBy=default.target
```

Turn it on:

```bash
systemctl --user daemon-reload
```

```bash
systemctl --user enable --now typing-coach
```

Useful afterwards:

| Task | Command |
|---|---|
| Is it running? | `systemctl --user status typing-coach` |
| Its log | `journalctl --user -u typing-coach -f` |
| Restart after a server change or a new key | `cargo build -p typing-server --release && systemctl --user restart typing-coach` |
| Stop it and stop starting it | `systemctl --user disable --now typing-coach` |

While the service runs, don't also start the server by hand: the second one can't use port 8080.

## Troubleshooting

| What you see | What it means and what to do |
|---|---|
| `cargo: command not found` | Rust isn't on your `PATH` in this terminal. Run `. "$HOME/.cargo/env"`, or open a new terminal. |
| `error: cannot listen on 127.0.0.1:8080: Address already in use` | A server is already running (perhaps in another terminal or as a service). Use that one, stop it, or start this one with `--addr 127.0.0.1:9000`. `ss -ltnp \| grep 8080` shows what holds the port. |
| `WARN dist has no index.html` | The web app isn't built. Run `trunk build --release`. |
| `WARN No account yet` | Create one with `user add` (see Accounts). |
| `WARN Neither ANTHROPIC_API_KEY nor GEMINI_API_KEY is set` | Passages are off. Add a key to `.env` and restart. Typing and drills still work. |
| The page says **Can't reach the server** | The server isn't running, or it stopped. Start it, then reload. |
| Sign-in is refused even with the right password | After 5 failed tries for one username (or 30 overall) within 15 minutes, sign-in pauses for a while. Wait 15 minutes, or reset the password from the command line. |
| **Settings → Passage writer** says the server has no key, but you added one | The server reads `.env` only when it starts. Restart it and reload the page. Check the line is `GEMINI_API_KEY=…` or `ANTHROPIC_API_KEY=…` with no spaces around `=`. |
| "The server's Claude (or Gemini) API key was rejected" | The key is wrong, revoked, or for another account. Fix it in `.env` and restart. **Check key** in Settings tests it for free. |
| "Rate limited (429)" (Claude) or "Gemini's rate limit or quota was reached (429)" | You've hit the account's request limit. Free-tier Gemini keys have low limits and don't work with Gemini 4 Neon. Wait a minute, or pick Hydrogen or Flash-Lite. |
| "Claude is overloaded right now" or "Gemini is busy or unavailable right now" | The AI service is overloaded. The server already retried twice; try again shortly, or switch provider in Settings. |
| The page looks old after `trunk build` | Reload it. If it still looks old, do a hard reload (Ctrl+Shift+R). |
| `trunk build` fails with a missing `wasm32-unknown-unknown` target | Run `rustup target add wasm32-unknown-unknown`. |
| You moved the project folder | Nothing to change, as long as you start the server from the new folder. If you set up the service, update the two paths in its file and run `systemctl --user daemon-reload`. |
