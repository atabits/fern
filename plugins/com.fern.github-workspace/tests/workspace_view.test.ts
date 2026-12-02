import assert from "node:assert/strict";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import * as esbuild from "esbuild";
import { GitHubClient } from "../src/github_api.ts";
import { PAT_SECRET_KEY } from "../src/settings.ts";
import { WorkspaceStore } from "../src/storage.ts";
import { GitHubSyncEngine } from "../src/sync.ts";
import type { FernHost } from "../src/types.ts";
import { createMockFernHost } from "./mock_fern.ts";

interface TestUiNode {
  type: string;
  key?: string;
  label?: string;
  title?: string;
  tooltip?: string;
  value?: string;
  loading?: boolean;
  selected?: boolean;
  onClick?: () => unknown;
  onChange?: (val: unknown) => unknown;
  children?: TestUiNode[];
  child?: TestUiNode;
}

interface ViewModule {
  createWorkspaceView: (deps: {
    store: WorkspaceStore;
    client: GitHubClient;
    syncEngine: GitHubSyncEngine;
    onAuthChanged: () => void;
  }) => { render: () => TestUiNode; mount: () => void; unmount: () => void };
}

const pluginDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const repoSdkSrc = path.resolve(pluginDir, "../../sdk/fern-sdk/src");

let cachedViewModulePromise: Promise<ViewModule> | null = null;

async function loadWorkspaceViewModule(): Promise<ViewModule> {
  if (!cachedViewModulePromise) {
    cachedViewModulePromise = (async () => {
      const result = await esbuild.build({
        entryPoints: [path.join(pluginDir, "src/ui/WorkspaceView.tsx")],
        bundle: true,
        write: false,
        format: "esm",
        target: "es2022",
        platform: "neutral",
        jsx: "automatic",
        jsxImportSource: "@fern/sdk",
        alias: {
          "@fern/sdk": path.join(repoSdkSrc, "index.ts"),
          "@fern/sdk/jsx-runtime": path.join(repoSdkSrc, "jsx-runtime.ts"),
          "@fern/sdk/jsx-dev-runtime": path.join(repoSdkSrc, "jsx-runtime.ts"),
        },
        plugins: [
          {
            name: "mock-fern-externals",
            setup(build) {
              build.onResolve({ filter: /^fern$/ }, () => ({
                path: "fern",
                namespace: "mock-fern",
              }));
              build.onResolve({ filter: /^fern:ui$/ }, () => ({
                path: "fern:ui",
                namespace: "mock-fern-ui",
              }));
              build.onLoad({ filter: /.*/, namespace: "mock-fern" }, () => ({
                contents: `
                  const proxy = new Proxy({}, {
                    get(_target, prop) {
                      const host = globalThis.__fernTestHost;
                      if (!host) throw new Error("__fernTestHost not initialized");
                      return host[prop];
                    }
                  });
                  export default proxy;
                `,
                loader: "js",
              }));
              build.onLoad({ filter: /.*/, namespace: "mock-fern-ui" }, () => ({
                contents: `
                  const make = (type) => (props, children) => ({
                    type,
                    ...(props ?? {}),
                    ...(children !== undefined ? { children } : {}),
                  });
                  export const vstack = make("vstack");
                  export const hstack = make("hstack");
                  export const grid = make("grid");
                  export const scroll = make("scroll");
                  export const card = make("card");
                  export const section = make("section");
                  export const divider = () => ({ type: "divider" });
                  export const spacer = make("spacer");
                  export const heading = make("heading");
                  export const text = make("text");
                  export const markdown = make("markdown");
                  export const keyValue = make("keyValue");
                  export const badge = make("badge");
                  export const progress = make("progress");
                  export const donut = make("donut");
                  export const emptyState = make("emptyState");
                  export const svg = make("svg");
                  export const button = make("button");
                  export const iconButton = make("iconButton");
                  export const input = make("input");
                  export const textArea = make("textArea");
                  export const select = make("select");
                  export const checkbox = make("checkbox");
                  export const toggle = make("toggle");
                  export const segmentedTabs = make("segmentedTabs");
                  export const listItem = make("listItem");
                `,
                loader: "js",
              }));
            },
          },
        ],
      });
      const code = result.outputFiles[0].text;
      const dataUrl = `data:text/javascript;base64,${Buffer.from(code, "utf8").toString("base64")}`;
      return (await import(dataUrl)) as ViewModule;
    })();
  }
  return cachedViewModulePromise;
}

