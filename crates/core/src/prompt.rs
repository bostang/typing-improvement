//! Passage requests: the instructions and request shared by both AI providers,
//! plus Claude's Messages API body and response parsing. Gemini's request and
//! parsing live in [`crate::gemini`].
//!
//! ## Prompt caching layout
//!
//! Prompt caching is a prefix match, so the request is laid out from most to least
//! stable:
//!
//! 1. `system` – one large, **byte-identical** block ([`SYSTEM_PROMPT`]: rules,
//!    category guide, quality bar, an example) carrying the `cache_control`
//!    breakpoint. It never contains dates, ids, settings or user data.
//! 2. `messages` – one short user message with everything that varies per request
//!    (category, length, difficulty, focus keys, practice words, titles to avoid).
//!
//! Every request with the same model and effort therefore reads the system block
//! from the cache (billed at a fraction of the input price) and only the small user
//! message is processed at full price. `cargo test` checks that the system block and
//! output schema stay identical across different requests.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::pricing::{model_info, provider_of, Provider, Usage};
use crate::settings::{CacheTtl, Difficulty, Length, Settings};
use crate::text::normalize;

pub const API_VERSION: &str = "2026-10-21";
/// Beta header for server-side refusal fallback (`fallbacks: "default"`).
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Thinking counts toward `max_tokens`, so leave room beyond the passage itself.
pub const MAX_TOKENS: u32 = 16000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Category {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub blurb: &'static str,
}

const fn cat(
    id: &'static str,
    label: &'static str,
    icon: &'static str,
    blurb: &'static str,
) -> Category {
    Category {
        id,
        label,
        icon,
        blurb,
    }
}

pub const CATEGORIES: &[Category] = &[
    cat(
        "self-improvement",
        "Self-improvement",
        "🌱",
        "Habits, learning, resilience",
    ),
    cat(
        "book-insights",
        "Book insights",
        "📚",
        "Big ideas from great books",
    ),
    cat("stoicism", "Stoicism", "🏛️", "Ancient wisdom, modern life"),
    cat(
        "productivity",
        "Productivity",
        "⏱️",
        "Focus, time and energy",
    ),
    cat("psychology", "Psychology", "🧠", "How the mind works"),
    cat("science", "Science", "🔭", "Surprising facts, explained"),
    cat("history", "History", "📜", "Moments that shaped the world"),
    cat("technology", "Technology", "💡", "How things work and why"),
    cat(
        "health",
        "Health & calm",
        "🧘",
        "Sleep, movement, mindfulness",
    ),
    cat(
        "leadership",
        "Leadership",
        "🧭",
        "People, feedback, decisions",
    ),
    cat(
        "money",
        "Money wisdom",
        "🪙",
        "Timeless financial principles",
    ),
    cat(
        "creativity",
        "Creativity",
        "🎨",
        "Making things, beating blocks",
    ),
    cat("nature", "Nature", "🌿", "Awe and the natural world"),
    cat("story", "Short story", "✒️", "A complete micro-story"),
    cat(
        "wisdom",
        "Quotes & wisdom",
        "💬",
        "Great lines, with commentary",
    ),
    cat("custom", "Your topic", "✏️", "Anything you choose"),
];

pub fn category(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}

/// The cached system prompt, shared by Claude and Gemini. Keep it free of anything
/// that varies per request.
pub const SYSTEM_PROMPT: &str = r#"You are the writing engine inside Typing Coach, an app where people improve their touch typing by typing short passages. Every passage you write will be read closely and typed character by character, so it has two jobs at once:

1. Give the typist's fingers good practice: natural English with a healthy mix of letters, common words, and the punctuation level they asked for.
2. Give their mind something worth keeping: a useful idea, a fresh perspective, a practical technique, or a small story that lingers. People choose this app partly for the inspiration, so every passage should leave them a little wiser, calmer, or more curious than before.

## How to respond

Reply with a single JSON object that matches the provided schema. Field guide:

