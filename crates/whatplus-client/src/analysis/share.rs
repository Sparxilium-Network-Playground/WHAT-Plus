//! 總覽的費用占比環圈圖：依模型，或依模型系列（Claude／GPT／Gemini／其他）。
//!
//! 每一塊的形狀在這裡算成 SVG path（viewbox 100×100），Slint 端用 `Path` 疊起來畫。

use std::collections::HashMap;
use std::f64::consts::TAU;

use slint::Color;
use what_core::ModelUsage;

use super::common::{Vc, model};
use super::format;
use crate::PieSlice;

/// 依模型時列出的塊數，其餘併入「其他」。
const TOP_MODELS: usize = 7;
const OUTER: f64 = 50.0;
const INNER: f64 = 31.0;

/// 依模型時的顏色（Okabe–Ito 色系加一個橄欖綠，深淺色背景都看得清楚），最多列出的 8 塊各不相同。
const MODEL_COLORS: [u32; TOP_MODELS + 1] = [
    0xE69F00, 0x56B4E9, 0x009E73, 0xD55E00, 0xCC79A7, 0x0072B2, 0xF0E442, 0x999933,
];
/// 「其他」的灰色。
const OTHER_COLOR: u32 = 0x8A94A3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Family {
    Claude,
    Gpt,
    Gemini,
    Other,
}

impl Family {
    const ALL: [Family; 4] = [Family::Claude, Family::Gpt, Family::Gemini, Family::Other];

    fn label(self, vc: &Vc) -> String {
        match self {
            Family::Claude => "Claude".into(),
            Family::Gpt => "GPT".into(),
            Family::Gemini => "Gemini".into(),
            Family::Other => vc.t("Other", "其他"),
        }
    }

    /// 與各工具的顏色一致：Claude 橘、GPT 藍、Gemini 紫紅。
    fn color(self) -> u32 {
        match self {
            Family::Claude => 0xD98A4E,
            Family::Gpt => 0x5B9BD5,
            Family::Gemini => 0xC987B8,
            Family::Other => OTHER_COLOR,
        }
    }
}

/// 依模型名稱判斷系列。
pub fn family(model: &str) -> Family {
    let m = model.to_ascii_lowercase();
    if m.contains("claude") {
        Family::Claude
    } else if m.contains("gemini") {
        Family::Gemini
    } else if m.contains("gpt")
        || m.contains("codex")
        || ["o1", "o3", "o4"].iter().any(|p| m.starts_with(p))
    {
        Family::Gpt
    } else {
        Family::Other
    }
}

/// (名稱, 費用, 顏色)
type Part = (String, f64, u32);

/// 依模型：同名模型（不同工具）合併，取費用最高的幾個，其餘併入「其他」。
pub fn by_model(models: &[ModelUsage], vc: &Vc) -> Vec<Part> {
    let mut costs: HashMap<&str, f64> = HashMap::new();
    for m in models {
        *costs.entry(m.model.as_str()).or_default() += m.totals.cost_usd;
    }
    let mut sorted: Vec<(&str, f64)> = costs.into_iter().filter(|(_, c)| *c > 0.0).collect();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));

    // 只多一個時直接列出，不必用「其他」包一個模型。
    let shown = if sorted.len() <= TOP_MODELS + 1 { sorted.len() } else { TOP_MODELS };
    let mut parts: Vec<Part> = sorted[..shown]
        .iter()
        .enumerate()
        .map(|(i, (name, cost))| (name.to_string(), *cost, MODEL_COLORS[i]))
        .collect();
    let rest: f64 = sorted[shown..].iter().map(|(_, c)| c).sum();
    if rest > 0.0 {
        parts.push((vc.t("Other", "其他"), rest, OTHER_COLOR));
    }
    parts
}

/// 依系列：固定 Claude、GPT、Gemini、其他的順序，沒有費用的系列不列。
pub fn by_family(models: &[ModelUsage], vc: &Vc) -> Vec<Part> {
    let mut costs: HashMap<Family, f64> = HashMap::new();
    for m in models {
        *costs.entry(family(&m.model)).or_default() += m.totals.cost_usd;
    }
    Family::ALL
        .iter()
        .filter_map(|f| {
            let cost = costs.get(f).copied().unwrap_or(0.0);
            (cost > 0.0).then(|| (f.label(vc), cost, f.color()))
        })
        .collect()
}

