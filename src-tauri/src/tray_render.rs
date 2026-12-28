#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::collections::BTreeMap;

use crate::pty_quota::{AccountBalance, QuotaGroup, QuotaSnapshot, Wallet};
use crate::storage::{
    self, AppSettings, PROVIDER_ANTIGRAVITY, PROVIDER_CLAUDE, PROVIDER_CODEX, PROVIDER_DSH,
    PROVIDER_GROK, PROVIDER_KIMI, PROVIDER_MINIMAX, PROVIDER_OPENCODE, PROVIDER_QODER,
    QUOTA_TRAY_PROVIDERS, TRAY_METRIC_LOWEST, TRAY_METRIC_SESSION,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayQuotaItem {
    pub provider: &'static str,
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayTokensItem {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayRenderPlan {
    pub quota_items: Vec<TrayQuotaItem>,
    pub tokens: Option<TrayTokensItem>,
}

impl TrayRenderPlan {
    pub fn is_icon_only(&self) -> bool {
        self.quota_items.is_empty() && self.tokens.is_none()
    }
}

fn is_provider_hidden(settings: &AppSettings, provider: &str) -> bool {
    settings.hidden_providers.iter().any(|h| h == provider)
}

/// Resolve which quota providers should appear in the menu bar strip.
/// - When `show_tray_title == false`: returns empty (quota strip off).
/// - When `tray_quota_providers` is non-empty: returns those pinned providers in canonical order.
/// - When `tray_quota_providers` is empty: follows `active_provider` (if it supports percentage quotas).
pub fn resolve_tray_quota_providers(settings: &AppSettings) -> Vec<&'static str> {
    if !settings.show_tray_title {
        return Vec::new();
    }
    if !settings.tray_quota_providers.is_empty() {
        let mut pinned = Vec::new();
        for raw in &settings.tray_quota_providers {
            let norm = storage::normalize_provider(raw);
            if QUOTA_TRAY_PROVIDERS.contains(&norm)
                && !is_provider_hidden(settings, norm)
                && !pinned.contains(&norm)
            {
                pinned.push(norm);
            }
        }
        pinned.sort_by_key(|p| {
            QUOTA_TRAY_PROVIDERS
                .iter()
                .position(|&q| q == *p)
                .unwrap_or(QUOTA_TRAY_PROVIDERS.len())
        });
        return pinned;
    }

    let active = storage::normalize_provider(&settings.active_provider);
    if QUOTA_TRAY_PROVIDERS.contains(&active) && !is_provider_hidden(settings, active) {
        vec![active]
    } else {
        Vec::new()
    }
}

fn select_primary_group<'a>(provider: &str, groups: &'a [QuotaGroup]) -> Option<&'a QuotaGroup> {
    if groups.is_empty() {
        return None;
    }
    match provider {
        PROVIDER_ANTIGRAVITY => groups
            .iter()
            .find(|g| g.name.to_ascii_uppercase().contains("GEMINI"))
            .or_else(|| groups.first()),
        PROVIDER_CODEX => groups
            .iter()
            .find(|g| g.name.to_ascii_uppercase().contains("CODEX"))
            .or_else(|| groups.first()),
        PROVIDER_CLAUDE => groups
            .iter()
            .find(|g| {
                let u = g.name.to_ascii_uppercase();
                u.contains("ALL MODELS") || u == "CLAUDE MODELS" || u == "CLAUDE"
            })
            .or_else(|| {
                groups
                    .iter()
                    .find(|g| g.name.to_ascii_uppercase().contains("CLAUDE"))
            })
            .or_else(|| groups.first()),
        PROVIDER_GROK => groups
            .iter()
            .find(|g| g.name.to_ascii_uppercase().contains("GROK"))
            .or_else(|| groups.first()),
        PROVIDER_KIMI => groups
            .iter()
            .find(|g| g.name.to_ascii_uppercase().contains("KIMI"))
            .or_else(|| groups.first()),
        PROVIDER_MINIMAX => groups
            .iter()
            .find(|g| g.name.to_ascii_uppercase().contains("GENERAL"))
            .or_else(|| groups.first()),
        PROVIDER_QODER => groups
            .iter()
            .find(|g| {
                let u = g.name.to_ascii_uppercase();
                u.contains("QODER") || u.contains("PLAN")
            })
            .or_else(|| groups.first()),
        PROVIDER_OPENCODE => groups
            .iter()
            .find(|g| g.name.to_ascii_uppercase().contains("OPENCODE"))
            .or_else(|| groups.first()),
        _ => groups.first(),
    }
}

fn weekly_window_label(status_text: &str) -> &'static str {
    let lower = status_text.to_ascii_lowercase();
    if lower.contains("month") || lower.contains("30d") {
        "Monthly"
    } else {
        "Weekly"
    }
}

/// Choose `(label, pct)` for a single provider snapshot according to `tray_quota_metric`.
pub fn select_quota_metric_for_snapshot(
    provider: &str,
    snapshot: &QuotaSnapshot,
    metric: &str,
) -> Option<(&'static str, i64)> {
    let group = select_primary_group(provider, &snapshot.groups)
        .filter(|g| g.weekly.is_some() || g.five_hour.is_some())
        .or_else(|| {
            snapshot
                .groups
                .iter()
                .find(|g| g.weekly.is_some() || g.five_hour.is_some())
        })?;

    let w7 = group.weekly.as_ref();
    let w5 = group.five_hour.as_ref();
    let norm_metric = storage::normalize_tray_quota_metric(metric);

    let chosen = match norm_metric {
        TRAY_METRIC_SESSION => w5
            .map(|w| ("Session", w.remaining_percent))
            .or_else(|| w7.map(|w| (weekly_window_label(&w.status_text), w.remaining_percent))),
        TRAY_METRIC_LOWEST => match (w5, w7) {
            (Some(s), Some(w)) => {
                if s.remaining_percent < w.remaining_percent {
                    Some(("Session", s.remaining_percent))
                } else {
                    Some((weekly_window_label(&w.status_text), w.remaining_percent))
                }
            }
            (Some(s), None) => Some(("Session", s.remaining_percent)),
            (None, Some(w)) => Some((weekly_window_label(&w.status_text), w.remaining_percent)),
            (None, None) => None,
        },
        _ => w7
            .map(|w| (weekly_window_label(&w.status_text), w.remaining_percent))
            .or_else(|| w5.map(|w| ("Session", w.remaining_percent))),
    };

    chosen.map(|(label, pct)| (label, pct.clamp(0.0, 100.0).round() as i64))
}

// Exact base-10 arithmetic for DeepSeek Harness wallet totals (1:1 parity with `ui/wallets.js`).
// Never converts through binary floats so rounding/truncation cannot drift.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExactDecimal {
    neg: bool,
    digits: Vec<u8>, // decimal digits without leading zeros (empty == 0)
    exp: i32,        // value = (-1)^neg * int(digits) * 10^exp
}

impl ExactDecimal {
    fn zero() -> Self {
        Self {
            neg: false,
            digits: Vec::new(),
            exp: 0,
        }
    }

    fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.is_empty() || s.len() > 80 {
            return None;
        }
        let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
            (true, r)
        } else if let Some(r) = s.strip_prefix('+') {
            (false, r)
        } else {
            (false, s)
        };
        let (mantissa, exp_part) = match rest.find(['e', 'E']) {
            Some(i) => (&rest[..i], Some(&rest[i + 1..])),
            None => (rest, None),
        };
        let explicit_exp: i32 = match exp_part {
            Some(e) => {
                if e.is_empty() {
                    return None;
                }
                e.parse().ok()?
            }
            None => 0,
        };
        if explicit_exp.abs() > 400 {
            return None;
        }
        let (whole, frac) = match mantissa.split_once('.') {
            Some((w, f)) => (w, f),
            None => (mantissa, ""),
        };
        if (whole.is_empty() && frac.is_empty())
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || !frac.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let mut digits: Vec<u8> = whole
            .bytes()
            .chain(frac.bytes())
            .map(|b| b - b'0')
            .collect();
        while digits.first() == Some(&0) {
            digits.remove(0);
        }
        if digits.is_empty() {
            return Some(Self::zero());
        }
        let exp = explicit_exp.checked_sub(frac.len() as i32)?;
        Some(Self { neg, digits, exp })
    }

    fn cmp_abs(a: &[u8], a_exp: i32, b: &[u8], b_exp: i32) -> std::cmp::Ordering {
        match (a.is_empty(), b.is_empty()) {
            (true, true) => return std::cmp::Ordering::Equal,
            (true, false) => return std::cmp::Ordering::Less,
            (false, true) => return std::cmp::Ordering::Greater,
            (false, false) => {}
        }
        let a_top = a_exp + a.len() as i32;
        let b_top = b_exp + b.len() as i32;
        if a_top != b_top {
            return a_top.cmp(&b_top);
        }
        let min_exp = a_exp.min(b_exp);
        let max_len = a.len().max(b.len()) + (a_exp - min_exp).unsigned_abs() as usize + 1;
        for pos in 0..max_len {
            let da = a.get(pos).copied().unwrap_or(0);
            let db = b.get(pos).copied().unwrap_or(0);
            if da != db {
                return da.cmp(&db);
            }
        }
        std::cmp::Ordering::Equal
    }

    fn align(a: &[u8], a_exp: i32, b: &[u8], b_exp: i32) -> (Vec<u8>, Vec<u8>, i32) {
        let min_exp = a_exp.min(b_exp);
        let mut av = a.to_vec();
        let mut bv = b.to_vec();
        av.resize(av.len() + (a_exp - min_exp) as usize, 0);
        bv.resize(bv.len() + (b_exp - min_exp) as usize, 0);
        let width = av.len().max(bv.len());
        let mut ap = vec![0u8; width - av.len()];
        ap.extend(av);
        let mut bp = vec![0u8; width - bv.len()];
        bp.extend(bv);
        (ap, bp, min_exp)
    }

    fn add_mag(a: &[u8], a_exp: i32, b: &[u8], b_exp: i32) -> (Vec<u8>, i32) {
        let (ap, bp, exp) = Self::align(a, a_exp, b, b_exp);
        let mut out = vec![0u8; ap.len()];
        let mut carry = 0u8;
        for i in (0..ap.len()).rev() {
            let sum = ap[i] + bp[i] + carry;
            out[i] = sum % 10;
            carry = sum / 10;
        }
        if carry > 0 {
            out.insert(0, carry);
        }
        while out.first() == Some(&0) {
            out.remove(0);
        }
        (out, exp)
    }

    fn sub_mag(big: &[u8], big_exp: i32, small: &[u8], small_exp: i32) -> (Vec<u8>, i32) {
        let (ap, bp, exp) = Self::align(big, big_exp, small, small_exp);
        let mut out = vec![0u8; ap.len()];
        let mut borrow = 0i8;
        for i in (0..ap.len()).rev() {
            let mut diff = ap[i] as i8 - bp[i] as i8 - borrow;
            if diff < 0 {
                diff += 10;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out[i] = diff as u8;
        }
        while out.first() == Some(&0) {
            out.remove(0);
        }
        (out, exp)
    }

    fn add(self, other: Self) -> Self {
        if self.digits.is_empty() {
            return other;
        }
        if other.digits.is_empty() {
            return self;
        }
        if self.neg == other.neg {
            let (digits, exp) = Self::add_mag(&self.digits, self.exp, &other.digits, other.exp);
            Self {
                neg: self.neg,
                digits,
                exp,
            }
        } else {
            match Self::cmp_abs(&self.digits, self.exp, &other.digits, other.exp) {
                std::cmp::Ordering::Equal => Self::zero(),
                std::cmp::Ordering::Greater => {
                    let (digits, exp) =
                        Self::sub_mag(&self.digits, self.exp, &other.digits, other.exp);
                    Self {
                        neg: self.neg,
                        digits,
                        exp,
                    }
                }
                std::cmp::Ordering::Less => {
                    let (digits, exp) =
                        Self::sub_mag(&other.digits, other.exp, &self.digits, self.exp);
                    Self {
                        neg: other.neg,
                        digits,
                        exp,
                    }
                }
            }
        }
    }

    fn format_currency(&self, currency: &str) -> String {
        let symbol = if currency == "CNY" { "¥" } else { "$" };
        if self.digits.is_empty() {
            return format!("{symbol}0.00");
        }
        // Shift to cents (exponent -2): value_in_cents = digits * 10^(exp + 2)
        let shift = self.exp + 2;
        let top_cent_pos = shift + self.digits.len() as i32;
        if top_cent_pos <= 0 {
            return if self.neg {
                format!("-{symbol}0.01")
            } else {
                format!("<{symbol}0.01")
            };
        }
        if top_cent_pos > 400 {
            return "—".to_string();
        }
        let cut = top_cent_pos as usize;
        let mut cents = Vec::with_capacity(cut + 1);
        for i in 0..cut {
            cents.push(self.digits.get(i).copied().unwrap_or(0));
        }
        // Positive amounts truncate; debts round half up (matching ui/wallets.js).
        if self.neg && self.digits.get(cut).copied().unwrap_or(0) >= 5 {
            let mut carry = 1u8;
            for d in cents.iter_mut().rev() {
                let s = *d + carry;
                *d = s % 10;
                carry = s / 10;
                if carry == 0 {
                    break;
                }
            }
            if carry > 0 {
                cents.insert(0, carry);
            }
        }
        while cents.len() < 3 {
            cents.insert(0, 0);
        }
        let split = cents.len() - 2;
        let mut int_part = String::new();
        for (idx, d) in cents[..split].iter().enumerate() {
            if idx > 0 && (split - idx) % 3 == 0 {
                int_part.push(',');
            }
            int_part.push((b'0' + *d) as char);
        }
        let frac0 = (b'0' + cents[split]) as char;
        let frac1 = (b'0' + cents[split + 1]) as char;
        let sign = if self.neg { "-" } else { "" };
        format!("{sign}{symbol}{int_part}.{frac0}{frac1}")
    }
}

