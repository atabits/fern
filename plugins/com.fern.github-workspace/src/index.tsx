import fern, { type SearchHit, type Task } from "fern";
import { closeModalView } from "@fern/sdk";
import { GitHubClient } from "./github_api.ts";
import { hasAuthCredentials, matchesRepoFilter, readSettings } from "./settings.ts";
import { WorkspaceStore } from "./storage.ts";
import { GitHubSyncEngine } from "./sync.ts";
import { createWorkspaceView } from "./ui/WorkspaceView.tsx";
import { safeOpenExternal } from "./urls.ts";

const SYNC_TIMER_ID = "github-workspace-sync";
const MIN_TIMER_MS = 60_000;
const MAX_TIMER_MS = 24 * 60 * 60 * 1000;

let unsubCompleted: (() => void) | null = null;
let unsubReopened: (() => void) | null = null;

function configureSyncTimer(syncEngine: GitHubSyncEngine): void {
  const settings = readSettings(fern);
  const authenticated = hasAuthCredentials(fern, settings);

  if (!settings.syncEnabled || !authenticated) {
    fern.timers.clearInterval(SYNC_TIMER_ID);
    return;
  }

  const intervalMs = Math.min(
    MAX_TIMER_MS,
    Math.max(MIN_TIMER_MS, settings.syncIntervalMin * 60_000),
  );

  fern.timers.setInterval(SYNC_TIMER_ID, intervalMs, async () => {
    await syncEngine.syncWorkspace({ force: false, silent: true });
  });
}

function buildSearchHits(
  store: WorkspaceStore,
  syncEngine: GitHubSyncEngine,
  rawQuery: string,
): SearchHit[] {
  const trimmed = rawQuery.trim();
  if (!trimmed) return [];

  const hasPrefix = trimmed.toLowerCase().startsWith("gh:");
  const withoutPrefix = hasPrefix ? trimmed.slice(3).trim() : trimmed;
  const q = withoutPrefix.toLowerCase();
  if (!hasPrefix && q.length < 2) {
    return [];
  }

  const settings = readSettings(fern);
  const cache = store.getState();
  const hits: SearchHit[] = [];
  const seen = new Set<string>();

  const pushWorkItems = (items: typeof cache.issues, badge: string): void => {
    for (const item of items) {
      if (seen.has(item.key)) continue;
      if (!matchesRepoFilter(item.repo, settings.reposFilter)) continue;
      const matches =
        !q ||
        item.title.toLowerCase().includes(q) ||
        item.repo.toLowerCase().includes(q) ||
        `#${item.number}`.includes(q) ||
        item.author.toLowerCase().includes(q) ||
        item.labels.some((l) => l.name.toLowerCase().includes(q));
      if (!matches) continue;
      seen.add(item.key);

      const linkedTask = syncEngine.getLinkedTask(item.key);
      hits.push({
        id: item.key,
        title: `#${item.number} ${item.title}`,
        subtitle: `${item.repo} · @${item.author}`,
        badge: linkedTask ? `${badge} · Task` : badge,
        taskId: linkedTask?.id,
        commandId: linkedTask ? undefined : "open_item",
        commandArg: linkedTask ? undefined : item.htmlUrl,
      });
      if (hits.length >= 20) return;
    }
  };

  pushWorkItems(cache.issues, "Issue");
  if (hits.length < 20) pushWorkItems(cache.reviews, "Review");
  if (hits.length < 20) pushWorkItems(cache.myPrs, "PR");

  if (hits.length < 20) {
    for (const notif of cache.notifications) {
      if (!matchesRepoFilter(notif.repo, settings.reposFilter)) continue;
      const matches =
        !q ||
        notif.subjectTitle.toLowerCase().includes(q) ||
        notif.repo.toLowerCase().includes(q) ||
        notif.reason.toLowerCase().includes(q);
      if (!matches) continue;
      hits.push({
        id: notif.key,
        title: notif.subjectTitle,
        subtitle: `${notif.repo} · ${notif.subjectType}`,
        badge: "Notification",
        commandId: "open_item",
        commandArg: notif.htmlUrl,
      });
      if (hits.length >= 20) break;
    }
  }

  return hits;
}

