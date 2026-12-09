#!/usr/bin/env bash
# Smoke test for a built Typing Coach. It starts the server binary with the
# built web app and a throwaway database, then checks the page and its files,
# the security headers, sign-in and sign-out, and that cross-site requests are
# refused. CI runs it against the release build; you can run it locally too:
#
#   cargo build --release -p typing-server && trunk build --release
#   scripts/smoke-test.sh                           # target/release/typing-server and dist/
#   scripts/smoke-test.sh path/to/typing-server path/to/dist
#
# It runs in a temporary folder with every API key removed from its
# environment, so it never reads your .env or data/ and never calls Claude or
# Gemini. Set SMOKE_PORT to use a port other than 18080.
set -euo pipefail

server_arg=${1:-target/release/typing-server}
dist_arg=${2:-dist}
port=${SMOKE_PORT:-18080}
base="http://127.0.0.1:${port}"

if [[ ! -x $server_arg ]]; then
  echo "error: $server_arg is not an executable (build it with: cargo build --release -p typing-server)" >&2
  exit 2
fi
if [[ ! -f $dist_arg/index.html ]]; then
  echo "error: $dist_arg/index.html not found (build it with: trunk build --release)" >&2
  exit 2
fi
server=$(realpath "$server_arg")
dist=$(realpath "$dist_arg")