/// Sum DeepSeek Harness `recharge + bonus` wallets separately per currency (`CNY`, then `USD`).
/// Returns `None` when no valid wallet entries exist so the UI never displays a fake zero.
pub fn format_balance_total_for_tray(balance: &AccountBalance) -> Option<String> {
    let mut totals: BTreeMap<&'static str, ExactDecimal> = BTreeMap::new();
    let add_wallet = |w: &Wallet, totals: &mut BTreeMap<&'static str, ExactDecimal>| {
        let currency = match w.currency.as_str() {
            "CNY" => "CNY",
            "USD" => "USD",
            _ => return,
        };
        let Some(val) = ExactDecimal::parse(&w.balance) else {
            return;
        };
        let entry = totals.entry(currency).or_insert_with(ExactDecimal::zero);
        let prev = std::mem::replace(entry, ExactDecimal::zero());
        *entry = prev.add(val);
    };
    for w in balance.recharge.iter().chain(balance.bonus.iter()) {
        add_wallet(w, &mut totals);
    }
    if totals.is_empty() {
        return None;
    }
    let mut parts = Vec::with_capacity(totals.len());
    for cur in ["CNY", "USD"] {
        if let Some(total) = totals.get(cur) {
            parts.push(total.format_currency(cur));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

fn placeholder_metric_label(metric: &str) -> &'static str {
    match storage::normalize_tray_quota_metric(metric) {
        TRAY_METRIC_SESSION => "Session",
        TRAY_METRIC_LOWEST => "Quota",
        _ => "Weekly",
    }
}

pub fn build_tray_render_plan(
    settings: &AppSettings,
    snapshots: &BTreeMap<String, Option<QuotaSnapshot>>,
    refreshing: &BTreeMap<String, bool>,
    formatted_today_tokens: Option<String>,
) -> TrayRenderPlan {
    let providers = resolve_tray_quota_providers(settings);
    let is_pinned_mode = !settings.tray_quota_providers.is_empty();
    let metric = storage::normalize_tray_quota_metric(&settings.tray_quota_metric);

    let mut quota_items = Vec::new();
    for provider in providers {
        let is_refreshing = refreshing.get(provider).copied().unwrap_or(false);
        let snap = snapshots.get(provider).and_then(|s| s.as_ref());

        // DeepSeek Harness uses a single-line currency balance (icon + amount, no label/%).
        if provider == PROVIDER_DSH {
            // Keep showing the last known balance while a refresh is in flight so the menu
            // bar does not flicker to "…" on every auto/manual refresh. Only an initial
            // refresh with no balance yet falls back to the ellipsis placeholder.
            if let Some(formatted) = snap
                .and_then(|s| s.balance.as_ref())
                .and_then(format_balance_total_for_tray)
            {
                quota_items.push(TrayQuotaItem {
                    provider,
                    label: String::new(),
                    value: formatted,
                });
                continue;
            }
            if is_refreshing {
                quota_items.push(TrayQuotaItem {
                    provider,
                    label: String::new(),
                    value: "…".to_string(),
                });
                continue;
            }
            if is_pinned_mode {
                quota_items.push(TrayQuotaItem {
                    provider,
                    label: String::new(),
                    value: "—".to_string(),
                });
            }
            continue;
        }

        // Keep showing the last known percentage while a refresh is in flight so the menu
        // bar does not flicker to "…" on every auto/manual refresh.
        if let Some(s) = snap {
            if let Some((label, pct)) = select_quota_metric_for_snapshot(provider, s, metric) {
                quota_items.push(TrayQuotaItem {
                    provider,
                    label: label.to_string(),
                    value: format!("{pct}%"),
                });
                continue;
            }
        }

        if is_refreshing {
            quota_items.push(TrayQuotaItem {
                provider,
                label: placeholder_metric_label(metric).to_string(),
                value: "…".to_string(),
            });
            continue;
        }

        // In explicit pinned mode, keep the slot visible with an em-dash placeholder so the
        // menu bar strip does not silently drop a user-pinned provider. In follow-active mode,
        // fall back cleanly to the plain VibeBar icon when the active CLI has no quota data yet.
        if is_pinned_mode {
            quota_items.push(TrayQuotaItem {
                provider,
                label: placeholder_metric_label(metric).to_string(),
                value: "—".to_string(),
            });
        }
    }

    let tokens = if settings.show_tray_tokens {
        formatted_today_tokens.map(|value| TrayTokensItem {
            label: "Tokens".to_string(),
            value,
        })
    } else {
        None
    };

    TrayRenderPlan {
        quota_items,
        tokens,
    }
}

#[cfg(target_os = "macos")]
mod macos_render {
    use super::*;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::AllocAnyThread;
    use objc2_app_kit::{
        NSAttributedStringNSStringDrawing, NSBezierPath, NSBitmapImageRep, NSColor,
        NSCompositingOperation, NSDeviceRGBColorSpace, NSFont, NSFontAttributeName,
        NSFontWeightSemibold, NSForegroundColorAttributeName,
        NSGraphicsContext, NSImage, NSImageInterpolation,
    };
    use objc2_foundation::{
        NSAttributedString, NSAttributedStringKey, NSData, NSDictionary, NSPoint, NSRect, NSSize,
        NSString,
    };

    const BAR_HEIGHT_PT: f64 = 22.0;
    const SCALE: usize = 2;
    const ICON_SIZE_PT: f64 = 15.0;
    // The DeepSeek whale glyph is wide and low (it fills ~72% of its square canvas height
    // versus ~90% for other provider icons), so draw it slightly larger to match their
    // visual weight in the menu bar.
    const DSH_ICON_SIZE_PT: f64 = 18.5;
    const OUTER_PAD_PT: f64 = 2.0;
    const ICON_TEXT_GAP_PT: f64 = 4.0;
    const ITEM_GAP_PT: f64 = 10.0;
    const DIVIDER_GAP_PT: f64 = 7.0;
    const DIVIDER_WIDTH_PT: f64 = 1.0;
    const DIVIDER_HEIGHT_PT: f64 = 14.0;
    const MAX_WIDTH_PT: f64 = 640.0;

    const LABEL_FONT_SIZE: f64 = 8.0;
    const VALUE_FONT_SIZE: f64 = 11.0;
    const SINGLE_VALUE_FONT_SIZE: f64 = 12.5;
    const SINGLE_ICON_TEXT_GAP_PT: f64 = 3.5;
    const LABEL_ALPHA: f64 = 0.72;
    const VALUE_ALPHA: f64 = 1.0;
    const DIVIDER_ALPHA: f64 = 0.3;
    /// Reserved value slot for percentage metrics so item widths stay stable when the
    /// remaining percentage crosses a digit boundary (9% <-> 10% <-> 100%).
    const PERCENT_SLOT_TEXT: &str = "100%";

    const ICON_FROSTGAUGE: &[u8] = include_bytes!("../icons/tray-icon.png");
    const ICON_ANTIGRAVITY: &[u8] = include_bytes!("../icons/tray-antigravity.png");
    const ICON_CODEX: &[u8] = include_bytes!("../icons/tray-codex.png");
    const ICON_CLAUDE: &[u8] = include_bytes!("../icons/tray-claude.png");
    const ICON_GROK: &[u8] = include_bytes!("../icons/tray-grok.png");
    const ICON_KIMI: &[u8] = include_bytes!("../icons/tray-kimi.png");
    const ICON_MINIMAX: &[u8] = include_bytes!("../icons/tray-minimax.png");
    const ICON_QODER: &[u8] = include_bytes!("../icons/tray-qoder.png");
    const ICON_OPENCODE: &[u8] = include_bytes!("../icons/tray-opencode.png");
    const ICON_DSH: &[u8] = include_bytes!("../icons/tray-dsh.png");

    fn provider_icon_bytes(provider: &str) -> &'static [u8] {
        match provider {
            PROVIDER_ANTIGRAVITY => ICON_ANTIGRAVITY,
            PROVIDER_CODEX => ICON_CODEX,
            PROVIDER_CLAUDE => ICON_CLAUDE,
            PROVIDER_GROK => ICON_GROK,
            PROVIDER_KIMI => ICON_KIMI,
            PROVIDER_MINIMAX => ICON_MINIMAX,
            PROVIDER_QODER => ICON_QODER,
            PROVIDER_OPENCODE => ICON_OPENCODE,
            PROVIDER_DSH => ICON_DSH,
            _ => ICON_FROSTGAUGE,
        }
    }

    /// Per-provider optical icon size. Dense glyphs (Codex, Qoder) are drawn slightly smaller
    /// while thin or narrow glyphs (Grok, Kimi, OpenCode) are drawn slightly larger so every
    /// provider icon carries the same visual weight in the menu bar.
    pub(super) fn provider_icon_size_pt(provider: &str) -> f64 {
        match provider {
            PROVIDER_DSH => DSH_ICON_SIZE_PT,
            PROVIDER_CODEX => 14.0,
            PROVIDER_QODER => 13.8,
            PROVIDER_ANTIGRAVITY => 15.5,
            PROVIDER_GROK => 16.0,
            PROVIDER_KIMI => 16.0,
            PROVIDER_MINIMAX => 15.5,
            PROVIDER_OPENCODE => 16.0,
            _ => ICON_SIZE_PT,
        }
    }

    /// Horizontal optical offset (pt) for glyphs whose artwork sits off-centre inside the
    /// square template canvas (Kimi's "K" leans right).
    pub(super) fn provider_icon_x_offset_pt(provider: &str) -> f64 {
        match provider {
            PROVIDER_KIMI => -1.0,
            _ => 0.0,
        }
    }

    fn make_attributed(
        text: &str,
        font: &NSFont,
        color: &NSColor,
    ) -> Retained<NSAttributedString> {
        let ns_str = NSString::from_str(text);
        let keys: [&NSAttributedStringKey; 2] = unsafe {
            [
                NSFontAttributeName,
                NSForegroundColorAttributeName,
            ]
        };
        let font_obj: &AnyObject = font.as_ref();
        let color_obj: &AnyObject = color.as_ref();
        let values: [&AnyObject; 2] = [font_obj, color_obj];
        let attrs: Retained<NSDictionary<NSAttributedStringKey, AnyObject>> =
            NSDictionary::from_slices(&keys, &values);
        unsafe {
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &ns_str,
                Some(&attrs),
            )
        }
    }

    fn load_nsimage(bytes: &[u8]) -> Option<Retained<NSImage>> {
        let data = NSData::with_bytes(bytes);
        NSImage::initWithData(NSImage::alloc(), &data)
    }

    /// Render a `TrayRenderPlan` into a 2x Retina template RGBA buffer `(rgba, width_px, height_px)`.
    /// Every pixel uses pure black RGB `(0, 0, 0, alpha)` so macOS `NSImage.isTemplate = true`
    /// adapts cleanly to both Light and Dark menu bars with native translucency hierarchy.
    pub fn render_macos_tray_rgba(plan: &TrayRenderPlan) -> Option<(Vec<u8>, u32, u32)> {
        if plan.is_icon_only() {
            return None;
        }

        let label_font =
            unsafe { NSFont::systemFontOfSize_weight(LABEL_FONT_SIZE, NSFontWeightSemibold) };
        let value_font = unsafe {
            NSFont::monospacedDigitSystemFontOfSize_weight(VALUE_FONT_SIZE, NSFontWeightSemibold)
        };
        let single_value_font = unsafe {
            NSFont::monospacedDigitSystemFontOfSize_weight(
                SINGLE_VALUE_FONT_SIZE,
                NSFontWeightSemibold,
            )
        };
        let label_color = NSColor::colorWithCalibratedWhite_alpha(0.0, LABEL_ALPHA);
        let value_color = NSColor::colorWithCalibratedWhite_alpha(0.0, VALUE_ALPHA);
        let divider_color = NSColor::colorWithCalibratedWhite_alpha(0.0, DIVIDER_ALPHA);
        let pct_slot_width = make_attributed(PERCENT_SLOT_TEXT, &value_font, &value_color)
            .size()
            .width;

        struct MeasuredItem {
            icon_bytes: &'static [u8],
            icon_size_pt: f64,
            icon_x_offset_pt: f64,
            label_attr: Option<Retained<NSAttributedString>>,
            label_dx: f64,
            value_attr: Retained<NSAttributedString>,
            value_dx: f64,
            text_width: f64,
            value_height: f64,
            gap_pt: f64,
        }

        let mut measured_quota: Vec<MeasuredItem> = Vec::with_capacity(plan.quota_items.len());
        for item in &plan.quota_items {
            let icon_size_pt = provider_icon_size_pt(item.provider);
            let icon_x_offset_pt = provider_icon_x_offset_pt(item.provider);
            if item.label.is_empty() {
                // Single-line compact style (e.g. DeepSeek whale + `¥12.34`) matching macOS menu bar.
                let value_attr = make_attributed(&item.value, &single_value_font, &value_color);
                let sz = value_attr.size();
                measured_quota.push(MeasuredItem {
                    icon_bytes: provider_icon_bytes(item.provider),
                    icon_size_pt,
                    icon_x_offset_pt,
                    label_attr: None,
                    label_dx: 0.0,
                    value_attr,
                    value_dx: 0.0,
                    text_width: sz.width.ceil(),
                    value_height: sz.height,
                    gap_pt: SINGLE_ICON_TEXT_GAP_PT,
                });
            } else {
                let label_attr = make_attributed(&item.label, &label_font, &label_color);
                let value_attr = make_attributed(&item.value, &value_font, &value_color);
                let lw = label_attr.size().width;
                let vw = value_attr.size().width;
                let is_percent = item.value.trim_end().ends_with('%');
                let raw_slot = if is_percent {
                    lw.max(vw).max(pct_slot_width)
                } else {
                    lw.max(vw)
                };
                let slot_w = raw_slot.ceil();
                measured_quota.push(MeasuredItem {
                    icon_bytes: provider_icon_bytes(item.provider),
                    icon_size_pt,
                    icon_x_offset_pt,
                    label_attr: Some(label_attr),
                    label_dx: ((slot_w - lw) / 2.0).max(0.0),
                    value_attr,
                    value_dx: ((slot_w - vw) / 2.0).max(0.0),
                    text_width: slot_w,
                    value_height: 0.0,
                    gap_pt: ICON_TEXT_GAP_PT,
                });
            }
        }

        let measured_tokens = plan.tokens.as_ref().map(|tok| {
            let label_attr = make_attributed(&tok.label, &label_font, &label_color);
            let value_attr = make_attributed(&tok.value, &value_font, &value_color);
            let lw = label_attr.size().width;
            let vw = value_attr.size().width;
            let slot_w = lw.max(vw).ceil();
            let label_dx = ((slot_w - lw) / 2.0).max(0.0);
            let value_dx = ((slot_w - vw) / 2.0).max(0.0);
            (label_attr, label_dx, value_attr, value_dx, slot_w)
        });

        let mut total_width_pt = OUTER_PAD_PT * 2.0;
        for (idx, item) in measured_quota.iter().enumerate() {
            if idx > 0 {
                total_width_pt += ITEM_GAP_PT;
            }
            total_width_pt += item.icon_size_pt + item.icon_x_offset_pt + item.gap_pt + item.text_width;
        }
        if let Some((_, _, _, _, tok_w)) = &measured_tokens {
            if measured_quota.is_empty() {
                // Tokens-only mode: FrostGauge icon + stacked Tokens / value
                total_width_pt += ICON_SIZE_PT + ICON_TEXT_GAP_PT + tok_w;
            } else {
                total_width_pt += DIVIDER_GAP_PT * 2.0 + DIVIDER_WIDTH_PT + tok_w;
            }
        }

        let width_pt = total_width_pt.ceil().clamp(BAR_HEIGHT_PT, MAX_WIDTH_PT);
        let width_px = (width_pt as usize) * SCALE;
        let height_px = (BAR_HEIGHT_PT as usize) * SCALE;
        let bytes_per_row = width_px * 4;

        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                width_px as isize,
                height_px as isize,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                bytes_per_row as isize,
                32,
            )
        }?;
        rep.setSize(NSSize::new(width_pt, BAR_HEIGHT_PT));

        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ctx));
        ctx.setImageInterpolation(NSImageInterpolation::High);

        let mut cursor_x = OUTER_PAD_PT;
        let icon_y = (BAR_HEIGHT_PT - ICON_SIZE_PT) / 2.0;
        let label_y = 11.8;
        let value_y = 0.3;

        for (idx, item) in measured_quota.iter().enumerate() {
            if idx > 0 {
                cursor_x += ITEM_GAP_PT;
            }
            let item_icon_y = (BAR_HEIGHT_PT - item.icon_size_pt) / 2.0;
            if let Some(icon_img) = load_nsimage(item.icon_bytes) {
                icon_img.drawInRect_fromRect_operation_fraction(
                    NSRect::new(
                        NSPoint::new(cursor_x + item.icon_x_offset_pt, item_icon_y),
                        NSSize::new(item.icon_size_pt, item.icon_size_pt),
                    ),
                    NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)),
                    NSCompositingOperation::SourceOver,
                    1.0,
                );
            }
            cursor_x += item.icon_size_pt + item.icon_x_offset_pt + item.gap_pt;
            if let Some(label_attr) = &item.label_attr {
                label_attr.drawAtPoint(NSPoint::new(cursor_x + item.label_dx, label_y));
                item.value_attr
                    .drawAtPoint(NSPoint::new(cursor_x + item.value_dx, value_y));
            } else {
                let centered_y = ((BAR_HEIGHT_PT - item.value_height) / 2.0 + 0.4).max(0.0);
                item.value_attr
                    .drawAtPoint(NSPoint::new(cursor_x, centered_y));
            }
            cursor_x += item.text_width;
        }

        if let Some((label_attr, label_dx, value_attr, value_dx, _tok_w)) = measured_tokens {
            if measured_quota.is_empty() {
                if let Some(icon_img) = load_nsimage(ICON_FROSTGAUGE) {
                    icon_img.drawInRect_fromRect_operation_fraction(
                        NSRect::new(
                            NSPoint::new(cursor_x, icon_y),
                            NSSize::new(ICON_SIZE_PT, ICON_SIZE_PT),
                        ),
                        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)),
                        NSCompositingOperation::SourceOver,
                        1.0,
                    );
                }
                cursor_x += ICON_SIZE_PT + ICON_TEXT_GAP_PT;
            } else {
                cursor_x += DIVIDER_GAP_PT;
                divider_color.setFill();
                NSBezierPath::fillRect(NSRect::new(
                    NSPoint::new(cursor_x, (BAR_HEIGHT_PT - DIVIDER_HEIGHT_PT) / 2.0),
                    NSSize::new(DIVIDER_WIDTH_PT, DIVIDER_HEIGHT_PT),
                ));
                cursor_x += DIVIDER_WIDTH_PT + DIVIDER_GAP_PT;
            }
            label_attr.drawAtPoint(NSPoint::new(cursor_x + label_dx, label_y));
            value_attr.drawAtPoint(NSPoint::new(cursor_x + value_dx, value_y));
        }

        ctx.flushGraphics();
        NSGraphicsContext::restoreGraphicsState_class();

        let data_ptr = rep.bitmapData();
        if data_ptr.is_null() {
            return None;
        }
        let stride = rep.bytesPerRow() as usize;
        let mut rgba = vec![0u8; width_px * height_px * 4];
        unsafe {
            for y in 0..height_px {
                let src_row = std::slice::from_raw_parts(data_ptr.add(y * stride), width_px * 4);
                let dst_row = &mut rgba[y * width_px * 4..(y + 1) * width_px * 4];
                for x in 0..width_px {
                    let a = src_row[x * 4 + 3];
                    // Normalize every pixel to pure black + alpha for crisp template rendering.
                    dst_row[x * 4] = 0;
                    dst_row[x * 4 + 1] = 0;
                    dst_row[x * 4 + 2] = 0;
                    dst_row[x * 4 + 3] = a;
                }
            }
        }

        Some((rgba, width_px as u32, height_px as u32))
    }
}

