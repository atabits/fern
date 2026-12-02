import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { GitHubClient } from "../src/github_api.ts";
import { todayLocalIso } from "../src/markdown.ts";
import { PAT_SECRET_KEY } from "../src/settings.ts";
import { WorkspaceStore } from "../src/storage.ts";
import { GitHubSyncEngine, mergeChecklistPreservingLocal, sameTagSet } from "../src/sync.ts";
import type { GitHubListMeta, GitHubTaskMeta } from "../src/types.ts";
import { createMockFernHost } from "./mock_fern.ts";

describe("GitHubSyncEngine two-way sync", () => {
  it("syncs issues -> repo lists, labels -> tags, checkboxes -> native checklist, and clean fern.meta", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      list_name_prefix: "GH: ",
      label_tag_prefix: "gh/",
      sync_issues_to_tasks: true,
      sync_reviews_to_tasks: true,
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) {
        return {
          status: 200,
          headers: { ETag: '"u1"' },
          body: { login: "devuser", name: "Dev User", html_url: "https://github.com/devuser" },
        };
      }
      if (req.url.includes("/issues?filter=assigned")) {
        return {
          status: 200,
          headers: { ETag: '"i1"' },
          body: [
            {
              number: 7,
              title: "Support GitHub ETag sync",
              body: "Overview text.\n\n- [ ] Parse checkboxes\n- [x] Store meta cleanly",
              state: "open",
              html_url: "https://github.com/atabits/fern/issues/7",
              repository: { full_name: "atabits/fern" },
              user: { login: "maintainer" },
              labels: [
                { name: "enhancement", color: "a2eeef" },
                { name: "good first issue", color: "7057ff" },
              ],
              comments: 1,
              updated_at: "2026-05-01T10:00:00Z",
            },
          ],
        };
      }
      if (req.url.includes("review-requested%3Adevuser")) {
        return {
          status: 200,
          headers: { ETag: '"r1"' },
          body: {
            items: [
              {
                number: 19,
                title: "Refactor plugin worker",
                body: "Please review",
                state: "open",
                draft: false,
                html_url: "https://github.com/atabits/fern/pull/19",
                repository_url: "https://api.github.com/repos/atabits/fern",
                user: { login: "teammate" },
                labels: [{ name: "rust", color: "dea584" }],
                comments: 4,
                updated_at: "2026-05-01T11:00:00Z",
              },
            ],
          },
        };
      }
      if (req.url.includes("author%3Adevuser")) {
        return { status: 200, headers: { ETag: '"p1"' }, body: { items: [] } };
      }
      if (req.url.includes("/notifications")) {
        return { status: 200, headers: { ETag: '"n1"', "X-Poll-Interval": "60" }, body: [] };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const summary = await engine.syncWorkspace({ force: true });
    assert.equal(summary.ok, true);
    assert.equal(summary.tasksCreated, 2);

    // 1. Repo -> List with clean list meta
    const lists = mock.host.lists.all();
    assert.equal(lists.length, 1);
    assert.equal(lists[0].name, "GH: atabits/fern");
    const listMeta = mock.host.meta.get<GitHubListMeta>("list", lists[0].id, "github");
    assert.equal(listMeta?.repo, "atabits/fern");

    // 2. Issue task has clean description (no metadata clutter), native checklist, labels->tags, and meta
    const issueTask = engine.getLinkedTask("issue:atabits/fern#7");
    assert.ok(issueTask);
    assert.equal(issueTask.title, "#7 Support GitHub ETag sync");
    assert.equal(issueTask.notes, "Overview text.\n\n- [ ] Parse checkboxes\n- [x] Store meta cleanly");
    assert.equal(issueTask.listId, lists[0].id);
    assert.deepEqual(issueTask.tags, ["gh/enhancement", "gh/good-first-issue"]);

    const checklist = mock.getChecklist(issueTask.id);
    assert.deepEqual(
      checklist.map((c) => ({ title: c.title, completed: c.completed })),
      [
        { title: "Parse checkboxes", completed: false },
        { title: "Store meta cleanly", completed: true },
      ],
    );

    const taskMeta = mock.host.meta.get<GitHubTaskMeta>("task", issueTask.id, "github");
    assert.equal(taskMeta?.key, "issue:atabits/fern#7");
    assert.equal(taskMeta?.autoClose, true);

    // 3. Review request PR task has autoClose = false so completing review never closes the PR
    const prTask = engine.getLinkedTask("pr:atabits/fern#19");
    assert.ok(prTask);
    assert.equal(prTask.title, "[Review] #19 Refactor plugin worker");
    const prMeta = mock.host.meta.get<GitHubTaskMeta>("task", prTask.id, "github");
    assert.equal(prMeta?.autoClose, false);

    // 4. Add a personal tag and verify a re-sync with 304 preserves personal tags and creates zero duplicates
    mock.host.tags.setTaskTags(issueTask.id, [...issueTask.tags, "personal-focus"]);
    mock.setHttpHandler((req) => {
      assert.ok(req.headers["If-None-Match"], `Expected If-None-Match on ${req.url}`);
      return { status: 304 };
    });

    const second = await engine.syncWorkspace({ force: true });
    assert.equal(second.ok, true);
    assert.equal(second.notModifiedEndpoints, second.fetchedEndpoints);
    assert.equal(second.tasksCreated, 0);
    assert.equal(second.tasksUpdated, 0);
    assert.equal(mock.host.tasks.list().length, 2);
    assert.deepEqual(mock.host.tasks.get(issueTask.id)?.tags, [
      "gh/enhancement",
      "gh/good-first-issue",
      "personal-focus",
    ]);
  });

  it("updates labels and checklist on GitHub changes while preserving personal tags and local checklist when unchanged", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      label_tag_prefix: "gh/",
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    let phase = 1;
    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) return { status: 200, body: { login: "dev" } };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };
      if (req.url.includes("/issues?filter=assigned")) {
        return {
          status: 200,
          body: [
            {
              number: 12,
              title: "Checklist & label sync",
              body:
                phase === 1
                  ? "- [ ] Item A\n- [ ] Item B"
                  : phase === 2
                    ? "- [ ] Item A\n- [ ] Item B"
                    : "- [x] Item A\n- [ ] Item B\n- [ ] Item C",
              state: "open",
              repository: { full_name: "acme/app" },
              user: { login: "dev" },
              labels:
                phase === 1
                  ? [{ name: "bug", color: "d73a4a" }]
                  : [{ name: "priority", color: "fbca04" }],
              updated_at: `2026-05-0${phase}T10:00:00Z`,
            },
          ],
        };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    await engine.syncWorkspace({ force: true });
    const task = engine.getLinkedTask("issue:acme/app#12")!;
    mock.host.tags.setTaskTags(task.id, [...task.tags, "my-personal-tag"]);
    // Simulate local user checking Item A in Fern while GitHub body did not change
    mock.host.tasks.update(task.id, {
      checklist: [
        { title: "Item A", completed: true },
        { title: "Item B", completed: false },
      ],
    });

    // Phase 2: labels changed on GitHub, body checklist unchanged -> local checklist preserved, tags updated
    phase = 2;
    await engine.syncWorkspace({ force: true });
    assert.deepEqual(mock.host.tasks.get(task.id)?.tags, ["my-personal-tag", "gh/priority"]);
    assert.equal(mock.getChecklist(task.id)[0].completed, true);

    // Phase 3: body checklist changed on GitHub -> native checklist updated with Item C
    phase = 3;
    await engine.syncWorkspace({ force: true });
    assert.deepEqual(
      mock.getChecklist(task.id).map((c) => ({ title: c.title, completed: c.completed })),
      [
        { title: "Item A", completed: true },
        { title: "Item B", completed: false },
        { title: "Item C", completed: false },
      ],
    );
  });

  it("handles task.reopened according to reopen_issue_on_reopen and postCommentAndMaybeClose", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      reopen_issue_on_reopen: true,
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const item = {
      key: "issue:acme/app#77",
      kind: "issue" as const,
      repo: "acme/app",
      owner: "acme",
      repoName: "app",
      number: 77,
      title: "Fix modal",
      body: "Body",
      state: "open" as const,
      draft: false,
      htmlUrl: "https://github.com/acme/app/issues/77",
      author: "dev",
      assignees: [],
      labels: [],
      commentsCount: 0,
      milestone: null,
      createdAt: "",
      updatedAt: "",
    };

    const task = engine.ensureTaskForItem(item, "assigned_issue");
    const calls: Array<{ method: string; url: string; body: unknown }> = [];
    mock.setHttpHandler((req) => {
      calls.push({
        method: req.method,
        url: req.url,
        body: typeof req.body === "string" ? JSON.parse(req.body) : req.body,
      });
      if (req.method === "POST") return { status: 201, body: { id: 1, body: "Closing now" } };
      if (req.method === "PATCH") {
        const b = JSON.parse(String(req.body)) as { state: string };
        return {
          status: 200,
          body: { number: 77, title: "Fix modal", state: b.state, repository: { full_name: "acme/app" } },
        };
      }
      return { status: 404 };
    });

    await engine.postCommentAndMaybeClose(item, "Closing now", true);
    assert.equal(mock.host.tasks.get(task.id)?.completed, true);
    assert.equal(calls.length, 2);
    assert.deepEqual(calls[1].body, { state: "closed", state_reason: "completed" });

    // Reopen locally -> pushes state: "open" to GitHub and restores issue into cache
    mock.host.tasks.reopen(task.id);
    await engine.handleTaskReopened(task.id);
    assert.equal(calls.length, 3);
    assert.deepEqual(calls[2].body, { state: "open" });
    assert.equal(mock.host.meta.get<GitHubTaskMeta>("task", task.id, "github")?.state, "open");
    assert.equal(store.getState().issues.some((i) => i.key === "issue:acme/app#77"), true);
  });

  it("coalesces concurrent syncWorkspace calls and respects rate-limit backoff on background sync", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    let userCalls = 0;
    mock.setHttpHandler(async (req) => {
      await Promise.resolve();
      if (req.url.endsWith("/user")) {
        userCalls += 1;
        return { status: 200, body: { login: "dev" } };
      }
      if (req.url.includes("/issues?filter=assigned")) return { status: 200, body: [] };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const [a, b] = await Promise.all([
      engine.syncWorkspace({ force: true }),
      engine.syncWorkspace({ force: true }),
    ]);
    assert.equal(a.ok, true);
    assert.equal(b.ok, true);
    assert.equal(userCalls, 1);

    // Rate limit remaining = 0 in future -> background sync skips
    store.update((c) => {
      c.rateLimit = {
        limit: 5000,
        remaining: 0,
        resetAtSec: Math.floor(Date.now() / 1000) + 600,
        updatedAt: Date.now(),
      };
    });
    const skipped = await engine.syncWorkspace({ force: false, silent: true });
    assert.equal(skipped.skipped, true);
    assert.equal(userCalls, 1);
  });

  it("handles beforeTaskComplete confirm/cancel + closing comment -> task.completed closes Issue on GitHub", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      close_issue_on_complete: true,
      confirm_before_close: true,
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const task = engine.ensureTaskForItem(
      {
        key: "issue:acme/web#55",
        kind: "issue",
        repo: "acme/web",
        owner: "acme",
        repoName: "web",
        number: 55,
        title: "Fix login button",
        body: "Details",
        state: "open",
        draft: false,
        htmlUrl: "https://github.com/acme/web/issues/55",
        author: "alice",
        assignees: ["dev"],
        labels: [],
        commentsCount: 0,
        milestone: null,
        createdAt: "2026-05-01T00:00:00Z",
        updatedAt: "2026-05-01T00:00:00Z",
      },
      "assigned_issue",
    );

    // Case 1: User declines confirm -> hook cancels completion
    mock.setConfirmHandler(() => false);
    const cancelled = await engine.handleBeforeTaskComplete(task);
    assert.equal(cancelled?.cancel, true);

    // Case 2: User confirms and enters a closing comment
    mock.setConfirmHandler(() => true);
    mock.setPromptHandler(() => "Fixed in commit abc1234!");
    const allowed = await engine.handleBeforeTaskComplete(task);
    assert.equal(allowed, undefined);

    const apiCalls: Array<{ method: string; url: string; body: unknown }> = [];
    mock.setHttpHandler((req) => {
      apiCalls.push({
        method: req.method,
        url: req.url,
        body: typeof req.body === "string" ? JSON.parse(req.body) : req.body,
      });
      if (req.method === "POST" && req.url.endsWith("/issues/55/comments")) {
        return { status: 201, body: { id: 900, body: "Fixed in commit abc1234!" } };
      }
      if (req.method === "PATCH" && req.url.endsWith("/issues/55")) {
        return {
          status: 200,
          body: {
            number: 55,
            title: "Fix login button",
            state: "closed",
            repository: { full_name: "acme/web" },
            updated_at: "2026-05-02T00:00:00Z",
          },
        };
      }
      return { status: 404 };
    });

    mock.host.tasks.complete(task.id);
    await engine.handleTaskCompleted(task.id);

    assert.equal(apiCalls.length, 2);
    assert.equal(apiCalls[0].method, "POST");
    assert.deepEqual(apiCalls[0].body, { body: "Fixed in commit abc1234!" });
    assert.equal(apiCalls[1].method, "PATCH");
    assert.deepEqual(apiCalls[1].body, { state: "closed", state_reason: "completed" });

    const metaAfter = mock.host.meta.get<GitHubTaskMeta>("task", task.id, "github");
    assert.equal(metaAfter?.state, "closed");
  });

  it("never closes a Pull Request on task.completed", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      close_issue_on_complete: true,
      confirm_before_close: true,
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const prTask = engine.ensureTaskForItem(
      {
        key: "pr:acme/web#88",
        kind: "pr",
        repo: "acme/web",
        owner: "acme",
        repoName: "web",
        number: 88,
        title: "Add dark theme",
        body: "",
        state: "open",
        draft: false,
        htmlUrl: "https://github.com/acme/web/pull/88",
        author: "bob",
        assignees: [],
        labels: [],
        commentsCount: 0,
        milestone: null,
        createdAt: "",
        updatedAt: "",
      },
      "review_request",
    );

    const hookDecision = await engine.handleBeforeTaskComplete(prTask);
    assert.equal(hookDecision, undefined);

    mock.host.tasks.complete(prTask.id);
    await engine.handleTaskCompleted(prTask.id);
    assert.equal(mock.fetches.length, 0);
  });

  it("detects remotely closed issues on GitHub and completes local Fern task without falsely completing unassigned open issues", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const closedRemoteTask = engine.ensureTaskForItem(
      {
        key: "issue:acme/app#1",
        kind: "issue",
        repo: "acme/app",
        owner: "acme",
        repoName: "app",
        number: 1,
        title: "Will be closed remotely",
        body: "",
        state: "open",
        draft: false,
        htmlUrl: "https://github.com/acme/app/issues/1",
        author: "a",
        assignees: ["dev"],
        labels: [],
        commentsCount: 0,
        milestone: null,
        createdAt: "",
        updatedAt: "",
      },
      "assigned_issue",
    );

    const unassignedOpenTask = engine.ensureTaskForItem(
      {
        key: "issue:acme/app#2",
        kind: "issue",
        repo: "acme/app",
        owner: "acme",
        repoName: "app",
        number: 2,
        title: "Will be unassigned but stay open",
        body: "",
        state: "open",
        draft: false,
        htmlUrl: "https://github.com/acme/app/issues/2",
        author: "a",
        assignees: ["dev"],
        labels: [],
        commentsCount: 0,
        milestone: null,
        createdAt: "",
        updatedAt: "",
      },
      "assigned_issue",
    );

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) {
        return { status: 200, body: { login: "dev" } };
      }
      if (req.url.includes("/issues?filter=assigned")) {
        return { status: 200, body: [] }; // Both disappeared from open assigned issues
      }
      if (req.url.includes("/search/issues")) {
        return { status: 200, body: { items: [] } };
      }
      if (req.url.includes("/notifications")) {
        return { status: 200, body: [] };
      }
      if (req.url.endsWith("/repos/acme/app/issues/1")) {
        return {
          status: 200,
          body: { number: 1, title: "Will be closed remotely", state: "closed", repository: { full_name: "acme/app" } },
        };
      }
      if (req.url.endsWith("/repos/acme/app/issues/2")) {
        return {
          status: 200,
          body: { number: 2, title: "Will be unassigned but stay open", state: "open", repository: { full_name: "acme/app" } },
        };
      }
      return { status: 404 };
    });

    const res = await engine.syncWorkspace({ force: true });
    assert.equal(res.ok, true);
    assert.equal(res.tasksCompletedRemotely, 1);
    assert.equal(mock.host.tasks.get(closedRemoteTask.id)?.completed, true);
    assert.equal(mock.host.tasks.get(unassignedOpenTask.id)?.completed, false);
  });

  it("schedules item for Today (creating task if needed) and clears someday bucket", () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const task = engine.scheduleItemForToday(
      {
        key: "pr:acme/app#44",
        kind: "pr",
        repo: "acme/app",
        owner: "acme",
        repoName: "app",
        number: 44,
        title: "Review payment PR",
        body: "- [ ] Check webhook signature",
        state: "open",
        draft: false,
        htmlUrl: "https://github.com/acme/app/pull/44",
        author: "bob",
        assignees: [],
        labels: [{ name: "urgent", color: "ff0000" }],
        commentsCount: 0,
        milestone: null,
        createdAt: "",
        updatedAt: "",
      },
      "review_request",
    );

    assert.equal(task.dueDate, todayLocalIso());
    assert.equal(task.scheduleBucket, "none");
    assert.equal(mock.getChecklist(task.id).length, 1);
  });

  it("does not spam-recreate user-deleted tasks on background sync, but recreates on explicit action", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const rawIssue = {
      number: 99,
      title: "Optional cleanup",
      body: "Body",
      state: "open",
      html_url: "https://github.com/acme/app/issues/99",
      repository: { full_name: "acme/app" },
      user: { login: "dev" },
      labels: [],
      comments: 0,
      updated_at: "2026-05-01T10:00:00Z",
    };

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) return { status: 200, body: { login: "dev" } };
      if (req.url.includes("/issues?filter=assigned")) return { status: 200, body: [rawIssue] };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    await engine.syncWorkspace({ force: true });
    const firstTask = engine.getLinkedTask("issue:acme/app#99");
    assert.ok(firstTask);

    // User trashes the task in Fern
    mock.host.tasks.delete(firstTask.id);
    assert.equal(engine.getLinkedTask("issue:acme/app#99"), null);

    // Next sync must NOT recreate the deleted task
    const res = await engine.syncWorkspace({ force: true });
    assert.equal(res.tasksCreated, 0);
    assert.equal(engine.getLinkedTask("issue:acme/app#99"), null);

    // Explicit "To Today" / Create Task button DOES recreate it cleanly
    const recreated = engine.scheduleItemForToday(store.getState().issues[0], "assigned_issue");
    assert.notEqual(recreated.id, firstTask.id);
    assert.equal(recreated.dueDate, todayLocalIso());
    // Old deleted task metadata must have been cleared so index rebuilds always find the live task
    assert.equal(mock.host.meta.get("task", firstTask.id, "github"), null);
    assert.equal(engine.countActiveLinkedTasks(), 1);
  });

  it("preserves local task edits (notes/title/custom list) and local checklist progress when GitHub adds a new checkbox", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    let phase = 1;
    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) return { status: 200, body: { login: "dev" } };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };
      if (req.url.includes("/issues?filter=assigned")) {
        return {
          status: 200,
          body: [
            {
              number: 30,
              title: "Original issue title",
              body:
                phase <= 2
                  ? "Original body\n\n- [ ] Step A\n- [x] Step B"
                  : "Original body\n\n- [ ] Step A\n- [ ] Step B\n- [ ] Step C",
              state: "open",
              repository: { full_name: "acme/app" },
              user: { login: "dev" },
              labels: [],
              updated_at: `2026-05-0${phase}T10:00:00Z`,
            },
          ],
        };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    await engine.syncWorkspace({ force: true });
    const task = engine.getLinkedTask("issue:acme/app#30")!;
    const customList = mock.host.lists.create("My Sprint");

    // User edits local notes, title, moves to custom list, and checks off Step A locally
    mock.host.tasks.update(task.id, {
      title: "Custom local title",
      notes: "My personal notes",
      listId: customList.id,
      checklist: [
        { title: "Step A", completed: true },
        { title: "Step B", completed: true },
      ],
    });

    // Phase 2: GitHub did NOT change title/body -> local title, notes, custom list MUST stay intact!
    phase = 2;
    await engine.syncWorkspace({ force: true });
    const afterPhase2 = mock.host.tasks.get(task.id)!;
    assert.equal(afterPhase2.title, "Custom local title");
    assert.equal(afterPhase2.notes, "My personal notes");
    assert.equal(afterPhase2.listId, customList.id);

    // Phase 3: GitHub unchecked Step B (`true -> false`) and added Step C, while Step A stayed unchecked remotely.
    // Expected: Step A stays locally checked (`true`), Step B honors remote uncheck (`false`), Step C added (`false`), custom list preserved!
    phase = 3;
    await engine.syncWorkspace({ force: true });
    const afterPhase3 = mock.host.tasks.get(task.id)!;
    assert.equal(afterPhase3.listId, customList.id);
    assert.deepEqual(
      mock.getChecklist(task.id).map((c) => ({ title: c.title, completed: c.completed })),
      [
        { title: "Step A", completed: true },
        { title: "Step B", completed: false },
        { title: "Step C", completed: false },
      ],
    );

    // Direct helper check for sameTagSet duplicate bug
    assert.equal(sameTagSet(["bug", "feat"], ["bug", "BUG"]), false);
    assert.equal(sameTagSet(["Bug", "Feat"], ["feat", "bug"]), true);
    assert.deepEqual(
      mergeChecklistPreservingLocal(
        [{ title: "A", completed: false }],
        [{ title: "A", completed: false }],
        [{ title: "A", completed: true }],
      ),
      [{ title: "A", completed: true }],
    );
  });

  it("does not leak phantom UUIDs into taskIndex/repoListIndex when fern.batch rolls back", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) return { status: 200, body: { login: "dev" } };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };
      if (req.url.includes("/issues?filter=assigned")) {
        return {
          status: 200,
          body: [
            { number: 1, title: "First", state: "open", repository: { full_name: "acme/app" } },
            { number: 2, title: "Second triggers failure", state: "open", repository: { full_name: "acme/app" } },
          ],
        };
      }
      return { status: 404 };
    });

    const origCreate = mock.host.tasks.create;
    let creates = 0;
    mock.host.tasks.create = (draft) => {
      creates += 1;
      if (creates === 2) {
        throw new Error("simulated SQLite failure");
      }
      return origCreate(draft);
    };

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const res = await engine.syncWorkspace({ force: true, silent: true });
    assert.equal(res.ok, false);
    assert.equal(mock.host.tasks.list().length, 0);
    assert.equal(mock.host.lists.all().length, 0);
    // Crucial: cache indexes must remain empty after rollback!
    assert.deepEqual(store.getState().taskIndex, {});
    assert.deepEqual(store.getState().repoListIndex, {});
  });

  it("resets stale feeds and ETags on account switch, detects remotely merged PRs, and bounds per-item ETags", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      sync_reviews_to_tasks: true,
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_alice");

    let activeAccount: "alice" | "bob" = "alice";
    let prMerged = false;

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) {
        return {
          status: 200,
          headers: { ETag: activeAccount === "alice" ? '"u-alice"' : '"u-bob"' },
          body: { login: activeAccount },
        };
      }
      if (req.url.includes("/issues?filter=assigned")) {
        return { status: 200, headers: { ETag: '"i-1"' }, body: [] };
      }
      if (req.url.includes("review-requested")) {
        if (activeAccount === "alice" && !prMerged) {
          return {
            status: 200,
            headers: { ETag: '"r-alice"' },
            body: {
              items: [
                {
                  number: 42,
                  title: "Feature PR",
                  state: "open",
                  repository_url: "https://api.github.com/repos/acme/app",
                  user: { login: "teammate" },
                },
              ],
            },
          };
        }
        return { status: 200, body: { items: [] } };
      }
      if (req.url.includes("author")) {
        return { status: 200, body: { items: [] } };
      }
      if (req.url.includes("/notifications")) {
        return {
          status: 200,
          headers: { ETag: activeAccount === "alice" ? '"n-alice"' : '"n-bob"' },
          body:
            activeAccount === "alice"
              ? [{ id: "n1", reason: "mention", repository: { full_name: "acme/app" }, subject: { title: "Alice notif", type: "Issue" } }]
              : [],
        };
      }
      if (req.url.endsWith("/repos/acme/app/issues/42")) {
        return {
          status: 200,
          headers: { ETag: '"pr-42-closed"' },
          body: { number: 42, title: "Feature PR", state: "closed", repository: { full_name: "acme/app" } },
        };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    // 1. Alice syncs -> gets PR #42 task and Alice notification
    await engine.syncWorkspace({ force: true });
    const prTask = engine.getLinkedTask("pr:acme/app#42");
    assert.ok(prTask);
    assert.equal(store.getState().notifications.length, 1);

    // 2. PR #42 is merged/closed on GitHub -> remote check completes Fern task and clears per-item ETag
    prMerged = true;
    const afterMerge = await engine.syncWorkspace({ force: true });
    assert.equal(afterMerge.tasksCompletedRemotely, 1);
    assert.equal(mock.host.tasks.get(prTask.id)?.completed, true);
    assert.equal(store.getState().etags["issue:acme/app#42"], undefined);

    // 3. Switch PAT to Bob -> stale Alice notifications and ETags are purged cleanly
    activeAccount = "bob";
    await engine.syncWorkspace({ force: false });
    assert.equal(store.getState().viewer?.login, "bob");
    assert.equal(store.getState().notifications.length, 0);

    // 4. Per-item ETags stay bounded <= 100 when saving
    store.update((c) => {
      for (let i = 0; i < 140; i += 1) {
        c.etags[`issue:acme/app#${i}`] = `"e-${i}"`;
      }
    });
    const remainingIssueEtags = Object.keys(store.getState().etags).filter((k) =>
      k.startsWith("issue:"),
    );
    assert.equal(remainingIssueEtags.length, 100);
  });

  it("rotates HTTP 404/410 unreachable tasks to the back of the remote-closure probe queue without starving other items", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    // Seed 12 disappeared tasks: #1..#5 will return 404, #6..#10 will return 410,
    // #11 is genuinely closed remotely, #12 is still open.
    const tasks: Array<{ number: number; id: string }> = [];
    const baseTime = 1_700_000_000_000;
    for (let n = 1; n <= 12; n += 1) {
      const task = engine.ensureTaskForItem(
        {
          key: `issue:acme/app#${n}`,
          kind: "issue",
          repo: "acme/app",
          owner: "acme",
          repoName: "app",
          number: n,
          title: `Issue #${n}`,
          body: "",
          state: "open",
          draft: false,
          htmlUrl: `https://github.com/acme/app/issues/${n}`,
          author: "dev",
          assignees: ["dev"],
          labels: [],
          commentsCount: 0,
          milestone: null,
          createdAt: "2026-05-01T00:00:00Z",
          updatedAt: "2026-05-01T00:00:00Z",
        },
        "assigned_issue",
      );
      const meta = mock.host.meta.get<GitHubTaskMeta>("task", task.id, "github")!;
      mock.host.meta.set("task", task.id, "github", {
        ...meta,
        syncedAt: baseTime + n,
      });
      tasks.push({ number: n, id: task.id });
    }

    // Seed stale per-item ETags for unreachable items to verify cleanup on 404/410.
    store.update((c) => {
      c.etags["issue:acme/app#1"] = '"etag-404"';
      c.etags["issue:acme/app#6"] = '"etag-410"';
    });

    const probedSync1: number[] = [];
    const probedSync2: number[] = [];
    let currentSync = 1;

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) return { status: 200, body: { login: "dev" } };
      if (req.url.includes("/issues?filter=assigned")) return { status: 200, body: [] };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };

      const issueMatch = /\/repos\/acme\/app\/issues\/(\d+)$/.exec(req.url);
      if (issueMatch) {
        const num = Number(issueMatch[1]);
        if (currentSync === 1) probedSync1.push(num);
        else probedSync2.push(num);

        if (num >= 1 && num <= 5) {
          return { status: 404, body: { message: "Not Found" } };
        }
        if (num >= 6 && num <= 10) {
          return { status: 410, body: { message: "This issue was deleted" } };
        }
        if (num === 11) {
          return {
            status: 200,
            body: {
              number: 11,
              title: "Issue #11",
              state: "closed",
              repository: { full_name: "acme/app" },
              updated_at: "2026-05-03T00:00:00Z",
            },
          };
        }
        if (num === 12) {
          return {
            status: 200,
            body: {
              number: 12,
              title: "Issue #12",
              state: "open",
              repository: { full_name: "acme/app" },
              updated_at: "2026-05-02T00:00:00Z",
            },
          };
        }
      }
      return { status: 404 };
    });

    // Sync 1: probes oldest 10 (#1..#10, all 404/410), bumps their syncedAt, does not close them.
    const res1 = await engine.syncWorkspace({ force: true });
    assert.equal(res1.ok, true);
    assert.equal(res1.tasksCompletedRemotely, 0);
    assert.deepEqual(probedSync1, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);

    const task11SyncedAt = mock.host.meta.get<GitHubTaskMeta>("task", tasks[10].id, "github")!.syncedAt;
    for (let i = 0; i < 10; i += 1) {
      assert.equal(mock.host.tasks.get(tasks[i].id)?.completed, false);
      const bumpedAt = mock.host.meta.get<GitHubTaskMeta>("task", tasks[i].id, "github")!.syncedAt;
      assert.ok(
        bumpedAt > task11SyncedAt,
        `expected 404/410 task #${i + 1} syncedAt (${bumpedAt}) > unprobed #11 (${task11SyncedAt})`,
      );
    }
    assert.equal(store.getState().etags["issue:acme/app#1"], undefined);
    assert.equal(store.getState().etags["issue:acme/app#6"], undefined);

    // Sync 2 (immediately after, potentially within the same ms): #11 and #12 MUST be probed first!
    currentSync = 2;
    const res2 = await engine.syncWorkspace({ force: true });
    assert.equal(res2.ok, true);
    assert.equal(res2.tasksCompletedRemotely, 1);
    assert.deepEqual(probedSync2.slice(0, 2), [11, 12]);
    assert.equal(mock.host.tasks.get(tasks[10].id)?.completed, true);
    assert.equal(mock.host.tasks.get(tasks[11].id)?.completed, false);
  });

  it("does not bump syncedAt on transient HTTP 500 during remote-closure probes", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const task = engine.ensureTaskForItem(
      {
        key: "issue:acme/app#50",
        kind: "issue",
        repo: "acme/app",
        owner: "acme",
        repoName: "app",
        number: 50,
        title: "Transient 500 issue",
        body: "",
        state: "open",
        draft: false,
        htmlUrl: "https://github.com/acme/app/issues/50",
        author: "dev",
        assignees: ["dev"],
        labels: [],
        commentsCount: 0,
        milestone: null,
        createdAt: "",
        updatedAt: "",
      },
      "assigned_issue",
    );
    const initialSyncedAt = 1_700_000_000_000;
    const meta = mock.host.meta.get<GitHubTaskMeta>("task", task.id, "github")!;
    mock.host.meta.set("task", task.id, "github", { ...meta, syncedAt: initialSyncedAt });

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) return { status: 200, body: { login: "dev" } };
      if (req.url.includes("/issues?filter=assigned")) return { status: 200, body: [] };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };
      if (req.url.endsWith("/repos/acme/app/issues/50")) {
        return { status: 500, body: { message: "Internal Server Error" } };
      }
      return { status: 404 };
    });

    const res = await engine.syncWorkspace({ force: true });
    assert.equal(res.ok, true);
    assert.equal(
      mock.host.meta.get<GitHubTaskMeta>("task", task.id, "github")?.syncedAt,
      initialSyncedAt,
    );
  });

  it("does not overwrite concurrently closed/deleted task metadata during async probes and stops early on HTTP 401", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const makeIssue = (n: number) => ({
      key: `issue:acme/app#${n}`,
      kind: "issue" as const,
      repo: "acme/app",
      owner: "acme",
      repoName: "app",
      number: n,
      title: `Issue #${n}`,
      body: "",
      state: "open" as const,
      draft: false,
      htmlUrl: `https://github.com/acme/app/issues/${n}`,
      author: "dev",
      assignees: ["dev"],
      labels: [],
      commentsCount: 0,
      milestone: null,
      createdAt: "",
      updatedAt: "",
    });

    const t1 = engine.ensureTaskForItem(makeIssue(61), "assigned_issue");
    const t2 = engine.ensureTaskForItem(makeIssue(62), "assigned_issue");
    const t3 = engine.ensureTaskForItem(makeIssue(63), "assigned_issue");
    const base = 1_700_000_000_000;
    for (const [idx, task] of [t1, t2, t3].entries()) {
      const m = mock.host.meta.get<GitHubTaskMeta>("task", task.id, "github")!;
      mock.host.meta.set("task", task.id, "github", { ...m, syncedAt: base + idx });
    }

    const probed: number[] = [];
    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) return { status: 200, body: { login: "dev" } };
      if (req.url.includes("/issues?filter=assigned")) return { status: 200, body: [] };
      if (req.url.includes("/search/issues")) return { status: 200, body: { items: [] } };
      if (req.url.includes("/notifications")) return { status: 200, body: [] };

      if (req.url.endsWith("/repos/acme/app/issues/61")) {
        probed.push(61);
        return { status: 404, body: { message: "Not Found" } };
      }
      if (req.url.endsWith("/repos/acme/app/issues/62")) {
        probed.push(62);
        // Simulate concurrent local completion + closed meta update while probes are running!
        mock.host.tasks.complete(t1.id);
        const curMeta = mock.host.meta.get<GitHubTaskMeta>("task", t1.id, "github")!;
        mock.host.meta.set("task", t1.id, "github", { ...curMeta, state: "closed" });
        return { status: 401, body: { message: "Bad credentials" } };
      }
      if (req.url.endsWith("/repos/acme/app/issues/63")) {
        probed.push(63);
        return { status: 200, body: { number: 63, title: "Issue #63", state: "open" } };
      }
      return { status: 404 };
    });

    const res = await engine.syncWorkspace({ force: true });
    assert.equal(res.ok, true);
    // HTTP 401 on #62 must abort remaining probes so #63 is not needlessly called
    assert.deepEqual(probed, [61, 62]);
    // Concurrent completion/closed meta on t1 must NOT be clobbered back to state: "open"
    assert.equal(mock.host.tasks.get(t1.id)?.completed, true);
    assert.equal(mock.host.meta.get<GitHubTaskMeta>("task", t1.id, "github")?.state, "closed");
  });

  it("does not reopen a locally closed issue when an in-flight sync finishes with a stale open snapshot", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      sync_issues_to_tasks: true,
      close_issue_on_complete: true,
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const engine = new GitHubSyncEngine(mock.host, store, client);

    const openIssuePayload = {
      number: 88,
      title: "Race condition issue",
      body: "Close me mid-sync",
      state: "open",
      html_url: "https://github.com/acme/app/issues/88",
      repository: { full_name: "acme/app" },
      user: { login: "dev" },
      labels: [],
      comments: 0,
      updated_at: "2026-05-01T10:00:00Z",
    };

    let syncPass = 0;
    let linkedTaskId = "";

    mock.setHttpHandler(async (req) => {
      if (req.url.endsWith("/user")) {
        return { status: 200, body: { login: "dev" } };
      }
      if (req.url.includes("/issues?filter=assigned")) {
        // Both pass 1 and pass 2 return #88 as open (pass 2's snapshot was fetched before local close).
        return { status: 200, body: [openIssuePayload] };
      }
      if (req.method === "PATCH" && req.url.endsWith("/repos/acme/app/issues/88")) {
        return {
          status: 200,
          body: {
            ...openIssuePayload,
            state: "closed",
            updated_at: "2026-05-01T10:05:00Z",
          },
        };
      }
      if (req.url.includes("review-requested%3Adev")) {
        if (syncPass === 2 && linkedTaskId) {
          // User completes the Fern task locally while executeSync is in flight.
          mock.host.tasks.complete(linkedTaskId);
          await engine.handleTaskCompleted(linkedTaskId);
        }
        return { status: 200, body: { items: [] } };
      }
      if (req.url.includes("author%3Adev")) {
        return { status: 200, body: { items: [] } };
      }
      if (req.url.includes("/notifications")) {
        return { status: 200, body: [] };
      }
      return { status: 404 };
    });

    // Pass 1: create linked Fern task for open issue #88.
    syncPass = 1;
    const first = await engine.syncWorkspace({ force: true });
    assert.equal(first.ok, true);
    const task = engine.getLinkedTask("issue:acme/app#88");
    assert.ok(task);
    assert.equal(task.completed, false);
    linkedTaskId = task.id;

    // Pass 2: fetchAssignedIssues sees #88 open, then user closes it locally before sync commits.
    syncPass = 2;
    const second = await engine.syncWorkspace({ force: true });
    assert.equal(second.ok, true);

    // Task must remain completed, meta must remain closed, and cache.issues must not resurrect #88.
    assert.equal(mock.host.tasks.get(linkedTaskId)?.completed, true);
    assert.equal(
      mock.host.meta.get<GitHubTaskMeta>("task", linkedTaskId, "github")?.state,
      "closed",
    );
    assert.equal(
      store.getState().issues.some((i) => i.key === "issue:acme/app#88"),
      false,
    );
  });
});
