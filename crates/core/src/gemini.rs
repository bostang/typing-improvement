//! Gemini request building and response parsing (the `generateContent` REST API).
//!
//! ## Prompt caching on Gemini
//!
//! Gemini caches on its own ("implicit caching"): there is nothing to set up and
//! no charge for writing the cache. It only caches a request whose identical
//! opening is at least [`MIN_CACHED_TOKENS`] long, and a hit is best effort. A hit
//! bills the cached tokens at 5% of the input price on Gemini 4 (10% on 3.5
//! Flash-Lite).
//!
//! The instructions Claude gets ([`SYSTEM_PROMPT`], about 2,200 tokens) are too
//! short for that on their own, so Gemini also gets [`MORE_EXAMPLES`]: worked
//! examples across categories and difficulty levels. Together they make a
//! `systemInstruction` of roughly 5,000 tokens that is byte-identical in every
//! request; everything that varies is in the short user message after it.
//! Changing the model or the thinking level starts a fresh cache.

use std::sync::LazyLock;

use serde_json::{json, Value};

use crate::pricing::{Provider, Usage};
use crate::prompt::{
    output_schema, read_passage, user_message, ApiConfig, ApiError, Generation, GenerationRequest,
    MAX_TOKENS, SYSTEM_PROMPT,
};

/// The API version in the request path.
pub const API_VERSION: &str = "v1beta";

/// Gemini 4 and 3.x only cache a prompt opening at least this long.
pub const MIN_CACHED_TOKENS: usize = 4096;

/// Extra worked examples, sent to Gemini after [`SYSTEM_PROMPT`]. They show the
/// rules in action and lift the cached opening above [`MIN_CACHED_TOKENS`].
/// `cargo test` checks that every example follows the typing rules it teaches.
pub const MORE_EXAMPLES: &str = r##"## More examples

The examples below show the format, tone, typing rules, and difficulty levels in practice. They are illustrations only: never reuse their topics, titles, sentences, or openings, and never refer to them. Every new passage needs its own fresh idea.

Request: category stoicism, difficulty easy, about 50 words.
Response:
{"title":"The Nightly Review","text":"Each night, Seneca looked back over his day. He asked where he had acted well and where he had slipped. He did not shout at himself. He named the mistake, forgave it, and planned a better answer. Try it tonight, before you sleep. Two honest minutes can teach more than a year of regret.","takeaway":"Review your day each night with honesty and kindness, then choose one better response for tomorrow.","source":"Stoic philosophy (Seneca, On Anger)"}

Request: category science, difficulty normal, about 100 words.
Response:
{"title":"Why Sunsets Glow Red","text":"At noon the sky looks blue because the air scatters short blue wavelengths of sunlight much more than long red ones. Tiny molecules of nitrogen and oxygen bounce blue light in every direction, so it seems to pour from the whole sky at once. At sunset, sunlight travels a far longer path through the atmosphere before it reaches your eyes. By then most of the blue has been scattered away, and what is left is the warm end of the spectrum: orange, red, and gold. A sunset isn't the sky changing color. It's sunlight taking the long way home.","takeaway":"Sunsets glow red because their light crosses so much air that the blue is scattered out along the way.","source":"Physics (Rayleigh scattering)"}

Request: category history, difficulty hard, about 100 words.
Response:
{"title":"A Clock Against the Ocean","text":"In 1714, Parliament offered a fortune (up to 20,000 pounds) to anyone who could find a ship's longitude at sea; sailors could judge latitude from the sun, but east and west remained guesswork, and guesswork sank fleets. John Harrison, a carpenter and self-taught clockmaker from Lincolnshire, proposed a radical answer: carry the time of home aboard a clock so steady that comparing it with local noon would reveal how far you had sailed. Astronomers doubted him. Harrison spent decades refining his machines; in 1761, his watch-sized H4 crossed to Jamaica and lost only about five seconds. Patience, it turned out, could be engineered.","takeaway":"Hard problems sometimes yield to patient craft rather than brilliant theory, so keep refining what works.","source":"History of navigation (John Harrison)"}

