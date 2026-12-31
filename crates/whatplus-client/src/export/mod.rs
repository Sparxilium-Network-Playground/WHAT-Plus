//! 匯出：把資料整理成表格（[`table`]），再寫成 CSV 或 Excel，與畫面的顯示格式無關。
//!
//! - `page`：「匯出」頁的操作
//! - `fetch`：向伺服器取資料，組成選取的工作表
//! - `summary`：由明細加總出每月、每日、專案等表格
//! - `views`：把分析頁的查詢結果轉成表格
//! - `csv`、`xlsx`：檔案格式
//! - `file`：存檔視窗與寫檔

mod choices;
mod csv;
mod fetch;
pub mod file;
mod page;
mod summary;
pub mod table;
pub mod views;
mod xlsx;

pub use csv::to_csv;
pub use page::{init, language_changed};
