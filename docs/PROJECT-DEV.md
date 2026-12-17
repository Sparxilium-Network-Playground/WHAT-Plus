# 開發說明

> 最後修改：2026-11-29

使用者文件：[INSTALL.md](INSTALL.md)（安裝、更新、常見問題）、[CLIENT-GUIDE.md](CLIENT-GUIDE.md)、[SERVER-TUI.md](SERVER-TUI.md)、[AGENT-TUI.md](AGENT-TUI.md)。原始設計草案見 [DESIGN.md](DESIGN.md)。

修改設定精靈、TUI 或客戶端畫面時，要同步更新對應的使用者文件。

## 建置與檢查

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
cargo build --release -p whatplus-client
```

- 價格快照：`.cargo/config.toml` 把 `CCUSAGE_PRICING_JSON_PATH` 指向 `vendor/pricing/litellm-pricing.json`（LiteLLM 原始檔，2026-11-28 下載），建置時不連網。ccusage 打包時只保留 Claude／OpenAI 系列；Gemini 等其他模型的內建價格來自 ccusage 自帶的 models.dev 快照，較新的模型（例如 `gemini-4-hydrogen`）要「立即更新」下載價格表後才有價格。更新這個檔案：把伺服器下載的 `pricing/litellm-pricing.json` 複製過來即可。
- Docker image：`docker build --target server .`、`docker build --target agent .`（同一個 `Dockerfile`）。
- russh 使用 `ring` 後端（`default-features = false`）。預設的 aws-lc-sys 在 Windows 需要 NASM，無法建置。
- SQLite 使用 `sqlite` crate，不用 rusqlite。ccusage 的 Antigravity adapter 已經連結 `sqlite3`，同一個 workspace 只能有一個連結 `sqlite3` 的套件。`whatplus-server/src/db/sql.rs` 是它的薄包裝。

## 架構

```
                SSH (russh)，subsystem "whatplus"，長度前綴 JSON
whatplus-agent ───────────────────────────┐
  (Docker, 每台電腦)                       ▼
  what-sources → UsageRecord ──Upload──▶ whatplus-server (Docker) ──REST──▶ Discord
                                           │ SQLite、排程、報告
whatplus-client ──Status/Schedules/...─────┘  ▲
  (Slint, Windows)                            │ 同一個資料庫
                              whatplus-server admin (TUI, docker compose exec)