export function activate(): void {
  const store = new WorkspaceStore(fern);
  const client = new GitHubClient(fern, store);
  const syncEngine = new GitHubSyncEngine(fern, store, client);
  const initialSettings = readSettings(fern);
  let lastAuthMode = initialSettings.authMode;
  let lastReposFilterKey = initialSettings.reposFilter.join(",");

  // 1. Register sidebar view ("workspace").
  fern.views.register(
    "workspace",
    createWorkspaceView({
      store,
      client,
      syncEngine,
      onAuthChanged: () => {
        configureSyncTimer(syncEngine);
      },
    }),
  );

  // 2. Register Command Search & deep-link commands.
  fern.commands.register("sync", async () => {
    const summary = await syncEngine.syncWorkspace({ force: true });
    if (summary.ok) {
      fern.ui.toast(
        `GitHub synced: ${summary.issuesCount} issues, ${summary.reviewsCount} reviews, ${summary.myPrsCount} PRs, ${summary.notificationsCount} unread`,
        "success",
      );
    } else if (summary.skipped && summary.reason) {
      fern.ui.toast(summary.reason, "warning");
    }
    return summary;
  });

  fern.commands.register("oauth_login", async () => {
    const settings = readSettings(fern);
    const result = await client.authorizeOAuth(settings);
    configureSyncTimer(syncEngine);
    fern.ui.toast("Signed in to GitHub via OAuth 2.0", "success");
    fern.views.refresh("workspace");
    await syncEngine.syncWorkspace({ force: true });
    return result;
  });

  fern.commands.register("oauth_logout", () => {
    const removed = client.logoutOAuth();
    configureSyncTimer(syncEngine);
    fern.ui.toast("Signed out of GitHub OAuth 2.0", "info");
    fern.views.refresh("workspace");
    return { removed };
  });

  fern.commands.register("open_item", (urlArg) =>
    safeOpenExternal(fern, urlArg, { githubOnly: true }),
  );

  // 3. Register Command Search provider (`gh:`).
  fern.search.registerProvider("gh-workspace", (query) =>
    buildSearchHits(store, syncEngine, query),
  );

  // 4. Intercept task completion for optional confirmation + closing comment.
  fern.hooks.beforeTaskComplete(async (task: Task) => syncEngine.handleBeforeTaskComplete(task));

  // 5. Push Fern task completion / reopen events back to GitHub Issues.
  unsubCompleted = fern.events.on("task.completed", async (ev) => {
    await syncEngine.handleTaskCompleted(ev.entityId);
  });

  unsubReopened = fern.events.on("task.reopened", async (ev) => {
    await syncEngine.handleTaskReopened(ev.entityId);
  });

  // 6. React to plugin setting and secret updates live.
  fern.settings.onChange((nextAll) => {
    const nextSettings = readSettings(fern, nextAll);
    const nextReposKey = nextSettings.reposFilter.join(",");
    if (nextSettings.authMode !== lastAuthMode) {
      lastAuthMode = nextSettings.authMode;
      store.update((c) => {
        c.etags = {};
        c.notificationsLastFetchAt = 0;
        c.rateLimitBlockedUntilMs = 0;
      });
    } else if (nextReposKey !== lastReposFilterKey) {
      store.update((c) => {
        for (const k of Object.keys(c.etags)) {
          if (k.startsWith("review_requests:") || k.startsWith("my_prs:")) {
            delete c.etags[k];
          }
        }
      });
    }
    lastReposFilterKey = nextReposKey;
    configureSyncTimer(syncEngine);
    fern.views.refresh("workspace");
  });

  // 7. Start periodic background sync timer if configured.
  configureSyncTimer(syncEngine);
}

export function deactivate(): void {
  fern.timers.clearInterval(SYNC_TIMER_ID);
  if (unsubCompleted) {
    unsubCompleted();
    unsubCompleted = null;
  }
  if (unsubReopened) {
    unsubReopened();
    unsubReopened = null;
  }
  try {
    closeModalView();
  } catch {
    // Host UI may already be tearing down during shutdown.
  }
}