Request: category productivity, difficulty normal, about 100 words, focus keys p and b, focus letter pairs pr and bl, practice words problem and probably.
Response:
{"title":"Break It Until It Moves","text":"Big projects rarely break us. Blurry ones do. When a problem feels too big, probably the real trouble is that the next step is blank. So break it down until a simple, physical action appears: open the budget, print the brief, book the call, block thirty minutes before lunch. Progress builds belief, and belief brings energy back. Keep a short list of these blunt, specific steps on your desk, and pick one whenever you feel stuck. You'll be surprised how often a problem that looked impossible becomes probable, then done, once you stop staring at the whole and press on the next small piece.","takeaway":"When a task stalls, shrink it into one concrete physical action you could start in the next minute.","source":"Getting Things Done by David Allen (the next action)"}

Request: category health, difficulty easy, about 50 words.
Response:
{"title":"A Steady Bedtime","text":"Your body keeps time like a quiet clock. When you sleep and wake at the same hours, that clock runs smoothly. Late nights on the weekend can leave you groggy on Monday. Pick a wake time you can keep every day. Get morning light, and let your evenings slowly grow dim.","takeaway":"Keep the same wake time every day, seek morning light, and dim your evenings.","source":"Sleep science (circadian rhythm)"}

Request: category psychology, difficulty normal, about 100 words.
Response:
{"title":"The Curve of Forgetting","text":"In the 1880s, a German psychologist named Hermann Ebbinghaus memorized long lists of nonsense syllables and tracked how fast he forgot them. The curve he drew was humbling: much of what he learned slipped away within a day. But he also noticed something hopeful. Each time he reviewed a list, the forgetting slowed down, and the gaps between reviews could grow longer. That is the spacing effect, and it still holds today. Cramming feels productive because everything seems familiar, yet familiarity fades fast. Review tomorrow, then in a few days, then next week, and the memory starts to stay.","takeaway":"Spread your reviews out over days instead of cramming, and each review makes the memory last longer.","source":"Memory research (Hermann Ebbinghaus)"}

Request: category story, difficulty normal, about 180 words.
Response:
{"title":"Roots and All","text":"Every Saturday at six, Rosa unlocked the community garden before anyone else arrived. She was seventy-one, and her knees complained about the kneeling, but the tomatoes never cared about her knees. That spring, a boy of about ten began to appear at the fence. He never came in. He only watched her pull weeds, his hands buried in his pockets. On the third Saturday, Rosa held out a spare trowel without looking up. \"The bindweed is winning,\" she said. \"I could use some help.\" He hesitated, then slipped through the gap in the fence. She showed him how to follow a root all the way down instead of snapping it at the surface. \"Leave the root,\" she said, \"and it's back by Tuesday.\" He nodded as if she had told him a secret. By July he arrived before her, opening the gate with the key she had finally lent him. Rosa never asked about his home, and he never explained. They simply pulled weeds side by side, roots and all, and the tomatoes grew.","takeaway":"Sometimes the kindest welcome is quiet: make room, hand someone a task, and let trust grow at its own pace.","source":"Original"}

Request: category technology, difficulty hard, about 100 words.
Response:
{"title":"Clocks in the Sky","text":"Your phone finds itself by listening to clocks in orbit. Each GPS satellite broadcasts its position and the exact time; your receiver compares several of those signals, and the tiny differences in arrival time (measured in billionths of a second) pin down where you stand. There's a twist straight out of Einstein: the satellites' clocks run fast relative to ours, gaining roughly 38 microseconds a day, because weaker gravity speeds them up more than their orbital velocity slows them down. Uncorrected, that drift would push your blue dot kilometers off course in a day. Engineers tune the clocks before launch; relativity is built into every route you follow.","takeaway":"Everyday tools rest on deep science: GPS works only because engineers correct for Einstein's relativity.","source":"Physics (relativity in GPS)"}

Request: category money, difficulty normal, about 100 words.
Response:
{"title":"The Rule of 72","text":"There's a quick trick for seeing how money grows: divide 72 by the yearly growth rate, and you get a rough number of years for it to double. At 6 percent, savings double in about twelve years. At 9 percent, in about eight. The same rule works against you, which is the part most people forget. Debt that charges 24 percent a year can double in roughly three years if you leave it alone. Compounding is not good or bad. It is a force, and it rewards whoever puts it to work first. So pay down expensive debt early, and start saving early.","takeaway":"Divide 72 by an interest rate to see how fast money doubles, whether it is savings or debt.","source":"Personal finance (the Rule of 72)"}

