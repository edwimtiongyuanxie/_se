# 測試執行報告

執行日期：2026-12-18（Asia/Kuala_Lumpur）
指令：`npm run test:all`（依序跑三層，任一層失敗即停止）

## 結果

| 層級 | 指令 | 結果 |
|---|---|---|
| 1. 單元測試（Rust） | `cargo test --manifest-path server/Cargo.toml --lib` | **19 passed**, 0 failed |
| 2. 系統測試（Web API，Node.js） | `node --test tests/system/api.test.mjs` | **8 pass**, 0 fail |
| 3. E2E 測試（Playwright 無頭 Chromium） | `playwright test` | **6 passed** |

三層合計 33 個測試全數通過；暖機狀態（已編譯、瀏覽器已下載）下 `npm run test:all` 約 7 秒跑完。

## 環境

- rustc / cargo 1.100.1（stable，minimal profile）
- Node.js v24.22.1、npm 10.9.4
- @playwright/test 1.66.1，Chrome Headless Shell 161.0.8219.4（headless）
- Server 測試時固定 `TODAY_OVERRIDE=2026-12-18`、`ALLOW_TEST_RESET=1`

## 備註

- 第一次執行需下載 Rust crates 與 Playwright 瀏覽器，時間會明顯較長；之後走快取。
- 本次執行環境中 Playwright 官方安裝器的下載多次在約 90% 中斷，改以 `curl -C -` 續傳同一份官方 Chrome Headless Shell zip 後放入 Playwright 快取目錄，版本與 `playwright install --only-shell chromium` 相同。一般網路環境直接用安裝指令即可。
- 單元測試第一次執行抓到一個真 bug：日期往返測試用了 `1970-01-01`，但 `due_date` 驗證只接受 2000–2100 年。已修正測試改以 epoch 錨點（day 0 = 1970-01-01、2000-01-01 = day 10957）驗證，之後 19 個全過。
