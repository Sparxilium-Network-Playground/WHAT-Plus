//! 把伺服器的報告預覽轉成 Discord 樣式的 [`Embed`]。

use jiff::Zoned;
use slint::{Color, ModelRc, StyledText, VecModel};
use whatplus_proto::EmbedPreview;

use crate::{Embed, EmbedField};

/// `None`（舊版伺服器）時回傳 `valid: false`，畫面改顯示純文字。
pub fn to_ui(embed: Option<&EmbedPreview>, zh: bool) -> Embed {
    let Some(e) = embed else {
        return Embed::default();
    };
    let now = Zoned::now();
    let fields: Vec<EmbedField> = e
        .fields
        .iter()
        .map(|f| EmbedField {
            name: unescape(&f.name).into(),
            value: markdown(&f.value),
        })
        .collect();
    Embed {
        valid: true,
        title: unescape(&e.title).into(),
        description: markdown(&e.description),
        has_description: !e.description.is_empty(),
        color: Color::from_rgb_u8((e.color >> 16) as u8, (e.color >> 8) as u8, e.color as u8),
        fields: ModelRc::new(VecModel::from(fields)),
        footer: e.footer.as_str().into(),
        time: clock(&now, zh).into(),
        footer_time: if zh {
            format!("今天 {}", clock(&now, zh))
        } else {
            format!("Today at {}", clock(&now, zh))
        }
        .into(),
    }
}

/// Discord 的 Markdown 子集。解析失敗（例如資料裡有不支援的 HTML 標籤）時顯示原文。
///
/// 空行在 Markdown 是段落分隔，StyledText 不會留白；換成只有不換行空白的一行，間距才與 Discord 相近。
fn markdown(text: &str) -> StyledText {
    let text = keep_blank_lines(text);
    StyledText::from_markdown(&text).unwrap_or_else(|_| StyledText::from_plain_text(&text))
}

/// 標題與欄位名稱以純文字顯示：去掉伺服器為 Markdown 加的跳脫反斜線與 `**`。
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
            }
            _ => out.push(ch),
        }
    }
    out
}

fn keep_blank_lines(text: &str) -> String {
    text.lines()
        .map(|l| if l.trim().is_empty() { "\u{00A0}" } else { l })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Discord 的時間格式：「上午 06:00」／「6:00 AM」。
fn clock(now: &Zoned, zh: bool) -> String {
    let (hour, minute) = (now.hour(), now.minute());
    let h12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    if zh {
        let half = if hour < 12 { "上午" } else { "下午" };
        format!("{half} {h12:02}:{minute:02}")
    } else {
        let half = if hour < 12 { "AM" } else { "PM" };
        format!("{h12}:{minute:02} {half}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats() {
        let t: Zoned = "2026-12-02T06:05:00+08:00[Asia/Taipei]".parse().unwrap();
        assert_eq!(clock(&t, true), "上午 06:05");
        assert_eq!(clock(&t, false), "6:05 AM");
        let t: Zoned = "2026-12-02T00:30:00+08:00[Asia/Taipei]".parse().unwrap();
        assert_eq!(clock(&t, false), "12:30 AM");
        let t: Zoned = "2026-12-02T13:00:00+08:00[Asia/Taipei]".parse().unwrap();
        assert_eq!(clock(&t, true), "下午 01:00");
    }

    #[test]
    fn unescape_names() {
        assert_eq!(unescape(r"my\_project"), "my_project");
        assert_eq!(unescape("**Usage report**"), "Usage report");
    }

    #[test]
    fn blank_lines_are_kept() {
        assert_eq!(keep_blank_lines("a\n\nb"), "a\n\u{00A0}\nb");
        assert_eq!(keep_blank_lines("a\nb"), "a\nb");
    }

    #[test]
    fn missing_embed_falls_back() {
        assert!(!to_ui(None, true).valid);
    }
}
