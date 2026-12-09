//! The models that can write passages, their prices, and token-cost accounting,
//! including what prompt caching saved.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::settings::CacheTtl;

/// Who writes the passages. The server holds one API key per provider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Provider {
    #[default]
    Claude,
    Gemini,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::Claude, Provider::Gemini];

    pub fn label(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::Gemini => "Gemini",
        }
    }

    /// The variable in the server's `.env` file that holds this provider's key.
    pub fn key_var(self) -> &'static str {
        match self {
            Provider::Claude => "ANTHROPIC_API_KEY",
            Provider::Gemini => "GEMINI_API_KEY",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Provider::Claude => "claude-opus-5-5",
            Provider::Gemini => "gemini-4-hydrogen",
        }
    }

    pub fn other(self) -> Provider {
        match self {
            Provider::Claude => Provider::Gemini,
            Provider::Gemini => Provider::Claude,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub provider: Provider,
    /// USD per million input tokens.
    pub input: f64,
    /// USD per million output tokens (thinking tokens bill as output).
    pub output: f64,
    /// USD per million cache-read tokens.
    pub cache_read: f64,
    /// Offered in the model picker (the rest only appear as fallback models).
    pub selectable: bool,
    /// Supports server-side refusal fallback (`fallbacks: "default"`).
    pub server_fallback: bool,
    pub blurb: &'static str,
}

pub const MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "claude-opus-5-5",
        label: "Claude Opus 5.5",
        provider: Provider::Claude,
        input: 4.0,
        output: 20.0,
        cache_read: 0.20,
        selectable: true,
        server_fallback: true,
        blurb: "Default. The best writing quality.",
    },
    ModelInfo {
        id: "claude-sonnet-5-5",
        label: "Claude Sonnet 5.5",
        provider: Provider::Claude,
        input: 2.0,
        output: 10.0,
        cache_read: 0.10,
        selectable: true,
        server_fallback: true,
        blurb: "Half the price of Opus, still a strong writer.",
    },
    ModelInfo {
        id: "claude-haiku-5-5",
        label: "Claude Haiku 5.5",
        provider: Provider::Claude,
        input: 0.10,
        output: 0.50,
        cache_read: 0.01,
        selectable: true,
        server_fallback: false,
        blurb: "Cheapest and fastest.",
    },
    // Gemini caches implicitly: there is no charge for writing the cache, and a
    // cache hit bills the cached tokens at `cache_read`.
    ModelInfo {
        id: "gemini-4-hydrogen",
        label: "Gemini 4 Hydrogen",
        provider: Provider::Gemini,
        input: 1.50,
        output: 7.50,
        cache_read: 0.075,
        selectable: true,
        server_fallback: false,
        blurb: "Default. Fast and capable, and it works with free-tier keys.",
    },
    ModelInfo {
        id: "gemini-4-neon",
        label: "Gemini 4 Neon",
        provider: Provider::Gemini,
        input: 3.0,
        output: 15.0,
        cache_read: 0.15,
        selectable: true,
        server_fallback: false,
        blurb: "More capable than Hydrogen, at twice the price. Paid-tier keys only.",
    },
    ModelInfo {
        id: "gemini-3.5-flash-lite",
        label: "Gemini 3.5 Flash-Lite",
        provider: Provider::Gemini,
        input: 0.30,
        output: 2.50,
        cache_read: 0.03,
        selectable: true,
        server_fallback: false,
        blurb: "Cheapest and fastest. Works with free-tier keys.",
    },
    // Models a declined request can fall back to (used for cost estimates only).
    ModelInfo {
        id: "claude-opus-5",
        label: "Claude Opus 5",
        provider: Provider::Claude,
        input: 5.0,
        output: 25.0,
        cache_read: 0.50,
        selectable: false,
        server_fallback: false,
        blurb: "",
    },
    ModelInfo {
        id: "claude-opus-4-8",
        label: "Claude Opus 4.8",
        provider: Provider::Claude,
        input: 5.0,
        output: 25.0,
        cache_read: 0.50,
        selectable: false,
        server_fallback: false,
        blurb: "",
    },
    ModelInfo {
        id: "claude-sonnet-5",
        label: "Claude Sonnet 5",
        provider: Provider::Claude,
        input: 2.0,
        output: 10.0,
        cache_read: 0.20,
        selectable: false,
        server_fallback: false,
        blurb: "",
    },
];

pub fn model_info(id: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|m| m.id == id)
}

