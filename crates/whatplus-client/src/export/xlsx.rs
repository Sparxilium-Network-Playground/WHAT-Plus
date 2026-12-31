//! Excel 活頁簿：每張表一個工作表，數字與日期都是可以計算的儲存格。

use anyhow::{Context, Result, bail};
use rust_xlsxwriter::{Color, ExcelDateTime, Format, Workbook, Worksheet};

use super::table::{Table, Value};

/// Excel 一個工作表最多的列數。
const MAX_ROWS: usize = 1_048_576;
/// 計算欄寬時看前面幾列。
const WIDTH_ROWS: usize = 500;

struct Formats {
    header: Format,
    int: Format,
    usd: Format,
    date: Format,
    time: Format,
}

pub fn to_xlsx(tables: &[Table], zh: bool) -> Result<Vec<u8>> {
    let num = |f: &str| Format::new().set_num_format(f);
    let formats = Formats {
        header: Format::new()
            .set_bold()
            .set_background_color(Color::RGB(0xE7E9EE)),
        int: num("#,##0"),
        usd: num("$#,##0.00"),
        date: num("yyyy-mm-dd"),
        time: num("yyyy-mm-dd hh:mm"),
    };
    let mut book = Workbook::new();
    for table in tables {
        let name = if zh { table.zh } else { table.en };
        sheet(book.add_worksheet(), table, name, zh, &formats)
            .with_context(|| format!("sheet \"{name}\""))?;
    }
    Ok(book.save_to_buffer()?)
}

fn sheet(ws: &mut Worksheet, table: &Table, name: &str, zh: bool, f: &Formats) -> Result<()> {
    if table.rows.len() >= MAX_ROWS {
        bail!("too many rows for Excel; choose a shorter range or CSV");
    }
    ws.set_name(name)?;
    ws.set_freeze_panes(1, 0)?;
    for (c, column) in table.columns.iter().enumerate() {
        let c = c as u16;
        let title = if zh { &column.zh } else { &column.en };
        ws.write_string_with_format(0, c, title, &f.header)?;
        let widest = table
            .rows
            .iter()
            .take(WIDTH_ROWS)
            .filter_map(|r| r.get(c as usize))
            .map(value_width)
            .chain([text_width(title) + 3])
            .max()
            .unwrap_or(8);
        ws.set_column_width(c, widest.clamp(8, 60) as f64 + 1.0)?;
    }
    for (r, row) in table.rows.iter().enumerate() {
        let r = r as u32 + 1;
        for (c, value) in row.iter().enumerate() {
            write(ws, r, c as u16, value, f)?;
        }
    }
    if !table.rows.is_empty() && !table.columns.is_empty() {
        ws.autofilter(
            0,
            0,
            table.rows.len() as u32,
            table.columns.len() as u16 - 1,
        )?;
    }
    Ok(())
}

fn write(ws: &mut Worksheet, r: u32, c: u16, value: &Value, f: &Formats) -> Result<()> {
    match value {
        Value::Empty => {}
        // 一律寫成文字儲存格，不會被當成公式。
        Value::Text(s) => {
            ws.write_string(r, c, s)?;
        }
        Value::Int(n) => {
            ws.write_number_with_format(r, c, *n as f64, &f.int)?;
        }
        Value::Usd(n) => {
            ws.write_number_with_format(r, c, *n, &f.usd)?;
        }
        Value::Date(d) => {
            let d = ExcelDateTime::from_ymd(d.year() as u16, d.month() as u8, d.day() as u8)?;
            ws.write_datetime_with_format(r, c, &d, &f.date)?;
        }
        Value::Time(t) => {
            let d = ExcelDateTime::from_ymd(t.year() as u16, t.month() as u8, t.day() as u8)?
                .and_hms(t.hour() as u16, t.minute() as u8, t.second() as f64)?;
            ws.write_datetime_with_format(r, c, &d, &f.time)?;
        }
    }
    Ok(())
}

fn value_width(v: &Value) -> usize {
    match v {
        Value::Empty => 0,
        Value::Text(s) => text_width(s),
        // 含千分位。
        Value::Int(n) => n.to_string().len() * 4 / 3 + 1,
        Value::Usd(_) => 12,
        Value::Date(_) => 10,
        Value::Time(_) => 16,
    }
}

/// 中日韓文字算兩格寬。
fn text_width(s: &str) -> usize {
    s.chars()
        .map(|c| if c as u32 >= 0x2E80 { 2 } else { 1 })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::table::col;
    use jiff::civil::date;

    #[test]
    fn writes_a_workbook_with_every_value_kind() {
        let table = |en, zh| Table {
            en,
            zh,
            columns: vec![col("a", "A", "甲"), col("b", "B", "乙")],
            rows: vec![
                vec![Value::text("=1+1"), Value::Int(5)],
                vec![Value::Usd(0.5), Value::Int(2)],
                vec![
                    Value::Date(date(2026, 12, 5)),
                    Value::Time(date(2026, 12, 5).at(9, 0, 0, 0)),
                ],
                vec![Value::Empty],
            ],
        };
        let bytes = to_xlsx(&[table("One", "一"), table("Two", "二")], true).unwrap();
        assert_eq!(&bytes[..2], b"PK");
        // 工作表名稱不能重複。
        assert!(to_xlsx(&[table("One", "一"), table("One", "一")], false).is_err());
    }
}