```

| Crate | 職責 |
|---|---|
| `what-core`、`what-sources`、`what-pricing` | 資料模型（含 `PricingInput`）、ccusage 轉接（只產生未計價的紀錄）、價格表與計價（`PricingTable::price`）、列出與搜尋模型單價（`catalog.rs`，`PricingTable::search`） |
| `what-query` | 用量分析（總覽、期間報表、專案、Session、計費區塊）；結果型別可序列化，伺服器計算、客戶端顯示 |
| `whatplus-proto` | `Request` / `Response`、資料型別、封包（4 bytes 長度＋JSON，上限 16 MB） |
| `whatplus-ssh` | 金鑰掃描／解析／產生（只支援 Ed25519）、指紋、IP 白名單、用戶端連線（TOFU）、`ws`：SSH over WebSocket（用戶端可帶 Cloudflare Access service token；`WsIo` 把 WebSocket 包成位元組串流給 russh，送出時每個 message 最多 64 KiB） |
| `whatplus-term` | 伺服器與來源端 TUI 共用的純文字繪製（GitStatus 風格） |
| `whatplus-server` | daemon（`run`）與 Admin TUI（`admin`） |
| `whatplus-agent` | 上傳（`run`）與設定 TUI（`admin`） |
| `whatplus-client` | Slint 管理客戶端 |

### 伺服器（`whatplus-server/src`）

| 模組 | 職責 |
|---|---|
| `config` | `config.conf`（key=value，有 `config.version`）；secret 只存路徑 |
| `db/` | 所有 SQL。設定變更一律經 `Store::mutate`（transaction + `revision + 1`）。`schema.sql`、`PRAGMA user_version` |
| `auth` | 公鑰＋白名單快照，依 revision 重新載入（對應 GitStatus 的 RuleSetHolder） |
| `ssh/` | `mod.rs`：自己 accept TCP，**握手前**檢查白名單與「至少一把 admin」（`Gate`）；`handler.rs`：russh Handler（`Entry::WebSocket` 只接受 agent 金鑰）；`session.rs`：一問一答迴圈；`ws.rs`：可選的 WebSocket 入口（`websocket.port`），通過同一個 `Gate` 後升級 WebSocket，再跑同一套 SSH。TCP 對方在 `websocket.trustedProxies` 內時，個別金鑰的 IP 限制與紀錄改用 `CF-Connecting-IP`／`X-Forwarded-For` 的位址 |
| `api/` | 請求處理，依角色限制（agent 只能 `Upload` / `UploadState`） |
| `report/` | `period`（期間與排程時間）、`aggregate`（彙總）、`format`（en / zh-TW 措辭，產生 `Card`）、`card`（報告卡片：標題、說明、欄位、顏色；`fit()` 套用 Discord embed 長度上限，`to_text()` 給客戶端預覽）。報告以一則 embed 發送，Bot 需要 Embed Links 權限 |
| `pricing/` | 伺服器計價。`mod.rs`：目前的價格表（`RwLock<Arc<PricingTable>>`），上傳時 `price_records`；`update` 下載 LiteLLM 價格表（`what_pricing::fetch_update`，存到 `pricing.dir`，預設資料庫旁的 `pricing/`）後換表並 `reprice_all`；啟動時價格表識別字串（`built-in:<版本>:<快照雜湊>`／`downloaded:<時間>`）與 `runtime_status` 不同就重新計價；快照雜湊來自 `what_pricing::embedded_snapshot_id`，同一版本號換了內建價格表也會重新計價。`auto.rs`：每分鐘檢查每日自動更新（設定存在 `server_setting`，預設關閉；設定儲存前的觸發時間不算） |
| `delivery`、`scheduler` | 產生並發送報告；排程每 30 秒檢查。手動推送可用 `SendReport.language` 覆蓋各頻道的語言（`None`＝各頻道自己的語言，欄位可省略以相容舊客戶端） |
| `discord/` | REST（列出 Server／頻道、發 embed 訊息，`allowed_mentions` 為空）；`gateway` 只在第一次啟動時 Identify 一次 |
| `sanitize` | 資料值進 Discord 前：移除控制字元與 bidi 控制字元、跳脫 Markdown、中和 `@`、截斷 |
| `tui/` | Admin TUI：Authorized keys、Import keys、Network allowlist、System status、Restart service |
| `setup_cli` | `whatplus-server setup` 的 `status`、`scan`、`check`、`add-key`、`allow`：給設定精靈呼叫的非互動指令，輸出 `key=value` 或 Tab 分隔欄位。`check` 從 stdin 讀 `label<Tab>公鑰行`：精靈在主機上讀取 `keys/` 與 `~/.ssh`（容器只掛載 `keys/`），選中 `~/.ssh` 的金鑰時把公鑰行複製到 `keys/` 再 `add-key` |

### 來源端（`whatplus-agent/src`）

- `collect`：呼叫 `what_sources::all_sources()` 讀取未計價的紀錄（`LoadedUsage::records()`），每筆附上 `PricingInput`。來源端不依賴 `what-pricing`。
- `snapshot`：容器內唯讀掛載的 Antigravity SQLite（WAL）無法與主機的寫入端共用 `-shm`，會讀到過期內容。設定 `WHATPLUS_ANTIGRAVITY_SNAPSHOT`（image 預設 `/tmp/whatplus-antigravity`）時，讀取前先把 `*.db`／`*.db-wal` 複製到該目錄（只複製大小或時間有變的檔案），再讓 ccusage 讀快照。`run` 與 `admin` 各用一個子目錄。
- `upload`：先問伺服器這台機器最新一筆**附有計價資料**的紀錄時間（`UploadState.latest_priced`），往前 24 小時起重送（伺服器以內容去重），分批送出，每批最多 2000 筆。伺服器沒有資料，或只有舊版來源端上傳的紀錄時全部上傳。
- `daemon`：每 30 秒讀一次 `agent.json`，間隔到了就上傳。伺服器位址、私鑰、已確認的指紋三者缺一就不連線。
- `tui/`：Server address、Private key（掃描或產生）、Verify server（TOFU）、Upload interval、Upload now、Re-send all、Show local usage sources。
- `config`：`agent.json` 以 0600 寫入（含 Access token）。`Host` 是網址或設定了 `access_client_id` 時經由 WebSocket 連線（`AgentConfig::tunnel`）。
- `setup_cli`：`whatplus-agent setup status|server|access|key|probe|trust|interval|sources`，給設定精靈呼叫。`access <client-id>` 從 stdin 讀 client secret。`trust` 的結束代碼：0 成功、3 金鑰被拒、4 是 admin 金鑰、5 指紋改變。
- 記憶體：image 設定 `WHAT_SOURCES_SINGLE_THREAD=1`，ccusage 一次只讀一個日誌檔。預設每個 CPU 核心同時讀入一整個檔案，100 MB 以上的 Claude 日誌會讓峰值到 840 MB，超過 `mem_limit: 512m` 被 OOM kill；單執行緒約 160 MB。
  ccusage 用 `fs::read` 一次讀入整個檔案，所以單執行緒的峰值約等於「最大的單一日誌檔＋100 MB」。實測一個 419 MB 的 Claude 對話檔讓峰值到 514 MB，超過 512m 後每次讀取都被 OOM kill（容器每十幾秒重啟、沒有任何記錄），因此 `mem_limit` 調為 2048m。

### 客戶端（`whatplus-client`）

```
ui/
  app.slint            主視窗：自訂標題列＋側邊導覽（依面板）＋頁面；視窗沒有系統外框（no-frame），邊緣有調整大小的細條
  state.slint          前後端介面：每頁一個 global；Nav 有目前的面板（分析／管理）與側邊欄開關
  analysis_state.slint 分析面板的 global（篩選、總覽、報表、專案／Session、計費區塊）
  theme.slint          色彩與尺寸
  widgets/             common（PageFrame、FormRow、CheckList、ContentOptions、ListRow）、sidebar、title_bar（WindowCtl）、analysis（統計卡、頁首篩選、目前區塊卡片）、bar_chart、pie_chart（環圈圖：每塊的 SVG path 由 `src/analysis/share.rs` 算好，Slint 用 `Path` 疊起來）、range_bar（總覽的範圍快速選擇與自訂日期，用 std-widgets 的 `DatePickerPopup`）、confirm_dialog、discord_embed
  pages/               每頁一個檔案
