//! 報告內容（每種語言一份措辭），產生成 [`Card`]。資料值一律先經 [`crate::sanitize::clean`]。

use what_core::{Source, TokenCounts, UsageTotals};
use what_query::AnalysisFilter;
use whatplus_proto::{Language, ModelListing, ReportContent};

use super::aggregate::ReportData;
use super::card::{COLOR_EMPTY, COLOR_REPORT, COLOR_TEST, Card, FIELD_VALUE_LIMIT};
use super::period::{Period, ReportKind};
use crate::sanitize::clean;

const NAME_LIMIT: usize = 60;

struct Texts {
    daily: &'static str,
    weekly: &'static str,
    monthly: &'static str,
    manual: &'static str,
    total: &'static str,
    by_tool: &'static str,
    by_model: &'static str,
    by_machine: &'static str,
    top_projects: &'static str,
    other: &'static str,
    continued: &'static str,
    requests: &'static str,
    tokens: &'static str,
    token_detail: &'static str,
    input: &'static str,
    output: &'static str,
    cache_write: &'static str,
    cache_read: &'static str,
    no_usage: &'static str,
    pricing_missing: &'static str,
    only: &'static str,
    previous: &'static str,
    same_point: &'static str,
    no_usage_short: &'static str,
}

const EN: Texts = Texts {
    daily: "Daily usage report",
    weekly: "Weekly usage report",
    monthly: "Monthly usage report",
    manual: "Usage report",
    total: "Total",
    by_tool: "By tool",
    by_model: "By model",
    by_machine: "By machine",
    top_projects: "Top projects",
    other: "Other",
    continued: " (continued)",
    requests: "requests",
    tokens: "tokens",
    token_detail: "Token details",
    input: "Input",
    output: "Output",
    cache_write: "Cache write",
    cache_read: "Cache read",
    no_usage: "No usage recorded in this period.",
    pricing_missing: "Some models have no price data; costs may be underestimated.",
    only: "Only",
    previous: "Previous period {label}: {value}",
    same_point: " (up to the same point)",
    no_usage_short: "no usage",
};

const ZH_TW: Texts = Texts {
    daily: "每日用量報告",
    weekly: "每週用量報告",
    monthly: "每月用量報告",
    manual: "用量報告",
    total: "總計",
    by_tool: "各工具",
    by_model: "各模型",
    by_machine: "各機器",
    top_projects: "專案排行",
    other: "其他",
    continued: "（續）",
    requests: "次請求",
    tokens: "tokens",
    token_detail: "Token 明細",
    input: "輸入",
    output: "輸出",
    cache_write: "快取寫入",
    cache_read: "快取讀取",
    no_usage: "這段期間沒有用量紀錄。",
    pricing_missing: "部分模型沒有價格資料，費用可能低估。",
    only: "只包含",
    previous: "上一期 {label}：{value}",
    same_point: "（同一時間點為止）",
    no_usage_short: "沒有用量",
};

fn texts(lang: Language) -> &'static Texts {
    match lang {
        Language::En => &EN,
        Language::ZhTw => &ZH_TW,
    }
}

pub fn money(v: f64) -> String {
    format!("${v:.2}")
}

pub fn compact(n: u64) -> String {
    let f = n as f64;
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{:.1}K", f / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1}M", f / 1e6),
        _ => format!("{:.2}B", f / 1e9),
    }
}

fn line(t: &Texts, name: &str, u: &UsageTotals, show_tokens: bool) -> String {
    if show_tokens {
        format!(
            "• {name}: **{}** · {} {}",
            money(u.cost_usd),
            compact(u.tokens.total()),
            t.tokens
        )
    } else {
        format!("• {name}: **{}**", money(u.cost_usd))
    }
}