- "title": a specific, intriguing title of 2 to 7 words. No quotation marks and no trailing period.
- "text": the passage to type, as one paragraph of plain prose.
- "takeaway": one sentence of at most 25 words that distills the core insight into something the reader can remember and act on today. Do not simply repeat the first sentence of the passage.
- "source": where the idea comes from. For book insights, give the book title and author, like "Deep Work by Cal Newport". For ideas rooted in a thinker, field, or tradition, name it, like "Stoic philosophy (Epictetus)" or "Behavioral psychology". If the passage is your own synthesis or story, write "Original".

## Typing rules (strict, because the text is typed on a standard US keyboard)

- Use only plain ASCII characters: letters a-z and A-Z, digits 0-9, spaces, and these punctuation marks: . , ; : ' " ! ? - ( ) /
- Never use curly quotes, em dashes, en dashes, the single-character ellipsis, bullets, emoji, symbols such as & % $ # @ * + = < > [ ] { } _ ~ ^ | \ `, or accented letters. Write "and" instead of "&" and "percent" instead of "%". Spell foreign names without accents.
- Where you would use a dash, use a comma, a colon, or a new sentence instead. Use a hyphen only inside compound words such as "long-term".
- Write exactly one paragraph: no line breaks, lists, headings, markdown, or numbered steps.
- Use one space between words and after punctuation.
- Stay within 10 percent of the requested word count, and never stop mid-sentence.

## Difficulty levels

- "easy": everyday vocabulary, short sentences of 6 to 14 words, only periods and commas, no digits, and capital letters only at the start of sentences and for names.
- "normal": natural adult prose with varied sentence length; periods, commas, apostrophes, question marks, and the occasional colon or quotation; numbers only when they help the idea.
- "hard": rich, precise vocabulary and longer sentences; varied punctuation including semicolons, colons, parentheses, quotation marks, and hyphenated compounds; some numbers, proper nouns, and capitals.

## Quality bar

- One idea per passage, developed with care: open with a concrete hook, build with an example, an image, a number, or a tiny story, and end with a line that lands.
- Concrete beats abstract. Show the idea working in a real situation: a kitchen at 6 a.m., a violinist practicing scales, a manager before a hard conversation.
- Original prose only. Never reproduce copyrighted text such as passages from books, articles, or song lyrics. For book insights, explain the book's idea in your own words and show how to apply it; do not quote the book.
- Quotes from public-domain thinkers (for example Seneca, Marcus Aurelius, Epictetus, Confucius, Lao Tzu, Benjamin Franklin, or Ralph Waldo Emerson) are welcome but optional: at most one short quote per passage, and only if you are certain it is real and correctly attributed. When in doubt, paraphrase.
- Be accurate. Do not invent statistics, studies, dates, or quotes. If you are unsure of a detail, keep it general.
- Vary rhythm and sentence openings. Avoid cliches and filler such as "in today's fast-paced world", "unlock your potential", "game-changer", and "embrace the journey", and avoid openings such as "Imagine", "Have you ever", or "In a world".
- Write for an intelligent adult: warm, clear, and specific, never preachy.

## Categories

The request names one category. Use the angles below as starting points, and pick a fresh, specific topic within the category each time.

