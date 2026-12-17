# 已接受的風險與已知限制（2026-11-13，2026-12-17 更新）

使用者已確認接受，或待後續加強：

- 伺服器的 SSH port 對區網開放（不是只綁 127.0.0.1）。以 IP 白名單（握手前檢查）＋公鑰＋角色限制保護。
- 來源端容器的私鑰沒有 passphrase（容器內無法輸入）。容器被入侵時可冒充該機器上傳紀錄，但不能改設定。
- 原始紀錄含專案名稱與 Session id，集中存放在伺服器上。
- Docker Desktop（Windows／macOS）的 port 轉送不保留來源 IP，伺服器看到的是 Docker 閘道，白名單無法分辨不同電腦。建議用 Linux 架伺服器。
- 經由 Cloudflare Tunnel 進來的連線，TCP 對方都是 cloudflared；全域白名單只能放行整個 tunnel 網段。真實 IP 只在對方屬於 `websocket.trustedProxies` 時才採信（`CF-Connecting-IP`／`X-Forwarded-For`），用於個別金鑰的 IP 限制與紀錄。
- 來源端的 Access service token 與 SSH 私鑰放在同一台電腦，兩者通常一起外洩；token 主要擋掃描，不算獨立的第二道防線。
- ccusage 一次讀入整個日誌檔，來源端記憶體峰值隨最大的單一日誌檔成長（見 `agent-memory.md`）。第三方套件的行為，無法從本專案修正。