/// 產生報告卡片，每張是一則訊息；只有放寬模型數量時才會超過一張。
/// 標題是報告種類，說明是期間與總計，其餘每個區塊一個欄位。
pub fn render(
    data: &ReportData,
    period: &Period,
    timezone: &str,
    content: &ReportContent,
    lang: Language,
) -> Vec<Card> {
    let t = texts(lang);
    let title = match period.kind {
        ReportKind::Daily => t.daily,
        ReportKind::Weekly => t.weekly,
        ReportKind::Monthly => t.monthly,
        ReportKind::Manual => t.manual,
    };
    let mut description = vec![format!(
        "{} ({})",
        period.label(),
        clean(timezone, NAME_LIMIT)
    )];
    if !content.filter.is_all() {
        description.push(format!("_{}: {}_", t.only, filter_text(&content.filter)));
    }

    if data.totals.requests == 0 {
        description.push(String::new());
        description.push(t.no_usage.to_string());
        let mut card = Card::new(title, COLOR_EMPTY);
        card.description = description.join("\n");
        return vec![card.fit()];
    }

    let mut card = Card::new(title, COLOR_REPORT);
    let tok = content.tokens;
    if content.totals {
        description.push(String::new());
        description.push(format!(
            "**{}**: **{}** · {} {} · {} {}",
            t.total,
            money(data.totals.cost_usd),
            compact(data.totals.tokens.total()),
            t.tokens,
            data.totals.requests,
            t.requests
        ));
        if let Some(prev) = &data.previous {
            description.push(previous_line(t, data.totals.cost_usd, prev));
        }
    }
    if data.pricing_missing {
        description.push(String::new());
        description.push(format!("_{}_", t.pricing_missing));
    }
    card.description = description.join("\n");

    if tok && data.totals.tokens.total() > 0 {
        card.field(t.token_detail, &token_lines(t, &data.totals.tokens));
    }
    if content.by_tool && !data.by_tool.is_empty() {
        let lines: Vec<String> = data
            .by_tool
            .iter()
            .map(|(source, u)| line(t, source.display_name(), u, tok))
            .collect();
        card.field(t.by_tool, &lines);
    }
    if content.by_model && !data.by_model.is_empty() {
        if content.expand_models {
            let lines = expanded_model_lines(t, &data.by_model, content.models, tok);
            for (i, part) in split_lines(&lines, FIELD_VALUE_LIMIT)
                .into_iter()
                .enumerate()
            {
                let suffix = if i == 0 { "" } else { t.continued };
                card.field(format!("{}{suffix}", t.by_model), part);
            }
        } else {
            card.field(
                t.by_model,
                &model_lines(t, &data.by_model, content.models, tok),
            );
        }
    }
    if content.by_machine && !data.by_machine.is_empty() {
        let lines: Vec<String> = data
            .by_machine
            .iter()
            .map(|(machine, u)| line(t, &clean(machine, NAME_LIMIT), u, tok))
            .collect();
        card.field(t.by_machine, &lines);
    }
    if content.top_projects && !data.top_projects.is_empty() {
        let lines: Vec<String> = data
            .top_projects
            .iter()
            .map(|(machine, project, u)| {
                let name = format!(
                    "{} / {}",
                    clean(machine, NAME_LIMIT),
                    clean(project, NAME_LIMIT)
                );
                line(t, &name, u, tok)
            })
            .collect();
        card.field(t.top_projects, &lines);
    }
    if content.expand_models {
        card.pages()
    } else {
        vec![card.fit()]
    }
}

/// 各類 token 一行一項，附上占總數的比例，例如 `• Cache read: **12.52B** · 97.8%`。
fn token_lines(t: &Texts, k: &TokenCounts) -> Vec<String> {
    let total = k.total() as f64;
    [
        (t.input, k.input),
        (t.output, k.output),
        (t.cache_write, k.cache_creation),
        (t.cache_read, k.cache_read),
    ]
    .into_iter()
    .map(|(name, n)| {
        let share = n as f64 / total * 100.0;
        format!("• {name}: **{}** · {share:.1}%", compact(n))
    })
    .collect()
}

