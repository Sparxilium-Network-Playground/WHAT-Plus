# 外網的來源端：經由 Cloudflare Tunnel 上傳

> 最後修改：2026-12-25 ｜ 基於 commit：`8018e16`

> 需要 0.2.10 以上的伺服器與來源端。

平常來源端在區網內直接用 SSH 連到伺服器的 `33445` port。不在區網的電腦（例如筆電帶出門、在別的地方的電腦）可以改經由 **Cloudflare Tunnel** 上傳，路由器不用開任何 port。

```
來源端 ── HTTPS（WebSocket，帶 Access service token）──► Cloudflare
       ── Tunnel ──► cloudflared 容器 ──► 伺服器的 WebSocket 入口（33446）
```

- WebSocket 裡跑的是**和區網完全相同的 SSH**：伺服器指紋（TOFU）、Ed25519 公鑰、角色都一樣。Cloudflare 只看得到 SSH 的密文，看不到用量內容。
- Cloudflare Access 的 service token 擋在最前面：沒有 token 的連線到不了伺服器。
- **只有來源端（agent）金鑰能從這個入口登入。** 管理客戶端的 admin 金鑰一律拒絕，管理只能在區網做。
- 需要一個放在 Cloudflare 的網域。Cloudflare Zero Trust 免費方案就夠用。

## 1. 伺服器：開啟 WebSocket 入口

**用設定精靈（建議）**：在 `deploy/server/` 執行 `sudo ./setup.sh`（Windows：`.\setup.ps1`），選 **2) Setup**，在第 6 步 **Agents outside your network** 回答 `y` 並貼上 Tunnel token（取得方式見第 2 節的步驟 1、2）。精靈會完成本節的設定並啟動 cloudflared；接著只要做第 2 節的步驟 3 和第 3 節。

**手動設定**：

以下的「資料資料夾」在 Linux 預設是 `/srv/whatplus-server`，Windows 是 `deploy\server`。在資料資料夾的 `config/config.conf` 加上：

```
websocket.port=33446
websocket.trustedProxies=172.30.33.0/24
```

- `websocket.port`：WebSocket 入口的 port（容器內）。**不要**在 `docker-compose.yml` 把它開到主機上，只給 cloudflared 連。
- `websocket.trustedProxies`：從這些位址來的連線，才採信 Cloudflare 帶來的原始 IP（`CF-Connecting-IP`）。`172.30.33.0/24` 是 `docker-compose.tunnel.yml` 為 cloudflared 建立的網路。

再到伺服器 Admin TUI 的 **Network allowlist**（或 `sudo docker exec whatplus-server whatplus-server setup allow 172.30.33.0/24`）加入 `172.30.33.0/24`。IP 白名單檢查的是直接連進來的位址，經由 tunnel 時就是 cloudflared 容器。

## 2. Cloudflare：建立 Tunnel

1. Cloudflare 控制台 → **Zero Trust** → **Networks** → **Tunnels** → **Create a tunnel**，類型選 **Cloudflared**。
2. 安裝方式選 Docker，複製畫面上 `--token` 後面那串 token（`eyJ` 開頭）。用精靈時貼給精靈；手動設定時存成資料資料夾的 `secrets/cf-tunnel-token`，內容只有這串 token。Linux 上這個檔案要屬於 cloudflared 容器的帳號：
   ```bash
   sudo chown 65532:65532 /srv/whatplus-server/secrets/cf-tunnel-token && sudo chmod 400 /srv/whatplus-server/secrets/cf-tunnel-token
   ```
3. **Public hostname**（新增主機名稱的畫面）：
   | 欄位 | 填什麼 |
   |---|---|
   | Subdomain／Domain | 例如 `whatplus.example.com` |
   | 路徑（Path） | **留空** |
   | 服務 URL（Service URL） | **`http://server:33446`** |

   舊版控制台把服務分成兩欄：Service type 選 **HTTP**，URL 填 `server:33446`。

   - 要用 `http://`：HTTPS 在 Cloudflare 端就結束了，入口只收一般 HTTP（內容仍有 SSH 加密）。不要選 `https://` 或 `tcp://`。
   - `server` 是 compose 裡伺服器容器的名稱，cloudflared 在同一個 Docker 網路裡用名稱就能連到。不要填 `localhost`，那會指向 cloudflared 容器自己。
   - 在 `config.conf` 改過 `websocket.port` 時，`33446` 要跟著改。
4. 手動設定時，在 `/etc/whatplus/server.env`（Windows：`deploy\server\.env`）加兩行，讓 cloudflared 一起啟動（精靈會自動寫入）：
   ```
   COMPOSE_PATH_SEPARATOR=:
   COMPOSE_FILE=docker-compose.yml:docker-compose.tunnel.yml
   ```
   然後執行 `sudo ./setup.sh upgrade`（Windows：`.\setup.ps1 upgrade`）。

## 3. Cloudflare：用 Access 保護