lang/zh_TW/LC_MESSAGES/whatplus-client.po
src/
  main.rs              啟動
  backend.rs           背景 tokio runtime、SSH 連線（閒置斷線時自動重連一次）
  ctx.rs               各頁共用狀態；`Ctx::call` 送請求並把結果帶回 UI 執行緒
  settings.rs          client.json（%APPDATA%\WHATPlus\config；WHATPLUS_CLIENT_CONFIG 可覆寫，測試用）
  convert.rs           協定型別 ↔ Slint 結構
  i18n.rs              Rust 端文字的中英文
  window.rs            標題列的視窗操作（winit：drag_window、drag_resize_window、最大化／最小化）
  analysis/            分析面板：送 Analyze 請求、把結果畫到各頁、表格排序與匯出 CSV
  pages/               每頁一個 controller
```

- `.slint` 字串用 `@tr("English")`，翻譯放 `.po`（不使用 msgctxt）。新增或修改 `@tr` 後要同步更新 `.po`。
- 確認對話框（刪除、立即發送）用程式內的 `widgets/confirm_dialog.slint`，顏色跟著深淺色主題；系統訊息框在深色主題下是白色的。對話框不阻塞事件迴圈，`pages/confirm.rs` 保存按下確認後要執行的 closure。只有 UI 建立前的啟動錯誤仍用系統訊息框。
- 視窗沒有系統外框，`window.rs` 在第一個視窗事件時請 DWM 畫圓角（`set_corner_preference`，Windows 11）；`app.slint` 的外框線也用 8px 圓角配合。
- 有表格（`StandardTableView`）的頁面會算出有限的最大寬度，Slint 會把視窗縮到最小寬度；`app.slint` 在這些頁面設 `max-width` 解除限制。新增有表格的頁面時也要加。
- **不要把多個頁面寫進同一個檔案**：新增頁面時，各加一個 `ui/pages/*.slint` 與 `src/pages/*.rs`。

## 協定

- 連線後第一個請求必須是 `Hello { protocol }`。伺服器接受 `MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION`（目前 1–2）；新版來源端與客戶端送 2，舊版伺服器會拒絕。
- 版本 2：`UsageRecord.pricing`（`PricingInput`，可省略）、`UploadState.latest_priced`、`GetPricing`／`SavePricingSettings`／`UpdatePricing`。版本 1 的來源端不送 `pricing`，伺服器保留它算好的費用。
- `SearchPrices { query }` → `PriceList { models, total }`（2026-11-29 加入，沒有升版）：伺服器用 `what_pricing::PricingTable::search` 搜尋，最多 `PRICE_SEARCH_LIMIT`（100）筆，關鍵字最長 `PRICE_QUERY_MAX_CHARS`（100）字元。ccusage 的 `PricingMap` 沒有列舉模型的方法，模型名稱從它的 Debug 輸出取得（`what-pricing/src/catalog.rs`，有測試保護）。
- `GetDiagnostics` → `Diagnostics { text }`（2026-11-29 加入，沒有升版）：伺服器組出純文字除錯資料（`api/admin_diagnostics.rs`）：狀態、價格表、機器、各機器／來源／模型的紀錄統計（`db/diagnostics.rs`），以及最近的 log。daemon 的 log 除了 stdout，另一份不含色碼的留在記憶體（`logbuf.rs`，最多 2000 行）。不放任何祕密：不讀 `daemon.restart_request`、Discord token 或公鑰內容。客戶端的「匯出除錯記錄」（`pages/debug_export.rs`）把這份資料和客戶端自己的記錄（`debug_log.rs`，每個請求只記種類與結果，不記內容）存成一個文字檔。
- `PreviewSchedule { schedule, language }`、`RunSchedule { schedule }`（2026-12-03 加入，沒有升版）：用表單上的排程（可以還沒儲存）產生或發送最近一期的報告（`latest_due` → `scheduled_period`），不更新排程的執行紀錄。預覽不需要頻道。
- `Response::Preview` 新增 `embed: Option<EmbedPreview>`（標題、描述、色條顏色、各欄位、頁尾，與送到 Discord 的 embed 相同；serde 預設 `None`）。客戶端用 `StyledText` 解析 Discord Markdown 畫出 Discord 樣式的預覽（`widgets/discord_embed.slint`、`src/embed.rs`）；舊版伺服器沒有這個欄位時改顯示純文字。預設字型的中文沒有粗體字面，粗體只對英數字有效。
- `ReportContent` 新增 `models`（各模型列出方式）、`compare`（與上一期比較，預設開）、`filter`（`what_query::AnalysisFilter`，只統計部分機器與工具）；都有 serde 預設值，舊的排程設定與舊版客戶端仍可讀取。舊版伺服器會忽略這些欄位。
- `Analyze { query, filter }` → `Analysis { result, timezone, machines }`（2026-12-03 加入，沒有升版）：分析面板的資料。`query` 是 `what_query::AnalysisQuery`（總覽、期間報表、專案、Session、計費區塊），`filter` 是來源與機器（空的代表全部）。伺服器只讀需要的期間（`what_query::needed_since`），依機器篩選後用 `what_query::run` 計算，時區用伺服器設定、一週從週一開始。Session 最多回傳最近的 5000 個，計費區塊只看最近 180 天。客戶端不保存紀錄，每次換頁或改篩選都重新查詢，較舊的回應直接丟棄。總覽查詢 `Overview { range_days, range }`：`range`（`RangePreset`，含 2026-12-04 加入的 `Between { since, until }` 自訂區間）有值時以它為準，最長 366 天；最近 N 天只送 `range_days`，舊版伺服器也看得懂。舊版伺服器會忽略 `range`，客戶端比對回傳的每日序列頭尾，對不上就提示更新伺服器。範圍只有一天時，`Overview` 另外帶 `hourly_series`（`what_core::report::hourly_series`，當地時間 0–23 時各一筆；2026-12-06 加入，其他範圍不送這個欄位），客戶端改畫每小時圖；收到單日範圍卻沒有這個欄位，代表是舊版伺服器。用量報表的每小時粒度用 `Hours { range }` → `Hours { report: HourlyReport }`（2026-12-06 加入；`rows` 為有用量的小時、由新到舊，`series` 為範圍內每天 24 小時、由舊到新），範圍 1～31 天（`what_query::MAX_HOURLY_DAYS`）；舊版伺服器不認得這個查詢，會回錯誤。
- 伺服器收到看不懂的請求（完整讀完但 JSON 解析失敗，例如較新的客戶端送來新的請求）時回 `Error`，不中斷連線。2026-11-29 之前的伺服器會直接斷線，所以仍要先升級伺服器。
- `PricingInput` 欄位對應 ccusage 計價函式的輸入：Claude 的原始模型名稱、快取寫入 5 分鐘／1 小時拆分（ccusage 欄位不公開，從 Debug 輸出讀取，有測試保護）、`speed`、日誌的 `costUSD`；Codex 的含快取輸入總數、service tier 與來源端電腦的預設 tier；Antigravity 的 token（output 含思考 token）。Antigravity 計價先在所有候選名稱（裸名稱、`google/`、`gemini/`、`vertex_ai/`、`openrouter/google/` 前綴）找完全相符的價格，都沒有才模糊比對；ccusage 原本直接模糊比對裸名稱，新的 Gemini 模型會對到其他平台的同名條目（例如 `databricks/…`）。
- 角色檢查在 `api::allowed`；admin 公鑰只能在伺服器 TUI 管理（`admin_keys::require_agent`）。
- 新增請求：`whatplus-proto::Request` 加一個變體 → `api::request_name` / `allowed` / `handle` → 補測試（`ssh/tests.rs` 是端到端範例）。不相容的變更要把 `PROTOCOL_VERSION` 加一。

## 資料模型（SQLite）

| 表 | 用途 |
|---|---|
| `configuration_state` | `revision`，daemon 輪詢以重新載入驗證設定 |
| `authorized_key` | 公鑰、角色、指紋（唯一）、個別 IP 限制、啟用 |
| `allowed_network` | 全域白名單 |
| `key_activity` | 最後連線時間、IP、入口（`direct`／`websocket`）、用戶端名稱與版本（Hello 的 `client`，去除控制字元、最多 64 字）。執行期，不 bump revision |
| `usage_record` | `(agent_id, record_key)` 唯一。`record_key` 是來源、時間、模型、session 與 token 數的 SHA-256 前 16 bytes；費用不列入，重送時會覆寫費用。`pricing_json` 是 `PricingInput`，NULL 表示舊版來源端上傳（沿用其費用）；舊版來源端重送時保留已有的 `pricing_json` 與伺服器算的費用 |
| `server_setting` | 管理客戶端修改的伺服器設定（JSON），目前只有價格表自動更新（`pricing`） |
| `discord_destination`、`destination_health` | 目的地與最近發送結果 |
| `report_schedule`、`schedule_run` | 排程與最近一次觸發。修改排程時 `created_at` 重設為現在，避免補送 |
| `runtime_status` | 心跳、host key 指紋、Discord 狀態、重啟 token、最近報告、最近一次被白名單拒絕的位址（同一位址每分鐘最多寫一次）、價格表（`pricing.*`：使用中的版本、識別字串、最近一次更新、自動更新處理到的觸發時間） |

Schema 版本 2 新增 `usage_record.pricing_json` 與 `server_setting`（版本 1 的資料庫以 `ALTER TABLE` 升級）。
Schema 版本 3 新增 `key_activity.last_seen_entry` 與 `last_client`（`add_column`：資料表存在且沒有該欄位時才 `ALTER TABLE`）。協定沒有升版：`KeyInfo.last_seen_entry`／`last_client` 與 `ServerStatus.websocket` 都有 serde 預設值，舊版客戶端忽略、新版客戶端讀舊伺服器時為 `None`。

變更 schema 時要把 `db::SCHEMA_VERSION` 加一並寫升級步驟；變更 `config.conf` 時要把 `config::CONFIG_VERSION` 與 setup 腳本的 `CONFIG_VERSION` 加一。

## 安全對照

| 項目 | 實作 |
|---|---|
| 傳輸 | 全程 SSH；不提供 shell、exec、pty、轉發。預設只開一個 port；可選的 WebSocket 入口（`websocket.port`，預設關閉）是同一套 SSH 包在 WebSocket 裡，只接受 agent 金鑰，給 Cloudflare Tunnel＋Access 後面的外網來源端（[REMOTE-AGENT.md](REMOTE-AGENT.md)） |
| 驗證 | 只接受 Ed25519 公鑰；`auth_rejection_time` 1 秒；每條連線最多 3 次嘗試；同時最多 32 條連線 |
| IP | 握手前檢查全域白名單（空白名單＝全部拒絕）；個別公鑰可再限制 CIDR |
| Fail-closed | 沒有啟用中的 admin 公鑰時拒絕所有連線、不排程；TUI 不允許停用或刪除最後一把 admin |
| 伺服器身分 | host key 第一次啟動時產生（`data/`，0600）；用戶端採 TOFU，指紋不符就拒絕 |
| Secret | Discord token 只從檔案讀取，錯誤訊息只含路徑；客戶端拿不到 |
| 輸出 | Discord 內容經 `sanitize`，`allowed_mentions` 為空；channel id 只接受數字 |
| 容器 | uid 10001（來源端在 Linux 上以日誌擁有者的 uid 執行）；日誌資料夾唯讀掛載 |

已知限制：Docker Desktop（Windows／macOS）的 port 轉送不保留來源 IP，伺服器看到的是 Docker 內部的閘道位址，所以白名單無法分辨不同的電腦。建議用 Linux 架伺服器。

## 設定精靈（deploy/*/setup.sh、setup.ps1）