pub fn to_ui(parts: Vec<Part>) -> slint::ModelRc<PieSlice> {
    let total: f64 = parts.iter().map(|p| p.1).sum();
    if total <= 0.0 {
        return model(Vec::new());
    }
    let mut start = 0.0;
    let slices = parts
        .into_iter()
        .map(|(label, cost, color)| {
            let fraction = cost / total;
            let end = (start + fraction).min(1.0);
            let slice = PieSlice {
                label: label.into(),
                cost: format::usd(cost).into(),
                percent: percent(fraction).into(),
                color: Color::from_rgb_u8((color >> 16) as u8, (color >> 8) as u8, color as u8),
                path: ring_path(start, end).into(),
            };
            start = end;
            slice
        })
        .collect();
    model(slices)
}

fn percent(fraction: f64) -> String {
    let p = fraction * 100.0;
    if p > 0.0 && p < 0.1 {
        "<0.1%".into()
    } else {
        format!("{p:.1}%")
    }
}

/// 從 12 點方向順時針，`start`～`end`（0～1）的一段環圈。整圈時拆成兩半，弧線才畫得出來。
fn ring_path(start: f64, end: f64) -> String {
    if end - start >= 0.999 {
        let mid = start + 0.5;
        return format!("{} {}", sector(start, mid), sector(mid, end));
    }
    sector(start, end)
}

fn sector(start: f64, end: f64) -> String {
    let point = |r: f64, f: f64| {
        let a = f * TAU;
        (OUTER + r * a.sin(), OUTER - r * a.cos())
    };
    let large = if end - start > 0.5 { 1 } else { 0 };
    let (x1, y1) = point(OUTER, start);
    let (x2, y2) = point(OUTER, end);
    let (x3, y3) = point(INNER, end);
    let (x4, y4) = point(INNER, start);
    format!(
        "M {x1:.3} {y1:.3} A {OUTER} {OUTER} 0 {large} 1 {x2:.3} {y2:.3} \
         L {x3:.3} {y3:.3} A {INNER} {INNER} 0 {large} 0 {x4:.3} {y4:.3} Z"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use what_core::{Source, UsageTotals};

    fn usage(model: &str, cost: f64) -> ModelUsage {
        ModelUsage {
            source: Source::ClaudeCode,
            model: model.into(),
            totals: UsageTotals {
                cost_usd: cost,
                ..Default::default()
            },
        }
    }

    fn vc() -> Vc {
        Vc {
            zh: false,
            tz: jiff::tz::TimeZone::UTC,
            now: jiff::Timestamp::UNIX_EPOCH,
        }
    }

    #[test]
    fn families() {
        assert_eq!(family("claude-opus-5-5"), Family::Claude);
        assert_eq!(family("gpt-6.1-sol"), Family::Gpt);
        assert_eq!(family("o3-mini"), Family::Gpt);
        assert_eq!(family("gpt-5-codex"), Family::Gpt);
        assert_eq!(family("gemini-4-hydrogen"), Family::Gemini);
        assert_eq!(family("grok-4"), Family::Other);
    }

    #[test]
    fn family_totals_keep_order() {
        let models = [
            usage("gemini-x", 1.0),
            usage("claude-a", 5.0),
            usage("claude-b", 3.0),
            usage("mystery", 0.5),
        ];
        let parts = by_family(&models, &vc());
        let names: Vec<_> = parts.iter().map(|p| (p.0.as_str(), p.1)).collect();
        assert_eq!(names, [("Claude", 8.0), ("Gemini", 1.0), ("Other", 0.5)]);
    }

    #[test]
    fn models_fold_into_other() {
        let mut models: Vec<_> = (0..10).map(|i| usage(&format!("m{i}"), 10.0 - i as f64)).collect();
        // 同名模型合併。
        models.push(usage("m9", 100.0));
        let parts = by_model(&models, &vc());
        assert_eq!(parts.len(), TOP_MODELS + 1);
        assert_eq!(parts[0].0, "m9");
        assert_eq!(parts[0].1, 101.0);
        assert_eq!(parts.last().unwrap().0, "Other");
        // 只多一個時不併入其他。
        let parts = by_model(&models[..8], &vc());
        assert_eq!(parts.len(), 8);
        assert!(parts.iter().all(|p| p.0 != "Other"));
        // 每一塊顏色都不同。
        let mut colors: Vec<_> = parts.iter().map(|p| p.2).collect();
        colors.dedup();
        colors.sort();
        colors.dedup();
        assert_eq!(colors.len(), parts.len());
    }

    #[test]
    fn ring_paths() {
        let full = ring_path(0.0, 1.0);
        assert_eq!(full.matches('M').count(), 2);
        let quarter = sector(0.0, 0.25);
        assert!(quarter.starts_with("M 50.000 0.000 A 50 50 0 0 1 100.000 50.000"), "{quarter}");
        assert!(sector(0.0, 0.75).contains(" 0 1 1 "));
        assert_eq!(percent(0.4567), "45.7%");
        assert_eq!(percent(0.0004), "<0.1%");
    }
}
