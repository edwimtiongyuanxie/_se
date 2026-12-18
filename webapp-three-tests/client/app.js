// TaskBoard client. Plain browser JavaScript, no build step and — by
// design for this demo — no client unit tests. The behaviour users see is
// covered end-to-end by the Playwright tests instead.
"use strict";

const PRIORITY_LABELS = { low: "低", medium: "中", high: "高" };

const state = { status: "all", query: "" };

const form = document.querySelector("#task-form");
const titleInput = document.querySelector("#title");
const categoryInput = document.querySelector("#category");
const prioritySelect = document.querySelector("#priority");
const dueDateInput = document.querySelector("#due-date");
const searchInput = document.querySelector("#search");
const listEl = document.querySelector('[data-testid="task-list"]');
const emptyEl = document.querySelector('[data-testid="empty-state"]');
const errorEl = document.querySelector('[data-testid="error-message"]');

function showError(message) {
  errorEl.textContent = message;
  errorEl.hidden = !message;
}

function escapeHtml(value) {
  return String(value).replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[ch]));
}

async function api(path, options = {}) {
  const response = await fetch(path, {
    headers: { "content-type": "application/json" },
    ...options,
  });
  if (response.status === 204) return null;
  const body = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(body.error || `請求失敗（HTTP ${response.status}）`);
  }
  return body;
}

function renderStats(stats) {
  document.querySelector('[data-testid="stat-total"]').textContent = stats.total;
  document.querySelector('[data-testid="stat-pending"]').textContent = stats.pending;
  document.querySelector('[data-testid="stat-done"]').textContent = stats.done;
  document.querySelector('[data-testid="stat-overdue"]').textContent = stats.overdue;
  document.querySelector('[data-testid="stat-rate"]').textContent = `${stats.completion_rate}%`;
}

function renderTasks(tasks) {
  emptyEl.hidden = tasks.length > 0;
  listEl.innerHTML = tasks.map((task) => `
    <li class="task${task.done ? " done" : ""}" data-testid="task-item" data-id="${task.id}">
      <label class="task-main">
        <input type="checkbox" data-testid="task-toggle" ${task.done ? "checked" : ""}
               aria-label="完成：${escapeHtml(task.title)}">
        <span class="task-title" data-testid="task-title">${escapeHtml(task.title)}</span>
      </label>
      <span class="badge category">${escapeHtml(task.category)}</span>
      <span class="badge priority-${task.priority}">優先級：${PRIORITY_LABELS[task.priority]}</span>
      ${task.due_date ? `<span class="badge due">截止：${escapeHtml(task.due_date)}</span>` : ""}
      ${task.overdue ? `<span class="badge overdue" data-testid="overdue-badge">已逾期</span>` : ""}
      ${task.done ? "" : `<span class="badge urgency">緊急度 ${task.urgency_score}</span>`}
      <button type="button" class="danger" data-testid="task-delete"
              aria-label="刪除：${escapeHtml(task.title)}">刪除</button>
    </li>`).join("");
}

async function refresh() {
  const params = new URLSearchParams({ status: state.status });
  if (state.query) params.set("q", state.query);
  const data = await api(`/api/tasks?${params}`);
  renderTasks(data.tasks);
  renderStats(data.stats);
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const title = titleInput.value.trim();
  if (!title) {
    showError("標題不可為空");
    titleInput.focus();
    return;
  }
  try {
    await api("/api/tasks", {
      method: "POST",
      body: JSON.stringify({
        title,
        category: categoryInput.value.trim() || undefined,
        priority: prioritySelect.value,
        due_date: dueDateInput.value || undefined,
      }),
    });
    showError("");
    form.reset();
    prioritySelect.value = "medium";
    titleInput.focus();
    await refresh();
  } catch (error) {
    showError(error.message);
  }
});

listEl.addEventListener("change", async (event) => {
  const checkbox = event.target.closest('[data-testid="task-toggle"]');
  if (!checkbox) return;
  const id = checkbox.closest("[data-id]").dataset.id;
  try {
    await api(`/api/tasks/${id}`, {
      method: "PATCH",
      body: JSON.stringify({ done: checkbox.checked }),
    });
    await refresh();
  } catch (error) {
    showError(error.message);
    await refresh();
  }
});

listEl.addEventListener("click", async (event) => {
  const button = event.target.closest('[data-testid="task-delete"]');
  if (!button) return;
  const id = button.closest("[data-id]").dataset.id;
  try {
    await api(`/api/tasks/${id}`, { method: "DELETE" });
    await refresh();
  } catch (error) {
    showError(error.message);
  }
});

document.querySelectorAll("[data-filter]").forEach((button) => {
  button.addEventListener("click", async () => {
    state.status = button.dataset.filter;
    document.querySelectorAll("[data-filter]").forEach((other) => {
      other.setAttribute("aria-pressed", String(other === button));
    });
    await refresh();
  });
});

searchInput.addEventListener("input", async () => {
  state.query = searchInput.value.trim();
  await refresh();
});

refresh().catch((error) => showError(`無法載入任務：${error.message}`));
