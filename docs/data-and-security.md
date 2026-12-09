# Your data, backups and security

## Where your data lives

| What | Where |
|---|---|
| Statistics, library, word bank, settings, usage log, accounts | `data/typing-coach.db` (SQLite). The folder is created readable only by you. |
| Recent changes not yet folded into the database file | `data/typing-coach.db-wal` and `data/typing-coach.db-shm`, next to it, while the server runs |
| API keys | `.env` in the project folder |
| The built web app | `dist/` (can always be rebuilt with `trunk build --release`) |

The browser keeps nothing important: a theme choice and, briefly, the text you're typing. Every browser you sign in from sees the same data.

## Backups

Use either way, or both:

1. **From the app.** **Settings → Your data → Export backup** downloads a JSON file with your full history, library, settings and usage totals. It never contains an API key or your password. **Import backup** restores one; you're asked before it replaces existing data.
2. **The database file.** Stop the server, then copy the whole `data/` folder:

   ```bash
   cp -r data ~/typing-coach-backup-$(date +%F)
   ```

   Copy it only while the server is stopped; while it runs, recent changes sit in the `-wal` file. If you have the `sqlite3` tool, this makes a consistent copy even while the server runs:

   ```bash
   sqlite3 data/typing-coach.db ".backup backup.db"
   ```

To restore a copied database, stop the server, put the files back into `data/`, and start it again.

Back up `.env` separately and privately if you don't want to create new API keys after losing it. Don't put it anywhere public.

### Moving to a new computer

1. Do the first-time setup from [running.md](running.md), but skip creating an account.
2. Copy `data/` (with the server stopped on the old computer) and `.env` into the project folder on the new one.
3. Run `chmod 600 .env` and start the server. Your account and everything else come with the database.

### Data from the browser-only version

The very first version kept everything in the browser's local storage. If a browser still has that data, a banner appears after you sign in: **Move it to the server** imports it into your account (asking first if the server already has data), **Download a copy** saves it as JSON, and **Discard** deletes it. An API key that the old version stored in the browser is deleted automatically.

## Security

- **Passwords** are hashed with Argon2id. The server never stores or logs a password. Passwords must be at least 10 characters.
- **Sessions** use a random 256-bit token in an `HttpOnly`, `SameSite=Strict` cookie that lasts 30 days and renews as you use the app. The database stores only a SHA-256 hash of the token, so a copy of the database can't be used to sign in. **Sign out everywhere**, and any password change, end your other sessions.
- **Guessing passwords** is slowed down: after 5 failed sign-ins for one username, or 30 in total, within 15 minutes, the server refuses sign-ins for a while.
- **Cross-site requests** are refused. Any request that changes data must come from the app's own page.
- **The page** has a strict Content Security Policy: only the app's own scripts run, it talks only to its own server, and other sites can't frame it.
- **API keys** are read from `.env` by the server and sent only to their own API: the Claude key in the `x-api-key` header to Anthropic, the Gemini key in the `x-goog-api-key` header to Google, never in a URL. They never reach the browser, the database, backups or the logs.
- **The server listens on 127.0.0.1 only** by default, so only your own computer can reach it.

Keep `.env` private (`chmod 600 .env`), and never commit it if you put the project in git. If a key leaks, delete it in the Claude Console or Google AI Studio, create a new one, put it in `.env`, and restart.

### Using it from other devices

Put the server behind a reverse proxy that serves HTTPS (for example Caddy or nginx), and keep the server itself on 127.0.0.1. The proxy must forward the `Host` header and set `X-Forwarded-Proto: https`; the server then marks the session cookie `Secure`. Don't expose port 8080 directly on a network, since passwords and cookies would travel unencrypted. The server warns at start-up if you make it listen on a non-local address.

A minimal Caddy example (`Caddyfile`), with your own domain name:

```
typing.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Caddy gets the HTTPS certificate itself and sets the forwarding headers.

Phones and tablets with on-screen keyboards aren't supported for typing; you need a physical keyboard.