function setTestHost(host: FernHost): void {
  (globalThis as unknown as { __fernTestHost: FernHost }).__fernTestHost = host;
}

function findNode(node: TestUiNode | undefined, pred: (n: TestUiNode) => boolean): TestUiNode | null {
  if (!node) return null;
  if (pred(node)) return node;
  if (node.child) {
    const found = findNode(node.child, pred);
    if (found) return found;
  }
  if (Array.isArray(node.children)) {
    for (const child of node.children) {
      const found = findNode(child, pred);
      if (found) return found;
    }
  }
  return null;
}

function flushMicrotasks(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe("WorkspaceView fetch deduplication and safe external URL opens", () => {
  it("fetches PR details exactly once when clicking a PR ListItem and deduplicates concurrent Refresh CI clicks", async () => {
    const { createWorkspaceView } = await loadWorkspaceViewModule();
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");
    setTestHost(mock.host);

    const store = new WorkspaceStore(mock.host);
    store.update((c) => {
      c.viewer = { login: "octocat", name: "Octocat", htmlUrl: "https://github.com/octocat" };
      c.lastSyncAt = Date.now();
      c.reviews = [
        {
          key: "pr:atabits/fern#10",
          kind: "pr",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          number: 10,
          title: "First PR (fresh cached)",
          body: "",
          state: "open",
          draft: false,
          htmlUrl: "https://github.com/atabits/fern/pull/10",
          author: "alice",
          assignees: [],
          labels: [],
          commentsCount: 0,
          milestone: null,
          createdAt: "2026-05-01T00:00:00Z",
          updatedAt: "2026-05-01T00:00:00Z",
        },
        {
          key: "pr:atabits/fern#20",
          kind: "pr",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          number: 20,
          title: "Second PR (needs CI fetch)",
          body: "",
          state: "open",
          draft: false,
          htmlUrl: "https://github.com/atabits/fern/pull/20",
          author: "bob",
          assignees: [],
          labels: [],
          commentsCount: 0,
          milestone: null,
          createdAt: "2026-05-01T00:00:00Z",
          updatedAt: "2026-05-01T00:00:00Z",
        },
      ];
      c.prDetails["pr:atabits/fern#10"] = {
        key: "pr:atabits/fern#10",
        headSha: "1111111",
        headRef: "feat/10",
        baseRef: "main",
        draft: false,
        merged: false,
        mergeableState: "clean",
        additions: 1,
        deletions: 0,
        changedFiles: 1,
        reviewComments: 0,
        ci: { overall: "passing", passed: 1, failed: 0, pending: 0, neutral: 0, total: 1, checks: [], warning: null },
        fetchedAt: Date.now(),
      };
    });

    let pr20FetchCalls = 0;
    let releasePr20!: () => void;
    const pr20Gate = new Promise<void>((resolve) => {
      releasePr20 = resolve;
    });

    mock.setHttpHandler(async (req) => {
      if (req.url.endsWith("/pulls/20")) {
        pr20FetchCalls += 1;
        await pr20Gate;
        return {
          status: 200,
          body: {
            head: { sha: "2222222", ref: "feat/20" },
            base: { ref: "main" },
            draft: false,
            merged: false,
            mergeable_state: "clean",
            additions: 5,
            deletions: 2,
            changed_files: 1,
            review_comments: 0,
          },
        };
      }
      if (req.url.includes("/check-runs")) {
        return { status: 200, body: { check_runs: [] } };
      }
      if (req.url.includes("/status")) {
        return { status: 200, body: { statuses: [] } };
      }
      return { status: 404 };
    });

    const client = new GitHubClient(mock.host, store);
    const syncEngine = new GitHubSyncEngine(mock.host, store, client);
    const view = createWorkspaceView({ store, client, syncEngine, onAuthChanged: () => {} });

    view.mount();
    let tree = view.render();

    // Switch to Review Requests tab
    const tabs = findNode(tree, (n) => n.type === "segmentedTabs")!;
    tabs.onChange?.("reviews");
    tree = view.render();
    assert.equal(pr20FetchCalls, 0);

    // Click PR #20 ListItem and immediately re-render (mirrors QuickJS handle_ui_event)
    const pr20Item = findNode(tree, (n) => n.type === "listItem" && n.key === "pr:atabits/fern#20")!;
    pr20Item.onClick?.();
    tree = view.render();
    await flushMicrotasks();

    // Must trigger EXACTLY ONE fetchPullRequestDetails call (no duplicate from ListItem + useEffect)
    assert.equal(pr20FetchCalls, 1);

    // Clicking Refresh CI while the first fetch is still in flight must deduplicate cleanly
    const refreshBtn = findNode(tree, (n) => n.type === "button" && n.label === "Refresh CI")!;
    assert.equal(refreshBtn.loading, true);
    const joinPromise = refreshBtn.onClick?.() as Promise<void>;
    await flushMicrotasks();
    assert.equal(pr20FetchCalls, 1);

    // Complete in-flight fetch and verify PR #20 details are populated
    releasePr20();
    await joinPromise;
    await flushMicrotasks();
    assert.equal(pr20FetchCalls, 1);
    assert.equal(store.getState().prDetails["pr:atabits/fern#20"]?.headSha, "2222222");

    view.unmount();
  });

  it("deduplicates concurrent notification preview fetches across rapid ListItem and Load Details clicks", async () => {
    const { createWorkspaceView } = await loadWorkspaceViewModule();
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");
    setTestHost(mock.host);

    const store = new WorkspaceStore(mock.host);
    store.update((c) => {
      c.viewer = { login: "octocat", name: "Octocat", htmlUrl: "https://github.com/octocat" };
      c.lastSyncAt = Date.now();
      c.notifications = [
        {
          key: "notif:99",
          threadId: "99",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          reason: "mention",
          unread: true,
          updatedAt: "2026-05-02T00:00:00Z",
          subjectType: "Issue",
          subjectTitle: "Mentioned in #77",
          subjectApiUrl: "https://api.github.com/repos/atabits/fern/issues/77",
          subjectNumber: 77,
          htmlUrl: "https://github.com/atabits/fern/issues/77",
        },
      ];
    });

    let issue77FetchCalls = 0;
    let releaseIssue77!: () => void;
    const issue77Gate = new Promise<void>((resolve) => {
      releaseIssue77 = resolve;
    });

    mock.setHttpHandler(async (req) => {
      if (req.url.endsWith("/repos/atabits/fern/issues/77")) {
        issue77FetchCalls += 1;
        await issue77Gate;
        return {
          status: 200,
          body: {
            number: 77,
            title: "Mentioned in #77",
            body: "Full preview body",
            state: "open",
            html_url: "https://github.com/atabits/fern/issues/77",
            repository: { full_name: "atabits/fern" },
            user: { login: "alice" },
          },
        };
      }
      return { status: 404 };
    });

    const client = new GitHubClient(mock.host, store);
    const syncEngine = new GitHubSyncEngine(mock.host, store, client);
    const view = createWorkspaceView({ store, client, syncEngine, onAuthChanged: () => {} });

    view.mount();
    let tree = view.render();

    const tabs = findNode(tree, (n) => n.type === "segmentedTabs")!;
    tabs.onChange?.("notifications");
    tree = view.render();

    // Rapid clicks on ListItem + Load Details while request is in flight
    const notifItem = findNode(tree, (n) => n.type === "listItem" && n.key === "notif:99")!;
    notifItem.onClick?.();
    notifItem.onClick?.();
    tree = view.render();
    await flushMicrotasks();
    assert.equal(issue77FetchCalls, 1);

    const loadDetailsBtn = findNode(tree, (n) => n.type === "button" && n.label === "Load Details")!;
    assert.equal(loadDetailsBtn.loading, true);
    const joinPromise = loadDetailsBtn.onClick?.() as Promise<void>;
    await flushMicrotasks();
    assert.equal(issue77FetchCalls, 1);

    releaseIssue77();
    await joinPromise;
    await flushMicrotasks();
    assert.equal(issue77FetchCalls, 1);
    assert.equal(store.getState().subjectPreviews["issue:atabits/fern#77"]?.body, "Full preview body");

    view.unmount();
  });

  it("hides malformed CI links, guards GitHub/notification links, and catches openExternal host errors", async () => {
    const { createWorkspaceView } = await loadWorkspaceViewModule();
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");
    setTestHost(mock.host);

    const store = new WorkspaceStore(mock.host);
    store.update((c) => {
      c.viewer = { login: "octocat", name: "Octocat", htmlUrl: "https://github.com/octocat" };
      c.lastSyncAt = Date.now();
      c.reviews = [
        {
          key: "pr:atabits/fern#300",
          kind: "pr",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          number: 300,
          title: "PR with bad & good URLs",
          body: "",
          state: "open",
          draft: false,
          htmlUrl: "https://evil.example/spoofed-pr",
          author: "bob",
          assignees: [],
          labels: [],
          commentsCount: 0,
          milestone: null,
          createdAt: "2026-05-01T00:00:00Z",
          updatedAt: "2026-05-01T00:00:00Z",
        },
      ];
      c.prDetails["pr:atabits/fern#300"] = {
        key: "pr:atabits/fern#300",
        headSha: "abcdef1",
        headRef: "feat/urls",
        baseRef: "main",
        draft: false,
        merged: false,
        mergeableState: "clean",
        additions: 1,
        deletions: 0,
        changedFiles: 1,
        reviewComments: 0,
        ci: {
          overall: "failing",
          passed: 1,
          failed: 1,
          pending: 0,
          neutral: 0,
          total: 2,
          checks: [
            {
              name: "bad-ci",
              source: "commit_status",
              state: "failing",
              detail: "failure",
              url: "https://ci.example.com/run\nwith-newline",
            },
            {
              name: "good-ci",
              source: "commit_status",
              state: "passing",
              detail: "success",
              url: "https://ci.example.com/runs/42",
            },
          ],
          warning: null,
        },
        fetchedAt: Date.now(),
      };
      c.notifications = [
        {
          key: "notif:bad",
          threadId: "bad",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          reason: "ci_activity",
          unread: true,
          updatedAt: "2026-05-02T00:00:00Z",
          subjectType: "CheckSuite",
          subjectTitle: "Bad URL notification",
          subjectApiUrl: null,
          subjectNumber: null,
          htmlUrl: "javascript:alert(1)",
        },
      ];
    });

    const client = new GitHubClient(mock.host, store);
    const syncEngine = new GitHubSyncEngine(mock.host, store, client);
    const view = createWorkspaceView({ store, client, syncEngine, onAuthChanged: () => {} });

    view.mount();
    let tree = view.render();

    const tabs = findNode(tree, (n) => n.type === "segmentedTabs")!;
    tabs.onChange?.("reviews");
    tree = view.render();

    // Malformed CI check URL must not render an IconButton
    assert.equal(
      findNode(tree, (n) => n.type === "iconButton" && n.tooltip === "Open bad-ci on GitHub"),
      null,
    );
    const goodCiBtn = findNode(
      tree,
      (n) => n.type === "iconButton" && n.tooltip === "Open good-ci on GitHub",
    )!;
    assert.ok(goodCiBtn);

    // Clicking "GitHub" on a spoofed non-GitHub item.htmlUrl warns and does NOT call openExternal
    const ghBtn = findNode(tree, (n) => n.type === "button" && n.label === "GitHub")!;
    ghBtn.onClick?.();
    assert.equal(mock.openedExternal.length, 0);
    assert.equal(mock.toasts.at(-1)?.level, "warning");

    // Clicking valid third-party CI check link opens external URL; if host throws, catches cleanly
    goodCiBtn.onClick?.();
    assert.deepEqual(mock.openedExternal, ["https://ci.example.com/runs/42"]);

    mock.host.system.openExternal = () => {
      throw new Error("openExternal rate limit exceeded (max 3 per 5s)");
    };
    assert.doesNotThrow(() => goodCiBtn.onClick?.());
    assert.equal(mock.toasts.at(-1)?.level, "warning");
    assert.ok(mock.toasts.at(-1)?.message.includes("rate limit exceeded"));

    // Switch to notifications and click "Open on GitHub" on javascript: URL -> blocked with warning
    const tabs2 = findNode(tree, (n) => n.type === "segmentedTabs")!;
    tabs2.onChange?.("notifications");
    tree = view.render();
    const openNotifBtn = findNode(tree, (n) => n.type === "button" && n.label === "Open on GitHub")!;
    assert.doesNotThrow(() => openNotifBtn.onClick?.());
    assert.equal(mock.toasts.at(-1)?.level, "warning");

    view.unmount();
  });

  it("auto-loads uncached first PR once on tab switch, suppresses failed auto-retry spam, and notifies when explicit Load Details fails", async () => {
    const { createWorkspaceView } = await loadWorkspaceViewModule();
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_test");
    setTestHost(mock.host);

    const store = new WorkspaceStore(mock.host);
    store.update((c) => {
      c.viewer = { login: "octocat", name: "Octocat", htmlUrl: "https://github.com/octocat" };
      c.lastSyncAt = Date.now();
      c.reviews = [
        {
          key: "pr:atabits/fern#11",
          kind: "pr",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          number: 11,
          title: "First PR (uncached, initially fails)",
          body: "",
          state: "open",
          draft: false,
          htmlUrl: "https://github.com/atabits/fern/pull/11",
          author: "alice",
          assignees: [],
          labels: [],
          commentsCount: 0,
          milestone: null,
          createdAt: "2026-05-01T00:00:00Z",
          updatedAt: "2026-05-01T00:00:00Z",
        },
        {
          key: "pr:atabits/fern#12",
          kind: "pr",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          number: 12,
          title: "Second PR (cached)",
          body: "",
          state: "open",
          draft: false,
          htmlUrl: "https://github.com/atabits/fern/pull/12",
          author: "bob",
          assignees: [],
          labels: [],
          commentsCount: 0,
          milestone: null,
          createdAt: "2026-05-01T00:00:00Z",
          updatedAt: "2026-05-01T00:00:00Z",
        },
      ];
      c.prDetails["pr:atabits/fern#12"] = {
        key: "pr:atabits/fern#12",
        headSha: "1212121",
        headRef: "feat/12",
        baseRef: "main",
        draft: false,
        merged: false,
        mergeableState: "clean",
        additions: 1,
        deletions: 0,
        changedFiles: 1,
        reviewComments: 0,
        ci: { overall: "passing", passed: 1, failed: 0, pending: 0, neutral: 0, total: 1, checks: [], warning: null },
        fetchedAt: Date.now(),
      };
      c.notifications = [
        {
          key: "notif:fail",
          threadId: "fail",
          repo: "atabits/fern",
          owner: "atabits",
          repoName: "fern",
          reason: "mention",
          unread: true,
          updatedAt: "2026-05-02T00:00:00Z",
          subjectType: "Issue",
          subjectTitle: "Failing preview #88",
          subjectApiUrl: "https://api.github.com/repos/atabits/fern/issues/88",
          subjectNumber: 88,
          htmlUrl: "https://github.com/atabits/fern/issues/88",
        },
      ];
    });

    let pr11Calls = 0;
    let issue88Calls = 0;
    let releaseIssue88!: () => void;
    const issue88Gate = new Promise<void>((resolve) => {
      releaseIssue88 = resolve;
    });

    mock.setHttpHandler(async (req) => {
      if (req.url.endsWith("/pulls/11")) {
        pr11Calls += 1;
        return { status: 500, body: { message: "temporary github outage" } };
      }
      if (req.url.endsWith("/repos/atabits/fern/issues/88")) {
        issue88Calls += 1;
        await issue88Gate;
        return { status: 500, body: { message: "preview failed" } };
      }
      return { status: 404 };
    });

    const client = new GitHubClient(mock.host, store);
    const syncEngine = new GitHubSyncEngine(mock.host, store, client);
    const view = createWorkspaceView({ store, client, syncEngine, onAuthChanged: () => {} });

    view.mount();
    let tree = view.render();

    // Switching to reviews auto-loads PR #11 once; clicking PR #11 ListItem triggers 0 extra calls
    findNode(tree, (n) => n.type === "segmentedTabs")!.onChange?.("reviews");
    tree = view.render();
    findNode(tree, (n) => n.type === "listItem" && n.key === "pr:atabits/fern#11")!.onClick?.();
    tree = view.render();
    await flushMicrotasks();
    assert.equal(pr11Calls, 1);

    // Switching away to PR #12 and back to PR #11 does NOT spam failed auto-load again
    findNode(tree, (n) => n.type === "listItem" && n.key === "pr:atabits/fern#12")!.onClick?.();
    tree = view.render();
    findNode(tree, (n) => n.type === "listItem" && n.key === "pr:atabits/fern#11")!.onClick?.();
    tree = view.render();
    await flushMicrotasks();
    assert.equal(pr11Calls, 1);

    // Clicking notification ListItem starts silent fetch; joining with explicit Load Details promotes warning toast
    findNode(tree, (n) => n.type === "segmentedTabs")!.onChange?.("notifications");
    tree = view.render();
    findNode(tree, (n) => n.type === "listItem" && n.key === "notif:fail")!.onClick?.();
    tree = view.render();
    const loadBtn = findNode(tree, (n) => n.type === "button" && n.label === "Load Details")!;
    const joined = loadBtn.onClick?.() as Promise<void>;
    await flushMicrotasks();
    assert.equal(issue88Calls, 1);

    releaseIssue88();
    await joined;
    await flushMicrotasks();
    assert.equal(mock.toasts.at(-1)?.level, "warning");
    assert.ok(mock.toasts.at(-1)?.message.includes("preview failed"));

    view.unmount();
  });
});