1. **Zero Trust** → **Access** → **Service auth** → **Create service token**。名稱建議用電腦名稱，**每台來源端各一個**，之後才能個別撤銷。
   - 畫面會顯示 **Client ID** 和 **Client Secret**。**Client Secret 只顯示這一次**，先複製下來。
   - 有效期限到了要重新產生，記下到期日。
2. **Access** → **Applications** → **Add an application** → **Self-hosted**：
   - Application domain：`whatplus.example.com`
   - Policy：Action 選 **Service Auth**（不是 Allow），Include 選 **Service Token**，選剛剛建立的 token。
   - 有多台來源端時，把每個 token 都加進 Include。

Action 選成 Allow 時，Cloudflare 會要求瀏覽器登入，來源端會顯示 `HTTP 302 ... redirected to a login page`。

## 4. 來源端：設定位址與 token

**用設定精靈**：在 `deploy/agent/` 執行 `./setup.sh`（Windows：`.\setup.ps1`），第 3 步 **Server address** 填主機名稱，接著填 Client ID 與 Client Secret（secret 輸入時不顯示）。

**用設定畫面**：在來源端的設定畫面（`docker compose exec agent whatplus-agent admin`）選 **Server address**：

| 欄位 | 填入 |
|---|---|
| Host | `whatplus.example.com`（也可以填完整的 `wss://` 網址） |
| Client ID | Access service token 的 Client ID |
| Client Secret | Access service token 的 Client Secret（輸入時只顯示 `*`） |

填了 Client ID 就不會再問 port。之後執行 **Verify server and test login**：顯示的指紋要和伺服器 Admin TUI 主選單的指紋**完全相同**，和區網連線時看到的也是同一個。

主選單會顯示：

```
 Server:       wss://whatplus.example.com/ (WebSocket, Cloudflare Access token set)
```

用指令設定（例如寫在腳本裡），在 `deploy/agent/` 依序執行：

```
docker compose run --rm -T agent setup server whatplus.example.com
docker compose run --rm -T agent setup access <Client ID>
docker compose run --rm -T agent setup probe
docker compose run --rm -T agent setup trust <指紋>
```

`setup access` 從標準輸入讀一行 Client Secret，不放在命令列，避免留在 shell 歷史與 process 列表。`setup access` 不給 Client ID 就會清除 token，回到直接連線。

要改回區網直接連線：**Server address** 的 Host 填區網位址，Client ID 留空。

## 安全性

| 項目 | 說明 |
|---|---|
| 內容 | 端對端是 SSH 加密，Cloudflare 只看得到連線的時間、流量與來源 IP |
| 第一道 | Cloudflare Access：沒有 service token 的連線在 Cloudflare 就被擋掉，不會碰到伺服器 |
| 第二道 | SSH：伺服器指紋（TOFU）、已註冊的 Ed25519 來源端金鑰 |
| 管理權限 | WebSocket 入口拒絕 admin 金鑰；管理客戶端只能在區網用 SSH port |
| Token 存放 | 存在來源端的 `data/agent.json`（Linux 上權限 0600），和私鑰在同一台電腦。電腦遺失時，到 Cloudflare 撤銷該台的 token，並在伺服器停用該台的金鑰 |
| IP 限制 | 全域白名單看到的是 cloudflared 容器的位址。個別金鑰的 IP 限制會用 Cloudflare 帶來的原始 IP（只在連線來自 `websocket.trustedProxies` 時採信） |

**不要**把 WebSocket 入口直接開到網際網路上（不經過 Cloudflare Access）。雖然裡面仍有 SSH 驗證，但會失去第一道防護。

## 其他反向代理

不用 Cloudflare 時，任何支援 WebSocket 的 HTTPS 反向代理都可以（例如 Caddy、nginx）：代理轉到伺服器的 `websocket.port`，來源端的 Host 填 `wss://你的網址/路徑`，Client ID 留空。代理自己的驗證要另外設定；`ws://`（沒有 TLS）只允許連到本機。

## 常見問題

| 訊息 | 原因 |
|---|---|
| `HTTP 403: the tunnel rejected the request` | Client ID／Secret 錯誤、token 已過期或被撤銷，或 Application 的 policy 沒有包含這個 token |
| `HTTP 302: the tunnel redirected to a login page` | 沒有設定 token，或 policy 的 Action 不是 **Service Auth** |
| `HTTP 502: the tunnel could not reach the server` | cloudflared 連不到伺服器，或伺服器拒絕了它：確認 `websocket.port` 已設定、伺服器已重啟、Public hostname 的服務 URL 是 `http://server:33446`，以及 `172.30.33.0/24` 在 IP 白名單內（被拒絕時伺服器 Admin TUI 的 System status 會顯示最近被拒絕的位址） |
| `HTTP 404: no WebSocket entry at this address` | 主機名稱或路徑錯誤：確認 Public hostname 的路徑留空、服務 URL 正確 |
| `The server rejected this key` | 金鑰沒有註冊、被停用，或這是 admin 金鑰 |