- 參考 GitStatus 的 `setup.sh`：編號步驟、每步說明值從哪裡取得、重跑時 Upgrade／Setup 選單、`upgrade` 參數不問問題。
- 資料庫操作一律透過 `docker compose --progress quiet run --rm -T <service> setup ...` 呼叫程式內的 `setup_cli`，不在腳本裡寫 SQL。
- `setup.sh` 與 `setup.ps1` 步驟與文字要保持一致；修改時兩個都要改，並更新 [INSTALL.md](INSTALL.md) 的步驟表。
- `setup.sh` 在 git 中必須是可執行（`git update-index --chmod=+x`）。
- Cloudflare Tunnel（伺服器第 6 步）：開啟時改 `config.conf` 的 `websocket.*`、白名單加入 `172.30.33.0/24`，並寫 `.env`（`COMPOSE_PATH_SEPARATOR=:`、`COMPOSE_FILE=docker-compose.yml:docker-compose.tunnel.yml`、`CF_TUNNEL_TOKEN`），所以之後所有 `docker compose` 指令都包含 cloudflared；關閉時把 `websocket.*` 註解掉、刪掉 `COMPOSE_*`，`up` 一律帶 `--remove-orphans` 移除 cloudflared。來源端第 3 步的 Client Secret 經由 stdin 交給 `setup access`，不放在命令列。
- PowerShell 5.1：不要對原生指令用 `2>$null`／`*>`（`$ErrorActionPreference = "Stop"` 時會變成例外），改用 `cmd /c "... >nul 2>&1"`。
- 測試精靈時可以用管線餵答案，但 `Read-Host -AsSecureString` 不讀管線（先建立 `secrets/discord-token`，回答不替換）。