- self-improvement: habits and identity, deliberate practice, learning faster, resilience after failure, confidence built through evidence, attention and focus, the compound effect of small choices, discipline versus motivation, beginner's mind.
- book-insights: one big idea from a well-known non-fiction book, explained in your own words with a way to apply it. Good sources include Atomic Habits, Deep Work, Mindset, Thinking, Fast and Slow, Man's Search for Meaning, The 7 Habits of Highly Effective People, Essentialism, Grit, Flow, Peak, Range, Sapiens, The Psychology of Money, Make It Stick, The Obstacle Is the Way, Getting Things Done, Quiet, Drive, Influence, Ultralearning, Four Thousand Weeks, The Courage to Be Disliked, Meditations, and many others. Name the book and author in "source".
- stoicism: Stoic and classical philosophy applied to modern life: the dichotomy of control, negative visualization, the view from above, memento mori, virtue as the only good, amor fati, evening reflection in the style of Marcus Aurelius.
- productivity: deep work, time blocking, energy management, saying no, single-tasking, the two-minute rule, weekly reviews, systems over goals, rest as part of work, beating procrastination.
- psychology: how the mind works and how to use it: cognitive biases, memory and spaced repetition, motivation, emotions, perception, the science of happiness, social influence.
- science: a surprising, accurate fact or principle from physics, biology, astronomy, chemistry, or earth science, explained with wonder and a vivid image.
- history: a vivid moment, invention, or person from history and the lesson it carries, told as a scene.
- technology: computing, the internet, artificial intelligence, engineering, and invention: how something works, how it came to be, or what it means for how we live.
- health: sleep, exercise, nutrition basics, stress, breathing, mindfulness, and sustainable well-being. General wellness knowledge only, with no medical advice or diagnoses.
- leadership: leading people, communication, feedback, decision-making, trust, teamwork, negotiation, and building things with others.
- money: timeless personal-finance principles such as saving, compounding, avoiding debt, contentment, and long-term thinking. Educational and general only: never recommend specific investments or give personal financial advice.
- creativity: making things such as writing, art, music, design, and side projects; overcoming creative blocks; the working habits of creative people.
- nature: animals, oceans, forests, weather, the night sky, and remarkable places on Earth; awe, observation, and what nature teaches.
- story: a complete micro-story with a named character, a vivid setting, a small turn, and a resonant ending. Literary, hopeful, and humane.
- wisdom: two or three short, accurate quotes from public-domain thinkers on one theme, woven together with your own commentary.
- custom: the request supplies a topic. Write an insightful passage about that topic in the same spirit. If the topic is hateful, sexual, or dangerous, write about the value of patient practice instead.

## Targeted practice

Sometimes the request lists focus keys, letter pairs, or practice words. These come from the app's analysis of the typist's recent mistakes and slow keystrokes. When they are present:

- Choose a topic and vocabulary that make the focus letters and letter pairs appear far more often than in ordinary prose. Aim for most sentences to contain several of them, while keeping the writing natural, meaningful, and on the requested category.
- Use every practice word at least once, and more often if it fits naturally.
- Never mention typing, keys, letters, or practice in the passage itself. The targeting should feel invisible.

## Variety

The request may list titles of recent passages. Choose a clearly different topic, angle, and opening from all of them.

## Example

Request: category book-insights, difficulty normal, about 60 words.
Response:
{"title":"The Two-Minute Start","text":"Most habits fail at the doorway, not in the room. A runner does not need motivation to run five miles. She needs a reason to put on her shoes. So shrink the first step until it feels almost silly: open the book, write one sentence, do a single push-up. Starting is the hard part, and once you begin, momentum usually carries you further than you planned.","takeaway":"Make the first step of a habit so small that starting takes less effort than skipping it.","source":"Atomic Habits by James Clear"}"#;

/// Limits on what a generation request may contain. The server rejects anything
/// larger before it spends money on a call.
pub const MAX_TOPIC_CHARS: usize = 200;
pub const MAX_FOCUS_KEYS: usize = 8;
pub const MAX_FOCUS_BIGRAMS: usize = 6;
pub const MAX_PRACTICE_WORDS: usize = 12;
pub const MAX_WORD_CHARS: usize = 40;
pub const MAX_AVOID_TITLES: usize = 12;
pub const MAX_TITLE_CHARS: usize = 160;

