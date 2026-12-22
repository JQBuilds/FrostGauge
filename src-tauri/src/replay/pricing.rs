//! Equivalent at public text rates on AS_OF. No API calls or historical billing.
//! https://developers.openai.com/api/docs/pricing
//! https://platform.claude.com/docs/en/about-claude/pricing
//! https://api-docs.deepseek.com/quick_start/pricing/
//! https://aistudio.google.com/docs/pricing
//! https://platform.minimax.io/docs/pricing/overview
//! https://platform.kimi.ai/docs/pricing/chat
//! https://docs.z.ai/guides/overview/pricing
//! https://docs.grok.com/developers/pricing
//! https://docs.grok.com/build/agents-window/models-and-pricing
//! https://docs.qwencloud.com/developer-guides/getting-started/pricing
//! https://docs.qwencloud.com/models/qwen4-35b-a3b
//! https://intl.cloud.tencent.com/ind/document/product/1300/78937
use crate::{claude_quota::CacheWrites, token_index::RequestDetail, token_usage::TokenTotals};
use serde::Serialize;
use std::collections::BTreeMap;

pub const AS_OF: &str = "2026-12-17";

// Milli-USD per million tokens. One token times one rate unit is one nano-USD.
// Noncached input, cache hit, output (incl. reasoning), short write, long write.
// Two zero write rates mean writes are billed as ordinary input.
type Rates = [u64; 5];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GapReason {
    Unidentified,
    NoRate,
    FreeRoute,
    Context,
    MissingDetails,
    InputOnly,
    Estimated,
}

struct Tariff {
    rates: Rates,
    peak: Option<Rates>,
    tier: &'static str,
    reference: Option<&'static str>,
}

