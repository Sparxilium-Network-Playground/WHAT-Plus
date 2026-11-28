//! 匯出除錯記錄：客戶端資訊與最近的動作，加上伺服器的除錯資料（已連線時），存成一個文字檔。
//!
//! 不含私鑰、passphrase 或 Discord token；金鑰只記錄檔名。

use std::fmt::Write;
use std::path::{Path, PathBuf};

use slint::ComponentHandle;
use whatplus_proto::{Request, Response};

use crate::ctx::Ctx;
use crate::{AppWindow, StatusBar, debug_log};

pub fn export(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let name = format!(
        "whatplus-debug-{}.txt",
        jiff::Zoned::now().strftime("%Y%m%d-%H%M%S")
    );
    let Some(path) = rfd::FileDialog::new()
        .set_file_name(&name)
        .add_filter("Text", &["txt"])
        .save_file()
    else {
        return;
    };
    let client = client_section(ctx, &ui);
    if !ui.global::<StatusBar>().get_connected() {
        let note = "not connected; connect to include the server diagnostics".to_string();
        write(ctx, &path, &client, &note);
        return;
    }
    ctx.info(ctx.t(
        "Collecting the server diagnostics…",
        "正在收集伺服器的除錯資料…",
    ));
    let ctx2 = ctx.clone();
    ctx.backend.spawn(
        ctx.backend.request(Request::GetDiagnostics),
        move |result| {
            let server = match result {
                Ok(Response::Diagnostics { text }) => text,
                Ok(_) => "unexpected response from the server".to_string(),
                Err(e) => format!("not available: {e}"),
            };
            write(&ctx2, &path, &client, &server);
        },
    );
}

fn client_section(ctx: &Ctx, ui: &AppWindow) -> String {
    let s = ctx.settings();
    let bar = ui.global::<StatusBar>();
    let addr = format!("{}:{}", s.host, s.port);
    let key_file = Path::new(&s.key_path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "-".into());
    let mut out = String::new();
    let _ = writeln!(out, "# Client");
    let _ = writeln!(out, "version: {}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out, "protocol: {}", whatplus_proto::PROTOCOL_VERSION);
    let _ = writeln!(
        out,
        "os: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(out, "language: {}  theme: {}", s.language, s.theme);
    let _ = writeln!(out, "server: {addr}");
    let _ = writeln!(
        out,
        "trusted fingerprint: {}",
        s.known_hosts.get(&addr).map(String::as_str).unwrap_or("-")
    );
    let _ = writeln!(out, "key file: {key_file}");
    let _ = writeln!(
        out,
        "connected: {} {}",
        bar.get_connected(),
        bar.get_connected_as()
    );
    let _ = writeln!(out, "\n## Client log");
    for line in debug_log::all() {
        let _ = writeln!(out, "{line}");
    }
    out
}

fn write(ctx: &Ctx, path: &PathBuf, client: &str, server: &str) {
    let text = format!(
        "WHAT Plus debug export {}\n\n{client}\n# Server diagnostics\n{server}\n",
        jiff::Zoned::now().strftime("%Y-%m-%d %H:%M:%S %:z")
    );
    match std::fs::write(path, text) {
        Ok(()) => ctx.info(ctx.t(
            &format!("Debug log saved to {}", path.display()),
            &format!("除錯記錄已存到 {}", path.display()),
        )),
        Err(e) => ctx.error(ctx.t(
            &format!("Cannot save {}: {e}", path.display()),
            &format!("無法儲存 {}：{e}", path.display()),
        )),
    }
}