pub fn selectable_models() -> impl Iterator<Item = &'static ModelInfo> {
    MODELS.iter().filter(|m| m.selectable)
}

/// The models offered in Settings for one provider.
pub fn models_for(provider: Provider) -> impl Iterator<Item = &'static ModelInfo> {
    selectable_models().filter(move |m| m.provider == provider)
}

/// The provider of a model id (Claude for unknown ids).
pub fn provider_of(model: &str) -> Provider {
    model_info(model).map(|m| m.provider).unwrap_or_default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// Input billed at the full price (the part after the cache breakpoint).
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    /// Cache writes split by TTL, when the API reports them.
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
}

impl Usage {
    /// Parse the `usage` object of a Messages API response.
    pub fn from_json(v: &Value) -> Usage {
        let n = |key: &str| v.get(key).and_then(Value::as_u64).unwrap_or(0);
        let cc = v.get("cache_creation");
        let m = |key: &str| {
            cc.and_then(|c| c.get(key))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        Usage {
            input_tokens: n("input_tokens"),
            output_tokens: n("output_tokens"),
            cache_creation_input_tokens: n("cache_creation_input_tokens"),
            cache_read_input_tokens: n("cache_read_input_tokens"),
            cache_write_5m: m("ephemeral_5m_input_tokens"),
            cache_write_1h: m("ephemeral_1h_input_tokens"),
        }
    }

    /// Parse the `usageMetadata` of a Gemini `generateContent` response. Gemini
    /// counts cached tokens inside `promptTokenCount`, and reports thinking
    /// separately from the answer; both bill as output.
    pub fn from_gemini(v: &Value) -> Usage {
        let n = |key: &str| v.get(key).and_then(Value::as_u64).unwrap_or(0);
        let prompt = n("promptTokenCount");
        let cached = n("cachedContentTokenCount").min(prompt);
        Usage {
            input_tokens: prompt - cached,
            output_tokens: n("candidatesTokenCount") + n("thoughtsTokenCount"),
            cache_read_input_tokens: cached,
            ..Default::default()
        }
    }

    /// Whole prompt size: uncached + written + read.
    pub fn prompt_tokens(&self) -> u64 {
        self.input_tokens + self.cache_creation_input_tokens + self.cache_read_input_tokens
    }

    pub fn cache_hit(&self) -> bool {
        self.cache_read_input_tokens > 0
    }

    pub fn add(&mut self, o: &Usage) {
        self.input_tokens += o.input_tokens;
        self.output_tokens += o.output_tokens;
        self.cache_creation_input_tokens += o.cache_creation_input_tokens;
        self.cache_read_input_tokens += o.cache_read_input_tokens;
        self.cache_write_5m += o.cache_write_5m;
        self.cache_write_1h += o.cache_write_1h;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    pub total: f64,
    /// What the same tokens would have cost with no caching at all.
    pub without_cache: f64,
}

impl Cost {
    /// Positive when caching saved money (a first write costs a little extra).
    pub fn saved(&self) -> f64 {
        self.without_cache - self.total
    }
}

pub fn cost(usage: &Usage, model: &str, ttl: CacheTtl) -> Cost {
    let p = model_info(model).unwrap_or(&MODELS[0]);
    const M: f64 = 1_000_000.0;
    let (w5, w1) = if usage.cache_write_5m + usage.cache_write_1h > 0 {
        (usage.cache_write_5m, usage.cache_write_1h)
    } else {
        match ttl {
            CacheTtl::FiveMinutes => (usage.cache_creation_input_tokens, 0),
            CacheTtl::OneHour => (0, usage.cache_creation_input_tokens),
        }
    };
    let total = usage.input_tokens as f64 * p.input / M
        + w5 as f64 * p.input * CacheTtl::FiveMinutes.write_multiplier() / M
        + w1 as f64 * p.input * CacheTtl::OneHour.write_multiplier() / M
        + usage.cache_read_input_tokens as f64 * p.cache_read / M
        + usage.output_tokens as f64 * p.output / M;
    let without_cache =
        usage.prompt_tokens() as f64 * p.input / M + usage.output_tokens as f64 * p.output / M;
    Cost {
        total,
        without_cache,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallRecord {
    pub ts: f64,
    /// The model that produced the reply (differs from the requested one after a fallback).
    pub model: String,
    pub usage: Usage,
    pub cost: f64,
    pub saved: f64,
    pub latency_ms: f64,
    pub fell_back: bool,
}

/// Running totals of API usage.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    pub requests: u32,
    pub cache_hits: u32,
    pub usage: Usage,
    pub cost: f64,
    pub saved: f64,
    pub last: Option<CallRecord>,
}

impl Ledger {
    pub fn add(&mut self, rec: CallRecord) {
        self.requests += 1;
        if rec.usage.cache_hit() {
            self.cache_hits += 1;
        }
        self.usage.add(&rec.usage);
        self.cost += rec.cost;
        self.saved += rec.saved;
        self.last = Some(rec);
    }
}

/// `$0.0042`, `$0.12`, `$3.40`
pub fn format_usd(x: f64) -> String {
    let sign = if x < 0.0 { "-" } else { "" };
    let a = x.abs();
    if a == 0.0 {
        "$0.00".into()
    } else if a < 0.01 {
        format!("{sign}${a:.4}")
    } else if a < 1.0 {
        format!("{sign}${a:.3}")
    } else {
        format!("{sign}${a:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_usage_and_prices_a_cache_hit() {
        let u = Usage::from_json(&json!({
            "input_tokens": 100,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 2000,
            "output_tokens": 500,
            "cache_creation": {"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": 0}
        }));
        assert!(u.cache_hit());
        assert_eq!(u.prompt_tokens(), 2100);
        let c = cost(&u, "claude-opus-5-5", CacheTtl::FiveMinutes);
        // 100*4 + 2000*0.2 + 500*20 = 400 + 400 + 10000 per million
        assert!((c.total - 0.0108).abs() < 1e-12, "{}", c.total);
        // uncached: 2100*4 + 500*20 = 18400 per million
        assert!((c.without_cache - 0.0184).abs() < 1e-12);
        assert!(c.saved() > 0.0);
    }

    #[test]
    fn cache_write_costs_more_than_uncached() {
        let u = Usage {
            input_tokens: 100,
            cache_creation_input_tokens: 2000,
            output_tokens: 0,
            ..Default::default()
        };
        let five = cost(&u, "claude-opus-5-5", CacheTtl::FiveMinutes);
        let hour = cost(&u, "claude-opus-5-5", CacheTtl::OneHour);
        assert!(five.saved() < 0.0);
        assert!(hour.total > five.total);
    }

    #[test]
    fn gemini_usage_and_prices() {
        let u = Usage::from_gemini(&json!({
            "promptTokenCount": 5000,
            "cachedContentTokenCount": 4800,
            "candidatesTokenCount": 300,
            "thoughtsTokenCount": 200,
            "totalTokenCount": 5500
        }));
        assert_eq!(u.input_tokens, 200);
        assert_eq!(u.cache_read_input_tokens, 4800);
        assert_eq!(u.output_tokens, 500);
        assert!(u.cache_hit());
        let c = cost(&u, "gemini-4-hydrogen", CacheTtl::FiveMinutes);
        // 200*1.5 + 4800*0.075 + 500*7.5 = 300 + 360 + 3750 per million
        assert!((c.total - 0.00441).abs() < 1e-12, "{}", c.total);
        // uncached: 5000*1.5 + 500*7.5 = 11250 per million
        assert!((c.without_cache - 0.01125).abs() < 1e-12);
        // No cache fields at all: everything at the full price.
        let miss =
            Usage::from_gemini(&json!({"promptTokenCount": 5000, "candidatesTokenCount": 300}));
        assert_eq!((miss.input_tokens, miss.cache_read_input_tokens), (5000, 0));
        assert!(!miss.cache_hit());
    }

    #[test]
    fn every_provider_has_a_selectable_default() {
        for p in Provider::ALL {
            let m = model_info(p.default_model()).unwrap();
            assert!(m.selectable && m.provider == p);
            assert!(models_for(p).count() >= 2);
            assert_eq!(p.other().other(), p);
        }
        assert_eq!(provider_of("gemini-4-neon"), Provider::Gemini);
        assert_eq!(provider_of("claude-haiku-5-5"), Provider::Claude);
        // Cached reads are always cheaper than fresh input.
        for m in MODELS {
            assert!(m.cache_read < m.input, "{}", m.id);
        }
    }

    #[test]
    fn formats_money() {
        assert_eq!(format_usd(0.0), "$0.00");
        assert_eq!(format_usd(0.00421), "$0.0042");
        assert_eq!(format_usd(0.123), "$0.123");
        assert_eq!(format_usd(3.4), "$3.40");
        assert_eq!(format_usd(-0.002), "-$0.0020");
    }
}