// The CLI identifies the log format. A compatible client may record another
// vendor's model. Match only known model IDs and explicitly documented versions.
fn tariff(model: &str, prompt: u64, single: bool) -> Result<Tariff, GapReason> {
    let mut tier = "";
    // A reference changes only the rate lookup. Keep the observed model in
    // rankings and subtotals, and disclose the basis separately from aliases.
    let (model, reference) = match model {
        // https://docs.guardrelay.ai/en/kimi-usage-api/
        "kimi-k3-256k" => ("kimi-k3", Some("Kimi K3")),
        // https://www.alibabacloud.com/help/en/model-studio/qwen4-max
        "qwen4-max-preview" => ("qwen4-max", Some("Qwen4-Max")),
        // https://models.opencode.ai/providers/opencode-go/
        "gemini-4-argon-contributor" => ("gemini-4-argon", Some("Gemini 4 Argon")),
        // The expired beta followed Flash pricing. Use today's equivalent.
        "deepseek-v4.1-flash-expires-on-0910" => {
            ("deepseek-v4.1-flash", Some("DeepSeek V4.1 Flash"))
        }
        // Several GLM previews used this ID. Only the shared text rate is known.
        "glm-x-preview" => ("glm-5.4", Some("GLM-5.2–5.4")),
        // https://github.com/anomalyco/models.dev/blob/dev/providers/opencode/models/gpt-5.3-codex-spark.toml
        "gpt-5.3-codex-spark" => (model, Some("OpenCode")),
        // https://docs.avalai.org/en/models/codex-auto-review (AvalAI charges)
        "codex-auto-review" => (model, Some("AvalAI")),
        // https://github.com/anomalyco/models.dev/blob/dev/providers/opencode-go/models/space-bunny.toml
        "space-bunny" => (model, Some("OpenCode Go")),
        // https://code.minimax.io/tools/m3.1-flash
        "minimax-m3.1-flash-preview" => ("minimax-m3.1-flash", Some("MiniMax M3.1 Flash (GA)")),
        // https://compute.info/ai/minimax/
        "minimax-m2.7" | "minimax-m2.7-highspeed" => (model, Some("MiniMax M2.7 · 2026-10")),
        // https://vercel.com/ai-gateway/models/stepfun/step-5-preview
        "step-5-preview" | "step-5" => (model, Some("Vercel AI Gateway")),
        // https://aicraftapi.net/model/sensenova-sensenova-6-8-flash.html
        "sensenova-6.8-flash" => (model, Some("AICraft (≈)")),
        _ => (model, None),
    };
    let rates = match model {
        "gpt-6.3-astra" | "gpt-6.2-astra" => [8000, 400, 40000, 10000, 20000],
        "gpt-6.2-sol" => [2000, 100, 10000, 2500, 5000],
        "gpt-6.1-sol" => [2000, 100, 10000, 2500, 2500],
        "gpt-6.1-terra" => [1000, 50, 5000, 1250, 2500],
        "gpt-6-astra" => [10000, 1000, 50000, 12500, 12500],
        "gpt-6-sol" => [2000, 200, 10000, 2500, 2500],
        "gpt-6-luna" => [100, 10, 500, 125, 250],
        "gpt-5.6-sol" => [5000, 500, 30000, 6250, 6250],
        "gpt-5.6-terra" => [2000, 200, 12000, 2500, 2500],
        "gpt-5.6-luna" => [200, 20, 1200, 250, 250],
        "gpt-5.5" => [5000, 500, 30000, 0, 0],
        "gpt-5.4" => [2500, 250, 15000, 0, 0],
        "gpt-5.4-mini" => [750, 75, 4500, 0, 0],
        "gpt-5.3-codex" | "gpt-5.3-codex-spark" | "gpt-5.2-codex" | "gpt-5.2" => {
            [1750, 175, 14000, 0, 0]
        }
        "gpt-5.1-codex-max" | "gpt-5-codex" => [1250, 125, 10000, 0, 0],
        "codex-auto-review" if !single => return Err(GapReason::MissingDetails),
        "codex-auto-review" if prompt > 272_000 => {
            tier = " (>272k)";
            [2000, 100, 7500, 2500, 2500]
        }
        "codex-auto-review" => [1000, 50, 5000, 1250, 1250],
        "claude-fable-5-2" | "claude-mythos-5-2" => [8000, 200, 40000, 10000, 16000],
        "claude-fable-5-1" | "claude-mythos-5-1" => [10000, 250, 50000, 12500, 20000],
        "claude-fable-5" | "claude-mythos-5" => [10000, 1000, 50000, 12500, 20000],
        "claude-opus-5-5" => [4000, 200, 20000, 5000, 8000],
        "claude-sonnet-5-5" | "claude-sonnet-5" => [2000, 100, 10000, 2500, 4000],
        "claude-haiku-5-5" if prompt > 100_000 => {
            tier = " (>100k)";
            [500, 50, 2500, 625, 1000]
        }
        "claude-haiku-5-5" => [100, 10, 500, 125, 200],
        "claude-opus-5"
        | "claude-opus-4-8"
        | "claude-opus-4-7"
        | "claude-opus-4-6"
        | "claude-opus-4-5"
        | "claude-opus-4-5-20251101" => [5000, 500, 25000, 6250, 10000],
        "claude-sonnet-4-6"
        | "claude-sonnet-4-5"
        | "claude-sonnet-4-5-20250929"
        | "claude-sonnet-4-20250514" => [3000, 300, 15000, 3750, 6000],
        "claude-haiku-4-5" | "claude-haiku-4-5-20251001" => [1000, 100, 5000, 1250, 2000],
        "claude-opus-4-1-20250805" | "claude-opus-4-20250514" => [15000, 1500, 75000, 18750, 30000],
        "deepseek-flash"
        | "deepseek-v4-flash"
        | "deepseek-v4-flash-vision-exp"
        | "deepseek-v4.1-flash"
        | "deepseek-v4.1-flash-1214" => [150, 3, 600, 0, 0],
        "deepseek-v4-pro" | "deepseek-v4-pro-0813" => [660, 22, 1980, 0, 0],
        "gemini-4-carbon" | "gemini-4-argon" => [4000, 200, 20000, 0, 0],
        "gemini-4-neon" => [3000, 150, 15000, 0, 0],
        "gemini-4-hydrogen" => [1500, 75, 7500, 0, 0],
        "gemini-3.8-flash" => [750, 75, 3750, 0, 0],
        "gemini-3.1-pro-preview" | "gemini-3.1-pro-preview-customtools" if prompt > 200_000 => {
            tier = " (>200k)";
            [4000, 400, 18000, 0, 0]
        }
        "gemini-3.1-pro-preview" | "gemini-3.1-pro-preview-customtools" => [2000, 200, 12000, 0, 0],
        "minimax-m4" => [800, 50, 3100, 0, 0],
        "minimax-m4-highspeed" => [1600, 100, 6200, 0, 0],
        "minimax-m3.1-flash" => [150, 15, 600, 0, 0],
        "space-bunny" => [150, 30, 600, 0, 0],
        "minimax-m3" if prompt > 512_000 => {
            tier = " (>512k)";
            [600, 120, 2400, 0, 0]
        }
        "minimax-m3" => [300, 60, 1200, 0, 0],
        "minimax-m2.7" => [300, 60, 1200, 375, 375],
        "minimax-m2.7-highspeed" => [600, 60, 2400, 375, 375],
        "qwen4-max" => [1500, 75, 4500, 1875, 3000],
        "qwen4-35b-a3b" => [60, 3, 360, 75, 120],
        "hy4" | "hy4-preview" => [834, 42, 2501, 0, 0],
        "step-5-preview" | "step-5" => [1000, 100, 2700, 0, 0],
        "sensenova-6.8-flash" => [320, 64, 1281, 0, 0],
        "kimi-k3.1-pro" => [2000, 200, 10000, 2000, 4000],
        "kimi-k3.1-pro-highspeed" => [4000, 200, 20000, 4000, 8000],
        "kimi-k3" => [3000, 300, 15000, 3000, 6000],
        "glm-5.4" | "glm-5.3" | "glm-5.2" => [1400, 260, 4400, 0, 0],
        "glm-5.3-flash" => [150, 30, 500, 0, 0],
        // Build uses its own context thresholds and Fast rates.
        "grok-4.6" | "grok-4.7" | "grok-4.7-build" | "grok-4.7-build-fast"
            if single && prompt > 500_000 =>
        {
            return Err(GapReason::Context)
        }
        "grok-4.6" | "grok-4.7" if prompt >= 200_000 => {
            tier = " (≥200k)";
            [4000, 1000, 12000, 0, 0]
        }
        "grok-4.7-build" | "grok-4.7-build-fast" if prompt > 256_000 => {
            tier = " (>256k)";
            if model == "grok-4.7-build-fast" {
                [6000, 1500, 18000, 0, 0]
            } else {
                [4000, 1000, 12000, 0, 0]
            }
        }
        "grok-4.7-build-fast" | "grok-4.6-build-fast" => [4000, 1000, 12000, 0, 0],
        "grok-4.6" | "grok-4.7" | "grok-4.6-build" | "grok-4.7-build" => [2000, 500, 6000, 0, 0],
        "hungerg-free" | "space-bunny-free" | "cat-jam-free" | "hy4-flash-free" => {
            return Err(GapReason::FreeRoute)
        }
        _ => return Err(GapReason::NoRate),
    };
    if !single && (model.starts_with("gpt-") || !tier.is_empty()) {
        return Err(GapReason::MissingDetails);
    }
    let rates = if model.starts_with("gpt-") && prompt > 272_000 {
        if !model.starts_with("gpt-6")
            && !model.starts_with("gpt-5.6-")
            && !matches!(model, "gpt-5.4" | "gpt-5.5")
        {
            return Err(GapReason::Context);
        }
        tier = " (>272k)";
        let [input, read, output, short, long] = rates;
        [input * 2, read * 2, output * 3 / 2, short * 2, long * 2]
    } else {
        rates
    };
    if prompt > 200_000
        && matches!(
            model,
            "claude-sonnet-4-5" | "claude-sonnet-4-5-20250929" | "claude-sonnet-4-20250514"
        )
    {
        return Err(GapReason::Context);
    }
    let peak = model.starts_with("deepseek-").then(|| rates.map(|v| v * 2));
    Ok(Tariff {
        rates,
        peak,
        tier,
        reference,
    })
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    #[serde(serialize_with = "super::decimal")]
    pub priced_tokens: u64,
    // Subset of priced_tokens. May overlap bounded or recorded-only usage.
    #[serde(serialize_with = "super::decimal")]
    pub reference_tokens: u64,
    #[serde(serialize_with = "super::decimal")]
    pub unmatched_tokens: u64,
    #[serde(serialize_with = "super::decimal")]
    pub bounded_tokens: u64,
    #[serde(serialize_with = "super::decimal")]
    pub recorded_only_tokens: u64,
    #[serde(serialize_with = "super::decimal")]
    pub low_nanos: u128,
    #[serde(serialize_with = "super::decimal")]
    pub high_nanos: u128,
    pub lines: BTreeMap<String, Line>,
    #[serde(skip)]
    pending: BTreeMap<(&'static str, Option<String>, GapReason), u64>,
    gaps: Vec<Gap>,
}

#[derive(Serialize)]
struct Gap {
    source: &'static str,
    model: Option<String>,
    reason: GapReason,
    #[serde(serialize_with = "super::decimal")]
    tokens: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    rates: Rates,
    #[serde(skip_serializing_if = "Option::is_none")]
    reference: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    peak_rates: Option<Rates>,
    // Input, reads, output, short writes, long writes, writes of unknown
    // duration, noncached input that may include an unknown number of writes.
    counts: [u64; 7],
    #[serde(serialize_with = "super::decimal")]
    low_nanos: u128,
    #[serde(serialize_with = "super::decimal")]
    high_nanos: u128,
}

impl Estimate {
    pub fn record(
        &mut self,
        source: &'static str,
        model: Option<&str>,
        t: &TokenTotals,
        detail: RequestDetail,
    ) {
        let result = match (source, model) {
            ("doubaowork", _) => Err(GapReason::InputOnly),
            ("qoder", _) => Err(GapReason::Estimated),
            (_, None) => Err(GapReason::Unidentified),
            (_, Some(id)) => self.price(source, id, t, detail),
        };
        if let Err(reason) = result {
            if matches!(
                reason,
                GapReason::Unidentified | GapReason::NoRate | GapReason::Context
            ) {
                self.unmatched_tokens += t.total_tokens;
            }
            *self
                .pending
                .entry((source, model.map(str::to_owned), reason))
                .or_default() += t.total_tokens;
        }
    }

    pub fn finish(&mut self) {
        self.gaps = std::mem::take(&mut self.pending)
            .into_iter()
            .map(|((source, model, reason), tokens)| Gap {
                source,
                model,
                reason,
                tokens,
            })
            .collect();
        self.gaps.sort_by_key(|g| std::cmp::Reverse(g.tokens));
    }

    fn price(
        &mut self,
        source: &str,
        model: &str,
        t: &TokenTotals,
        detail: RequestDetail,
    ) -> Result<(), GapReason> {
        use GapReason::MissingDetails;
        let prompt = t
            .input_tokens
            .checked_add(t.cached_input_tokens)
            .ok_or(MissingDetails)?;
        let output = t
            .output_tokens
            .checked_add(t.reasoning_tokens)
            .ok_or(MissingDetails)?;
        let Tariff {
            rates,
            peak,
            tier,
            reference,
        } = tariff(model, prompt, t.turns == 1)?;
        // Older Harness turns may have explicit cache hits and no write count
        // or separate total. DeepSeek bills every recorded non-hit at the same
        // price. Price only the recorded buckets, never infer additional tokens.
        let writes = detail.writes();
        let recorded_only = source == "dsh"
            && writes.is_none()
            && model.starts_with("deepseek-")
            && t.turns == 1
            && (detail == RequestDetail::ReadsOnly || t.cached_input_tokens > 0);
        if t.turns == 0
            || prompt.checked_add(output) != Some(t.total_tokens)
            || (matches!(source, "codex" | "trae" | "dsh") && writes.is_none() && !recorded_only)
        {
            return Err(MissingDetails);
        }
        let mut w = writes.unwrap_or_default();
        if w.total > t.input_tokens || w.short.checked_add(w.long).is_none_or(|n| n > w.total) {
            return Err(MissingDetails);
        }
        if rates[3] == 0 {
            // Normalization already folded writes into noncached input.
            w = CacheWrites::default();
        } else if model.starts_with("gpt-") {
            // Anthropic retention labels cannot establish OpenAI's cache TTL.
            w.short = 0;
            w.long = 0;
        }
        let ambiguous = if writes.is_none() && rates[3] > 0 {
            t.input_tokens
        } else {
            0
        };
        let counts = [
            t.input_tokens - w.total - ambiguous,
            t.cached_input_tokens,
            output,
            w.short,
            w.long,
            w.total - w.short - w.long,
            ambiguous,
        ];
        // Cache writes can cost less than ordinary input (M2.7 Highspeed).
        let cost = |prices: Rates, unknown_ttl: u64, unknown_split: u64| {
            prices
                .into_iter()
                .chain([unknown_ttl, unknown_split])
                .zip(counts)
                .map(|(p, n)| u128::from(p) * u128::from(n))
                .sum::<u128>()
        };
        let low = cost(rates, rates[3], rates[0].min(rates[3]));
        let upper = peak.unwrap_or(rates);
        let high = cost(upper, upper[4], upper[0].max(upper[4]));
        let line = self.lines.entry(format!("{model}{tier}")).or_insert(Line {
            rates,
            reference,
            peak_rates: peak,
            counts: [0; 7],
            low_nanos: 0,
            high_nanos: 0,
        });
        for (dst, n) in line.counts.iter_mut().zip(counts) {
            *dst += n;
        }
        line.low_nanos += low;
        line.high_nanos += high;
        self.priced_tokens += t.total_tokens;
        if reference.is_some() {
            self.reference_tokens += t.total_tokens;
        }
        if ambiguous > 0 {
            self.bounded_tokens += t.total_tokens;
        }
        if recorded_only {
            self.recorded_only_tokens += t.total_tokens;
        }
        self.low_nanos += low;
        self.high_nanos += high;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    impl Estimate {
        fn add(&mut self, source: &'static str, model: &str, t: &TokenTotals, writes: CacheWrites) {
            let id = super::super::model_id(source, model);
            self.record(source, id.as_deref(), t, RequestDetail::Writes(writes));
        }
    }

    #[test]
    fn harness_prices_only_documented_ids_with_complete_usage() {
        let mut estimate = Estimate::default();
        let mut request = TokenTotals {
            input_tokens: 200,
            cached_input_tokens: 100,
            output_tokens: 20,
            reasoning_tokens: 30,
            total_tokens: 350,
            turns: 1,
        };
        for id in ["deepseek-v4-flash", "deepseek-v4-flash-vision-exp"] {
            estimate.add("dsh", id, &request, CacheWrites::default());
        }
        estimate.add(
            "dsh",
            "deepseek/deepseek-v4-pro",
            &request,
            CacheWrites::default(),
        );
        let pro = &estimate.lines["deepseek-v4-pro"];
        assert_eq!(pro.counts, [200, 100, 50, 0, 0, 0, 0]);
        assert_eq!(pro.peak_rates, Some([1320, 44, 3960, 0, 0]));
        for id in [
            "deepseek-pro",
            "deepseek-flash-custom",
            "deepseek-v4.1-flash-expires-on-0911",
            "dsh-unknown",
        ] {
            estimate.add("dsh", id, &request, CacheWrites::default());
        }
        request.total_tokens += 10;
        estimate.add("dsh", "deepseek-flash", &request, CacheWrites::default());
        assert_eq!(estimate.priced_tokens, 3 * 350);
        assert_eq!(estimate.unmatched_tokens, 4 * 350);
        assert_eq!(
            estimate.low_nanos,
            2 * (200 * 150 + 100 * 3 + 50 * 600) + 200 * 660 + 100 * 22 + 50 * 1980
        );
        assert_eq!(estimate.high_nanos, estimate.low_nanos * 2);
    }

    #[test]
    fn pricing_uses_normalized_model_ids_across_clients_and_explains_every_gap() {
        assert_eq!(
            super::super::model_id("antigravity", "gemini-4-neon-xhigh").as_deref(),
            Some("gemini-4-neon")
        );
        assert_eq!(
            super::super::model_id("antigravity", "gemini-4-neon-custom").as_deref(),
            Some("gemini-4-neon-custom")
        );
        let mut e = Estimate::default();
        let t = TokenTotals {
            input_tokens: 100,
            cached_input_tokens: 200,
            output_tokens: 50,
            reasoning_tokens: 0,
            total_tokens: 350,
            turns: 1,
        };
        e.add(
            "antigravity",
            "Gemini 4 Neon (XHigh)",
            &t,
            Default::default(),
        );
        e.add("antigravity", "Gemini 4 Neon (Low)", &t, Default::default());
        e.add("codex", "gpt-6.3-astra", &t, Default::default());
        e.add(
            "claude",
            "deepseek-flash",
            &t,
            CacheWrites {
                total: 5,
                ..Default::default()
            },
        );
        e.add("kimi", "k3", &t, Default::default());
        assert_eq!(e.lines["gemini-4-neon"].counts, [200, 400, 100, 0, 0, 0, 0]);
        assert_eq!(
            e.lines["deepseek-flash"].low_nanos,
            100 * 150 + 200 * 3 + 50 * 600
        );
        assert_eq!(e.lines["kimi-k3"].rates[2], 15000);
        assert_eq!(e.lines["gpt-6.3-astra"].rates[1], 400);
        for (source, id) in [
            ("antigravity", "Gemini 4 Neon (unlisted)"),
            ("claude", "models/not/a/model"),
            ("claude", "deepseek-flash-private"),
            ("claude", "deepseek-flash-private"),
            ("doubaowork", "gemini-4-neon"),
            ("qoder", "claude-opus-5-5"),
        ] {
            e.add(source, id, &t, Default::default());
        }
        e.record("codex", Some("gpt-6.1-terra"), &t, RequestDetail::Missing);
        e.finish();
        assert_eq!(e.priced_tokens, 5 * 350);
        assert_eq!(e.gaps.iter().map(|g| g.tokens).sum::<u64>(), 7 * 350);
        assert_eq!(e.gaps[0].tokens, 700);
        assert_eq!(e.gaps[0].reason, GapReason::NoRate);
        assert_eq!(e.gaps.iter().filter(|g| g.model.is_none()).count(), 2);
        assert!(e.gaps.iter().any(|g| g.reason == GapReason::Estimated));
        assert!(e.gaps.iter().any(|g| g.reason == GapReason::InputOnly));
        assert!(e.gaps.iter().any(|g| g.reason == GapReason::MissingDetails));
    }

    #[test]
    fn reference_prices_preserve_ids_and_exclude_free_and_unresolved_routes() {
        let mut e = Estimate::default();
        let t = TokenTotals {
            input_tokens: 10,
            cached_input_tokens: 20,
            output_tokens: 5,
            total_tokens: 35,
            turns: 1,
            ..Default::default()
        };
        for (id, expected) in [
            ("gpt-5.3-codex-spark", 10 * 1750 + 20 * 175 + 5 * 14000),
            (
                "deepseek-v4.1-flash-expires-on-0910",
                10 * 150 + 20 * 3 + 5 * 600,
            ),
            ("kimi-k3-256k", 10 * 3000 + 20 * 300 + 5 * 15000),
            ("qwen4-max-preview", 10 * 1500 + 20 * 75 + 5 * 4500),
            ("glm-x-preview", 10 * 1400 + 20 * 260 + 5 * 4400),
            ("minimax-m3.1-flash-preview", 10 * 150 + 20 * 15 + 5 * 600),
            ("space-bunny", 10 * 150 + 20 * 30 + 5 * 600),
            ("codex-auto-review", 10 * 1000 + 20 * 50 + 5 * 5000),
        ] {
            e.add("claude", id, &t, Default::default());
            assert!(e.lines[id].reference.is_some());
            assert_eq!(e.lines[id].low_nanos, expected);
        }
        e.add(
            "claude",
            "qwen4-max",
            &t,
            CacheWrites {
                total: 5,
                ..Default::default()
            },
        );
        let qwen = &e.lines["qwen4-max"];
        assert!(qwen.reference.is_none());
        assert_eq!(qwen.low_nanos, 5 * 1500 + 5 * 1875 + 20 * 75 + 5 * 4500);
        assert_eq!(qwen.high_nanos - qwen.low_nanos, 5 * (3000 - 1875));
        for id in [
            "space-bunny-free",
            "hy4-flash-free",
            "glm-x-preview-private",
            "minimax-m78",
        ] {
            e.add("claude", id, &t, Default::default());
        }
        e.finish();
        assert_eq!(e.priced_tokens, 9 * 35);
        assert_eq!(e.reference_tokens, 8 * 35);
        assert_eq!(
            e.gaps
                .iter()
                .filter(|g| g.reason == GapReason::FreeRoute)
                .count(),
            2
        );
        assert_eq!(
            e.gaps
                .iter()
                .filter(|g| g.reason == GapReason::NoRate)
                .count(),
            2
        );
        let json = serde_json::to_value(e).unwrap();
        assert_eq!(json["referenceTokens"], "280");
        assert_eq!(
            json["lines"]["gpt-5.3-codex-spark"]["reference"],
            "OpenCode"
        );
        assert!(json["lines"]["qwen4-max"].get("reference").is_none());
    }

    #[test]
    fn grok_build_and_api_use_their_own_long_context_thresholds() {
        for (model, prompt, standard, long) in [
            ("grok-4.6", 199_999, [2000, 500, 6000], [4000, 1000, 12000]),
            ("grok-4.7", 199_999, [2000, 500, 6000], [4000, 1000, 12000]),
            (
                "grok-4.7-build",
                256_000,
                [2000, 500, 6000],
                [4000, 1000, 12000],
            ),
            (
                "grok-4.7-build-fast",
                256_000,
                [4000, 1000, 12000],
                [6000, 1500, 18000],
            ),
        ] {
            assert_eq!(tariff(model, prompt, true).unwrap().rates[..3], standard);
            assert_eq!(tariff(model, prompt + 1, true).unwrap().rates[..3], long);
            assert!(matches!(
                tariff(model, prompt + 1, false),
                Err(GapReason::MissingDetails)
            ));
            assert!(matches!(
                tariff(model, 500_001, true),
                Err(GapReason::Context)
            ));
        }
        assert_eq!(
            tariff("grok-4.6-build", 300_000, true).unwrap().rates[0],
            2000
        );
    }

    #[test]
    fn combined_input_range_also_handles_writes_cheaper_than_input() {
        let mut e = Estimate::default();
        let t = TokenTotals {
            input_tokens: 100,
            total_tokens: 100,
            turns: 4,
            ..Default::default()
        };
        e.record(
            "minimax",
            Some("minimax-m2.7-highspeed"),
            &t,
            RequestDetail::Missing,
        );
        assert_eq!((e.low_nanos, e.high_nanos), (37_500, 60_000));
        assert_eq!(e.priced_tokens, 100);
        assert_eq!(e.bounded_tokens, 100);
        assert_eq!(e.reference_tokens, 100);
    }

    #[test]
    fn historical_ranges_use_only_known_buckets_and_do_not_invent_long_requests() {
        let mut e = Estimate::default();
        let t = TokenTotals {
            input_tokens: 50_000,
            cached_input_tokens: 180_000,
            output_tokens: 1_000,
            reasoning_tokens: 0,
            total_tokens: 231_000,
            turns: 3,
        };
        e.record(
            "claude",
            Some("claude-opus-5-5"),
            &t,
            RequestDetail::Missing,
        );
        e.record(
            "antigravity",
            Some("gemini-3.1-pro-preview"),
            &t,
            RequestDetail::Missing,
        );
        e.record(
            "claude",
            Some("claude-haiku-5-5"),
            &t,
            RequestDetail::Missing,
        );
        assert_eq!(e.bounded_tokens, 231_000);
        assert_eq!(e.priced_tokens, 231_000);
        assert_eq!(e.low_nanos, 50_000 * 4000 + 180_000 * 200 + 1_000 * 20000);
        assert_eq!(e.high_nanos - e.low_nanos, 50_000 * (8000 - 4000));
        assert_eq!(tariff("minimax-m3", 512_000, true).unwrap().rates[0], 300);
        assert_eq!(tariff("minimax-m3", 512_001, true).unwrap().rates[0], 600);
        assert_eq!(
            tariff("claude-haiku-5-5", 100_001, true).unwrap().rates[0],
            500
        );
    }

    #[test]
    fn standard_cost_separates_read_write_and_reasoning_once() {
        let mut e = Estimate::default();
        let t = TokenTotals {
            input_tokens: 1000,
            cached_input_tokens: 2000,
            output_tokens: 200,
            reasoning_tokens: 100,
            total_tokens: 3300,
            turns: 1,
        };
        e.add("codex", "gpt-5.4", &t, CacheWrites::default());
        assert_eq!(
            (e.priced_tokens, e.low_nanos, e.high_nanos),
            (3300, 7_500_000, 7_500_000)
        );
        e.add(
            "claude",
            "claude-sonnet-4-6",
            &t,
            CacheWrites {
                total: 800,
                short: 100,
                long: 200,
            },
        );
        assert_eq!(
            e.low_nanos,
            7_500_000 + 600_000 + 600_000 + 4_500_000 + 600 * 3750 + 200 * 6000
        );
        assert_eq!(e.high_nanos - e.low_nanos, 500 * (6000 - 3750));
        for m in ["gpt-5.4-custom", "codex", "gpt-5.3-codex-spark-custom"] {
            e.add("codex", m, &t, CacheWrites::default());
        }
        e.add(
            "claude",
            "claude-sonnet-4-6",
            &t,
            CacheWrites {
                total: 1001,
                ..Default::default()
            },
        );
        assert_eq!(e.priced_tokens, 6600);
    }
    #[test]
    fn sol_versions_have_distinct_read_write_and_long_context_rates() {
        let request = TokenTotals {
            input_tokens: 2000,
            cached_input_tokens: 8000,
            output_tokens: 500,
            reasoning_tokens: 500,
            total_tokens: 11000,
            turns: 1,
        };
        for (id, expected, long_rates) in [
            ("gpt-6.1-sol", 15_300_000, [4000, 200, 15000, 5000, 5000]),
            (
                "gpt-5.6-sol",
                45_250_000,
                [10000, 1000, 45000, 12500, 12500],
            ),
        ] {
            let mut estimate = Estimate::default();
            estimate.add(
                "codex",
                id,
                &request,
                CacheWrites {
                    total: 1000,
                    ..Default::default()
                },
            );
            assert_eq!(
                (estimate.low_nanos, estimate.high_nanos),
                (expected, expected)
            );
            assert_eq!(estimate.priced_tokens, 11000);
            assert_eq!(tariff(id, 272_001, true).unwrap().rates, long_rates);
        }
    }

    #[test]
    fn long_context_depends_on_the_request_and_not_the_annual_sum() {
        assert_eq!(
            tariff("codex-auto-review", 272_001, true).unwrap().rates,
            [2000, 100, 7500, 2500, 2500]
        );
        assert!(matches!(
            tariff("codex-auto-review", 300_000, false),
            Err(GapReason::MissingDetails)
        ));
        assert_eq!(
            tariff("gpt-6.2-sol", 272000, true).unwrap().rates,
            [2000, 100, 10000, 2500, 5000]
        );
        assert_eq!(
            tariff("gpt-6.2-sol", 272001, true).unwrap().rates,
            [4000, 200, 15000, 5000, 10000]
        );
    }
}