Request: category leadership, difficulty normal, about 100 words.
Response:
{"title":"Ask the Quiet Question","text":"Before a big decision, a good manager asks one simple question in the meeting: what am I missing? It sounds small, but it changes the room. People who were holding back a worry suddenly have permission to say it. The junior engineer mentions the test that keeps failing. The salesperson admits the client is nervous. None of this is pleasant to hear, and that is exactly why it matters. Problems found on Tuesday are cheaper than problems found after launch. Ask the question, wait through the silence, and thank the first person who answers honestly.","takeaway":"Invite bad news on purpose by asking what you are missing, then reward the people who tell you.","source":"Leadership practice (psychological safety)"}

Request: category nature, difficulty normal, about 100 words.
Response:
{"title":"A Mind in Eight Arms","text":"An octopus has three hearts, blue blood, and a brain that is only partly in its head. About two-thirds of its neurons sit in its eight arms, which can taste what they touch and react before the central brain weighs in. Researchers have watched octopuses unscrew jar lids, slip through gaps the size of a coin, and change color in a fraction of a second. Yet this clever animal usually lives only a year or two. It never meets its parents and learns nearly everything alone. Intelligence, it turns out, can evolve along paths very different from ours.","takeaway":"Intelligence can take forms very different from ours, so stay curious about minds unlike your own.","source":"Marine biology (octopus cognition)"}

Request: category nature, difficulty easy, about 180 words.
Response:
{"title":"The Bird That Chases Summer","text":"The Arctic tern is a small white bird with a black cap. It weighs about as much as a deck of cards. Yet each year, it flies from one end of the world to the other. It raises its chicks in the far north, under the long summer sun. When autumn comes, it heads south over the open ocean. It reaches the ice near Antarctica just as summer begins there. A few months later, it turns around and flies home. Because it follows summer, it sees more daylight than almost any other animal. Over a long life, its trips add up to an amazing distance. It is like flying to the moon and back a few times. The tern does not rush to get there. It rides the wind, rests when it can, and feeds along the way. It rarely takes the straight path, but it almost always arrives. There is a lesson in that small, tireless bird. A great journey is rarely one brave leap. It is a long chain of ordinary days, each one a little farther along.","takeaway":"Big journeys are built from patient, ordinary days, so keep moving a little farther each day.","source":"Nature (Arctic tern migration)"}

Request: category creativity, difficulty normal, about 100 words.
Response:
{"title":"Three Pages Before Breakfast","text":"Julia Cameron suggests a strange habit for anyone who feels creatively stuck: every morning, write three pages by hand, about anything at all. The pages are not meant to be good. You complain about the weather, list chores, and repeat yourself. That is the point. Somewhere in the second page, the noise thins out and an honest thought slips through, an idea for a song, a sentence you want to keep, a worry you finally name. The habit works because it separates making from judging. You fill the page first and decide what matters later, often much later.","takeaway":"Make first and judge later: a daily page of unfiltered writing clears the way for better ideas.","source":"The Artist's Way by Julia Cameron"}

Request: category wisdom, difficulty normal, about 100 words.
Response:
{"title":"The Quiet Thief","text":"Seneca opened his letters to Lucilius with a warning about time: \"While we are postponing, life speeds by.\" Nearly seventeen centuries later, Benjamin Franklin put the same idea into his almanac: \"Lost time is never found again.\" Neither man was scolding the reader for resting. Both were pointing at the quiet thief of a good life, which is the vague plan to begin someday. Someday has no date on it, so it never arrives. The cure is almost embarrassingly simple: choose one thing you keep postponing, give it ten minutes today, and let tomorrow inherit momentum instead of excuses.","takeaway":"Pick one thing you keep postponing and give it ten minutes today, because someday never comes on its own.","source":"Seneca, Letters to Lucilius (Letter 1), and Benjamin Franklin, Poor Richard's Almanack"}

