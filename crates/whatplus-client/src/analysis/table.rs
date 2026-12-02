//! 可排序的表格資料：每格同時保存顯示文字與排序用的值；可匯出 CSV。

use std::cmp::Ordering;

use slint::{ModelRc, StandardListViewItem, VecModel};

#[derive(Debug, Clone)]
pub enum Key {
    Num(f64),
    Text(String),
}

#[derive(Debug, Clone)]
pub struct Cell {
    pub text: String,
    pub key: Key,
}

impl Cell {
    pub fn text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            key: Key::Text(text.to_lowercase()),
            text,
        }
    }

    pub fn num(text: impl Into<String>, value: f64) -> Self {
        Self {
            text: text.into(),
            key: Key::Num(value),
        }
    }

    /// 顯示文字與排序鍵不同（例如顯示日期、以時間戳排序）。
    pub fn keyed(text: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            key: Key::Text(key.into()),
        }
    }
}

fn compare(a: &Key, b: &Key) -> Ordering {
    match (a, b) {
        (Key::Num(x), Key::Num(y)) => x.total_cmp(y),
        (Key::Text(x), Key::Text(y)) => x.cmp(y),
        (Key::Num(_), Key::Text(_)) => Ordering::Less,
        (Key::Text(_), Key::Num(_)) => Ordering::Greater,
    }
}

/// 表格內容與目前的排序設定；重新整理資料後會套用上次的排序。
#[derive(Default)]
pub struct SortableTable {
    rows: Vec<Vec<Cell>>,
    sort: Option<(usize, bool)>,
}

impl SortableTable {
    pub fn set_rows(&mut self, rows: Vec<Vec<Cell>>) {
        self.rows = rows;
        if let Some((column, ascending)) = self.sort {
            self.apply_sort(column, ascending);
        }
    }

    pub fn sort(&mut self, column: usize, ascending: bool) {
        self.sort = Some((column, ascending));
        self.apply_sort(column, ascending);
    }

    fn apply_sort(&mut self, column: usize, ascending: bool) {
        self.rows.sort_by(|a, b| {
            let ord = match (a.get(column), b.get(column)) {
                (Some(x), Some(y)) => compare(&x.key, &y.key),
                _ => Ordering::Equal,
            };
            if ascending { ord } else { ord.reverse() }
        });
    }

    pub fn model(&self) -> ModelRc<ModelRc<StandardListViewItem>> {
        let rows: Vec<ModelRc<StandardListViewItem>> = self
            .rows
            .iter()
            .map(|row| {
                let items: Vec<StandardListViewItem> = row
                    .iter()
                    .map(|c| StandardListViewItem::from(c.text.as_str()))
                    .collect();
                ModelRc::new(VecModel::from(items))
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    }
}

impl SortableTable {
    /// 目前的內容（含排序）轉成 CSV；開頭加 BOM，Excel 才會用 UTF-8 開啟。
    pub fn to_csv(&self, headers: &[String]) -> String {
        let mut out = String::from("\u{feff}");
        let line = |cells: Vec<&str>| {
            cells
                .into_iter()
                .map(csv_field)
                .collect::<Vec<_>>()
                .join(",")
        };
        out.push_str(&line(headers.iter().map(String::as_str).collect()));
        out.push_str("\r\n");
        for row in &self.rows {
            out.push_str(&line(row.iter().map(|c| c.text.as_str()).collect()));
            out.push_str("\r\n");
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

fn csv_field(text: &str) -> String {
    // 開頭是 = + - @ 的欄位加上 '，避免試算表當成公式執行。
    let text = if text.starts_with(['=', '+', '-', '@']) && text.parse::<f64>().is_err() {
        format!("'{text}")
    } else {
        text.to_string()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_quotes_and_guards_formulas() {
        let mut table = SortableTable::default();
        table.set_rows(vec![vec![
            Cell::text("a, \"b\""),
            Cell::text("=cmd"),
            Cell::num("-1.5", -1.5),
        ]]);
        let csv = table.to_csv(&["x".into(), "y".into(), "z".into()]);
        assert_eq!(csv, "\u{feff}x,y,z\r\n\"a, \"\"b\"\"\",'=cmd,-1.5\r\n");
    }

    #[test]
    fn sorts_numbers_numerically_and_keeps_sort_after_refresh() {
        let mut table = SortableTable::default();
        table.set_rows(vec![
            vec![Cell::text("b"), Cell::num("10", 10.0)],
            vec![Cell::text("a"), Cell::num("9", 9.0)],
        ]);
        table.sort(1, false);
        assert_eq!(table.rows[0][0].text, "b");
        table.set_rows(vec![
            vec![Cell::text("x"), Cell::num("1", 1.0)],
            vec![Cell::text("y"), Cell::num("100", 100.0)],
        ]);
        assert_eq!(table.rows[0][0].text, "y");
        table.sort(0, true);
        assert_eq!(table.rows[0][0].text, "x");
    }
}