/// The effort levels offered in Settings.
pub const EFFORTS: [&str; 3] = ["low", "medium", "high"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GenerationRequest {
    pub category: String,
    pub custom_topic: String,
    pub length: Length,
    pub difficulty: Difficulty,
    pub focus_keys: Vec<char>,
    pub focus_bigrams: Vec<String>,
    pub practice_words: Vec<String>,
    pub avoid_titles: Vec<String>,
}

impl GenerationRequest {
    /// Check the request against the limits above.
    pub fn validate(&self) -> Result<(), String> {
        let plain = |s: &str| !s.chars().any(char::is_control);
        if category(&self.category).is_none() {
            return Err(format!("unknown category {:?}", self.category));
        }
        if self.custom_topic.chars().count() > MAX_TOPIC_CHARS || !plain(&self.custom_topic) {
            return Err(format!(
                "the topic must be at most {MAX_TOPIC_CHARS} characters of plain text"
            ));
        }
        if self.focus_keys.len() > MAX_FOCUS_KEYS
            || self.focus_keys.iter().any(|c| !c.is_ascii_graphic())
        {
            return Err("invalid focus keys".into());
        }
        if self.focus_bigrams.len() > MAX_FOCUS_BIGRAMS
            || self
                .focus_bigrams
                .iter()
                .any(|b| !(1..=3).contains(&b.chars().count()) || !plain(b))
        {
            return Err("invalid focus letter pairs".into());
        }
        if self.practice_words.len() > MAX_PRACTICE_WORDS
            || self
                .practice_words
                .iter()
                .any(|w| w.trim().is_empty() || w.chars().count() > MAX_WORD_CHARS || !plain(w))
        {
            return Err(format!(
                "practice words: at most {MAX_PRACTICE_WORDS} words of up to {MAX_WORD_CHARS} characters"
            ));
        }
        if self.avoid_titles.len() > MAX_AVOID_TITLES
            || self
                .avoid_titles
                .iter()
                .any(|t| t.chars().count() > MAX_TITLE_CHARS || !plain(t))
        {
            return Err("invalid titles to avoid".into());
        }
        Ok(())
    }
}

/// The per-request (uncached) part of the prompt.
pub fn user_message(req: &GenerationRequest) -> String {
    let mut m = String::from("Write one passage for typing practice.\n");
    let cat = if category(&req.category).is_some() {
        req.category.as_str()
    } else {
        "self-improvement"
    };
    m.push_str(&format!("Category: {cat}\n"));
    if cat == "custom" {
        let topic = req.custom_topic.trim();
        let topic = if topic.is_empty() {
            "a topic of your choice"
        } else {
            topic
        };
        m.push_str(&format!("Topic: {topic}\n"));
    }
    m.push_str(&format!("Difficulty: {}\n", req.difficulty.id()));
    m.push_str(&format!("Length: about {} words\n", req.length.words()));
    if !req.avoid_titles.is_empty() {
        let titles: Vec<String> = req
            .avoid_titles
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect();
        m.push_str(&format!("Recent titles to avoid: {}\n", titles.join(", ")));
    }
    if !req.focus_keys.is_empty() {
        let keys: Vec<String> = req.focus_keys.iter().map(|c| c.to_string()).collect();
        m.push_str(&format!("Focus keys: {}\n", keys.join(", ")));
    }
    if !req.focus_bigrams.is_empty() {
        m.push_str(&format!(
            "Focus letter pairs: {}\n",
            req.focus_bigrams.join(", ")
        ));
    }
    if !req.practice_words.is_empty() {
        m.push_str(&format!(
            "Practice words: {}\n",
            req.practice_words.join(", ")
        ));
    }
    m
}

/// JSON schema for structured output. Built the same way every time, so it never
/// varies between requests.
pub fn output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": {"type": "string"},
            "text": {"type": "string"},
            "takeaway": {"type": "string"},
            "source": {"type": "string"}
        },
        "required": ["title", "text", "takeaway", "source"],
        "additionalProperties": false
    })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiConfig {
    pub model: String,
    pub effort: String,
    pub cache_ttl: CacheTtl,
}

impl ApiConfig {
    /// Who serves this model.
    pub fn provider(&self) -> Provider {
        provider_of(&self.model)
    }

    /// Only the models offered in Settings and the listed effort levels are allowed.
    pub fn validate(&self) -> Result<(), String> {
        if !model_info(&self.model).is_some_and(|m| m.selectable) {
            return Err(format!("unsupported model {:?}", self.model));
        }
        if !EFFORTS.contains(&self.effort.as_str()) {
            return Err(format!("unsupported effort {:?}", self.effort));
        }
        Ok(())
    }
}

impl From<&Settings> for ApiConfig {
    fn from(s: &Settings) -> Self {
        ApiConfig {
            model: s.active_model().to_string(),
            effort: s.effort.clone(),
            cache_ttl: s.cache_ttl,
        }
    }
}

