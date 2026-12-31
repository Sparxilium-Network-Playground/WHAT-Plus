//! 可排序的表格資料：每格同時保存顯示文字與排序用的值。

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
    /// （查詢結果中的索引, 內容）。
    rows: Vec<(usize, Vec<Cell>)>,
    sort: Option<(usize, bool)>,
}

impl SortableTable {
    pub fn set_rows(&mut self, rows: Vec<Vec<Cell>>) {
        self.rows = rows.into_iter().enumerate().collect();
        if let Some((column, ascending)) = self.sort {
            self.apply_sort(column, ascending);
        }
    }

    pub fn sort(&mut self, column: usize, ascending: bool) {
        self.sort = Some((column, ascending));
        self.apply_sort(column, ascending);
    }

    fn apply_sort(&mut self, column: usize, ascending: bool) {
        self.rows.sort_by(|(_, a), (_, b)| {
            let ord = match (a.get(column), b.get(column)) {
                (Some(x), Some(y)) => compare(&x.key, &y.key),
                _ => Ordering::Equal,
            };
            if ascending { ord } else { ord.reverse() }
        });
    }

    /// 目前的排序：每一列在查詢結果中的索引。
    pub fn order(&self) -> Vec<usize> {
        self.rows.iter().map(|(i, _)| *i).collect()
    }

    pub fn model(&self) -> ModelRc<ModelRc<StandardListViewItem>> {
        let rows: Vec<ModelRc<StandardListViewItem>> = self
            .rows
            .iter()
            .map(|(_, row)| {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_numbers_numerically_and_keeps_sort_after_refresh() {
        let mut table = SortableTable::default();
        table.set_rows(vec![
            vec![Cell::text("b"), Cell::num("10", 10.0)],
            vec![Cell::text("a"), Cell::num("9", 9.0)],
        ]);
        table.sort(1, false);
        assert_eq!(table.rows[0].1[0].text, "b");
        table.set_rows(vec![
            vec![Cell::text("x"), Cell::num("1", 1.0)],
            vec![Cell::text("y"), Cell::num("100", 100.0)],
        ]);
        assert_eq!(table.rows[0].1[0].text, "y");
        table.sort(0, true);
        assert_eq!(table.rows[0].1[0].text, "x");
        assert_eq!(table.order(), [0, 1]);
    }
}
