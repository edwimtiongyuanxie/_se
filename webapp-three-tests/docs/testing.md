# 三層測試說明

## 一句話分工

- **單元測試**回答：「這條規則算得對嗎？」
- **系統測試**回答：「這台 server 對外承諾的 API 行為對嗎？」
- **E2E 測試**回答：「使用者照著畫面操作，結果對嗎？」

越下層越快、越精準、越便宜；越上層越慢，但越接近真實使用。所以邊界情況（閏年、長度上限、加分上限）放單元測試窮舉，E2E 只走關鍵流程。

## 第 1 層：單元測試（Rust server）

- 位置：`server/src/lib.rs` 底部 `#[cfg(test)] mod tests`，共 19 個。
- 指令：`npm run test:unit`（即 `cargo test --lib`）。
- 特性：不啟動 server、不連網路、不讀真實時鐘——「今天」是當參數傳進去的，所以任何時間跑結果都一樣。
- 覆蓋重點：
  - 標題 trim、空白拒絕、80 字上限（算**字元**不算 byte，中文不會被誤殺）
  - 優先級接受 `high` / `高`，拒絕 `urgent`
  - 日期嚴格驗證：`2026-02-30` 拒絕、閏年規則（含 2000 可、2100 不可）
  - 逾期定義（待辦且截止日 < 今天）、緊急度公式與逾期加分上限、已完成 0 分
  - Store 行為：id 分配、驗證失敗不消耗 id、更新失敗不半套用、排序/篩選/搜尋、統計

Client 依需求不寫單元測試；client 的邏輯刻意保持薄（顯示 + 呼叫 API），規則全部放 server 測。

## 第 2 層：系統測試（Web API 黑箱）

- 位置：`tests/system/api.test.mjs`，共 8 個。用 Node.js 內建 test runner，零額外相依。
- 指令：`npm run test:system`（先 `cargo build`，再 `node --test`）。
- 做法：spawn 真正編譯好的 server binary，`PORT=0` 讓系統挑空 port，從 stdout 的 `listening on http://...` 解析實際位址，再用 `fetch` 打 HTTP。測試完全不知道 Rust 內部長怎樣。
- 確定性：啟動時給 `TODAY_OVERRIDE=2026-12-18` 固定今天、`ALLOW_TEST_RESET=1` 開啟 reset 端點，每個測試前清空。
- 覆蓋重點：health 與靜態檔案、建立的預設值與衍生欄位、6 種非法輸入都回 400 且不建資料、排序/篩選/搜尋、PATCH 的 404/400/不半套用、DELETE 後再刪 404、統計、未知路由 404。

## 第 3 層：E2E 測試（Playwright 無頭瀏覽器）

- 位置：`tests/e2e/taskboard.spec.js`，共 6 個；設定在 `playwright.config.js`（headless Chromium、`workers: 1`）。
- 指令：`npm run test:e2e`（先 build server，Playwright 的 `webServer` 會自己啟動它，port 3100）。
- 做法：真的開瀏覽器頁面，用 `data-testid` 與無障礙標籤（`getByLabel("完成：寫作業")`）定位元素，模擬打字、點擊、勾選、搜尋、重新整理。
- 每個測試前先打 `/api/test/reset`，所以測試彼此獨立、順序不影響結果。
- 覆蓋重點：新增後清單與統計更新且重新整理還在、空標題錯誤訊息、完成後篩選、搜尋與刪除、逾期徽章、優先級排序。
- 失敗時自動留截圖與 trace（`test-results/`），可用 `npx playwright show-trace` 回放。

## 故意改壞會被哪一層抓到（對照表）

| 改壞的地方 | 單元 | 系統 | E2E |
|---|---|---|---|
| 緊急度公式寫錯（例如逾期不加分） | ✅ 直接指出哪個 assert | ✅ urgency_score 不符 | ⚠️ 排序測試可能抓到 |
| 閏年判斷寫錯 | ✅ | ⚠️ 只有剛好測到該日期才抓到 | ❌ |
| API 把 201 回成 200 | ❌（沒測 HTTP） | ✅ | ❌（畫面照常運作） |
| 刪除按鈕的事件綁錯 | ❌ | ❌（API 本身正常） | ✅ |
| 空標題錯誤訊息沒顯示 | ❌ | ❌ | ✅ |
| JSON 欄位改名但 client 沒跟著改 | ❌ | ✅（欄位斷言） | ✅（畫面空白） |

這張表就是三層都要有的理由：每一層都有其他層抓不到的東西。

## 怎麼加新測試

- 新規則（例如「標題不可含連結」）：先在 `lib.rs` 加純函數 + 單元測試，handler 呼叫它，再視需要補一個系統測試確認回 400。
- 新 API 端點：補系統測試（成功 + 錯誤路徑各一）。
- 新使用者流程：補一個 E2E，元素記得加 `data-testid` 或無障礙標籤，不要用 CSS class 定位。
