# 驗證紀錄：伺服器資料位置（0.2.18，2026-12-25）

## 已確認
- `setup.sh`：在 Debian 12 容器以替身 `docker` 指令跑過十種情況：首次安裝（含拒絕系統資料夾與不合法路徑）、重新 clone 後升級、設定檔遺失由容器取回、資料夾不存在、沒有安裝時升級、搬移、搬移後再升級、不搬直接升級、搬移後啟動失敗再退回、中斷的複製與非空資料夾。權限、token 搬移與指紋保留都符合預期。
- compose 檔與 `setup.ps1 upgrade`：以 Docker Desktop 與真的伺服器映像檔執行，服務啟動並讀到指紋；舊 `.env` 的 token 移到檔案，cloudflared 有讀到（測試用的假 token 被拒絕）。
- Linux 檔案權限：cloudflared 讀得到 uid 65532、400 的 token 檔，讀不到 uid 10001 的檔案。

## 未確認
- 沒有在真的 Linux 主機上以真的 Docker 完整跑過 `setup.sh` 的搬移。
- 沒有用有效的 Tunnel token 連上 Cloudflare。