## 驗證紀錄（2026-11-13）

**伺服器計價（2026-11-29）**

- 本機三種工具的日誌改走新路徑（未計價紀錄＋`PricingTable::price`）後，每日費用與舊版（來源端計價）逐日完全相同。過程中發現 ccusage 只接受固定 3 位小數秒的時間字串，已改為固定格式並加測試。
- 原生伺服器（Windows，不經 Docker）端到端：上傳 18,682 筆真實紀錄，全部由伺服器計價；2026-10（Asia/Taipei）總計 $249.62，與本機計算相同。「立即更新」實際下載 LiteLLM 價格表（4,964 個模型），重新計算 18,682 筆；重啟後載入已下載的版本且不重複計價。自動更新設定儲存後顯示下次時間，無效時間被拒絕。
- 客戶端（背景截圖＋送點擊）：連線後「價格表」頁正確顯示狀態與自動更新設定；按「立即更新」下載成功並重新計算全部紀錄，狀態列顯示完成訊息。
- 模型價格搜尋（2026-11-29，原生伺服器＋已下載的價格表）：空白搜尋列出 4,978 個模型中的前 100 個；`opus 4` 找到 99 個，`claude sonnet 4` 找到 70 個，`claude-sonnet-4`、`claude-sonnet-4-5` 排在供應商前綴的版本之前，Sonnet 4.5 顯示 $3／$15／$3.75／$0.30 與長上下文 $6／$22.50。
- Docker（Docker Desktop）：重新建置兩個 image。新版來源端容器上傳 18,729 筆，全部由伺服器計價，2026-10 總計同樣是 $249.62。舊版來源端容器（0.1.0，協定 1）可以登入並上傳，紀錄保留來源端算的費用；換成新版 image 後第一次上傳重送全部紀錄，全部改由伺服器計價。客戶端在容器中「立即更新」成功（4,964 個模型，重新計算 37,463 筆），重啟容器後載入已下載的版本且不重複計價，記憶體約 27 MiB。

