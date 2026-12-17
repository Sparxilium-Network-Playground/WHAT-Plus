# 整體架構與通訊（2026-11-13 確認，2026-12-17 更新）

實作細節以 `docs/PROJECT-DEV.md` 為準；這裡只記決策與理由。

## 元件
- 三個元件，全部 Rust、同一個 workspace：
  - `whatplus-server`：Docker（Linux 容器），SSH 服務、SQLite、排程、Discord Bot。
  - `whatplus-agent`：Docker（Linux 容器），唯讀掛載 `.claude`／`.codex`／`.gemini`，定期上傳。
  - `whatplus-client`：Slint 單一 EXE，只做 Windows。
- 用量讀取沿用 ccusage（git 依賴，鎖定 commit），不自己寫日誌解析。

## 通訊
- 全程 SSH（russh），只接受自訂 subsystem `whatplus`，內容是長度前綴 JSON。不提供 shell、exec、轉發。
- 決策：**不開 HTTP API**。理由：只維護一套驗證（Ed25519 公鑰＋角色＋IP 白名單），攻擊面最小。
  - 例外：可選的 WebSocket 入口（見 `remote-agents-websocket.md`），裡面仍是同一套 SSH。
- 只用 Ed25519 公鑰，不支援密碼。角色 `admin`／`agent`；客戶端可以管理 agent 公鑰，**不能新增 admin**（admin 只能在伺服器 TUI 或設定精靈註冊），避免客戶端被盜用時擴大權限。
- 伺服器 host key 第一次啟動時產生；來源端與客戶端用 TOFU，指紋不符就拒絕。
- Fail-closed：沒有啟用中的 admin 公鑰時拒絕所有連線、不排程。

## 資料
- 來源端上傳**原始紀錄**加計價原始資料（`PricingInput`），費用由伺服器算（見 `server-side-pricing.md`）。
- 去重：`(agent_id, record_key)`，`record_key` 由內容雜湊而來，重送會覆寫不會重複。
- 設定變更一律在 transaction 內 `revision + 1`，daemon 依 revision 重新載入。

## Discord
- Bot Token 只在伺服器的設定精靈設定，存成 secret 檔；客戶端拿不到也改不了。
- Bot 只發訊息：不註冊指令、不監聽、不用 privileged intent；內容一律經 sanitize，`allowed_mentions` 為空。

## 語言
- 伺服器與來源端（TUI、log、錯誤訊息）英文；客戶端繁中／English；Discord 報告依頻道設定的語言。
