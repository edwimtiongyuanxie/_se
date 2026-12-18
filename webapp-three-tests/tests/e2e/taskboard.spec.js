// Layer 3: E2E tests — Playwright driving a real (headless) Chromium
// through the same clicks and typing a user would do. The server under
// test is started by playwright.config.js with a pinned "today"
// (2026-12-18) and the test-reset endpoint enabled.
//
// Run with: npm run test:e2e   (builds the server first)

const { test, expect } = require("@playwright/test");

async function createTask(page, { title, category, priority, dueDate } = {}) {
  await page.getByTestId("title-input").fill(title);
  if (category) await page.getByTestId("category-input").fill(category);
  if (priority) await page.getByTestId("priority-select").selectOption(priority);
  if (dueDate) await page.getByTestId("due-date-input").fill(dueDate);
  await page.getByTestId("add-button").click();
  await expect(page.getByTestId("task-item").filter({ hasText: title })).toBeVisible();
}

test.beforeEach(async ({ page, request }) => {
  const reset = await request.post("/api/test/reset");
  expect(reset.ok()).toBeTruthy();
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "TaskBoard 任務清單" })).toBeVisible();
});

test("新增任務後出現在清單、統計更新，重新整理後還在", async ({ page }) => {
  await expect(page.getByTestId("empty-state")).toBeVisible();

  await createTask(page, {
    title: "交期末報告",
    category: "學校",
    priority: "high",
    dueDate: "2026-12-18",
  });

  const item = page.getByTestId("task-item").filter({ hasText: "交期末報告" });
  await expect(item).toContainText("學校");
  await expect(item).toContainText("優先級：高");
  await expect(item).toContainText("截止：2026-12-18");
  await expect(page.getByTestId("stat-total")).toHaveText("1");
  await expect(page.getByTestId("stat-pending")).toHaveText("1");
  await expect(page.getByTestId("empty-state")).toBeHidden();

  await page.reload();
  await expect(page.getByTestId("task-title")).toHaveText("交期末報告");
});

test("空標題會顯示錯誤，而且不會新增任務", async ({ page }) => {
  await page.getByTestId("add-button").click();

  await expect(page.getByTestId("error-message")).toHaveText("標題不可為空");
  await expect(page.getByTestId("task-item")).toHaveCount(0);
  await expect(page.getByTestId("stat-total")).toHaveText("0");
  await expect(page.getByTestId("empty-state")).toBeVisible();
});

test("勾選完成後統計與篩選都正確", async ({ page }) => {
  await createTask(page, { title: "寫作業" });
  await createTask(page, { title: "買牛奶", category: "生活" });

  await page.getByLabel("完成：寫作業").check();

  await expect(page.getByTestId("stat-done")).toHaveText("1");
  await expect(page.getByTestId("stat-pending")).toHaveText("1");
  await expect(page.getByTestId("stat-rate")).toHaveText("50%");

  await page.getByTestId("filter-done").click();
  await expect(page.getByTestId("task-item")).toHaveCount(1);
  await expect(page.getByTestId("task-title")).toHaveText("寫作業");

  await page.getByTestId("filter-pending").click();
  await expect(page.getByTestId("task-item")).toHaveCount(1);
  await expect(page.getByTestId("task-title")).toHaveText("買牛奶");
});

test("搜尋可以篩選，刪除會移除任務", async ({ page }) => {
  await createTask(page, { title: "交期末報告", category: "學校" });
  await createTask(page, { title: "買牛奶", category: "生活" });

  await page.getByTestId("search-input").fill("學校");
  await expect(page.getByTestId("task-item")).toHaveCount(1);
  await expect(page.getByTestId("task-title")).toHaveText("交期末報告");

  await page.getByTestId("search-input").fill("");
  await expect(page.getByTestId("task-item")).toHaveCount(2);

  await page.getByLabel("刪除：買牛奶").click();
  await expect(page.getByTestId("task-item")).toHaveCount(1);
  await expect(page.getByTestId("stat-total")).toHaveText("1");
});

test("截止日已過的任務顯示「已逾期」徽章", async ({ page }) => {
  // Server "today" is pinned to 2026-12-18 in playwright.config.js.
  await createTask(page, { title: "過期的報告", dueDate: "2026-12-17" });

  await expect(page.getByTestId("overdue-badge")).toHaveText("已逾期");
  await expect(page.getByTestId("stat-overdue")).toHaveText("1");
});

test("高優先級任務排在低優先級前面", async ({ page }) => {
  await createTask(page, { title: "低優先級的事", priority: "low" });
  await createTask(page, {
    title: "高優先級的事",
    priority: "high",
    dueDate: "2026-12-18",
  });

  await expect(page.getByTestId("task-title").nth(0)).toHaveText("高優先級的事");
  await expect(page.getByTestId("task-title").nth(1)).toHaveText("低優先級的事");
});