/// 與上一期比較，例如 `Previous period 2026-10: $120.00 · **+12.5%** (+$15.00)`。
fn previous_line(t: &Texts, current: f64, prev: &super::Previous) -> String {
    let mut label = clean(&prev.label, NAME_LIMIT);
    if prev.partial {
        label.push_str(t.same_point);
    }
    let before = prev.totals.cost_usd;
    let value = if prev.totals.requests == 0 || before <= 0.0 {
        t.no_usage_short.to_string()
    } else {
        let diff = current - before;
        let sign = if diff < 0.0 { "-" } else { "+" };
        let pct = diff / before * 100.0;
        format!(
            "{} · **{sign}{:.1}%** ({sign}{})",
            money(before),
            pct.abs(),
            money(diff.abs())
        )
    };
    t.previous
        .replace("{label}", &label)
        .replace("{value}", &value)
}

/// 篩選條件的說明，例如 `desktop, laptop · Claude Code`。名稱太多時只列前幾個。
fn filter_text(filter: &AnalysisFilter) -> String {
    const MAX_NAMES: usize = 10;
    let mut parts = Vec::new();
    if !filter.machines.is_empty() {
        let mut names: Vec<String> = filter
            .machines
            .iter()
            .take(MAX_NAMES)
            .map(|m| clean(m, NAME_LIMIT))
            .collect();
        if filter.machines.len() > MAX_NAMES {
            names.push(format!("+{}", filter.machines.len() - MAX_NAMES));
        }
        parts.push(names.join(", "));
    }
    if !filter.sources.is_empty() {
        let tools: Vec<&str> = Source::ALL
            .into_iter()
            .filter(|s| filter.sources.contains(s))
            .map(|s| s.display_name())
            .collect();
        parts.push(tools.join(", "));
    }
    parts.join(" · ")
}

/// 依設定列出模型，其餘併入「其他」；整段超過 Discord 欄位長度時，從費用最低的開始併入「其他」。
fn model_lines(
    t: &Texts,
    models: &[(String, UsageTotals)],
    listing: ModelListing,
    tok: bool,
) -> Vec<String> {
    let mut shown = listed_count(models, listing);
    loop {
        let lines = first_models(t, models, shown, tok);
        let length: usize = lines.iter().map(|l| l.chars().count() + 1).sum();
        if length <= FIELD_VALUE_LIMIT || shown == 0 {
            return lines;
        }
        shown -= 1;
    }
}

/// 放寬上限：最多列出 [`ModelListing::MAX_EXPANDED`] 個，不管欄位長度。
fn expanded_model_lines(
    t: &Texts,
    models: &[(String, UsageTotals)],
    listing: ModelListing,
    tok: bool,
) -> Vec<String> {
    let shown = listed_count(models, listing).min(ModelListing::MAX_EXPANDED as usize);
    first_models(t, models, shown, tok)
}

fn listed_count(models: &[(String, UsageTotals)], listing: ModelListing) -> usize {
    match listing {
        ModelListing::All => models.len(),
        ModelListing::Top(n) => models.len().min(n as usize),
        ModelListing::MinCost(min) => models.iter().take_while(|(_, u)| u.cost_usd >= min).count(),
    }
}

/// 前 `shown` 個模型各一行，其餘加總成「其他」。
fn first_models(
    t: &Texts,
    models: &[(String, UsageTotals)],
    shown: usize,
    tok: bool,
) -> Vec<String> {
    let mut lines: Vec<String> = models[..shown]
        .iter()
        .map(|(model, u)| line(t, &clean(model, NAME_LIMIT), u, tok))
        .collect();
    if shown < models.len() {
        let mut other = UsageTotals::default();
        for (_, u) in &models[shown..] {
            other.merge(u);
        }
        lines.push(line(t, t.other, &other, tok));
    }
    lines
}

/// 依長度上限把整行分成幾段（換行也算一個字元）。
fn split_lines(lines: &[String], limit: usize) -> Vec<&[String]> {
    let mut parts = Vec::new();
    let (mut start, mut length) = (0, 0);
    for (i, l) in lines.iter().enumerate() {
        let size = l.chars().count() + 1;
        if i > start && length + size > limit {
            parts.push(&lines[start..i]);
            (start, length) = (i, 0);
        }
        length += size;
    }
    if start < lines.len() {
        parts.push(&lines[start..]);
    }
    parts
}

