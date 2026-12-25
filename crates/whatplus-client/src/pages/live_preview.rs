//! 跟著設定自動更新的預覽：最後一次變更後稍等一下才向伺服器要，只採用最新一次的回應。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use slint::{ModelRc, Timer, TimerMode, VecModel};
use whatplus_proto::{ReportContent, Request, Response};

use crate::ctx::Ctx;
use crate::{AppWindow, Embed};

/// 預覽內容：Discord 樣式的訊息（很舊的伺服器沒有）與純文字，或錯誤訊息。
type Preview = Result<(ModelRc<Embed>, String), String>;

const DELAY: Duration = Duration::from_millis(350);

/// 0.2.20 以前的伺服器拒絕超過 50 個模型時的訊息。
const OLD_LIMIT: &str = "number of models must be between 1 and 50";

fn expands_models(request: &Request) -> bool {
    let on = |c: &ReportContent| c.by_model && c.expand_models;
    match request {
        Request::PreviewReport { content, .. } => on(content),
        Request::PreviewSchedule { schedule, .. } => on(&schedule.content),
        _ => false,
    }
}

fn too_old(ctx: &Ctx) -> String {
    ctx.t(
        "The server is too old to raise the model limit. Update the server to 0.2.21 or later, or clear \"Raise the limit\".",
        "伺服器版本太舊，不支援放寬模型上限。請把伺服器更新到 0.2.21 以上，或取消勾選「放寬上限」。",
    )
}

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
            let request = build(&ctx, &ui);
            let expanded = expands_models(&request);
            ctx.call_quiet(request, move |ctx, ui, result| {
                if generation.load(Ordering::Relaxed) != current {
                    return;
                }
                show(
                    ctx,
                    ui,
                    match result {
                        // 舊版伺服器忽略放寬上限，或仍以 50 為上限。
                        Ok(Response::Preview { embeds, .. }) if expanded && embeds.is_empty() => {
                            Err(too_old(ctx))
                        }
                        Err(e) if expanded && e.contains(OLD_LIMIT) => Err(too_old(ctx)),
                        Ok(Response::Preview {
                            text,
                            embed,
                            embeds,
                        }) => {
                            let embeds = if embeds.is_empty() {
                                embed.into_iter().collect()
                            } else {
                                embeds
                            };
                            let embeds: Vec<Embed> = embeds
                                .iter()
                                .map(|e| crate::embed::to_ui(e, ctx.zh()))
                                .collect();
                            Ok((ModelRc::new(VecModel::from(embeds)), text))
                        }
                        Ok(_) => Err("unexpected response".into()),
                        Err(e) => Err(e),
                    },
                );
            });
        });
    }
}
