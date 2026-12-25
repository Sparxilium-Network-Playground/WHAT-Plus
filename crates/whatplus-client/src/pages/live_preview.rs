//! 跟著設定自動更新的預覽：最後一次變更後稍等一下才向伺服器要，只採用最新一次的回應。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use slint::{Timer, TimerMode};
use whatplus_proto::{Request, Response};

use crate::ctx::Ctx;
use crate::{AppWindow, Embed};

/// 預覽內容：Discord 樣式與純文字，或錯誤訊息。
type Preview = Result<(Embed, String), String>;

const DELAY: Duration = Duration::from_millis(350);

#[derive(Default)]
pub struct LivePreview {
    timer: Timer,
    /// 每次變更加一；回應到達時若已經不是最新的就丟棄。
    generation: Arc<AtomicU64>,
}

impl LivePreview {
    /// 安排一次更新。`build` 在等待結束後才執行，讀到的是當時的設定。
    pub fn schedule(
        &self,
        ctx: &Ctx,
        build: fn(&Ctx, &AppWindow) -> Request,
        show: fn(&Ctx, &AppWindow, Preview),
    ) {
        let current = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let generation = self.generation.clone();
        let ctx = ctx.clone();
        self.timer.start(TimerMode::SingleShot, DELAY, move || {
            let Some(ui) = ctx.ui.upgrade() else { return };
            let generation = generation.clone();
            ctx.call_quiet(build(&ctx, &ui), move |ctx, ui, result| {
                if generation.load(Ordering::Relaxed) != current {
                    return;
                }
                show(
                    ctx,
                    ui,
                    match result {
                        Ok(Response::Preview { text, embed }) => {
                            Ok((crate::embed::to_ui(embed.as_ref(), ctx.zh()), text))
                        }
                        Ok(_) => Err("unexpected response".into()),
                        Err(e) => Err(e),
                    },
                );
            });
        });
    }
}