**初版**

- `cargo test --workspace` 全數通過。`ssh/tests.rs` 端到端涵蓋：TOFU、指紋不符、未註冊的金鑰、角色限制、重送去重、停用金鑰、空白名單、沒有 admin。
- 本機實測（Windows，不經 Docker）：來源端讀取真實日誌，上傳 15,453 筆，伺服器筆數一致；客戶端連線、狀態、預覽報告、排程頁、來源機器頁正常。
- Docker（Windows 11 + Docker Desktop 29.9）：兩個 image 建置成功（各約 126 MB）。伺服器容器：產生 host key、沒有 admin 時拒絕連線、白名單外的連線在握手前關閉、Discord token 錯誤時顯示 `ERROR`。來源端容器以唯讀掛載真實日誌上傳 15,542 筆，三個工具的筆數與原生執行一致（修正 Antigravity WAL 問題後）。伺服器看到的來源 IP 是 `172.17.0.1`（Docker 閘道），證實上述已知限制。
- 測試時從主機（Windows）直接寫入容器正在使用的 SQLite 會遺失：WAL 的 `-shm` 無法跨主機與 Docker VM 共用。要從主機改資料庫，先停止容器、寫入後 `PRAGMA wal_checkpoint(TRUNCATE)` 再啟動。正式使用一律透過容器內的 TUI，不受影響。
- 設定精靈（Windows + Docker Desktop，以管線餵答案）：伺服器 `setup.ps1` 全新安裝（時區、Token、建置、選 admin 金鑰、白名單、啟動並顯示指紋）與重跑 Setup（顯示並加入 `Last refused` 位址）；來源端 `setup.ps1` 全新安裝（資料夾、建置、伺服器位址、產生金鑰、比對指紋並登入、間隔、第一次上傳 15,612 筆）。
- **尚未驗證**：實際發送 Discord 訊息（沒有測試用 Bot Token）、TUI 的按鍵操作流程、Linux 上實際執行 `setup.sh`（只做了 `bash -n` 語法檢查；步驟與 `setup.ps1` 相同）。
