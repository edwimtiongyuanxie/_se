# TaskBoard — 三層測試示範網站應用

一個任務清單網站，同時示範三種測試怎麼分工：

| 層級 | 測什麼 | 工具 | 位置 | 指令 |
|---|---|---|---|---|
| 1. 單元測試 | Rust server 的純邏輯：驗證、日期、緊急度、排序、統計 | `cargo test` | `server/src/lib.rs` 的 `#[cfg(test)]`（19 個） | `npm run test:unit` |
| 2. 系統測試 | Web API 黑箱測試：真的啟動 server 程序，用 HTTP 打它 | Node.js 內建 test runner | `tests/system/api.test.mjs`（8 個） | `npm run test:system` |
| 3. E2E 測試 | 使用者流程：無頭瀏覽器真的點、真的打字 | Playwright（headless Chromium） | `tests/e2e/taskboard.spec.js`（6 個） | `npm run test:e2e` |

Client（`client/`，原生 JavaScript）**沒有單元測試**，照需求省略；它在使用者眼中的行為由第 3 層 E2E 覆蓋。
一鍵跑完三層：`npm run test:all`（任一層失敗就停在那一層）。

## 架構

```
瀏覽器 (client/index.html + app.js + styles.css)
   │  fetch JSON
   ▼
Rust server (Axum)  server/src/main.rs   ← 只負責啟動、綁 port
   │
   ├─ HTTP handlers  server/src/lib.rs   ← 薄薄一層：解析請求、回狀態碼
   ├─ 領域邏輯       server/src/lib.rs   ← 驗證/日期/緊急度/排序/統計（單元測試測這裡）
   └─ 記憶體 store   TaskStore           ← demo 用，重啟即清空（可換 SQLite）
```

Client 檔案用 `include_str!` 嵌進 Rust binary，所以部署就是一支執行檔，不用另外架靜態檔案 server。

## 功能

- 新增任務：標題（必填、≤80 字）、分類、優先級（低/中/高）、截止日期
- 清單依「緊急度」排序：優先級 + 截止日遠近算分，逾期加分、已完成沉底
- 勾選完成、刪除、依狀態篩選（全部/待辦/已完成）、關鍵字搜尋（標題/分類）
- 統計卡：全部 / 待辦 / 已完成 / 已逾期 / 完成率

## 怎麼跑

前置：Rust（`rustup`）、Node.js 20+。

```bash
npm install                     # 安裝 @playwright/test
npx playwright install --only-shell chromium # 下載無頭 Chromium（第一次才需要）

npm start                       # 啟動網站 → http://127.0.0.1:3000
npm run test:all                # 三層測試全跑
```

單獨跑某一層：`npm run test:unit`、`npm run test:system`、`npm run test:e2e`。
E2E 想看瀏覽器畫面除錯：`npx playwright test --headed`（需要桌面環境）或 `--ui`。

## API

| 方法 | 路徑 | 說明 |
|---|---|---|
| GET | `/api/health` | 健康檢查 |
| GET | `/api/tasks?status=all\|pending\|done&q=關鍵字&priority=high` | 清單（已排序）+ 統計 |
| POST | `/api/tasks` | 新增；body `{title, category?, priority?, due_date?}`，成功 201，驗證失敗 400 |
| PATCH | `/api/tasks/{id}` | 更新 `{done?, title?, priority?}`；不存在 404；沒欄位 400 |
| DELETE | `/api/tasks/{id}` | 刪除；成功 204，不存在 404 |
| GET | `/api/stats` | 統計 |
| POST | `/api/test/reset` | 清空資料。**只有** server 以 `ALLOW_TEST_RESET=1` 啟動時存在，否則 404 |

錯誤格式統一：`{"error": "說明"}`。任務物件含衍生欄位 `urgency_score` 與 `overdue`。

## 環境變數

| 變數 | 預設 | 說明 |
|---|---|---|
| `HOST` / `PORT` | `127.0.0.1` / `3000` | `PORT=0` 讓系統挑空 port（系統測試用這個，靠 stdout 的 `listening on ...` 取得實際 port） |
| `TODAY_OVERRIDE` | 無 | 固定「今天」`YYYY-MM-DD`，讓逾期/緊急度測試不依賴真實時鐘 |
| `ALLOW_TEST_RESET` | 無 | `=1` 才開啟 `/api/test/reset`（測試 harness 用，正式啟動不要開） |

## 為什麼這樣分三層

- **單元測試**最快、最精準，測「規則對不對」：閏年、標題長度算字元不算 byte、逾期加分有上限、更新失敗不留半成品。壞了立刻知道是哪條規則。
- **系統測試**測「整台 server 對不對」：狀態碼、JSON 形狀、篩選排序、404/400 行為。它不碰 Rust 內部，換實作也不用改測試。
- **E2E** 最慢但最接近使用者，測「人用起來對不對」：按鈕點了清單有沒有變、空標題錯誤有沒有顯示、重新整理資料還在不在。只覆蓋關鍵流程，不窮舉邊界（邊界交給前兩層）。

更完整的說明與「故意改壞一個地方，三層各自怎麼抓到」的對照，見 [docs/testing.md](docs/testing.md)；實際執行結果見 [docs/test-report.md](docs/test-report.md)，畫面預覽見 [docs/preview.png](docs/preview.png)。

## 已知限制（demo 取捨）

- 資料存記憶體，重啟清空；沒有登入、多使用者、資料庫。
- 「今天」以 UTC 計算（測試用 `TODAY_OVERRIDE` 固定）；正式產品應改用使用者時區。
- E2E 共用一台 server 與其記憶體資料，所以 `workers: 1` 串行跑，每個測試前 reset。