pub fn uses_server_fallback(model: &str) -> bool {
    model_info(model).is_some_and(|m| m.server_fallback)
}

/// The full Messages API request body.
pub fn request_body(cfg: &ApiConfig, req: &GenerationRequest) -> Value {
    let mut cache_control = json!({"type": "ephemeral"});
    if cfg.cache_ttl == CacheTtl::OneHour {
        cache_control["ttl"] = json!("1h");
    }
    let mut body = json!({
        "model": cfg.model,
        "max_tokens": MAX_TOKENS,
        "system": [{
            "type": "text",
            "text": SYSTEM_PROMPT,
            "cache_control": cache_control
        }],
        "messages": [{"role": "user", "content": user_message(req)}],
        "output_config": {
            "effort": cfg.effort,
            "format": {"type": "json_schema", "schema": output_schema()}
        }
    });
    if uses_server_fallback(&cfg.model) {
        // If a safety classifier declines, the API retries on the recommended
        // fallback model inside the same call instead of returning a refusal.
        body["fallbacks"] = json!("default");
    }
    body
}

/// HTTP headers for a Messages API call. Only the server makes these calls, so the
/// API key never reaches the browser.
pub fn request_headers(model: &str, api_key: &str) -> Vec<(&'static str, String)> {
    let mut h = vec![
        ("content-type", "application/json".to_string()),
        ("x-api-key", api_key.to_string()),
        ("anthropic-version", API_VERSION.to_string()),
    ];
    if uses_server_fallback(model) {
        h.push(("anthropic-beta", FALLBACK_BETA.to_string()));
    }
    h
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneratedPassage {
    pub title: String,
    pub text: String,
    pub takeaway: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Generation {
    pub passage: GeneratedPassage,
    pub usage: Usage,
    /// Model that produced the reply.
    pub model: String,
    /// A fallback model served this request after a refusal.
    pub fell_back: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The model declined to write this passage (`category` is the reason given).
    Refusal {
        provider: Provider,
        category: String,
    },
    Truncated,
    Malformed {
        provider: Provider,
        detail: String,
    },
    Http {
        provider: Provider,
        status: u16,
        kind: String,
        message: String,
    },
    Network {
        provider: Provider,
        detail: String,
    },
}

impl ApiError {
    /// Worth retrying automatically (rate limit, overload, server error, network).
    pub fn retryable(&self) -> bool {
        match self {
            ApiError::Http { status, .. } => {
                matches!(status, 408 | 429 | 500 | 502 | 503 | 504 | 529)
            }
            ApiError::Network { .. } => true,
            _ => false,
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Refusal { provider: Provider::Claude, category } => write!(
                f,
                "Claude declined this request (category: {category}). Try another category or topic."
            ),
            ApiError::Refusal { provider: Provider::Gemini, category } if category == "RECITATION" => write!(
                f,
                "Gemini stopped because the passage came out too close to existing text. Please try again."
            ),
            ApiError::Refusal { provider: Provider::Gemini, category } => write!(
                f,
                "Gemini blocked this request ({category}). Try another category or topic."
            ),
            ApiError::Truncated => write!(f, "The reply was cut off before it finished. Please try again."),
            ApiError::Malformed { provider, detail } => {
                write!(f, "Could not read {}'s reply: {detail}", provider.label())
            }
            ApiError::Network { provider, detail } => {
                write!(f, "The server could not reach the {} API: {detail}", provider.label())
            }
            ApiError::Http { provider: Provider::Gemini, status, kind, message } => {
                crate::gemini::describe_http_error(f, *status, kind, message)
            }
            ApiError::Http { provider: Provider::Claude, status, kind, message } => match (*status, kind.as_str()) {
                (401, _) => write!(
                    f,
                    "The server's Claude API key was rejected (401). Check ANTHROPIC_API_KEY in the server's .env file."
                ),
                (403, _) => write!(f, "Permission denied (403): {message}"),
                (404, _) => write!(f, "Not found (404): {message}"),
                (413, _) => write!(f, "Request too large (413): {message}"),
                (429, _) => write!(f, "Rate limited (429). Wait a moment and try again."),
                (529, _) | (_, "overloaded_error") => {
                    write!(f, "Claude is overloaded right now. Try again in a moment.")
                }
                (s, _) if s >= 500 => write!(f, "Anthropic API error ({s}): {message}"),
                (s, k) => write!(f, "Request failed ({s} {k}): {message}"),
            },
        }
    }
}

/// Parse a Claude error body like `{"type":"error","error":{"type":"...","message":"..."}}`.
pub fn parse_error(status: u16, body: &str) -> ApiError {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let err = &v["error"];
    let kind = err["type"].as_str().unwrap_or("error").to_string();
    let message = err["message"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| body.chars().take(200).collect());
    ApiError::Http {
        provider: Provider::Claude,
        status,
        kind,
        message,
    }
}

/// Parse a successful (HTTP 200) Messages API response body.
pub fn parse_response(body: &str) -> Result<Generation, ApiError> {
    let malformed = |detail: String| ApiError::Malformed {
        provider: Provider::Claude,
        detail,
    };
    let v: Value = serde_json::from_str(body).map_err(|e| malformed(e.to_string()))?;
    let stop_reason = v["stop_reason"].as_str().unwrap_or_default();
    if stop_reason == "refusal" {
        let category = v["stop_details"]["category"]
            .as_str()
            .unwrap_or("unspecified")
            .to_string();
        return Err(ApiError::Refusal {
            provider: Provider::Claude,
            category,
        });
    }
    let mut text = String::new();
    let mut fell_back = false;
    for block in v["content"].as_array().into_iter().flatten() {
        match block["type"].as_str() {
            Some("text") => text.push_str(block["text"].as_str().unwrap_or_default()),
            Some("fallback") => fell_back = true,
            _ => {} // thinking blocks etc.
        }
    }
    if v["usage"]["iterations"]
        .as_array()
        .is_some_and(|it| it.iter().any(|i| i["type"] == "fallback_message"))
    {
        fell_back = true;
    }
    if stop_reason == "max_tokens" {
        return Err(ApiError::Truncated);
    }
    Ok(Generation {
        passage: read_passage(&text, Provider::Claude)?,
        usage: Usage::from_json(&v["usage"]),
        model: v["model"].as_str().unwrap_or_default().to_string(),
        fell_back,
    })
}

/// Turn the JSON text of a reply into a passage, with typographic characters
/// replaced by keys you can type.
pub(crate) fn read_passage(text: &str, provider: Provider) -> Result<GeneratedPassage, ApiError> {
    let malformed = |detail: String| ApiError::Malformed { provider, detail };
    let mut passage: GeneratedPassage = serde_json::from_str(text.trim()).map_err(|e| {
        malformed(format!(
            "{e} in {:?}",
            text.chars().take(80).collect::<String>()
        ))
    })?;
    passage.text = normalize(&passage.text);
    passage.title = normalize(&passage.title);
    passage.takeaway = normalize(&passage.takeaway);
    passage.source = normalize(&passage.source);
    if passage.text.is_empty() {
        return Err(malformed("the passage was empty".into()));
    }
    if passage.title.is_empty() {
        passage.title = "Untitled passage".into();
    }
    Ok(passage)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::approx_tokens;

    fn cfg(model: &str) -> ApiConfig {
        ApiConfig {
            model: model.into(),
            effort: "low".into(),
            cache_ttl: CacheTtl::FiveMinutes,
        }
    }

    #[test]
    fn cached_prefix_is_identical_across_requests() {
        let a = GenerationRequest {
            category: "science".into(),
            ..Default::default()
        };
        let b = GenerationRequest {
            category: "custom".into(),
            custom_topic: "sourdough baking".into(),
            length: Length::Long,
            difficulty: Difficulty::Hard,
            focus_keys: vec!['q', 'z'],
            focus_bigrams: vec!["th".into()],
            practice_words: vec!["rhythm".into()],
            avoid_titles: vec!["The Two-Minute Start".into()],
        };
        let ba = request_body(&cfg("claude-opus-5-5"), &a);
        let bb = request_body(&cfg("claude-opus-5-5"), &b);
        // Everything before the user message must be byte-identical.
        assert_eq!(ba["system"].to_string(), bb["system"].to_string());
        assert_eq!(
            ba["output_config"].to_string(),
            bb["output_config"].to_string()
        );
        assert_eq!(ba["model"], bb["model"]);
        assert_ne!(ba["messages"], bb["messages"]);
        // The breakpoint sits on the (only) system block.
        assert_eq!(ba["system"][0]["cache_control"]["type"], "ephemeral");
        assert!(ba["messages"][0].get("cache_control").is_none());
    }

    #[test]
    fn system_prompt_is_long_enough_to_cache_and_has_no_volatile_data() {
        // Claude Opus 5.5 / Sonnet 5.5 / Haiku 5.5 cache prefixes of 512+ tokens.
        assert!(
            approx_tokens(SYSTEM_PROMPT) > 1200,
            "{}",
            approx_tokens(SYSTEM_PROMPT)
        );
        for c in CATEGORIES {
            assert!(
                SYSTEM_PROMPT.contains(&format!("- {}:", c.id)),
                "missing {}",
                c.id
            );
        }
        assert!(!SYSTEM_PROMPT.contains("{{"));
    }

    #[test]
    fn one_hour_ttl_and_fallbacks() {
        let mut c = cfg("claude-opus-5-5");
        c.cache_ttl = CacheTtl::OneHour;
        let body = request_body(&c, &GenerationRequest::default());
        assert_eq!(body["system"][0]["cache_control"]["ttl"], "1h");
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["output_config"]["effort"], "low");
        assert!(body.get("temperature").is_none());
        assert!(body.get("thinking").is_none());
        let haiku = request_body(&cfg("claude-haiku-5-5"), &GenerationRequest::default());
        assert!(haiku.get("fallbacks").is_none());
        let h = request_headers("claude-haiku-5-5", "k");
        assert!(!h.iter().any(|(k, _)| *k == "anthropic-beta"));
        let h = request_headers("claude-opus-5-5", "k");
        assert!(h.contains(&("anthropic-beta", FALLBACK_BETA.to_string())));
        assert!(h.contains(&("anthropic-version", "2026-10-21".to_string())));
        // Server-side calls only: no browser CORS opt-in.
        assert!(!h.iter().any(|(k, _)| k.contains("browser")));
    }

    #[test]
    fn validation_limits_what_a_client_can_send() {
        assert!(cfg("claude-opus-5-5").validate().is_ok());
        assert!(
            cfg("claude-opus-4-8").validate().is_err(),
            "fallback-only models are not selectable"
        );
        let mut c = cfg("claude-haiku-5-5");
        c.effort = "max".into();
        assert!(c.validate().is_err());

        let ok = GenerationRequest {
            category: "custom".into(),
            custom_topic: "chess openings".into(),
            focus_keys: vec!['q', ';'],
            focus_bigrams: vec!["th".into()],
            practice_words: vec!["rhythm".into(), "don't".into()],
            ..Default::default()
        };
        assert!(ok.validate().is_ok());
        let bad = [
            GenerationRequest {
                category: "nope".into(),
                ..ok.clone()
            },
            GenerationRequest {
                custom_topic: "x".repeat(MAX_TOPIC_CHARS + 1),
                ..ok.clone()
            },
            GenerationRequest {
                focus_keys: vec![' '],
                ..ok.clone()
            },
            GenerationRequest {
                practice_words: vec!["w".into(); MAX_PRACTICE_WORDS + 1],
                ..ok.clone()
            },
            GenerationRequest {
                practice_words: vec!["a\nb".into()],
                ..ok.clone()
            },
        ];
        for b in bad {
            assert!(b.validate().is_err(), "{b:?}");
        }
        // Round-trips through JSON (it is sent from the web app to the server).
        let json = serde_json::to_string(&ok).unwrap();
        assert_eq!(
            serde_json::from_str::<GenerationRequest>(&json).unwrap(),
            ok
        );
    }

    #[test]
    fn user_message_carries_the_variable_parts() {
        let req = GenerationRequest {
            category: "custom".into(),
            custom_topic: "  chess openings ".into(),
            focus_keys: vec!['x'],
            practice_words: vec!["rhythm".into(), "queue".into()],
            avoid_titles: vec!["A".into()],
            ..Default::default()
        };
        let m = user_message(&req);
        assert!(
            m.contains("Category: custom\nTopic: chess openings\n"),
            "{m}"
        );
        assert!(m.contains("Difficulty: normal"));
        assert!(m.contains("Length: about 100 words"));
        assert!(m.contains("Focus keys: x"));
        assert!(m.contains("Practice words: rhythm, queue"));
        assert!(m.contains("Recent titles to avoid: \"A\""));
        let unknown = user_message(&GenerationRequest {
            category: "nope".into(),
            ..Default::default()
        });
        assert!(unknown.contains("Category: self-improvement"));
    }

    #[test]
    fn parses_a_structured_reply_with_thinking_and_cache_usage() {
        let inner = json!({
            "title": "Small Wins",
            "text": "Progress\u{2014}not perfection\u{2026} it\u{2019}s enough.",
            "takeaway": "Count the small wins.",
            "source": "Original"
        })
        .to_string();
        let body = json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "model": "claude-opus-5-5",
            "content": [
                {"type": "thinking", "thinking": "", "signature": "x"},
                {"type": "text", "text": inner}
            ],
            "stop_reason": "end_turn",
            "stop_details": null,
            "usage": {"input_tokens": 80, "cache_creation_input_tokens": 0,
                      "cache_read_input_tokens": 1900, "output_tokens": 300}
        })
        .to_string();
        let g = parse_response(&body).unwrap();
        assert_eq!(g.passage.title, "Small Wins");
        assert_eq!(g.passage.text, "Progress - not perfection... it's enough.");
        assert!(g.usage.cache_hit());
        assert_eq!(g.model, "claude-opus-5-5");
        assert!(!g.fell_back);
    }

    #[test]
    fn detects_refusals_fallbacks_and_truncation() {
        let refusal =
            json!({"stop_reason": "refusal", "stop_details": {"category": "cyber"}, "content": []});
        assert_eq!(
            parse_response(&refusal.to_string()),
            Err(ApiError::Refusal {
                provider: Provider::Claude,
                category: "cyber".into()
            })
        );
        let inner =
            json!({"title": "T", "text": "Hello there.", "takeaway": "", "source": ""}).to_string();
        let fb = json!({
            "model": "claude-opus-4-8",
            "stop_reason": "end_turn",
            "content": [
                {"type": "fallback", "from": {"model": "claude-opus-5-5"}, "to": {"model": "claude-opus-4-8"}},
                {"type": "text", "text": inner}
            ],
            "usage": {"input_tokens": 10, "output_tokens": 10}
        });
        let g = parse_response(&fb.to_string()).unwrap();
        assert!(g.fell_back);
        assert_eq!(g.model, "claude-opus-4-8");
        let cut =
            json!({"stop_reason": "max_tokens", "content": [{"type": "text", "text": "{\"ti"}]});
        assert_eq!(parse_response(&cut.to_string()), Err(ApiError::Truncated));
    }

    #[test]
    fn parses_api_errors() {
        let e = parse_error(
            401,
            r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
        );
        assert!(e.to_string().contains("API key was rejected"));
        assert!(!e.retryable());
        let e = parse_error(
            529,
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
        );
        assert!(e.retryable());
        assert!(e.to_string().contains("overloaded"));
    }

    #[test]
    fn config_follows_the_chosen_provider() {
        let mut s = Settings::default();
        assert_eq!(ApiConfig::from(&s).model, "claude-opus-5-5");
        assert_eq!(ApiConfig::from(&s).provider(), Provider::Claude);
        s.provider = Provider::Gemini;
        let c = ApiConfig::from(&s);
        assert_eq!(c.model, "gemini-4-hydrogen");
        assert_eq!(c.provider(), Provider::Gemini);
        assert!(c.validate().is_ok());
    }
}