Request: category custom (topic: learning to cook), difficulty normal, about 100 words.
Response:
{"title":"Cook the Moves, Not the Recipe","text":"Most beginners think cooking is about recipes, but good cooks mostly master a handful of moves. Learn to chop an onion evenly, so every piece cooks at the same speed. Learn to heat the pan before the oil, so food sears instead of steaming. Learn to taste as you go and add salt in small steps, because salt added early seasons the food all the way through. Once those moves feel natural, recipes stop being rigid instructions and become suggestions. That is when cooking turns from a chore into a kind of play, and dinner becomes something you invent.","takeaway":"Master a few basic techniques, and every recipe becomes a flexible starting point instead of a script.","source":"Original"}

Request: category self-improvement, difficulty hard, about 100 words.
Response:
{"title":"Confidence Is a Verdict","text":"Confidence isn't a mood you summon before the big moment; it's a verdict your mind reaches after reviewing the evidence. Tell yourself \"I'm a great speaker\" without proof, and some skeptical part of you objects. Give it proof instead: rehearse the talk aloud (twice, then a third time on video), field hard questions from a friend, and keep a written log of every small success. Each entry is an exhibit for the defense. Over weeks, the case becomes difficult to dismiss. Self-trust, in other words, is earned the way any trust is earned: by keeping promises, especially the unglamorous ones nobody else sees.","takeaway":"Build confidence by collecting evidence: rehearse, test yourself, and record every small promise you keep.","source":"Psychology of self-efficacy (Albert Bandura)"}

Request: category stoicism, difficulty hard, about 100 words.
Response:
{"title":"What Is Up to Us","text":"Epictetus was born into slavery and later taught philosophy in Nicopolis; the handbook of his teachings, compiled by his student Arrian, opens with a blunt division: some things are up to us (our judgments, intentions, and desires), and everything else is not. Reputation, weather, traffic, and other people's opinions all fall into the second group. The division sounds bleak until you try it. Before a job interview, for example, you can't control the panel's verdict; you can control your preparation, your sleep, and the honesty of your answers. Pour your energy there, accept the rest with calm, and anxiety loses much of its grip.","takeaway":"Put your effort into what you control, such as preparation and honesty, and meet the rest with calm.","source":"Stoic philosophy (Epictetus, the Enchiridion)"}

Request: category book-insights, difficulty normal, about 100 words.
Response:
{"title":"The Freedom of a Short List","text":"Oliver Burkeman starts with an unsettling number: if you live to eighty, you get roughly four thousand weeks. His point is not to frighten you into hustling harder. It's the opposite. Because time is so limited, you will never clear the list, answer every message, or read every good book. Trying to do it all only keeps you shallow and anxious. The relief comes when you accept this and choose on purpose. Decide which few things deserve your best hours, and let the rest wait, or let it go. Finishing everything was never possible. Choosing well always is.","takeaway":"Since you can never do everything, decide on purpose which few things get your best time.","source":"Four Thousand Weeks by Oliver Burkeman"}"##;

/// The full `systemInstruction` text: the shared instructions plus the examples.
pub fn system_instruction() -> &'static str {
    static TEXT: LazyLock<String> = LazyLock::new(|| format!("{SYSTEM_PROMPT}\n\n{MORE_EXAMPLES}"));
    &TEXT
}

/// Gemini's name for a thinking level (`LOW`, `MEDIUM` or `HIGH`).
pub fn thinking_level(effort: &str) -> &'static str {
    match effort {
        "low" => "LOW",
        "medium" => "MEDIUM",
        _ => "HIGH",
    }
}

/// The `generateContent` request body. Sampling settings such as `temperature`
/// are left out on purpose: Gemini 4 ignores them or rejects them.
pub fn request_body(cfg: &ApiConfig, req: &GenerationRequest) -> Value {
    json!({
        "systemInstruction": {"parts": [{"text": system_instruction()}]},
        "contents": [{"role": "user", "parts": [{"text": user_message(req)}]}],
        "generationConfig": {
            "responseMimeType": "application/json",
            "responseJsonSchema": output_schema(),
            // Thinking counts toward this limit too.
            "maxOutputTokens": MAX_TOKENS,
            "thinkingConfig": {"thinkingLevel": thinking_level(&cfg.effort)}
        }
    })
}

