# 驗證紀錄：WebSocket 入口、唯讀狀態、記憶體（2026-12-13～2026-12-17）

## WebSocket 入口（0.2.10～0.2.11）
- `ssh/tests.rs` 的 `websocket_entry_accepts_agent_keys_only`：經 WebSocket 時 TOFU 指紋與 SSH port 相同、agent 金鑰可登入、admin 與未註冊金鑰被拒。
- `ssh/ws.rs` 的 `forwarded_address_only_from_trusted_proxies`：只有對方在 `websocket.trustedProxies` 內時才採信轉送的位址。
- 使用者在 Linux 伺服器實際跑過 `setup.sh`（含第 6 步 Cloudflare Tunnel）。cloudflared 是否已連上 Cloudflare、外網來源端是否實際上傳，尚未確認。

## 唯讀狀態與用戶端版本（0.2.12～0.2.13）
- Schema 3 升級測試：版本 2 的 `key_activity` 加上 `last_seen_entry`、`last_client` 欄位，舊資料保留。
- 協定相容測試：新欄位都有 serde 預設值，新舊雙向解析成功，沒有升協定版本。
- 客戶端截圖（本機測試伺服器）：來源機器頁顯示版本與「直接連線／經由 Tunnel」；狀態頁顯示 WebSocket 入口列；狀態頁與價格表頁的長文字換行後最後一列不再被切掉。

## 設定精靈 tunnel token 檢查（2026-12-17）
- bash 版 token 檢查單獨測試：Access Client ID、Tunnel ID、整行 `docker run` 指令、拒絕後重填、確認後使用，結果都正確。
- PowerShell 版通過語法檢查，判斷邏輯單獨跑過；完整精靈與 cloudflared 記錄顯示沒有實際跑過。

## 來源端記憶體（0.2.14～0.2.15）
- 原生實測：多執行緒峰值約 1.25 GB；單執行緒約 514 MB（最大單一日誌檔 419 MB）。
- 容器 0.2.14（2048m）：上傳成功、沒有重啟；`VmHWM` 563 MB，上傳後 `VmRSS` 約 158 MB。
- 容器 0.2.15（加 `malloc_trim`）：上傳成功、沒有重啟；`VmHWM` 約 563 MB，上傳後 `VmRSS` 約 43 MB。`docker stats` 約 457 MiB，主要是檔案快取。
- `cargo test --workspace` 115 項通過，`cargo clippy --workspace --all-targets` 沒有警告。