/// 「這個頻道已設定為報告目的地」的測試卡片。
pub fn test_card(destination_name: &str, lang: Language) -> Card {
    let name = clean(destination_name, NAME_LIMIT);
    let (title, body) = match lang {
        Language::En => (
            "WHAT Plus test message",
            format!("This channel is set up as a report destination \"{name}\"."),
        ),
        Language::ZhTw => (
            "WHAT Plus 測試訊息",
            format!("此頻道已設定為報告目的地「{name}」。"),
        ),
    };
    let mut card = Card::new(title, COLOR_TEST);
    card.description = body;
    card.fit()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::period::manual_period;
    use whatplus_proto::ManualRange;

    #[test]
    fn empty_report_and_languages() {
        let now: jiff::Zoned = "2026-11-13T10:00:00+08:00[Asia/Taipei]".parse().unwrap();
        let p = manual_period(ManualRange::Today, &now).unwrap();
        let en = render(
            &ReportData::default(),
            &p,
            "Asia/Taipei",
            &ReportContent::default(),
            Language::En,
        )
        .remove(0);
        assert!(en.description.contains("No usage"));
        assert_eq!(en.color, COLOR_EMPTY);
        assert!(en.fields.is_empty());
        let zh = render(
            &ReportData::default(),
            &p,
            "Asia/Taipei",
            &ReportContent::default(),
            Language::ZhTw,
        )
        .remove(0);
        assert!(zh.description.contains("沒有用量"));
    }

    #[test]
    fn test_card_mentions_destination() {
        let card = test_card("Server / #dev @everyone", Language::ZhTw);
        assert_eq!(card.title, "WHAT Plus 測試訊息");
        // `#` 會被跳脫成 `\#`（Markdown），顯示時仍是 `#`。
        assert!(card.description.contains("Server / \\#dev"));
        assert!(!card.description.contains("@everyone"));
    }

    fn usage(cost: f64) -> UsageTotals {
        UsageTotals {
            cost_usd: cost,
            requests: 1,
            ..Default::default()
        }
    }

    #[test]
    fn token_details_are_their_own_field() {
        let now: jiff::Zoned = "2026-11-13T10:00:00+08:00[Asia/Taipei]".parse().unwrap();
        let p = manual_period(ManualRange::Today, &now).unwrap();
        let mut data = ReportData {
            totals: usage(1.0),
            ..Default::default()
        };
        data.totals.tokens = TokenCounts {
            input: 1_500,
            output: 500,
            cache_creation: 0,
            cache_read: 8_000,
            ..Default::default()
        };
        let mut content = ReportContent {
            tokens: true,
            ..Default::default()
        };
        let card = render(&data, &p, "Asia/Taipei", &content, Language::ZhTw).remove(0);
        assert_eq!(card.fields[0].name, "Token 明細");
        assert_eq!(
            card.fields[0].value,
            "• 輸入: **1.5K** · 15.0%\n• 輸出: **500** · 5.0%\n• 快取寫入: **0** · 0.0%\n• 快取讀取: **8.0K** · 80.0%"
        );
        content.tokens = false;
        let card = render(&data, &p, "Asia/Taipei", &content, Language::ZhTw).remove(0);
        assert!(card.fields.iter().all(|f| f.name != "Token 明細"));
    }

    #[test]
    fn previous_line_formats() {
        let prev = |cost: f64, partial: bool| crate::report::Previous {
            label: "2026-10".into(),
            totals: usage(cost),
            partial,
        };
        assert_eq!(
            previous_line(&EN, 135.0, &prev(120.0, false)),
            "Previous period 2026-10: $120.00 · **+12.5%** (+$15.00)"
        );
        assert_eq!(
            previous_line(&ZH_TW, 90.0, &prev(120.0, true)),
            "上一期 2026-10（同一時間點為止）：$120.00 · **-25.0%** (-$30.00)"
        );
        let none = crate::report::Previous {
            label: "2026-10".into(),
            totals: UsageTotals::default(),
            partial: false,
        };
        assert_eq!(
            previous_line(&EN, 5.0, &none),
            "Previous period 2026-10: no usage"
        );
    }

    #[test]
    fn filter_line() {
        let now: jiff::Zoned = "2026-11-13T10:00:00+08:00[Asia/Taipei]".parse().unwrap();
        let p = manual_period(ManualRange::Today, &now).unwrap();
        let mut content = ReportContent::default();
        content.filter.machines = vec!["desktop".into()];
        content.filter.sources = vec![Source::Codex, Source::ClaudeCode];
        let data = ReportData::default();
        let card = render(&data, &p, "Asia/Taipei", &content, Language::En).remove(0);
        assert!(
            card.description
                .contains("_Only: desktop · Claude Code, Codex_")
        );
    }

    #[test]
    fn model_listing() {
        let models: Vec<(String, UsageTotals)> = [5.0, 2.0, 0.5, 0.1]
            .iter()
            .enumerate()
            .map(|(i, c)| (format!("m{i}"), usage(*c)))
            .collect();
        let lines = |l| model_lines(&EN, &models, l, false);
        assert_eq!(lines(ModelListing::All).len(), 4);
        let top = lines(ModelListing::Top(2));
        assert_eq!(top.len(), 3);
        assert!(top[2].contains("Other") && top[2].contains("$0.60"));
        let min = lines(ModelListing::MinCost(1.0));
        assert_eq!(min.len(), 3);
        assert!(min[1].contains("m1"));
        // 全部列出但超過欄位長度時，最後的模型併入「其他」。
        let many: Vec<(String, UsageTotals)> = (0..100)
            .map(|i| {
                (
                    format!("model-with-a-long-name-{i:03}"),
                    usage(100.0 - i as f64),
                )
            })
            .collect();
        let all = model_lines(&EN, &many, ModelListing::All, true);
        let length: usize = all.iter().map(|l| l.chars().count() + 1).sum();
        assert!(length <= FIELD_VALUE_LIMIT);
        assert!(all.last().unwrap().contains("Other"));
    }

    #[test]
    fn expanded_models_use_several_messages() {
        let now: jiff::Zoned = "2026-11-13T10:00:00+08:00[Asia/Taipei]".parse().unwrap();
        let p = manual_period(ManualRange::Today, &now).unwrap();
        let data = |n: usize| ReportData {
            totals: usage(1.0),
            by_model: (0..n)
                .map(|i| {
                    (
                        format!("model-with-a-long-name-{i:03}"),
                        usage(1000.0 - i as f64),
                    )
                })
                .collect(),
            ..Default::default()
        };
        let mut content = ReportContent {
            models: ModelListing::All,
            expand_models: true,
            ..Default::default()
        };
        let listed = |cards: &[Card]| -> Vec<String> {
            cards
                .iter()
                .flat_map(|c| &c.fields)
                .filter(|f| f.name.starts_with("各模型"))
                .flat_map(|f| f.value.lines().map(String::from).collect::<Vec<_>>())
                .collect()
        };
        let render = |d: &ReportData, c: &ReportContent| {
            super::render(d, &p, "Asia/Taipei", c, Language::ZhTw)
        };
        // 剛好 256 個：全部列出，沒有「其他」。
        let cards = render(&data(256), &content);
        assert!(cards.len() > 1);
        assert!(cards[0].title.ends_with(&format!("(1/{})", cards.len())));
        assert_eq!(cards[0].fields[0].name, "各模型");
        assert_eq!(cards[0].fields[1].name, "各模型（續）");
        let lines = listed(&cards);
        assert_eq!(lines.len(), 256);
        assert!(lines[255].contains("-255"));
        // 超過 256 個：多的併入「其他」。
        let lines = listed(&render(&data(300), &content));
        assert_eq!(lines.len(), 257);
        assert!(lines[256].contains("其他"));
        // 內容少時仍是一則，標題不加頁碼。
        let cards = render(&data(3), &content);
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].title, "用量報告");
        // 沒勾選時維持一則。
        content.expand_models = false;
        assert_eq!(render(&data(256), &content).len(), 1);
    }

    #[test]
    fn compact_numbers() {
        assert_eq!(compact(999), "999");
        assert_eq!(compact(1_500), "1.5K");
        assert_eq!(compact(2_500_000), "2.5M");
    }
}
