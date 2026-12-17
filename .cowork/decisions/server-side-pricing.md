# 費用只在伺服器計算（2026-11-29）

- 使用者要求：費用只在伺服器算；客戶端可以手動更新價格表，或設定每天幾點自動更新。
- 做法：來源端只上傳 `PricingInput`（計價用的原始資料），不依賴 `what-pricing`；伺服器用 `PricingTable::price` 計價，換價格表就 `reprice_all`。
- 自動更新**預設關閉**。理由：安全優先，伺服器預設不主動連外；只有使用者要求時才連 `raw.githubusercontent.com`。
- 協定升到 2（`UsageRecord.pricing`、`UploadState.latest_priced`）。版本 1 的來源端仍可上傳，伺服器保留它算好的費用（`pricing_json` 為 NULL）。
- 陷阱：ccusage 的時間字串解析只接受固定 3 位小數秒（`%Y-%m-%dT%H:%M:%S%.3fZ`），已改為固定格式並加測試。
