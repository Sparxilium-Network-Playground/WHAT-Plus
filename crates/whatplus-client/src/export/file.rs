//! 存檔視窗與寫檔（CSV、Excel、除錯記錄共用）。

use std::path::{Path, PathBuf};

use slint::ComponentHandle;

use crate::AppWindow;
use crate::ctx::Ctx;

/// 詢問存檔位置；取消時回傳 `None`。視窗屬於主視窗，不會被它蓋住。
pub fn ask(ui: &AppWindow, name: &str, kind: &str, extension: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_parent(&ui.window().window_handle())
        .set_file_name(name)
        .add_filter(kind, &[extension])
        .save_file()
}

/// 在檔案總管開啟檔案所在的資料夾並選取它。
pub fn show_in_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // explorer 自己解析參數，路徑要整個放在引號裡（檔名不能包含引號）。
        std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()?;
    }
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}

/// 顯示存檔結果。
pub fn report(ctx: &Ctx, path: &Path, result: std::io::Result<()>) {
    let p = path.display();
    match result {
        Ok(()) => ctx.info(ctx.t(&format!("Saved to {p}"), &format!("已存到 {p}"))),
        Err(e) => ctx.error(ctx.t(
            &format!("Cannot save {p}: {e}"),
            &format!("無法儲存 {p}：{e}"),
        )),
    }
}
