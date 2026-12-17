# 外網來源端：WebSocket 入口包 SSH（2026-12-13）

## 需求
不在區網的來源端也要能上傳，不在路由器開 port。

## 比較過的方案
1. 純 HTTPS API：TLS 在 Cloudflare 邊緣解開，Cloudflare 看得到用量明文；要另做驗證與防重放；違反「沒有 HTTP 端點」原則。**不採用。**
2. 伺服器開 WebSocket 入口，裡面跑同一套 SSH，以 tunnel 的一般 HTTP 服務發布：走 Cloudflare 官方支援的路線，端對端加密不變，驗證全部沿用。**採用。**
3. 直接對接 `cloudflared access tcp` 的 WebSocket 協定：伺服器不用改，但該協定沒有公開規格（官方文件只支援用 cloudflared 當用戶端），也只能搭配 Cloudflare。**不採用。**
4. Tailscale／WARP：程式不用改、白名單正常，但每台都要裝 VPN 用戶端。保留為使用者可自行選擇的替代方案。

## 決策細節
- `websocket.port` 預設關閉；開啟後只接受 **agent** 金鑰，admin 從這個入口一律拒絕（管理客戶端只能在區網用）。
- 來源端帶 Cloudflare Access service token（`cf-access-client-id`／`cf-access-client-secret`）；Access policy 用 Service Auth。
- `WsIo` 每次寫入後立即 flush（russh 不呼叫 flush），每個 WebSocket message 最多 64 KiB（超過 1 MiB 上限會被斷線）。
- Tunnel 的開關與 token **只在伺服器設定精靈**（第 6 步）設定，不放進管理客戶端。理由：cloudflared 容器、compose 檔與 `.env` 都在主機上，伺服器程式碰不到；tunnel token 是祕密，不應經過客戶端；對外開放應由有主機權限的人決定。
- 管理客戶端只做**唯讀**顯示：狀態頁顯示入口開關、port、信任的代理；來源機器頁顯示每台最近一次是直接連線或經由 Tunnel，以及用戶端版本。
- Cloudflare 新版控制台只有一個「服務 URL」欄位：路徑留空，填 `http://server:33446`（不是 `https://`、`tcp://`，也不是 `localhost`）。
- 設定精靈會擋下常見的誤貼：Access service token 的 Client ID（`*.access`）、Tunnel ID（UUID）；不是 `eyJ` 開頭的值要確認才存；整行 `docker run ... --token eyJ...` 會自動取出 token。
