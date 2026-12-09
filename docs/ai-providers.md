# AI passages: Claude and Gemini

Passages are written by Claude or Gemini, whichever you pick in **Settings → Passage writer**. The server makes every AI call with the keys in `.env`; the browser never sees a key. Drills, analysis and your own texts work without any key.

## Setting up a key

| Provider | Where to get a key | Line in `.env` |
|---|---|---|
| Claude | [Claude Console](https://platform.claude.com), Settings → API keys | `ANTHROPIC_API_KEY=…` |
| Gemini | [Google AI Studio](https://aistudio.google.com), **Get API key** | `GEMINI_API_KEY=…` |

After editing `.env`, restart the server and reload the page. Then press **Check key** in Settings. The check is free: for Claude it asks the Models API about the selected model, which bills no tokens; for Gemini it reads the model's details, which generates nothing.

To change or remove a key, edit or delete its line in `.env` and restart. With only one key, the app uses that provider automatically.

## Models and prices

Prices are in US dollars per million tokens. Thinking tokens bill as output.

### Claude

| Model | Input | Output | Cached input | Notes |
|---|---|---|---|---|
| **Claude Opus 5.5** (default) | $4 | $20 | $0.20 | Best writing quality |
| Claude Sonnet 5.5 | $2 | $10 | $0.10 | Half the price, still a strong writer |
| Claude Haiku 5.5 | $0.10 | $0.50 | $0.01 | Cheapest and fastest |

**Effort** (low, medium, high; default low) sets how much Claude thinks before writing. With the defaults a medium passage costs about $0.02 for the first one and about $0.01 for each later one while the cache is warm.

For Opus 5.5 and Sonnet 5.5 the request turns on Anthropic's **server-side fallback**: if the main model declines a request, a fallback model writes the passage in the same call. The app tells you when that happens and prices the call at the fallback model's rates.

### Gemini

| Model | Input | Output | Cached input | Free-tier key |
|---|---|---|---|---|
| **Gemini 4 Hydrogen** (default) | $1.50 | $7.50 | $0.075 | Works |
| Gemini 4 Neon | $3 | $15 | $0.15 | Paid key needed |
| Gemini 3.5 Flash-Lite | $0.30 | $2.50 | $0.03 | Works |

**Thinking** (low, medium, high; default low) is Gemini's thinking level. With Hydrogen and the defaults, a medium passage costs about $0.013 when Gemini misses its cache and about $0.004 when it hits.

With a **free-tier key** Gemini costs nothing, but Google may use your requests and the passages to improve its products, and the rate limits are lower. The app still counts list prices, so on the free tier its spend figures show what you would have paid.

Each provider keeps its own model choice, so switching back and forth doesn't lose it. Effort/thinking is shared.

## How a passage is requested

Each request has two parts:

1. **Fixed instructions**, identical on every call: the writing rules, ASCII-only typing rules (so every character can be typed on a normal keyboard), the guide to the categories, example passages, and the JSON format of the answer. They live in `crates/core/src/prompt.rs` (`SYSTEM_PROMPT`); Gemini also gets 18 extra examples from `crates/core/src/gemini.rs` (`MORE_EXAMPLES`).
2. **The short request**: category or your topic, length, difficulty, the titles of recent passages to avoid repeats, and, with "Target my weak spots", your focus keys, letter pairs and practice words.

The answer must be JSON with a title, the text, a one-line takeaway and a source. Both providers are asked for structured output (Claude with `output_config.format`, Gemini with `responseJsonSchema`), and the server checks and cleans the result before it reaches the browser.

## Caching

Caching is why the fixed instructions come first and never change: both providers can then reuse them at a discount.

### Claude: prompt caching

The instructions (about 2,200 tokens) are marked with `cache_control`. The first passage writes them to the cache, which costs 1.25× normal input for the 5-minute cache or 2× for the 1-hour cache. Each later passage while the cache is alive reads them at a tenth of the input price or less, and each read extends the cache's life. Changing the model or effort starts a fresh cache.

Pick the **1 hour** cache if you usually take more than 5 minutes between passages.

### Gemini: implicit caching

Gemini caches by itself, with nothing to set and no charge for writing the cache, but:

- It only caches a request whose opening is at least **4,096 tokens**. The shared instructions are too short, so Gemini's version adds 18 examples, bringing it to roughly 6,000 tokens. A test in `gemini.rs` fails if the examples are trimmed below the minimum.
- A hit is **best effort**. When Google finds the instructions in its cache, they're billed at a 95% discount (90% on Flash-Lite), but some passages will be billed at full price.

The trade-off: on a miss, the longer instructions cost more than the short ones would. On a paid key the extra examples pay for themselves when roughly two passages in three hit the cache. The difference is under a cent per passage with Hydrogen either way, and the examples also show Gemini more of what a good passage looks like.

### Checking that caching works

After each passage a message says what happened: "Prompt cached (N tokens)" or "Cache hit: N prompt tokens read at a discount" for Claude, and "Cache hit: …" or "no cache hit this time" for Gemini. **Settings → Usage and cache savings** shows how many passages were served from cache and the dollars saved. The numbers come from the APIs' own usage fields (`cache_creation_input_tokens` and `cache_read_input_tokens` for Claude, `cachedContentTokenCount` for Gemini).

## Errors and retries

- Rate limits (429), overload and temporary server errors (408, 500, 502, 503, 504, 529) and network failures are retried up to twice, after 1.5 s and 3 s, or after the wait the API asks for.
- If the API asks for a wait longer than 20 seconds, you get its message straight away instead of a long spinner.
- A rejected key, a refused request (for example a blocked topic), or an answer cut off before it finished each produce a plain message explaining what to do.
- Every call, successful or not, is logged by the server without the key. Successful calls are recorded in the database with their token counts and cost.

## Sources

Model ids, prices and API behaviour come from the providers' documentation, checked in December 2026. Prices change; if they do, update `crates/core/src/pricing.rs` (see [development.md](development.md#adding-or-changing-a-model)).

- Anthropic: [prompt caching](https://platform.claude.com/docs/en/build-with-claude/prompt-caching), [refusals and fallback](https://platform.claude.com/docs/en/build-with-claude/refusals-and-fallback). Claude prices are on the pricing page of the [Claude docs](https://platform.claude.com/docs).
- Google: [models](https://ai.google.dev/gemini-api/docs/models), [pricing](https://ai.google.dev/gemini-api/docs/pricing), [Gemini 4 Hydrogen](https://ai.google.dev/gemini-api/docs/whats-new-gemini-4-hydrogen), [caching](https://ai.google.dev/gemini-api/docs/caching), [thinking](https://ai.google.dev/gemini-api/docs/thinking), [structured output](https://ai.google.dev/gemini-api/docs/structured-output), [generateContent](https://ai.google.dev/api/generate-content)
