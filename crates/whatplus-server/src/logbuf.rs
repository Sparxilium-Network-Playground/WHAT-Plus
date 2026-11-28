//! 最近的 log 留在記憶體中（不寫檔），讓管理客戶端可以匯出除錯資料。

use std::collections::VecDeque;
use std::io;
use std::sync::{Mutex, OnceLock};

use tracing_subscriber::fmt::MakeWriter;

/// 最多保留的行數（約數百 KB）。
const MAX_LINES: usize = 2000;

static LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();

fn lines() -> &'static Mutex<VecDeque<String>> {
    LINES.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_LINES)))
}

fn push(text: &str) {
    let mut buf = lines().lock().unwrap_or_else(|p| p.into_inner());
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        if buf.len() == MAX_LINES {
            buf.pop_front();
        }
        buf.push_back(line.to_string());
    }
}

/// 最近的 `max` 行（由舊到新）。
pub fn recent(max: usize) -> Vec<String> {
    let buf = lines().lock().unwrap_or_else(|p| p.into_inner());
    buf.iter()
        .skip(buf.len().saturating_sub(max))
        .cloned()
        .collect()
}

/// 給 `tracing_subscriber::fmt` 用的 writer：每個事件寫完後存進緩衝區。
#[derive(Clone, Copy, Default)]
pub struct LogBuffer;

pub struct EventWriter(Vec<u8>);

impl io::Write for EventWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for EventWriter {
    fn drop(&mut self) {
        push(&String::from_utf8_lossy(&self.0));
    }
}

impl<'a> MakeWriter<'a> for LogBuffer {
    type Writer = EventWriter;

    fn make_writer(&'a self) -> Self::Writer {
        EventWriter(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn keeps_recent_lines() {
        for i in 0..(MAX_LINES + 5) {
            let mut w = LogBuffer.make_writer();
            writeln!(w, "line {i}").unwrap();
        }
        let last = recent(3);
        assert_eq!(last.len(), 3);
        assert_eq!(last[2], format!("line {}", MAX_LINES + 4));
        assert_eq!(recent(usize::MAX).len(), MAX_LINES);
    }
}