work=$(mktemp -d)
pid=
cleanup() {
  if [[ -n $pid ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

failures=0
ok() { printf 'ok   %s\n' "$1"; }
bad() {
  printf 'FAIL %s\n' "$1"
  failures=$((failures + 1))
  if [[ -n ${GITHUB_ACTIONS:-} ]]; then
    printf '::error title=Smoke test::%s\n' "$1"
  fi
}
# expect <description> <command...>: run a check and record the result.
expect() {
  local what=$1
  shift
  if "$@"; then ok "$what"; else bad "$what"; fi
}
show_server_log() {
  echo "server log:" >&2
  # The prefix keeps log lines from being read as GitHub workflow commands.
  sed 's/^/  | /' "$work/server.log" >&2
}
die() {
  bad "$1"
  show_server_log
  exit 1
}
# status <curl args...>: print only the HTTP status code.
status() { curl -sS -o /dev/null -w '%{http_code}' "$@"; }

# A clean environment: no API keys or overrides from the caller's shell, and a
# working folder with no .env in it or above it.
unset ANTHROPIC_API_KEY GEMINI_API_KEY ANTHROPIC_BASE_URL GEMINI_BASE_URL TYPING_COACH_ADDR TYPING_COACH_DIST
export TYPING_COACH_DB="$work/smoke.db" RUST_LOG="typing_server=info,warn"
cd "$work"

password=$(head -c 24 /dev/urandom | base64 | tr -dc 'A-Za-z0-9')
if ! printf '%s\n' "$password" | "$server" user add smoke --password-stdin >"$work/user-add.log" 2>&1; then
  sed 's/^/  | /' "$work/user-add.log" >&2
  die "creating the test account failed"
fi
ok "created a test account with user add --password-stdin"

"$server" serve --addr "127.0.0.1:${port}" --dist "$dist" >"$work/server.log" 2>&1 &
pid=$!
for _ in $(seq 50); do
  if curl -fsS -o /dev/null "$base/api/session" 2>/dev/null; then break; fi
  kill -0 "$pid" 2>/dev/null || die "the server exited during start-up"
  sleep 0.2
done
curl -fsS -o /dev/null "$base/api/session" || die "the server did not answer on $base within 10 seconds"
ok "the server is up on $base"

# 1. The page, with a strict Content Security Policy and the other security headers.
: >"$work/index.raw-headers"
: >"$work/index.html"
code=$(curl -sS -D "$work/index.raw-headers" -o "$work/index.html" -w '%{http_code}' "$base/" || true)
expect "GET / returns 200" test "$code" = 200
tr -d '\r' <"$work/index.raw-headers" >"$work/index.headers"
csp=$(grep -i '^content-security-policy:' "$work/index.headers" || true)
expect "the CSP only runs this server's own scripts" grep -qF "script-src 'self'" <<<"$csp"
expect "the CSP allows Trunk's inline loader by its hash" grep -qF "'sha256-" <<<"$csp"
expect "the CSP forbids framing by other sites" grep -qF "frame-ancestors 'none'" <<<"$csp"
expect "the CSP forbids plugins" grep -qF "object-src 'none'" <<<"$csp"
for header in "x-content-type-options: nosniff" "x-frame-options: DENY" "referrer-policy: no-referrer" \
  "cross-origin-opener-policy: same-origin"; do
  expect "header $header" grep -qixF -- "$header" "$work/index.headers"
done

# 2. Every file the page loads (the JS glue, the wasm module, the CSS) is served.
mapfile -t assets < <(grep -oE '/[A-Za-z0-9._-]+\.(js|wasm|css)' "$work/index.html" | sort -u)
expect "index.html references the JS, wasm and CSS files (${#assets[@]} found)" test "${#assets[@]}" -ge 3
for asset in "${assets[@]}"; do
  read -r code type < <(curl -sS -o /dev/null -w '%{http_code} %{content_type}\n' "$base$asset" || true)
  expect "GET $asset returns 200" test "${code:-000}" = 200
  if [[ $asset == *.wasm ]]; then
    expect "$asset is served as application/wasm" test "${type:-}" = application/wasm
  fi
done

# 3. Signed out: the session says so, and the data endpoints refuse.
session=$(curl -fsS "$base/api/session" || true)
expect "GET /api/session reports no user and an existing account" \
  grep -q '"user":null.*"setup_required":false' <<<"$session"
expect "GET /api/data without a session returns 401" test "$(status "$base/api/data")" = 401
expect "API responses are not cached" grep -qi '^cache-control: no-store' < <(curl -sS -D - -o /dev/null "$base/api/session")
expect "an unknown API path returns 404" test "$(status "$base/api/no-such-endpoint")" = 404

# 4. Wrong password is refused; the right one signs in with a hardened cookie.
expect "a wrong password is refused with 401" test "$(status -H "Origin: $base" -H 'Content-Type: application/json' \
  --data '{"username":"smoke","password":"not-the-password"}' "$base/api/login")" = 401
code=$(status -D "$work/login.headers" -c "$work/cookies" -H "Origin: $base" -H 'Content-Type: application/json' \
  --data "{\"username\":\"smoke\",\"password\":\"${password}\"}" "$base/api/login")
expect "POST /api/login with the right password returns 200" test "$code" = 200
expect "the session cookie is HttpOnly and SameSite=Strict" grep -qiE '^set-cookie:.*HttpOnly.*SameSite=Strict' "$work/login.headers"
expect "the session belongs to the new account" grep -q '"username":"smoke"' < <(curl -fsS -b "$work/cookies" "$base/api/session" || true)
expect "GET /api/data with the session returns 200" test "$(status -b "$work/cookies" "$base/api/data")" = 200

# 5. A state-changing request started by another site is refused, even with the cookie.
expect "a cross-site POST is refused with 403" \
  test "$(status -X POST -b "$work/cookies" -H 'Sec-Fetch-Site: cross-site' "$base/api/logout")" = 403
expect "a POST from a foreign Origin is refused with 403" \
  test "$(status -X POST -b "$work/cookies" -H 'Origin: https://evil.example' "$base/api/logout")" = 403

# 6. Signing out ends the session on the server, not just in the browser.
cp "$work/cookies" "$work/cookies.before-logout"
expect "POST /api/logout returns 204" test "$(status -X POST -b "$work/cookies" -H "Origin: $base" "$base/api/logout")" = 204
expect "the old session cookie no longer works" test "$(status -b "$work/cookies.before-logout" "$base/api/data")" = 401

if ((failures > 0)); then
  show_server_log
  echo "$failures smoke check(s) failed" >&2
  exit 1
fi
echo "All smoke checks passed."