/// Parse a successful (HTTP 200) `generateContent` response body.
pub fn parse_response(body: &str) -> Result<Generation, ApiError> {
    let malformed = |detail: String| ApiError::Malformed {
        provider: Provider::Gemini,
        detail,
    };
    let v: Value = serde_json::from_str(body).map_err(|e| malformed(e.to_string()))?;
    let Some(candidate) = v["candidates"].as_array().and_then(|c| c.first()) else {
        // A blocked prompt gets no candidates at all.
        return Err(match v["promptFeedback"]["blockReason"].as_str() {
            Some(reason) => ApiError::Refusal {
                provider: Provider::Gemini,
                category: reason.to_string(),
            },
            None => malformed("the reply had no answer in it".into()),
        });
    };
    let text: String = candidate["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["thought"].as_bool() != Some(true))
        .filter_map(|part| part["text"].as_str())
        .collect();
    match candidate["finishReason"].as_str().unwrap_or("STOP") {
        "STOP" | "FINISH_REASON_UNSPECIFIED" => {}
        "MAX_TOKENS" => return Err(ApiError::Truncated),
        reason @ ("SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII"
        | "LANGUAGE") => {
            return Err(ApiError::Refusal {
                provider: Provider::Gemini,
                category: reason.to_string(),
            });
        }
        other if text.trim().is_empty() => {
            return Err(malformed(format!("it stopped without an answer ({other})")))
        }
        _ => {}
    }
    Ok(Generation {
        passage: read_passage(&text, Provider::Gemini)?,
        usage: Usage::from_gemini(&v["usageMetadata"]),
        model: v["modelVersion"].as_str().unwrap_or_default().to_string(),
        fell_back: false,
    })
}

/// Parse an error body. `generateContent` answers with
/// `{"error": {"code": 400, "message": "...", "status": "INVALID_ARGUMENT", "details": [...]}}`;
/// the newer Interactions API uses `{"error": {"code": "invalid_request", "message": "..."}}`.
/// Both are read, and a `reason` in the details (such as `API_KEY_INVALID`) wins.
pub fn parse_error(status: u16, body: &str) -> ApiError {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let err = &v["error"];
    let reason = err["details"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|d| d["reason"].as_str());
    let kind = reason
        .or_else(|| err["status"].as_str())
        .or_else(|| err["code"].as_str())
        .unwrap_or("error")
        .to_string();
    let message = match err["message"].as_str() {
        Some(m) => m.trim().chars().take(400).collect(),
        None => body.chars().take(200).collect(),
    };
    ApiError::Http {
        provider: Provider::Gemini,
        status,
        kind,
        message,
    }
}

/// How long Google asks us to wait before retrying (`google.rpc.RetryInfo`), in seconds.
pub fn retry_delay_secs(body: &str) -> Option<f64> {
    let v: Value = serde_json::from_str(body).ok()?;
    v["error"]["details"]
        .as_array()?
        .iter()
        .find_map(|d| d["retryDelay"].as_str())
        .and_then(|s| s.trim().strip_suffix('s')?.parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 0.0)
}

/// The message shown for a failed Gemini call.
pub(crate) fn describe_http_error(
    f: &mut std::fmt::Formatter<'_>,
    status: u16,
    kind: &str,
    message: &str,
) -> std::fmt::Result {
    let key_problem = status == 401
        || kind == "API_KEY_INVALID"
        || (matches!(status, 400 | 403) && message.to_ascii_lowercase().contains("api key"));
    if key_problem {
        return write!(
            f,
            "The server's Gemini API key was rejected ({status}). Check GEMINI_API_KEY in the server's .env file."
        );
    }
    match status {
        403 => write!(f, "Gemini refused the request (403): {message}"),
        404 => write!(f, "Not found (404): {message}"),
        429 => write!(
            f,
            "Gemini's rate limit or quota was reached (429). Free-tier keys only work with some models. Google says: {message}"
        ),
        500 | 502 | 503 | 504 => {
            write!(f, "Gemini is busy or unavailable right now ({status}). Try again in a moment.")
        }
        s => write!(f, "Request failed ({s} {kind}): {message}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt::{category, Category};
    use crate::settings::{CacheTtl, Difficulty, Length};
    use crate::text::approx_tokens;

    fn cfg(model: &str, effort: &str) -> ApiConfig {
        ApiConfig {
            model: model.into(),
            effort: effort.into(),
            cache_ttl: CacheTtl::FiveMinutes,
        }
    }

    #[test]
    fn cached_opening_is_identical_and_long_enough_to_cache() {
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
            practice_words: vec!["rhythm".into()],
            avoid_titles: vec!["The Two-Minute Start".into()],
            ..Default::default()
        };
        let c = cfg("gemini-4-hydrogen", "low");
        let (ba, bb) = (request_body(&c, &a), request_body(&c, &b));
        assert_eq!(
            ba["systemInstruction"].to_string(),
            bb["systemInstruction"].to_string()
        );
        assert_eq!(
            ba["generationConfig"].to_string(),
            bb["generationConfig"].to_string()
        );
        assert_ne!(ba["contents"], bb["contents"]);
        // Gemini needs 4,096 tokens before it caches. A token is roughly four
        // characters of English, so keep a safety margin above that.
        let tokens = approx_tokens(system_instruction());
        assert!(tokens >= MIN_CACHED_TOKENS * 115 / 100, "{tokens}");
        assert!(system_instruction().starts_with(SYSTEM_PROMPT));
    }

    #[test]
    fn request_uses_structured_output_and_a_thinking_level() {
        let body = request_body(
            &cfg("gemini-4-neon", "medium"),
            &GenerationRequest::default(),
        );
        let g = &body["generationConfig"];
        assert_eq!(g["responseMimeType"], "application/json");
        assert_eq!(g["responseJsonSchema"], output_schema());
        assert_eq!(g["thinkingConfig"]["thinkingLevel"], "MEDIUM");
        assert_eq!(g["maxOutputTokens"], MAX_TOKENS);
        for key in ["temperature", "topP", "topK"] {
            assert!(g.get(key).is_none(), "{key}");
        }
        assert_eq!(body["contents"][0]["role"], "user");
        assert_eq!(thinking_level("low"), "LOW");
        assert_eq!(thinking_level("high"), "HIGH");
    }

    /// Every example must follow the rules the instructions teach.
    #[test]
    fn examples_follow_the_typing_rules() {
        let lines: Vec<&str> = MORE_EXAMPLES.lines().collect();
        let mut seen = Vec::<&Category>::new();
        let mut count = 0;
        for (i, line) in lines.iter().enumerate() {
            let Some(rest) = line.strip_prefix("Request: category ") else {
                continue;
            };
            let cat_id: String = rest
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || *c == '-')
                .collect();
            let cat = category(&cat_id).unwrap_or_else(|| panic!("unknown category in {line}"));
            seen.push(cat);
            let words: usize = rest
                .split("about ")
                .nth(1)
                .and_then(|s| s.split(' ').next())
                .and_then(|n| n.parse().ok())
                .unwrap_or_else(|| panic!("no word count in {line}"));
            let easy = rest.contains("difficulty easy");
            assert_eq!(lines[i + 1], "Response:");
            let p: crate::prompt::GeneratedPassage = serde_json::from_str(lines[i + 2]).unwrap();
            let allowed = |c: char| c.is_ascii_alphanumeric() || " .,;:'\"!?-()/".contains(c);
            for field in [&p.text, &p.title, &p.takeaway, &p.source] {
                assert!(field.chars().all(allowed), "{field}");
                assert!(!field.contains("  "), "{field}");
            }
            let n = p.text.split_whitespace().count();
            assert!(
                n * 10 >= words * 9 && n * 10 <= words * 11,
                "{} has {n} words, wanted about {words}",
                p.title
            );
            assert!(
                (2..=7).contains(&p.title.split_whitespace().count()),
                "{}",
                p.title
            );
            assert!(!p.title.ends_with('.'));
            assert!(
                p.takeaway.split_whitespace().count() <= 25,
                "{}",
                p.takeaway
            );
            if easy {
                assert!(
                    p.text
                        .chars()
                        .all(|c| c.is_ascii_alphabetic() || " .,".contains(c)),
                    "{}",
                    p.title
                );
            }
            count += 1;
        }
        assert!(count >= 18, "{count}");
        seen.sort_by_key(|c| c.id);
        seen.dedup();
        assert!(seen.len() >= 14, "examples should cover most categories");
    }

    #[test]
    fn parses_a_reply_with_thoughts_and_a_cache_hit() {
        let inner = json!({
            "title": "Small Wins",
            "text": "Progress\u{2014}not perfection\u{2026} it\u{2019}s enough.",
            "takeaway": "Count the small wins.",
            "source": "Original"
        })
        .to_string();
        let body = json!({
            "candidates": [{
                "content": {"role": "model", "parts": [
                    {"text": "Planning the passage...", "thought": true},
                    {"text": inner, "thoughtSignature": "c2lnbmF0dXJl"}
                ]},
                "finishReason": "STOP",
                "index": 0
            }],
            "usageMetadata": {"promptTokenCount": 5100, "cachedContentTokenCount": 4900,
                              "candidatesTokenCount": 310, "thoughtsTokenCount": 150, "totalTokenCount": 5560},
            "modelVersion": "gemini-4-hydrogen",
            "responseId": "abc"
        })
        .to_string();
        let g = parse_response(&body).unwrap();
        assert_eq!(g.passage.title, "Small Wins");
        assert_eq!(g.passage.text, "Progress - not perfection... it's enough.");
        assert_eq!(g.usage.cache_read_input_tokens, 4900);
        assert_eq!(g.usage.input_tokens, 200);
        assert_eq!(g.usage.output_tokens, 460);
        assert_eq!(g.model, "gemini-4-hydrogen");
        assert!(!g.fell_back);
    }

    #[test]
    fn detects_blocks_truncation_and_empty_answers() {
        let blocked = json!({"promptFeedback": {"blockReason": "SAFETY"}, "usageMetadata": {"promptTokenCount": 10}});
        let e = parse_response(&blocked.to_string()).unwrap_err();
        assert_eq!(
            e,
            ApiError::Refusal {
                provider: Provider::Gemini,
                category: "SAFETY".into()
            }
        );
        assert!(e.to_string().starts_with("Gemini blocked this request"));

        let cut = json!({"candidates": [{"content": {"parts": [{"text": "{\"ti"}]}, "finishReason": "MAX_TOKENS"}]});
        assert_eq!(parse_response(&cut.to_string()), Err(ApiError::Truncated));

        let recited = json!({"candidates": [{"finishReason": "RECITATION"}]});
        let e = parse_response(&recited.to_string()).unwrap_err();
        assert!(e.to_string().contains("too close to existing text"), "{e}");

        let empty = json!({"candidates": [{"content": {"parts": []}, "finishReason": "OTHER"}]});
        let e = parse_response(&empty.to_string()).unwrap_err();
        assert!(
            e.to_string().contains("Could not read Gemini's reply"),
            "{e}"
        );
    }

    #[test]
    fn parses_api_errors() {
        let bad_key = r#"{"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.",
            "status": "INVALID_ARGUMENT", "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo",
            "reason": "API_KEY_INVALID", "domain": "googleapis.com"}]}}"#;
        let e = parse_error(400, bad_key);
        assert!(e.to_string().contains("GEMINI_API_KEY"), "{e}");
        assert!(!e.retryable());

        let quota = r#"{"error": {"code": 429, "message": "You exceeded your current quota.",
            "status": "RESOURCE_EXHAUSTED", "details": [{"@type": "type.googleapis.com/google.rpc.RetryInfo",
            "retryDelay": "37s"}]}}"#;
        let e = parse_error(429, quota);
        assert!(e.retryable());
        assert!(e.to_string().contains("quota"), "{e}");
        assert_eq!(retry_delay_secs(quota), Some(37.0));
        assert_eq!(retry_delay_secs(bad_key), None);

        let interactions =
            r#"{"error": {"code": "invalid_request", "message": "bad thinking level"}}"#;
        match parse_error(400, interactions) {
            ApiError::Http { kind, message, .. } => {
                assert_eq!(kind, "invalid_request");
                assert_eq!(message, "bad thinking level");
            }
            other => panic!("{other:?}"),
        }
        let busy = parse_error(503, "<html>Service Unavailable</html>");
        assert!(busy.retryable());
        assert!(busy.to_string().contains("busy"), "{busy}");
    }
}
