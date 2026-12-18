// Layer 2: system tests — black-box Web API tests.
//
// These tests know nothing about Rust internals. They spawn the real
// compiled server binary on an OS-assigned port (PORT=0) and talk to it
// over HTTP exactly like a real client would, with "today" pinned via
// TODAY_OVERRIDE so overdue/urgency assertions are deterministic.
//
// Run with: npm run test:system   (builds the server first)

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import path from "node:path";
import { after, before, beforeEach, test } from "node:test";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const binary = path.join(
  root,
  "server/target/debug",
  process.platform === "win32" ? "taskboard-server.exe" : "taskboard-server",
);

let server;
let baseUrl;

before(async () => {
  server = spawn(binary, [], {
    env: {
      ...process.env,
      HOST: "127.0.0.1",
      PORT: "0", // OS picks a free port; the server prints it on stdout.
      ALLOW_TEST_RESET: "1",
      TODAY_OVERRIDE: "2026-12-18",
    },
    stdio: ["ignore", "pipe", "pipe"],
  });

  baseUrl = await new Promise((resolve, reject) => {
    let stdout = "";
    let stderr = "";
    const timer = setTimeout(
      () => reject(new Error(`server did not start in 15s\nstdout: ${stdout}\nstderr: ${stderr}`)),
      15_000,
    );
    server.stdout.on("data", (chunk) => {
      stdout += chunk;
      const match = stdout.match(/listening on (http:\/\/[^\s]+)/);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
    server.stderr.on("data", (chunk) => { stderr += chunk; });
    server.on("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`server exited early (code ${code})\nstdout: ${stdout}\nstderr: ${stderr}`));
    });
  });
});

after(() => {
  server?.kill("SIGTERM");
});

beforeEach(async () => {
  const response = await fetch(`${baseUrl}/api/test/reset`, { method: "POST" });
  assert.equal(response.status, 204, "test reset should clear all tasks");
});

async function request(method, pathname, body) {
  const response = await fetch(`${baseUrl}${pathname}`, {
    method,
    headers: body === undefined ? undefined : { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await response.text();
  return {
    status: response.status,
    headers: response.headers,
    text,
    json: text ? JSON.parse(text) : null,
  };
}

async function createTask(body) {
  const result = await request("POST", "/api/tasks", body);
  assert.equal(result.status, 201, `create failed: ${result.text}`);
  return result.json;
}

test("health endpoint and static client are served", async () => {
  const health = await request("GET", "/api/health");
  assert.equal(health.status, 200);
  assert.equal(health.json.status, "ok");
  assert.equal(health.json.service, "taskboard");

  const index = await fetch(`${baseUrl}/`);
  assert.equal(index.status, 200);
  assert.match(index.headers.get("content-type"), /text\/html/);
  assert.match(await index.text(), /TaskBoard 任務清單/);

  const script = await fetch(`${baseUrl}/app.js`);
  assert.equal(script.status, 200);
  assert.match(script.headers.get("content-type"), /javascript/);

  const styles = await fetch(`${baseUrl}/styles.css`);
  assert.equal(styles.status, 200);
  assert.match(styles.headers.get("content-type"), /text\/css/);
});

test("creating a task applies defaults and derived fields", async () => {
  const task = await createTask({
    title: "  交期末報告  ",
    priority: "high",
    due_date: "2026-12-18", // due "today" (pinned)
  });
  assert.equal(task.title, "交期末報告"); // trimmed by the server
  assert.equal(task.category, "一般"); // default category
  assert.equal(task.done, false);
  assert.equal(task.overdue, false);
  assert.equal(task.urgency_score, 90); // high (60) + due today (30)

  const list = await request("GET", "/api/tasks");
  assert.equal(list.status, 200);
  assert.equal(list.json.tasks.length, 1);
  assert.deepEqual(list.json.stats, {
    total: 1, pending: 1, done: 0, overdue: 0, completion_rate: 0,
  });
});

test("invalid input is rejected with 400 and creates nothing", async () => {
  const invalidBodies = [
    [{}, /title/],
    [{ title: "   " }, /title/],
    [{ title: "字".repeat(81) }, /title/],
    [{ title: "ok", priority: "urgent" }, /priority/],
    [{ title: "ok", due_date: "2026-02-30" }, /due_date/],
    [{ title: "ok", category: "類".repeat(25) }, /category/],
  ];
  for (const [body, messagePattern] of invalidBodies) {
    const result = await request("POST", "/api/tasks", body);
    assert.equal(result.status, 400, JSON.stringify(body));
    assert.match(result.json.error, messagePattern);
  }

  const list = await request("GET", "/api/tasks");
  assert.equal(list.json.tasks.length, 0);
});

test("list supports sorting, status/priority filters and search", async () => {
  await createTask({ title: "買牛奶", category: "生活", priority: "low" });
  const urgent = await createTask({
    title: "交期末報告", category: "學校", priority: "high", due_date: "2026-12-17",
  });
  await createTask({ title: "整理筆記", category: "學校", priority: "medium" });

  const all = await request("GET", "/api/tasks");
  assert.equal(all.json.tasks[0].id, urgent.id, "overdue high-priority task sorts first");
  assert.equal(all.json.tasks[0].overdue, true);
  assert.equal(all.json.tasks[0].urgency_score, 102); // 60 + 40 + 1 day * 2

  const school = await request("GET", "/api/tasks?q=" + encodeURIComponent("學校"));
  assert.deepEqual(
    school.json.tasks.map((task) => task.title).sort(),
    ["交期末報告", "整理筆記"],
  );

  const high = await request("GET", "/api/tasks?priority=high");
  assert.equal(high.json.tasks.length, 1);
  assert.equal(high.json.tasks[0].title, "交期末報告");

  await request("PATCH", `/api/tasks/${urgent.id}`, { done: true });
  const pending = await request("GET", "/api/tasks?status=pending");
  assert.equal(pending.json.tasks.length, 2);
  const done = await request("GET", "/api/tasks?status=done");
  assert.equal(done.json.tasks.length, 1);
  assert.equal(done.json.tasks[0].urgency_score, 0, "done tasks score 0");

  assert.equal((await request("GET", "/api/tasks?status=archived")).status, 400);
  assert.equal((await request("GET", "/api/tasks?priority=urgent")).status, 400);
});

test("patch updates fields, validates, and 404s on missing tasks", async () => {
  const task = await createTask({ title: "舊標題" });

  const patched = await request("PATCH", `/api/tasks/${task.id}`, {
    done: true, title: "新標題", priority: "low",
  });
  assert.equal(patched.status, 200);
  assert.equal(patched.json.done, true);
  assert.equal(patched.json.title, "新標題");
  assert.equal(patched.json.priority, "low");

  assert.equal((await request("PATCH", "/api/tasks/9999", { done: true })).status, 404);
  assert.equal((await request("PATCH", `/api/tasks/${task.id}`, {})).status, 400);

  // A patch mixing a valid change with an invalid one applies neither.
  const rejected = await request("PATCH", `/api/tasks/${task.id}`, {
    done: false, title: "   ",
  });
  assert.equal(rejected.status, 400);
  const list = await request("GET", "/api/tasks");
  assert.equal(list.json.tasks[0].done, true);
  assert.equal(list.json.tasks[0].title, "新標題");
});

test("delete removes the task and a second delete is 404", async () => {
  const task = await createTask({ title: "要刪掉的" });

  const deleted = await request("DELETE", `/api/tasks/${task.id}`);
  assert.equal(deleted.status, 204);
  assert.equal(deleted.text, "");

  const list = await request("GET", "/api/tasks");
  assert.equal(list.json.tasks.length, 0);
  assert.equal((await request("DELETE", `/api/tasks/${task.id}`)).status, 404);
});

test("stats endpoint counts pending overdue tasks only", async () => {
  await createTask({ title: "過期的", due_date: "2026-12-01" });
  const finished = await createTask({ title: "做完的", due_date: "2026-12-01" });
  await request("PATCH", `/api/tasks/${finished.id}`, { done: true });
  await createTask({ title: "普通的" });

  const stats = await request("GET", "/api/stats");
  assert.equal(stats.status, 200);
  assert.deepEqual(stats.json, {
    total: 3, pending: 2, done: 1, overdue: 1, completion_rate: 33.3,
  });
});

test("unknown routes return 404", async () => {
  assert.equal((await request("GET", "/api/does-not-exist")).status, 404);
});
