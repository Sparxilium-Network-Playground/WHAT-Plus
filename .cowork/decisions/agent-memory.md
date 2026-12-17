# 來源端記憶體：mem_limit 2048m＋malloc_trim（2026-12-17）

## 問題
來源端容器（`mem_limit: 512m`）每十幾秒被 OOM kill，重啟後沒有任何記錄，從某天起完全沒有上傳。`docker inspect` 在重啟後 `OOMKilled` 會變回 `false`，要用 `docker events --filter event=oom` 才看得到。

## 原因
- ccusage 的 Claude adapter 用 `fs::read` 一次讀入整個日誌檔。
- 單執行緒（`WHAT_SOURCES_SINGLE_THREAD=1`）時峰值約等於「最大的單一日誌檔＋100 MB」。一個 419 MB 的對話檔讓峰值到 514 MB。
- 多執行緒（原生預設）峰值實測約 1.25 GB。
- 只讀 Codex 或 Antigravity 時峰值只有幾 MB，問題只在 Claude Code。

## 決策
- `mem_limit` 改為 2048m（使用者指定）。這是上限不是保留，平時不會佔用。
- 每次上傳後呼叫 `malloc_trim(0)`（只在 Linux glibc 編譯）。理由：讀完後 glibc 把大量小物件釋放出的堆積區留著重用，上傳之間程式一直佔約 158 MB；trim 後降到約 43 MB。代價是每次幾毫秒，下次上傳重新配置頁面。
- 沒有採用 `MALLOC_MMAP_THRESHOLD_`／`MALLOC_ARENA_MAX` 環境變數：只能讓大區塊不進堆積區，解析時的小物件仍會留著。
- `docker stats` 的數字含檔案快取（剛讀過的日誌，約 400 MiB），系統需要時會收回，不算程式佔用；判斷要看容器內 `/proc/1/status` 的 `VmRSS`。

## 未解
峰值仍隨最大的單一日誌檔成長；ccusage 是第三方套件，不改它就無法壓低。
