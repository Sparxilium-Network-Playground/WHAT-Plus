# 伺服器設定與資料的位置（2026-12-25，0.2.18）

## 決策
- Linux：部署設定放 `/etc/whatplus/server.env`，資料放 `/srv/whatplus-server`（`config/`、`data/`、`keys/`、`secrets/`）。原始碼資料夾不留任何設定，刪掉或重新 clone 都不影響。
- `server.env` 不含機密；遺失時可從既有容器的掛載取回，或重跑精靈指定資料資料夾。備份只需要顧資料資料夾。
- Tunnel token 從 `.env` 的環境變數改成檔案 `secrets/cf-tunnel-token`，只掛進 cloudflared 容器，擁有者是它的 uid 65532。`docker inspect` 不再看得到 token。
- 容器名稱固定為 `whatplus-server`、`whatplus-cloudflared`，日常指令用 `docker exec`／`docker logs`，不必帶 `--env-file`。
- Windows 沒有 `/srv`，維持在 `deploy\server`。來源端不搬：以使用者自己的帳號執行，資料也容易重建。

## 搬移舊安裝
- 只有互動執行時才詢問；`upgrade` 不問問題，資料留在原位並提示。
- 先停止掛載該資料夾的容器，再複製、逐檔比對。複製中途中斷會留下 `.unfinished-copy` 標記，下次重新複製，不會被當成完整資料。
- 新位置啟動成功後，才刪掉 `.env` 的 token，並把原檔收進 `old-data-<時間>/`。收起來是為了避免之後被誤認為目前的資料；不自動刪除。
- 設定檔指到的資料夾沒有資料時停止（可能是硬碟沒掛載），不建立空資料庫。