#[cfg(target_os = "macos")]
pub use macos_render::render_macos_tray_rgba;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pty_quota::QuotaWindow;
    use crate::storage::{PROVIDER_CODEBUDDY, TRAY_METRIC_WEEKLY};

    fn make_window(pct: f64, status: &str) -> QuotaWindow {
        QuotaWindow {
            remaining_percent: pct,
            used_percent: (100.0 - pct).max(0.0),
            status_text: status.to_string(),
            resets_in: None,
        }
    }

    fn make_snap(
        provider: &str,
        group_name: &str,
        five_h: Option<f64>,
        weekly: Option<f64>,
    ) -> QuotaSnapshot {
        QuotaSnapshot {
            provider: provider.to_string(),
            source: "test".to_string(),
            agy_binary: provider.to_string(),
            balance: None,
            cli_version: None,
            account: None,
            plan: None,
            fetched_at: "2026-12-05T00:00:00Z".to_string(),
            cached: false,
            groups: vec![QuotaGroup {
                name: group_name.to_string(),
                models: vec![],
                weekly: weekly.map(|p| make_window(p, "Resets in 2d")),
                five_hour: five_h.map(|p| make_window(p, "Resets in 2h")),
            }],
        }
    }

    #[test]
    fn resolve_providers_supports_follow_active_pinned_multi_and_off() {
        let mut s = AppSettings {
            show_tray_title: true,
            active_provider: PROVIDER_CLAUDE.to_string(),
            tray_quota_providers: vec![],
            ..AppSettings::default()
        };
        assert_eq!(resolve_tray_quota_providers(&s), vec![PROVIDER_CLAUDE]);

        // CodeBuddy has no percentage quota -> empty quota list in follow-active mode.
        s.active_provider = PROVIDER_CODEBUDDY.to_string();
        assert!(resolve_tray_quota_providers(&s).is_empty());

        // Pinned multi-select preserves canonical order and ignores hidden/non-quota providers.
        s.tray_quota_providers = vec![
            PROVIDER_OPENCODE.to_string(),
            PROVIDER_MINIMAX.to_string(),
            PROVIDER_CODEX.to_string(),
            PROVIDER_CLAUDE.to_string(),
            PROVIDER_CODEBUDDY.to_string(),
        ];
        s.hidden_providers = vec![PROVIDER_CLAUDE.to_string()];
        assert_eq!(
            resolve_tray_quota_providers(&s),
            vec![PROVIDER_CODEX, PROVIDER_MINIMAX, PROVIDER_OPENCODE]
        );

        // Turning off show_tray_title hides all quota items.
        s.show_tray_title = false;
        assert!(resolve_tray_quota_providers(&s).is_empty());
    }

    #[test]
    fn metric_selection_handles_weekly_session_lowest_and_fallbacks() {
        let claude = make_snap(PROVIDER_CLAUDE, "CLAUDE MODELS", Some(18.0), Some(86.0));
        assert_eq!(
            select_quota_metric_for_snapshot(PROVIDER_CLAUDE, &claude, TRAY_METRIC_WEEKLY),
            Some(("Weekly", 86))
        );
        assert_eq!(
            select_quota_metric_for_snapshot(PROVIDER_CLAUDE, &claude, TRAY_METRIC_SESSION),
            Some(("Session", 18))
        );
        assert_eq!(
            select_quota_metric_for_snapshot(PROVIDER_CLAUDE, &claude, TRAY_METRIC_LOWEST),
            Some(("Session", 18))
        );

        // Codex with weekly-only falls back cleanly when session is requested.
        let codex = make_snap(PROVIDER_CODEX, "CODEX MODELS", None, Some(82.0));
        assert_eq!(
            select_quota_metric_for_snapshot(PROVIDER_CODEX, &codex, TRAY_METRIC_SESSION),
            Some(("Weekly", 82))
        );

        // Tie in lowest mode prefers Weekly.
        let tied = make_snap(PROVIDER_MINIMAX, "MiniMax General", Some(50.0), Some(50.0));
        assert_eq!(
            select_quota_metric_for_snapshot(PROVIDER_MINIMAX, &tied, TRAY_METRIC_LOWEST),
            Some(("Weekly", 50))
        );
    }

    #[test]
    fn build_plan_handles_multi_provider_tokens_refreshing_and_icon_only() {
        let mut snaps = BTreeMap::new();
        snaps.insert(
            PROVIDER_CODEX.to_string(),
            Some(make_snap(PROVIDER_CODEX, "CODEX MODELS", Some(91.0), Some(82.0))),
        );
        snaps.insert(
            PROVIDER_CLAUDE.to_string(),
            Some(make_snap(PROVIDER_CLAUDE, "CLAUDE MODELS", Some(18.0), Some(86.0))),
        );
        snaps.insert(
            PROVIDER_MINIMAX.to_string(),
            Some(make_snap(PROVIDER_MINIMAX, "MiniMax General", Some(100.0), Some(78.0))),
        );
        let mut refreshing = BTreeMap::new();
        refreshing.insert(PROVIDER_MINIMAX.to_string(), true);

        let s = AppSettings {
            show_tray_title: true,
            show_tray_tokens: true,
            tray_quota_providers: vec![
                PROVIDER_CODEX.to_string(),
                PROVIDER_CLAUDE.to_string(),
                PROVIDER_MINIMAX.to_string(),
            ],
            tray_quota_metric: TRAY_METRIC_LOWEST.to_string(),
            ..AppSettings::default()
        };
        let plan = build_tray_render_plan(&s, &snaps, &refreshing, Some("12.3M".to_string()));
        assert!(!plan.is_icon_only());
        assert_eq!(
            plan.quota_items,
            vec![
                TrayQuotaItem {
                    provider: PROVIDER_CODEX,
                    label: "Weekly".to_string(),
                    value: "82%".to_string(),
                },
                TrayQuotaItem {
                    provider: PROVIDER_CLAUDE,
                    label: "Session".to_string(),
                    value: "18%".to_string(),
                },
                // Refreshing with an existing snapshot keeps the last known percentage
                // instead of flickering to "…" while the refresh is in flight.
                TrayQuotaItem {
                    provider: PROVIDER_MINIMAX,
                    label: "Weekly".to_string(),
                    value: "78%".to_string(),
                },
            ]
        );
        assert_eq!(
            plan.tokens,
            Some(TrayTokensItem {
                label: "Tokens".to_string(),
                value: "12.3M".to_string(),
            })
        );

        // A refreshing provider with no snapshot yet still shows the ellipsis placeholder.
        let first_plan = build_tray_render_plan(
            &s,
            &BTreeMap::new(),
            &refreshing,
            Some("12.3M".to_string()),
        );
        assert_eq!(
            first_plan.quota_items.last().unwrap(),
            &TrayQuotaItem {
                provider: PROVIDER_MINIMAX,
                label: "Quota".to_string(),
                value: "…".to_string(),
            }
        );

        // Both off -> icon-only plan.
        let off = AppSettings {
            show_tray_title: false,
            show_tray_tokens: false,
            ..AppSettings::default()
        };
        let off_plan = build_tray_render_plan(&off, &snaps, &BTreeMap::new(), None);
        assert!(off_plan.is_icon_only());

        // Tokens only -> quota_items empty, tokens present.
        let tok_only = AppSettings {
            show_tray_title: false,
            show_tray_tokens: true,
            ..AppSettings::default()
        };
        let tok_plan =
            build_tray_render_plan(&tok_only, &snaps, &BTreeMap::new(), Some("450万".to_string()));
        assert!(!tok_plan.is_icon_only());
        assert!(tok_plan.quota_items.is_empty());
        assert_eq!(
            tok_plan.tokens,
            Some(TrayTokensItem {
                label: "Tokens".to_string(),
                value: "450万".to_string(),
            })
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_renderer_produces_non_empty_retina_template_rgba() {
        let plan = TrayRenderPlan {
            quota_items: vec![
                TrayQuotaItem {
                    provider: PROVIDER_CODEX,
                    label: "Weekly".to_string(),
                    value: "82%".to_string(),
                },
                TrayQuotaItem {
                    provider: PROVIDER_CLAUDE,
                    label: "Session".to_string(),
                    value: "18%".to_string(),
                },
                TrayQuotaItem {
                    provider: PROVIDER_MINIMAX,
                    label: "Weekly".to_string(),
                    value: "78%".to_string(),
                },
            ],
            tokens: Some(TrayTokensItem {
                label: "Tokens".to_string(),
                value: "12.3M".to_string(),
            }),
        };
        let (rgba, w, h) = render_macos_tray_rgba(&plan).expect("should render retina strip");
        assert_eq!(h, 44);
        assert!(w > 200);
        assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
        // Must contain visible non-zero alpha pixels and strictly black RGB channels.
        let non_zero_alpha = rgba.chunks_exact(4).filter(|px| px[3] > 0).count();
        assert!(non_zero_alpha > 200);
        assert!(rgba
            .chunks_exact(4)
            .all(|px| px[0] == 0 && px[1] == 0 && px[2] == 0));

        // Optional visual dump when FROSTGAUGE_DUMP_TRAY_PREVIEW is set to a directory path.
        if let Ok(out_dir) = std::env::var("FROSTGAUGE_DUMP_TRAY_PREVIEW") {
            let dir = std::path::Path::new(&out_dir);
            let _ = std::fs::create_dir_all(dir);
            let cases: Vec<(&str, TrayRenderPlan)> = vec![
                ("multi_with_tokens", plan),
                (
                    "two_items_like_ref",
                    TrayRenderPlan {
                        quota_items: vec![
                            TrayQuotaItem {
                                provider: PROVIDER_CLAUDE,
                                label: "Session".to_string(),
                                value: "18%".to_string(),
                            },
                            TrayQuotaItem {
                                provider: PROVIDER_CODEX,
                                label: "Weekly".to_string(),
                                value: "71%".to_string(),
                            },
                        ],
                        tokens: None,
                    },
                ),
                (
                    "all_six_providers",
                    TrayRenderPlan {
                        quota_items: vec![
                            TrayQuotaItem {
                                provider: PROVIDER_ANTIGRAVITY,
                                label: "Weekly".to_string(),
                                value: "15%".to_string(),
                            },
                            TrayQuotaItem {
                                provider: PROVIDER_CODEX,
                                label: "Weekly".to_string(),
                                value: "82%".to_string(),
                            },
                            TrayQuotaItem {
                                provider: PROVIDER_CLAUDE,
                                label: "Session".to_string(),
                                value: "18%".to_string(),
                            },
                            TrayQuotaItem {
                                provider: PROVIDER_GROK,
                                label: "Weekly".to_string(),
                                value: "94%".to_string(),
                            },
                            TrayQuotaItem {
                                provider: PROVIDER_KIMI,
                                label: "Weekly".to_string(),
                                value: "63%".to_string(),
                            },
                            TrayQuotaItem {
                                provider: PROVIDER_MINIMAX,
                                label: "Weekly".to_string(),
                                value: "78%".to_string(),
                            },
                        ],
                        tokens: None,
                    },
                ),
                (
                    "tokens_only",
                    TrayRenderPlan {
                        quota_items: vec![],
                        tokens: Some(TrayTokensItem {
                            label: "Tokens".to_string(),
                            value: "1234万".to_string(),
                        }),
                    },
                ),
            ];
            for (name, p) in cases {
                if let Some((buf, cw, ch)) = render_macos_tray_rgba(&p) {
                    let raw_path = dir.join(format!("{name}_{cw}x{ch}.rgba"));
                    let _ = std::fs::write(&raw_path, &buf);
                }
            }
        }
    }

    #[test]
    fn qoder_monthly_credits_render_in_tray_metrics() {
        let snap = QuotaSnapshot {
            provider: PROVIDER_QODER.to_string(),
            source: crate::qoder_quota::QODER_OFFICIAL_SOURCE.to_string(),
            agy_binary: "/usr/local/bin/qodercli".to_string(),
            cli_version: Some("1.2.1".to_string()),
            account: Some("dev@example.com".to_string()),
            plan: Some("Pro".to_string()),
            balance: None,
            fetched_at: "2026-12-19T00:00:00Z".to_string(),
            cached: false,
            groups: vec![QuotaGroup {
                name: "QODER CREDITS".to_string(),
                models: vec!["Plan Credits".to_string()],
                weekly: Some(crate::pty_quota::QuotaWindow {
                    remaining_percent: 77.5,
                    used_percent: 22.5,
                    status_text: "Monthly Plan Credits · 1550/2000 left".to_string(),
                    resets_in: Some("14d 2h".to_string()),
                }),
                five_hour: None,
            }],
        };
        assert_eq!(
            select_quota_metric_for_snapshot(PROVIDER_QODER, &snap, "weekly"),
            Some(("Monthly", 78))
        );
        #[cfg(target_os = "macos")]
        {
            let plan = TrayRenderPlan {
                quota_items: vec![TrayQuotaItem {
                    provider: PROVIDER_QODER,
                    label: "Monthly".to_string(),
                    value: "78%".to_string(),
                }],
                tokens: None,
            };
            let rendered = macos_render::render_macos_tray_rgba(&plan);
            assert!(rendered.is_some());
        }
    }

    fn dsh_snap(recharge: Vec<(&str, &str)>, bonus: Vec<(&str, &str)>) -> QuotaSnapshot {
        QuotaSnapshot {
            provider: PROVIDER_DSH.to_string(),
            source: crate::dsh_quota::LOCAL_SOURCE.to_string(),
            agy_binary: "/usr/local/bin/dsh".to_string(),
            cli_version: Some("0.3.0".to_string()),
            account: None,
            plan: None,
            balance: Some(AccountBalance {
                recharge: recharge
                    .into_iter()
                    .map(|(c, b)| Wallet {
                        currency: c.to_string(),
                        balance: b.to_string(),
                    })
                    .collect(),
                bonus: bonus
                    .into_iter()
                    .map(|(c, b)| Wallet {
                        currency: c.to_string(),
                        balance: b.to_string(),
                    })
                    .collect(),
            }),
            fetched_at: "2026-12-22T00:00:00Z".to_string(),
            cached: false,
            groups: vec![],
        }
    }

    #[test]
    fn dsh_balance_sums_recharge_and_bonus_exactly_per_currency() {
        let b = |r: Vec<(&str, &str)>, g: Vec<(&str, &str)>| {
            format_balance_total_for_tray(dsh_snap(r, g).balance.as_ref().unwrap())
        };
        // Standard CNY recharge + bonus = ¥12.34
        assert_eq!(
            b(vec![("CNY", "10.00")], vec![("CNY", "2.34")]),
            Some("¥12.34".to_string())
        );
        // Positive amounts truncate (never float-round up)
        assert_eq!(
            b(vec![("CNY", "12.349")], vec![("CNY", "0")]),
            Some("¥12.34".to_string())
        );
        // Large amount with comma grouping
        assert_eq!(
            b(vec![("CNY", "1000.00")], vec![("CNY", "234.56")]),
            Some("¥1,234.56".to_string())
        );
        // Scientific zero & real zero
        assert_eq!(
            b(vec![("CNY", "0E-16")], vec![("CNY", "0.00")]),
            Some("¥0.00".to_string())
        );
        // Sub-cent positive
        assert_eq!(
            b(vec![("CNY", "0.004")], vec![("CNY", "0.004")]),
            Some("<¥0.01".to_string())
        );
        // Negative debt rounds half-up with -0.01 min
        assert_eq!(
            b(vec![("CNY", "-0.004")], vec![]),
            Some("-¥0.01".to_string())
        );
        assert_eq!(
            b(vec![("CNY", "-1.235")], vec![]),
            Some("-¥1.24".to_string())
        );
        // Recharge + debt offsets cleanly
        assert_eq!(
            b(vec![("CNY", "-1.00")], vec![("CNY", "3.50")]),
            Some("¥2.50".to_string())
        );
        // USD formatting
        assert_eq!(
            b(vec![("USD", "10.00")], vec![("USD", "2.34")]),
            Some("$12.34".to_string())
        );
        // Dual currency stays separate (never sums CNY + USD)
        assert_eq!(
            b(
                vec![("USD", "1.20"), ("CNY", "10.00")],
                vec![("CNY", "2.34")]
            ),
            Some("¥12.34 · $1.20".to_string())
        );
        // Empty wallets & invalid entries return None (never fake zero)
        assert_eq!(b(vec![], vec![]), None);
        assert_eq!(b(vec![("EUR", "10.00")], vec![]), None);
        assert_eq!(b(vec![("CNY", "not-a-number")], vec![]), None);
    }

    #[test]
    fn dsh_tray_plan_handles_pinned_follow_mixed_hidden_off_refreshing_and_empty() {
        let mut settings = AppSettings {
            active_provider: PROVIDER_DSH.to_string(),
            show_tray_title: true,
            show_tray_tokens: true,
            tray_quota_providers: vec![],
            ..Default::default()
        };
        let mut snaps = BTreeMap::new();
        snaps.insert(
            PROVIDER_DSH.to_string(),
            Some(dsh_snap(vec![("CNY", "10.00")], vec![("CNY", "2.34")])),
        );
        snaps.insert(
            PROVIDER_ANTIGRAVITY.to_string(),
            Some(make_snap(PROVIDER_ANTIGRAVITY, "GEMINI", Some(86.0), Some(78.0))),
        );
        snaps.insert(
            PROVIDER_CLAUDE.to_string(),
            Some(make_snap(PROVIDER_CLAUDE, "CLAUDE ALL MODELS", Some(55.0), Some(41.0))),
        );

        // Follow-active mode shows single-line DeepSeek balance (empty label, no %)
        let plan = build_tray_render_plan(&settings, &snaps, &BTreeMap::new(), Some("217万".into()));
        assert_eq!(
            plan.quota_items,
            vec![TrayQuotaItem {
                provider: PROVIDER_DSH,
                label: String::new(),
                value: "¥12.34".to_string(),
            }]
        );
        assert_eq!(plan.tokens.as_ref().map(|t| t.value.as_str()), Some("217万"));

        // Follow-active with empty/unknown snapshot omits DSH instead of showing fake ¥0.00
        let empty_snaps = BTreeMap::from([(PROVIDER_DSH.to_string(), Some(dsh_snap(vec![], vec![])))]);
        let follow_empty = build_tray_render_plan(&settings, &empty_snaps, &BTreeMap::new(), None);
        assert!(follow_empty.is_icon_only());

        // Pinned mixed mode: Agy %, Claude %, DSH ¥12.34 + Tokens
        settings.tray_quota_providers = vec![
            PROVIDER_DSH.to_string(),
            PROVIDER_CLAUDE.to_string(),
            PROVIDER_ANTIGRAVITY.to_string(),
        ];
        let mixed = build_tray_render_plan(&settings, &snaps, &BTreeMap::new(), Some("217万".into()));
        assert_eq!(
            mixed.quota_items,
            vec![
                TrayQuotaItem {
                    provider: PROVIDER_ANTIGRAVITY,
                    label: "Weekly".to_string(),
                    value: "78%".to_string(),
                },
                TrayQuotaItem {
                    provider: PROVIDER_CLAUDE,
                    label: "Weekly".to_string(),
                    value: "41%".to_string(),
                },
                TrayQuotaItem {
                    provider: PROVIDER_DSH,
                    label: String::new(),
                    value: "¥12.34".to_string(),
                },
            ]
        );

        // Pinned DSH refreshing keeps the last known balance instead of flickering to "…"
        let ref_map = BTreeMap::from([(PROVIDER_DSH.to_string(), true)]);
        let refreshing_known = build_tray_render_plan(&settings, &snaps, &ref_map, None);
        assert_eq!(
            refreshing_known.quota_items.last().unwrap(),
            &TrayQuotaItem {
                provider: PROVIDER_DSH,
                label: String::new(),
                value: "¥12.34".to_string(),
            }
        );

        // Pinned DSH refreshing shows "…" only when no balance has been fetched yet;
        // missing/failed snapshot shows "—" (never fake zero)
        let refreshing_plan = build_tray_render_plan(&settings, &empty_snaps, &ref_map, None);
        assert_eq!(
            refreshing_plan.quota_items.last().unwrap(),
            &TrayQuotaItem {
                provider: PROVIDER_DSH,
                label: String::new(),
                value: "…".to_string(),
            }
        );
        let missing_plan = build_tray_render_plan(&settings, &BTreeMap::new(), &BTreeMap::new(), None);
        assert_eq!(
            missing_plan.quota_items.last().unwrap(),
            &TrayQuotaItem {
                provider: PROVIDER_DSH,
                label: String::new(),
                value: "—".to_string(),
            }
        );

        // Hidden DSH is excluded
        settings.hidden_providers = vec![PROVIDER_DSH.to_string()];
        let hidden_plan = build_tray_render_plan(&settings, &snaps, &BTreeMap::new(), None);
        assert!(!hidden_plan.quota_items.iter().any(|i| i.provider == PROVIDER_DSH));

        // Quota display off hides DSH balance even when pinned
        settings.hidden_providers.clear();
        settings.show_tray_title = false;
        let off_plan = build_tray_render_plan(&settings, &snaps, &BTreeMap::new(), None);
        assert!(off_plan.is_icon_only());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn dsh_icon_draws_larger_to_match_other_provider_icons() {
        assert_eq!(macos_render::provider_icon_size_pt(PROVIDER_CLAUDE), 15.0);
        assert_eq!(macos_render::provider_icon_size_pt(PROVIDER_DSH), 18.5);
        assert!(
            macos_render::provider_icon_size_pt(PROVIDER_DSH)
                > macos_render::provider_icon_size_pt(PROVIDER_CLAUDE)
        );
        // Optical balancing: dense glyphs shrink slightly, thin/narrow glyphs grow slightly.
        assert!(macos_render::provider_icon_size_pt(PROVIDER_CODEX) < 15.0);
        assert!(macos_render::provider_icon_size_pt(PROVIDER_QODER) < 15.0);
        assert!(macos_render::provider_icon_size_pt(PROVIDER_GROK) > 15.0);
        assert!(macos_render::provider_icon_size_pt(PROVIDER_KIMI) > 15.0);
        assert!(macos_render::provider_icon_x_offset_pt(PROVIDER_KIMI) < 0.0);
        assert_eq!(macos_render::provider_icon_x_offset_pt(PROVIDER_CLAUDE), 0.0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn menu_bar_item_width_is_stable_across_percent_digit_counts() {
        let render_width = |value: &str| {
            let plan = TrayRenderPlan {
                quota_items: vec![TrayQuotaItem {
                    provider: PROVIDER_CLAUDE,
                    label: "Weekly".to_string(),
                    value: value.to_string(),
                }],
                tokens: None,
            };
            macos_render::render_macos_tray_rgba(&plan).map(|(_, w, _)| w)
        };
        let w8 = render_width("8%").expect("render 8%");
        let w82 = render_width("82%").expect("render 82%");
        let w100 = render_width("100%").expect("render 100%");
        assert_eq!(w8, w82, "1-digit vs 2-digit percentage must not resize the status item");
        assert_eq!(w82, w100, "2-digit vs 3-digit percentage must not resize the status item");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_renderer_renders_dsh_whale_and_balance_template_rgba() {
        let dsh_only = TrayRenderPlan {
            quota_items: vec![TrayQuotaItem {
                provider: PROVIDER_DSH,
                label: String::new(),
                value: "¥12.34".to_string(),
            }],
            tokens: None,
        };
        let (rgba, w, h) =
            macos_render::render_macos_tray_rgba(&dsh_only).expect("should render DSH strip");
        assert_eq!(h, 44);
        assert!(w >= 100, "expected compact width for whale + ¥12.34, got {w}px");
        assert!(rgba
            .chunks_exact(4)
            .all(|px| px[0] == 0 && px[1] == 0 && px[2] == 0));
        assert!(rgba.chunks_exact(4).filter(|px| px[3] > 0).count() > 150);

        let mixed = TrayRenderPlan {
            quota_items: vec![
                TrayQuotaItem {
                    provider: PROVIDER_ANTIGRAVITY,
                    label: "Weekly".to_string(),
                    value: "78%".to_string(),
                },
                TrayQuotaItem {
                    provider: PROVIDER_CLAUDE,
                    label: "Weekly".to_string(),
                    value: "41%".to_string(),
                },
                TrayQuotaItem {
                    provider: PROVIDER_DSH,
                    label: String::new(),
                    value: "¥12.34".to_string(),
                },
            ],
            tokens: Some(TrayTokensItem {
                label: "Tokens".to_string(),
                value: "217万".to_string(),
            }),
        };
        let (mrgba, mw, mh) =
            macos_render::render_macos_tray_rgba(&mixed).expect("should render mixed strip");
        assert_eq!(mh, 44);
        assert!(mw > w);
        assert!(mrgba
            .chunks_exact(4)
            .all(|px| px[0] == 0 && px[1] == 0 && px[2] == 0));

        if let Ok(out_dir) = std::env::var("FROSTGAUGE_DUMP_TRAY_PREVIEW") {
            let dir = std::path::Path::new(&out_dir);
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join(format!("dsh_only_{w}x{h}.rgba")), &rgba);
            let _ = std::fs::write(dir.join(format!("mixed_dsh_{mw}x{mh}.rgba")), &mrgba);
        }
    }
}
