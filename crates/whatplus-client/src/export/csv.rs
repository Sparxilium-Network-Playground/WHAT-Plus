//! CSV：固定的英文欄位名稱與未經格式化的數值，方便其他工具讀取。

use super::table::{Table, Value};

/// 開頭加 BOM，Excel 才會用 UTF-8 開啟。
pub fn to_csv(table: &Table) -> String {
    let mut out = String::from("\u{feff}");
    line(&mut out, table.columns.iter().map(|c| c.id.clone()));
    for row in &table.rows {
        line(&mut out, row.iter().map(value));
    }
    out
}

fn line(out: &mut String, fields: impl Iterator<Item = String>) {
    for (i, f) in fields.enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&f);
    }
    out.push_str("\r\n");
}

fn value(v: &Value) -> String {
    match v {
        Value::Empty => String::new(),
        Value::Text(s) => text(s),
        Value::Int(n) => n.to_string(),
        Value::Usd(n) => format!("{n:.6}"),
        Value::Date(d) => d.to_string(),
        Value::Time(t) => t.strftime("%Y-%m-%d %H:%M:%S").to_string(),
    }
}

fn text(s: &str) -> String {
    // 開頭是 = + - @ 的文字加上 '，避免試算表當成公式執行。
    let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::table::col;
    use jiff::civil::date;

    #[test]
    fn writes_raw_values_and_guards_text() {
        let table = Table {
            en: "T",
            zh: "T",
            columns: vec![
                col("a", "A", "甲"),
                col("b", "B", "乙"),
                col("c", "C", "丙"),
            ],
            rows: vec![
                vec![
                    Value::text("a, \"b\""),
                    Value::text("=cmd"),
                    Value::Usd(0.0012344),
                ],
                vec![
                    Value::Int(1234567),
                    Value::Date(date(2026, 12, 5)),
                    Value::Time(date(2026, 12, 5).at(9, 8, 7, 0)),
                ],
                vec![Value::Empty, Value::Int(2), Value::Empty],
            ],
        };
        assert_eq!(
            to_csv(&table),
            "\u{feff}a,b,c\r\n\"a, \"\"b\"\"\",'=cmd,0.001234\r\n\
             1234567,2026-12-05,2026-12-05 09:08:07\r\n,2,\r\n"
        );
    }
}
