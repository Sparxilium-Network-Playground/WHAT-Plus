# .cowork 索引

| 檔案 | 摘要 | 關鍵字 |
|------|------|--------|
| `decisions/architecture.md` | 三個元件、全程 SSH 不開 HTTP、角色與 TOFU、Discord 只發不收 | architecture, ssh, russh, role, admin, agent, tofu, discord |
| `decisions/accepted-risks.md` | 使用者已接受的風險與已知限制（區網 port、無 passphrase、Docker Desktop IP、tunnel） | risk, security, allowlist, docker-desktop, passphrase |
| `decisions/server-side-pricing.md` | 費用只在伺服器算，自動更新預設關閉，協定 2 | pricing, litellm, protocol, reprice |
| `decisions/remote-agents-websocket.md` | 外網來源端：WebSocket 包 SSH＋Cloudflare Tunnel/Access；比較過的方案；客戶端只唯讀 | websocket, cloudflare, tunnel, access, remote |
| `decisions/third-party-http-api.md` | 第三方 App 用 HTTP API 回報用量：不做，及日後可沿用的判斷 | http, api, third-party, bearer, source |
| `decisions/agent-memory.md` | 來源端 OOM 原因、mem_limit 2048m、上傳後 malloc_trim | memory, oom, mem_limit, malloc_trim, ccusage |
| `decisions/client-ui.md` | 客戶端外觀、發送／排程頁選用 A 版的理由、原位確認、上次結果 | ui, slint, theme, skin, push, schedule, preview |
| `decisions/client-export.md` | 匯出獨立成模組、「匯出」頁、總表與篩選的設計、驗證結果 | export, filter, csv, xlsx, excel, rust_xlsxwriter, detail |
| `decisions/server-data-location.md` | 伺服器設定在 /etc/whatplus、資料在 /srv/whatplus-server；搬移舊安裝與 tunnel token 改用檔案 | deploy, srv, etc, setup, migration, token |
| `verification/pricing-and-initial.md` | 初版與伺服器計價的實測結果、仍未驗證的項目 | test, docker, pricing, verification |
| `verification/remote-agents-and-status.md` | WebSocket 入口、唯讀狀態、token 檢查、記憶體的驗證結果 | test, websocket, status, memory, verification |
| `verification/client-ui.md` | 0.2.16～0.2.19 新介面的截圖與操作驗證、未確認項目 | test, ui, screenshot, schedule, verification |
| `verification/server-data-location.md` | 伺服器資料位置與搬移的測試結果、未確認項目 | test, setup, docker, migration, verification |
