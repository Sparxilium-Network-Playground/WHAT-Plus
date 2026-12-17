# 第三方 App 用 HTTP API 回報用量：不做（2026-12-17）

## 提案
一個第三方聊天 App（經由 OpenRouter 計費）想用 Bearer token＋HTTP API 回報用量到伺服器。

## 結論
使用者決定不整合。理由：該 App 回報的計費方式有不少情況無法反映實際價格，落差過大。伺服器端沒有為此改任何程式或文件。

## 討論中確認、日後若重新考慮可沿用的判斷
- 現有 Cloudflare 主機名稱受 Access 保護，只帶 Bearer token 的 App 會在 Cloudflare 被擋；要嘛 App 同時帶 Access service token（較安全），要嘛另開不受 Access 保護的主機名稱（只靠 Bearer token，要另做限速與失敗鎖定）。
- HTTP 入口應另開 port（例如 `api.port`，預設關閉），不要與 WebSocket 入口共用；用 `hyper`，不要自己解析 HTTP。
- token 每個等於一台來源機器，只存 SHA-256 雜湊，只顯示一次。
- 回報的 `cost_usd` 有值時直接採用；沒有時依模型名稱查價格表，找不到標成缺價格。
- 來源分兩類：讀本機日誌的工具（Claude Code、Codex、Antigravity、OpenCode 等）一定要寫解析器；主動回報的 App 適合註冊制。長期若來源超過三、四個，先把 `Source` 改成動態清單（內建來源＋註冊的 App），圖表、篩選、報告依清單產生。資料庫已存文字代號，不需要搬資料。
