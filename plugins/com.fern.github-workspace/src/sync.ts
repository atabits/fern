import type { Task, TaskList, TaskPatch } from "fern";
import { GitHubApiError, type GitHubClient } from "./github_api.ts";
import {
  extractMarkdownChecklist,
  hashChecklist,
  hashText,
  mergeSyncedTags,
  normalizeLabelToTag,
  pickRepoColor,
  todayLocalIso,
} from "./markdown.ts";
import { hasAuthCredentials, matchesRepoFilter, readSettings } from "./settings.ts";
import type { WorkspaceStore } from "./storage.ts";
import type {
  FernHost,
  GitHubChecklistItem,
  GitHubItemSource,
  GitHubListMeta,
  GitHubTaskMeta,
  GitHubWorkItem,
  PluginSettings,
  SyncSummary,
} from "./types.ts";

const META_KEY_GITHUB = "github";
const MAX_REMOTE_CLOSE_CHECKS_PER_SYNC = 10;
const NOTIFICATION_POLL_JITTER_MS = 2_000;

export function formatTaskTitle(item: GitHubWorkItem, source: GitHubItemSource): string {
  if (item.kind === "pr") {
    const prefix = source === "review_request" ? "[Review]" : "[PR]";
    return `${prefix} #${item.number} ${item.title}`;
  }
  return `#${item.number} ${item.title}`;
}

function sameStringArray(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

export function sameTagSet(a: readonly string[], b: readonly string[]): boolean {
  const setA = new Set(a.map((t) => t.trim().toLowerCase()).filter((t) => t.length > 0));
  const setB = new Set(b.map((t) => t.trim().toLowerCase()).filter((t) => t.length > 0));
  if (setA.size !== setB.size) return false;
  for (const tag of setB) {
    if (!setA.has(tag)) return false;
  }
  return true;
}

function deduplicateTags(tags: readonly string[]): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const tag of tags) {
    const trimmed = tag.trim();
    if (!trimmed) continue;
    const lower = trimmed.toLowerCase();
    if (!seen.has(lower)) {
      seen.add(lower);
      out.push(trimmed);
    }
  }
  return out;
}

/**
 * Merges updated GitHub checkboxes with local Fern checklist completion state so
 * adding/editing checkboxes on GitHub preserves local checkmarks on unchanged items,
 * while still honoring explicit remote unchecks (`true -> false`).
 */
export function mergeChecklistPreservingLocal(
  remoteItems: readonly GitHubChecklistItem[],
  prevRemoteItems: readonly GitHubChecklistItem[] | undefined,
  localItems: readonly { title: string; completed: boolean }[],
): GitHubChecklistItem[] {
  const localByTitle = new Map<string, boolean[]>();
  for (const item of localItems) {
    const key = item.title.trim().toLowerCase();
    const queue = localByTitle.get(key) ?? [];
    queue.push(item.completed);
    localByTitle.set(key, queue);
  }

  const prevRemoteByTitle = new Map<string, boolean[]>();
  for (const item of prevRemoteItems ?? []) {
    const key = item.title.trim().toLowerCase();
    const queue = prevRemoteByTitle.get(key) ?? [];
    queue.push(item.completed);
    prevRemoteByTitle.set(key, queue);
  }

  return remoteItems.map((remote) => {
    const key = remote.title.trim().toLowerCase();
    const localDone = localByTitle.get(key)?.shift();
    const prevRemoteDone = prevRemoteByTitle.get(key)?.shift();

    if (remote.completed) {
      return { title: remote.title, completed: true };
    }
    if (prevRemoteDone === true) {
      // GitHub explicitly unchecked an item that used to be checked remotely.
      return { title: remote.title, completed: false };
    }
    return {
      title: remote.title,
      completed: Boolean(localDone),
    };
  });
}

function isStaleAgainstLocalMeta(
  item: GitHubWorkItem,
  prevMeta: GitHubTaskMeta,
  syncStartedAt?: number,
): boolean {
  if (syncStartedAt !== undefined && prevMeta.syncedAt && prevMeta.syncedAt >= syncStartedAt) {
    return true;
  }
  const itemUpdatedMs = Date.parse(item.updatedAt);
  const prevUpdatedMs = Date.parse(prevMeta.updatedAt);
  if (
    Number.isFinite(itemUpdatedMs) &&
    Number.isFinite(prevUpdatedMs) &&
    itemUpdatedMs <= prevUpdatedMs
  ) {
    return true;
  }
  return false;
}

export class GitHubSyncEngine {
  private readonly host: FernHost;
  private readonly store: WorkspaceStore;
  private readonly client: GitHubClient;
  private inFlight: Promise<SyncSummary> | null = null;
  private readonly locallyClosedAt = new Map<string, number>();

  constructor(host: FernHost, store: WorkspaceStore, client: GitHubClient) {
    this.host = host;
    this.store = store;
    this.client = client;
  }

  isSyncing(): boolean {
    return this.inFlight !== null;
  }

  getLinkedTask(itemKey: string): Task | null {
    const taskId = this.store.getState().taskIndex[itemKey];
    if (!taskId) {
      return null;
    }
    const task = this.host.tasks.get(taskId);
    if (!task || task.deletedAt !== null) {
      return null;
    }
    return task;
  }

  countActiveLinkedTasks(): number {
    let count = 0;
    for (const key of Object.keys(this.store.getState().taskIndex)) {
      if (this.getLinkedTask(key) !== null) {
        count += 1;
      }
    }
    return count;
  }

  async syncWorkspace(
    options: { force?: boolean; silent?: boolean; refreshView?: boolean } = {},
  ): Promise<SyncSummary> {
    if (this.inFlight) {
      return this.inFlight;
    }
    const run = this.executeSync(options).finally(() => {
      this.inFlight = null;
    });
    this.inFlight = run;
    return run;
  }

  private async executeSync(options: {
    force?: boolean;
    silent?: boolean;
    refreshView?: boolean;
  }): Promise<SyncSummary> {
    const settings = readSettings(this.host);
    const cache = this.store.getState();

    if (!hasAuthCredentials(this.host, settings)) {
      return {
        ok: false,
        skipped: true,
        reason: "GitHub credentials are not configured.",
        viewer: cache.viewer?.login ?? null,
        issuesCount: cache.issues.length,
        reviewsCount: cache.reviews.length,
        myPrsCount: cache.myPrs.length,
        notificationsCount: cache.notifications.length,
        tasksCreated: 0,
        tasksUpdated: 0,
        tasksCompletedRemotely: 0,
        notModifiedEndpoints: 0,
        fetchedEndpoints: 0,
      };
    }

    const nowMs = Date.now();
    const coreExhausted =
      cache.rateLimit !== null &&
      cache.rateLimit.remaining === 0 &&
      cache.rateLimit.resetAtSec * 1000 > nowMs;
    if (!options.force && (coreExhausted || cache.rateLimitBlockedUntilMs > nowMs)) {
      return {
        ok: false,
        skipped: true,
        reason: "GitHub API rate limit exhausted; waiting for reset.",
        viewer: cache.viewer?.login ?? null,
        issuesCount: cache.issues.length,
        reviewsCount: cache.reviews.length,
        myPrsCount: cache.myPrs.length,
        notificationsCount: cache.notifications.length,
        tasksCreated: 0,
        tasksUpdated: 0,
        tasksCompletedRemotely: 0,
        notModifiedEndpoints: 0,
        fetchedEndpoints: 0,
      };
    }

    let fetchedEndpoints = 0;
    let notModifiedEndpoints = 0;

    try {
      const prevViewerLogin = cache.viewer?.login?.toLowerCase() ?? null;
      let accountSwitched = false;

      // 1. Fetch authenticated viewer (ETag cached).
      let viewer = cache.viewer;
      let viewerRes = await this.client.fetchViewer(settings);
      fetchedEndpoints += 1;
      if (viewerRes.notModified) {
        notModifiedEndpoints += 1;
        if (!viewer) {
          this.store.update((c) => {
            delete c.etags["viewer"];
          });
          viewerRes = await this.client.fetchViewer(settings);
          fetchedEndpoints += 1;
        }
      }
      if (viewerRes.data) {
        viewer = viewerRes.data;
        if (prevViewerLogin && viewer.login.toLowerCase() !== prevViewerLogin) {
          accountSwitched = true;
          const nextViewerEtag = this.store.getState().etags["viewer"];
          this.store.resetAccountData();
          this.store.update((c) => {
            c.viewer = viewer;
            if (nextViewerEtag) {
              c.etags["viewer"] = nextViewerEtag;
            }
          });
        } else {
          this.store.update((c) => {
            c.viewer = viewer;
          });
        }
      }

      if (!viewer) {
        throw new Error("Could not resolve authenticated GitHub user.");
      }

      // 2. Assigned issues (ETag cached, paginated on 200).
      const syncStartedAt = Date.now();
      const issuesRes = await this.client.fetchAssignedIssues(settings);
      fetchedEndpoints += 1;
      let issues = accountSwitched ? [] : cache.issues;
      if (issuesRes.notModified) {
        notModifiedEndpoints += 1;
      } else if (issuesRes.data) {
        issues = issuesRes.data;
      }

      // 3. Review requests (ETag cached).
      const reviewsRes = await this.client.fetchReviewRequests(settings, viewer.login);
      fetchedEndpoints += 1;
      let reviews = accountSwitched ? [] : cache.reviews;
      if (reviewsRes.notModified) {
        notModifiedEndpoints += 1;
      } else if (reviewsRes.data) {
        reviews = reviewsRes.data;
      }

      // 4. My open PRs (ETag cached).
      const myPrsRes = await this.client.fetchMyPrs(settings, viewer.login);
      fetchedEndpoints += 1;
      let myPrs = accountSwitched ? [] : cache.myPrs;
      if (myPrsRes.notModified) {
        notModifiedEndpoints += 1;
      } else if (myPrsRes.data) {
        myPrs = myPrsRes.data;
      }

      // 5. Notifications (ETag cached + respects X-Poll-Interval on background sync).
      let notifications = accountSwitched ? [] : cache.notifications;
      const pollWaitMs = Math.max(
        10_000,
        cache.notificationsPollIntervalSec * 1000 - NOTIFICATION_POLL_JITTER_MS,
      );
      const shouldPollNotifications =
        Boolean(options.force) ||
        accountSwitched ||
        nowMs - cache.notificationsLastFetchAt >= pollWaitMs;
      if (shouldPollNotifications) {
        try {
          const notifRes = await this.client.fetchNotifications(settings);
          fetchedEndpoints += 1;
          if (notifRes.notModified) {
            notModifiedEndpoints += 1;
          } else if (notifRes.data) {
            notifications = notifRes.data;
          }
          this.store.update((c) => {
            c.notificationsLastFetchAt = Date.now();
          });
        } catch (err) {
          // Fine-grained PATs may omit notifications scope; log and continue syncing issues/PRs.
          if (err instanceof GitHubApiError && (err.status === 403 || err.status === 404)) {
            console.warn("GitHub notifications unavailable:", err.message);
          } else {
            throw err;
          }
        }
      }

      // Filter out issues that were closed locally while this sync was in flight
      // so stale snapshots never resurrect closed items in `cache.issues`.
      const currentTaskIndex = this.store.getState().taskIndex;
      issues = issues.filter((item) => {
        const closedAt = this.locallyClosedAt.get(item.key);
        if (closedAt !== undefined && closedAt >= syncStartedAt) {
          return false;
        }
        const linkedTaskId = currentTaskIndex[item.key];
        if (linkedTaskId) {
          const meta = this.host.meta.get<GitHubTaskMeta>("task", linkedTaskId, META_KEY_GITHUB);
          if (meta?.state === "closed" && isStaleAgainstLocalMeta(item, meta, syncStartedAt)) {
            return false;
          }
        }
        return true;
      });

      this.store.update((c) => {
        c.viewer = viewer;
        c.issues = issues;
        c.reviews = reviews;
        c.myPrs = myPrs;
        c.notifications = notifications;
        c.lastSyncAt = Date.now();
        c.lastSyncNotModified =
          fetchedEndpoints > 0 && notModifiedEndpoints === fetchedEndpoints;
        c.lastError = null;
      });

      // 6. Check whether any locally open synced issues or PRs were closed/merged remotely on GitHub.
      const activeOpenKeys = new Set<string>([
        ...issues.map((i) => i.key),
        ...reviews.map((r) => r.key),
        ...myPrs.map((p) => p.key),
      ]);
      const remoteCheck = await this.detectRemotelyClosedTasks(settings, activeOpenKeys);

      // 7. Apply all task, list, tag, checklist, and meta updates atomically in one synchronous batch.
      const itemsToSync: Array<{ item: GitHubWorkItem; source: GitHubItemSource }> = [];
      const seenKeys = new Set<string>();

      const enqueue = (list: readonly GitHubWorkItem[], source: GitHubItemSource): void => {
        for (const item of list) {
          if (!matchesRepoFilter(item.repo, settings.reposFilter)) {
            continue;
          }
          if (seenKeys.has(item.key)) {
            continue;
          }
          seenKeys.add(item.key);
          itemsToSync.push({ item, source });
        }
      };

      if (settings.syncIssuesToTasks) {
        enqueue(issues, "assigned_issue");
      }
      if (settings.syncReviewsToTasks) {
        enqueue(reviews, "review_request");
      }
      if (settings.syncMyPrsToTasks) {
        enqueue(myPrs, "my_pr");
      }

      // Stage index mutations in local copies so a rolled-back `fern.batch` never
      // leaves phantom UUIDs in `this.store`.
      const txTaskIndex: Record<string, string> = { ...this.store.getState().taskIndex };
      const txRepoListIndex: Record<string, string> = { ...this.store.getState().repoListIndex };
      for (const staleKey of remoteCheck.prunedKeys) {
        delete txTaskIndex[staleKey];
      }

      const txStats = this.host.batch(() => {
        this.rebuildTaskIndexIfEmpty(txTaskIndex);
        const existingLists = settings.autoCreateRepoLists ? this.host.lists.all() : [];
        let tasksCreated = 0;
        let tasksUpdated = 0;
        let tasksCompletedRemotely = 0;

        for (const { item, source } of itemsToSync) {
          const outcome = this.upsertTaskInTx(
            item,
            source,
            settings,
            existingLists,
            txTaskIndex,
            txRepoListIndex,
            {
              scheduleToday: false,
              allowRecreateDeleted: false,
              syncStartedAt,
            },
          );
          if (outcome.status === "created") tasksCreated += 1;
          else if (outcome.status === "updated") tasksUpdated += 1;
        }

        const checkedNow = Date.now();
        const boundedMaxSyncedAt = Math.min(
          remoteCheck.maxCandidateSyncedAt,
          checkedNow + 10_000,
        );
        const bumpedSyncedAt = Math.max(checkedNow, boundedMaxSyncedAt + 1);
        for (const openChecked of remoteCheck.checkedStillOpen) {
          const task = this.host.tasks.get(openChecked.taskId);
          if (!task || task.completed || task.deletedAt !== null) {
            continue;
          }
          const latestMeta = this.host.meta.get<GitHubTaskMeta>(
            "task",
            openChecked.taskId,
            META_KEY_GITHUB,
          );
          if (!latestMeta || latestMeta.state !== "open") {
            continue;
          }
          this.host.meta.set("task", openChecked.taskId, META_KEY_GITHUB, {
            ...latestMeta,
            syncedAt: bumpedSyncedAt,
          } satisfies GitHubTaskMeta);
        }

        for (const closed of remoteCheck.closed) {
          const task = this.host.tasks.get(closed.taskId);
          if (task && !task.completed && task.deletedAt === null) {
            this.host.tasks.complete(closed.taskId);
            this.host.meta.set("task", closed.taskId, META_KEY_GITHUB, {
              ...closed.meta,
              state: "closed",
              updatedAt: closed.updatedAt || closed.meta.updatedAt,
              syncedAt: checkedNow,
            } satisfies GitHubTaskMeta);
            tasksCompletedRemotely += 1;
          }
        }

        return { tasksCreated, tasksUpdated, tasksCompletedRemotely };
      });

      this.store.update((c) => {
        c.taskIndex = txTaskIndex;
        c.repoListIndex = txRepoListIndex;
        for (const closed of remoteCheck.closed) {
          delete c.etags[`issue:${closed.meta.repo.toLowerCase()}#${closed.meta.number}`];
        }
        for (const etagKey of remoteCheck.clearedEtagKeys) {
          delete c.etags[etagKey];
        }
      });

      for (const [key, closedAt] of this.locallyClosedAt) {
        if (closedAt < syncStartedAt) {
          this.locallyClosedAt.delete(key);
        }
      }

      if (options.refreshView !== false) {
        this.host.views.refresh("workspace");
      }

      return {
        ok: true,
        skipped: false,
        viewer: viewer.login,
        issuesCount: issues.length,
        reviewsCount: reviews.length,
        myPrsCount: myPrs.length,
        notificationsCount: notifications.length,
        tasksCreated: txStats.tasksCreated,
        tasksUpdated: txStats.tasksUpdated,
        tasksCompletedRemotely: txStats.tasksCompletedRemotely,
        notModifiedEndpoints,
        fetchedEndpoints,
      };
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      console.error("GitHub Workspace sync failed:", msg);
      this.store.update((c) => {
        c.lastError = msg;
      });
      if (!options.silent) {
        this.host.ui.toast(`GitHub sync failed: ${msg}`, "error");
      }
      if (options.refreshView !== false) {
        this.host.views.refresh("workspace");
      }
      return {
        ok: false,
        skipped: false,
        viewer: cache.viewer?.login ?? null,
        issuesCount: cache.issues.length,
        reviewsCount: cache.reviews.length,
        myPrsCount: cache.myPrs.length,
        notificationsCount: cache.notifications.length,
        tasksCreated: 0,
        tasksUpdated: 0,
        tasksCompletedRemotely: 0,
        notModifiedEndpoints,
        fetchedEndpoints,
        error: msg,
      };
    }
  }

  private async detectRemotelyClosedTasks(
    settings: PluginSettings,
    activeOpenKeys: ReadonlySet<string>,
  ): Promise<{
    closed: Array<{ taskId: string; meta: GitHubTaskMeta; updatedAt: string }>;
    checkedStillOpen: Array<{ taskId: string; meta: GitHubTaskMeta }>;
    prunedKeys: string[];
    clearedEtagKeys: string[];
    maxCandidateSyncedAt: number;
  }> {
    const cache = this.store.getState();
    const candidates: Array<{ taskId: string; meta: GitHubTaskMeta }> = [];
    const prunedKeys: string[] = [];

    for (const [ghKey, taskId] of Object.entries(cache.taskIndex)) {
      if (!ghKey.startsWith("issue:") && !ghKey.startsWith("pr:")) {
        continue;
      }
      if (activeOpenKeys.has(ghKey)) {
        continue;
      }
      const task = this.host.tasks.get(taskId);
      if (!task) {
        prunedKeys.push(ghKey);
        continue;
      }
      if (task.completed || task.deletedAt !== null) {
        continue;
      }
      const meta = this.host.meta.get<GitHubTaskMeta>("task", taskId, META_KEY_GITHUB);
      if (!meta || meta.state !== "open" || !meta.owner || !meta.repoName) {
        continue;
      }
      candidates.push({ taskId, meta });
    }

    // Check oldest-verified candidates first so >10 disappeared items rotate fairly without starvation.
    candidates.sort((a, b) => (a.meta.syncedAt || 0) - (b.meta.syncedAt || 0));
    const maxCandidateSyncedAt = candidates.reduce(
      (max, c) => Math.max(max, c.meta.syncedAt || 0),
      0,
    );
    const batch = candidates.slice(0, MAX_REMOTE_CLOSE_CHECKS_PER_SYNC);

    const closed: Array<{ taskId: string; meta: GitHubTaskMeta; updatedAt: string }> = [];
    const checkedStillOpen: Array<{ taskId: string; meta: GitHubTaskMeta }> = [];
    const clearedEtagKeys: string[] = [];
    for (const cand of batch) {
      try {
        const res = await this.client.fetchSingleIssue(
          settings,
          cand.meta.owner,
          cand.meta.repoName,
          cand.meta.number,
        );
        if (!res.notModified && res.data && res.data.state === "closed") {
          closed.push({
            taskId: cand.taskId,
            meta: cand.meta,
            updatedAt: res.data.updatedAt,
          });
        } else {
          checkedStillOpen.push(cand);
        }
      } catch (err) {
        if (err instanceof GitHubApiError) {
          if (err.isRateLimit || err.isAuthError) {
            console.warn(
              `Stopping remote-status probe due to ${err.isAuthError ? "auth error" : "rate limit"} on ${cand.meta.repo}#${cand.meta.number}:`,
              err,
            );
            break;
          }
          if (err.status === 404 || err.status === 410 || err.status === 403) {
            // Unreachable (deleted/transferred/revoked) item: bump syncedAt so it rotates to
            // the back of the queue instead of starving the oldest-10 probe batch forever.
            checkedStillOpen.push(cand);
            clearedEtagKeys.push(
              `issue:${cand.meta.owner.toLowerCase()}/${cand.meta.repoName.toLowerCase()}#${cand.meta.number}`,
            );
          }
        }
        console.warn(`Could not verify remote status of ${cand.meta.repo}#${cand.meta.number}:`, err);
      }
    }
    return { closed, checkedStillOpen, prunedKeys, clearedEtagKeys, maxCandidateSyncedAt };
  }

  private rebuildTaskIndexIfEmpty(txTaskIndex: Record<string, string>): void {
    if (Object.keys(txTaskIndex).length > 0) {
      return;
    }
    const existingTasks = this.host.tasks.list({ includeDeleted: true });
    const bestByKey = new Map<string, Task>();
    for (const task of existingTasks) {
      const meta = this.host.meta.get<GitHubTaskMeta>("task", task.id, META_KEY_GITHUB);
      if (!meta || typeof meta.key !== "string" || meta.key.length === 0) {
        continue;
      }
      const prev = bestByKey.get(meta.key);
      if (!prev) {
        bestByKey.set(meta.key, task);
        continue;
      }
      const prevLive = prev.deletedAt === null;
      const curLive = task.deletedAt === null;
      // Always prefer an active task over a trashed one; break ties by newest createdAt.
      if ((!prevLive && curLive) || (prevLive === curLive && task.createdAt > prev.createdAt)) {
        bestByKey.set(meta.key, task);
      }
    }
    for (const [key, task] of bestByKey.entries()) {
      txTaskIndex[key] = task.id;
    }
  }

  private ensureRepoListInTx(
    repo: string,
    settings: PluginSettings,
    existingLists: TaskList[],
    txRepoListIndex: Record<string, string>,
  ): string | undefined {
    if (!settings.autoCreateRepoLists) {
      return undefined;
    }
    const repoLower = repo.trim().toLowerCase();

    const cachedId = txRepoListIndex[repoLower];
    if (cachedId) {
      const found = existingLists.find((l) => l.id === cachedId && !l.archived);
      if (found) {
        return found.id;
      }
    }

    // Match by list meta first.
    for (const list of existingLists) {
      if (list.archived) continue;
      const meta = this.host.meta.get<GitHubListMeta>("list", list.id, META_KEY_GITHUB);
      if (meta && meta.repo.toLowerCase() === repoLower) {
        txRepoListIndex[repoLower] = list.id;
        return list.id;
      }
    }

    // Match by exact formatted name (`<prefix><owner/repo>`).
    const desiredName = `${settings.listNamePrefix}${repo}`.trim() || repo;
    const byName = existingLists.find(
      (l) => !l.archived && l.name.trim().toLowerCase() === desiredName.toLowerCase(),
    );
    if (byName) {
      this.host.meta.set("list", byName.id, META_KEY_GITHUB, {
        version: 1,
        repo,
        managed: false,
      } satisfies GitHubListMeta);
      txRepoListIndex[repoLower] = byName.id;
      return byName.id;
    }

    // Create a new dedicated list for this repository.
    const created = this.host.lists.create({
      name: desiredName,
      color: pickRepoColor(repo),
    });
    this.host.meta.set("list", created.id, META_KEY_GITHUB, {
      version: 1,
      repo,
      managed: true,
    } satisfies GitHubListMeta);
    existingLists.push(created);
    txRepoListIndex[repoLower] = created.id;
    return created.id;
  }

  private upsertTaskInTx(
    item: GitHubWorkItem,
    source: GitHubItemSource,
    settings: PluginSettings,
    existingLists: TaskList[],
    txTaskIndex: Record<string, string>,
    txRepoListIndex: Record<string, string>,
    options: { scheduleToday: boolean; allowRecreateDeleted: boolean; syncStartedAt?: number },
  ): { status: "created" | "updated" | "unchanged" | "skipped"; task: Task | null } {
    const listId = this.ensureRepoListInTx(item.repo, settings, existingLists, txRepoListIndex);
    const notes = item.body;
    const bodyHash = hashText(notes);
    const checklist = settings.syncChecklist ? extractMarkdownChecklist(item.body) : [];
    const checklistHash = hashChecklist(checklist);
    const syncedLabels = settings.syncLabelsToTags
      ? deduplicateTags(
          item.labels
            .map((lbl) => normalizeLabelToTag(lbl.name, settings.labelTagPrefix))
            .filter((t) => t.length > 0),
        )
      : [];

    const existingId = txTaskIndex[item.key];
    let existingTask = existingId ? this.host.tasks.get(existingId) : null;

    if (existingTask && existingTask.deletedAt !== null) {
      if (!options.allowRecreateDeleted) {
        return { status: "skipped", task: null };
      }
      // Remove stale metadata from the old trashed task so index rebuilds never pick it again.
      this.host.meta.delete("task", existingTask.id, META_KEY_GITHUB);
      existingTask = null;
    }

    const nowMs = Date.now();
    const today = options.scheduleToday ? todayLocalIso() : undefined;

    if (!existingTask) {
      const title = formatTaskTitle(item, source);
      const created = this.host.tasks.create({
        title,
        notes,
        listId: listId ?? null,
        tags: syncedLabels,
        checklist: settings.syncChecklist && checklist.length > 0 ? checklist : undefined,
        dueDate: today ?? null,
        scheduleBucket: options.scheduleToday ? "none" : undefined,
      });

      const meta: GitHubTaskMeta = {
        version: 1,
        key: item.key,
        kind: item.kind,
        source,
        repo: item.repo,
        owner: item.owner,
        repoName: item.repoName,
        number: item.number,
        htmlUrl: item.htmlUrl,
        state: item.state,
        updatedAt: item.updatedAt,
        syncedAt: nowMs,
        syncedLabels,
        syncedChecklistHash: checklistHash,
        syncedChecklist: checklist,
        syncedTitle: title,
        syncedBodyHash: bodyHash,
        managedListId: listId ?? null,
        autoClose: item.kind === "issue",
      };
      this.host.meta.set("task", created.id, META_KEY_GITHUB, meta);
      txTaskIndex[item.key] = created.id;
      return { status: "created", task: created };
    }

    const prevMeta = this.host.meta.get<GitHubTaskMeta>("task", existingTask.id, META_KEY_GITHUB);
    const effectiveSource: GitHubItemSource =
      prevMeta && prevMeta.source !== "manual" ? prevMeta.source : source;
    const title = formatTaskTitle(item, effectiveSource);
    const patch: TaskPatch = {};
    let mutated = false;

    const remoteTitleChanged =
      prevMeta?.syncedTitle === undefined ? existingTask.title !== title : prevMeta.syncedTitle !== title;
    if (remoteTitleChanged && existingTask.title !== title) {
      patch.title = title;
      mutated = true;
    }

    const remoteBodyChanged =
      prevMeta?.syncedBodyHash === undefined
        ? existingTask.notes !== notes
        : prevMeta.syncedBodyHash !== bodyHash;
    if (remoteBodyChanged && existingTask.notes !== notes) {
      patch.notes = notes;
      mutated = true;
    }

    // Only move the task to the repo list if it has no list yet or is still in the previously
    // managed repo list — never yank a task out of a custom list the user intentionally chose.
    const canManageList =
      existingTask.listId === null ||
      prevMeta?.managedListId === undefined ||
      existingTask.listId === prevMeta.managedListId;
    if (settings.autoCreateRepoLists && listId && canManageList && existingTask.listId !== listId) {
      patch.listId = listId;
      mutated = true;
    }

    if (
      settings.syncChecklist &&
      checklistHash !== (prevMeta?.syncedChecklistHash ?? "")
    ) {
      const localChecklist = this.host.tasks.checklist(existingTask.id);
      patch.checklist = mergeChecklistPreservingLocal(
        checklist,
        prevMeta?.syncedChecklist,
        localChecklist,
      );
      mutated = true;
    }

    if (
      options.scheduleToday &&
      (existingTask.dueDate !== today || existingTask.scheduleBucket !== "none")
    ) {
      patch.dueDate = today ?? null;
      patch.scheduleBucket = "none";
      mutated = true;
    }

    let updatedTask = existingTask;
    if (mutated) {
      updatedTask = this.host.tasks.update(existingTask.id, patch);
    }

    if (settings.syncLabelsToTags) {
      const mergedTags = mergeSyncedTags(
        updatedTask.tags,
        prevMeta?.syncedLabels ?? [],
        syncedLabels,
      );
      if (!sameTagSet(updatedTask.tags, mergedTags)) {
        this.host.tags.setTaskTags(existingTask.id, mergedTags);
        mutated = true;
      }
    }

    const isStaleStateSnapshot =
      prevMeta !== null && isStaleAgainstLocalMeta(item, prevMeta, options.syncStartedAt);

    // Reflect remote reopen if the issue was previously closed and reopened on GitHub,
    // unless our fetched snapshot is older than a local state change made after sync started.
    if (!isStaleStateSnapshot) {
      if (item.state === "open" && prevMeta?.state === "closed" && updatedTask.completed) {
        updatedTask = this.host.tasks.reopen(existingTask.id);
        mutated = true;
      } else if (item.state === "closed" && !updatedTask.completed) {
        updatedTask = this.host.tasks.complete(existingTask.id);
        mutated = true;
      }
    }

    const nextMeta: GitHubTaskMeta = {
      version: 1,
      key: item.key,
      kind: item.kind,
      source: effectiveSource,
      repo: item.repo,
      owner: item.owner,
      repoName: item.repoName,
      number: item.number,
      htmlUrl: item.htmlUrl,
      state: isStaleStateSnapshot && prevMeta ? prevMeta.state : item.state,
      updatedAt: isStaleStateSnapshot && prevMeta ? prevMeta.updatedAt : item.updatedAt,
      syncedAt: isStaleStateSnapshot && prevMeta ? prevMeta.syncedAt : nowMs,
      syncedLabels: settings.syncLabelsToTags ? syncedLabels : (prevMeta?.syncedLabels ?? []),
      syncedChecklistHash: settings.syncChecklist
        ? checklistHash
        : (prevMeta?.syncedChecklistHash ?? ""),
      syncedChecklist: settings.syncChecklist ? checklist : prevMeta?.syncedChecklist,
      syncedTitle: title,
      syncedBodyHash: bodyHash,
      managedListId: settings.autoCreateRepoLists ? (listId ?? prevMeta?.managedListId ?? null) : (prevMeta?.managedListId ?? null),
      autoClose: item.kind === "issue",
    };

    const metaChanged =
      !prevMeta ||
      prevMeta.state !== nextMeta.state ||
      prevMeta.updatedAt !== nextMeta.updatedAt ||
      prevMeta.source !== nextMeta.source ||
      prevMeta.syncedTitle !== nextMeta.syncedTitle ||
      prevMeta.syncedBodyHash !== nextMeta.syncedBodyHash ||
      prevMeta.syncedChecklistHash !== nextMeta.syncedChecklistHash ||
      !sameStringArray(prevMeta.syncedLabels, nextMeta.syncedLabels);

    if (mutated || metaChanged) {
      this.host.meta.set("task", existingTask.id, META_KEY_GITHUB, nextMeta);
    }

    txTaskIndex[item.key] = existingTask.id;
    return { status: mutated ? "updated" : "unchanged", task: updatedTask };
  }

  ensureTaskForItem(
    item: GitHubWorkItem,
    source: GitHubItemSource,
    options: { scheduleToday?: boolean; refreshView?: boolean } = {},
  ): Task {
    const settings = readSettings(this.host);
    const txTaskIndex: Record<string, string> = { ...this.store.getState().taskIndex };
    const txRepoListIndex: Record<string, string> = { ...this.store.getState().repoListIndex };

    const task = this.host.batch(() => {
      this.rebuildTaskIndexIfEmpty(txTaskIndex);
      const existingLists = settings.autoCreateRepoLists ? this.host.lists.all() : [];
      const res = this.upsertTaskInTx(
        item,
        source,
        settings,
        existingLists,
        txTaskIndex,
        txRepoListIndex,
        {
          scheduleToday: Boolean(options.scheduleToday),
          allowRecreateDeleted: true,
        },
      );
      if (!res.task) {
        throw new Error(`Failed to create or update Fern task for ${item.repo}#${item.number}`);
      }
      return res.task;
    });

    this.store.update((c) => {
      c.taskIndex = txTaskIndex;
      c.repoListIndex = txRepoListIndex;
    });
    if (options.refreshView) {
      this.host.views.refresh("workspace");
    }
    return task;
  }

  scheduleItemForToday(
    item: GitHubWorkItem,
    source: GitHubItemSource,
    options: { refreshView?: boolean } = {},
  ): Task {
    const task = this.ensureTaskForItem(item, source, {
      scheduleToday: true,
      refreshView: options.refreshView,
    });
    this.host.ui.toast(`Scheduled ${item.repo}#${item.number} for Today`, "success");
    return task;
  }

  async postCommentAndMaybeClose(
    item: GitHubWorkItem,
    commentBody: string,
    alsoCloseIssue: boolean,
  ): Promise<void> {
    const settings = readSettings(this.host);
    await this.client.postComment(settings, item.owner, item.repoName, item.number, commentBody);

    if (alsoCloseIssue && item.kind === "issue" && item.state === "open") {
      await this.setIssueStateAndSyncLocal(item, "closed");
      this.host.ui.toast(`Comment posted & ${item.repo}#${item.number} closed`, "success");
      return;
    }

    this.store.update((cache) => {
      for (const bucket of [cache.issues, cache.reviews, cache.myPrs]) {
        const found = bucket.find((entry) => entry.key === item.key);
        if (found) {
          found.commentsCount += 1;
        }
      }
      const preview = cache.subjectPreviews[item.key];
      if (preview) {
        preview.commentsCount += 1;
      }
    });
    this.host.ui.toast(`Comment posted on ${item.repo}#${item.number}`, "success");
    this.host.views.refresh("workspace");
  }

  async setIssueStateAndSyncLocal(
    item: GitHubWorkItem,
    targetState: "open" | "closed",
    options: { refreshView?: boolean } = {},
  ): Promise<void> {
    const settings = readSettings(this.host);
    const updatedRemote = await this.client.setIssueState(
      settings,
      item.owner,
      item.repoName,
      item.number,
      targetState,
    );

    const linkedTaskId = this.store.getState().taskIndex[item.key];
    if (linkedTaskId) {
      this.host.batch(() => {
        const task = this.host.tasks.get(linkedTaskId);
        if (task && task.deletedAt === null) {
          if (targetState === "closed" && !task.completed) {
            this.host.tasks.complete(linkedTaskId);
          } else if (targetState === "open" && task.completed) {
            this.host.tasks.reopen(linkedTaskId);
          }
          const prevMeta = this.host.meta.get<GitHubTaskMeta>(
            "task",
            linkedTaskId,
            META_KEY_GITHUB,
          );
          if (prevMeta) {
            this.host.meta.set("task", linkedTaskId, META_KEY_GITHUB, {
              ...prevMeta,
              state: targetState,
              updatedAt: updatedRemote?.updatedAt ?? prevMeta.updatedAt,
              syncedAt: Date.now(),
            } satisfies GitHubTaskMeta);
          }
        }
      });
    }

    if (targetState === "closed") {
      this.locallyClosedAt.set(item.key, Date.now());
    } else {
      this.locallyClosedAt.delete(item.key);
    }

    this.store.update((cache) => {
      if (targetState === "closed") {
        cache.issues = cache.issues.filter((i) => i.key !== item.key);
      } else if (updatedRemote) {
        const idx = cache.issues.findIndex((i) => i.key === item.key);
        if (idx >= 0) {
          cache.issues[idx] = updatedRemote;
        } else {
          cache.issues.unshift(updatedRemote);
        }
      }
      const preview = cache.subjectPreviews[item.key];
      if (preview) {
        preview.state = targetState;
      }
      delete cache.etags["assigned_issues"];
    });
    if (options.refreshView !== false) {
      this.host.views.refresh("workspace");
    }
  }

  async handleBeforeTaskComplete(
    task: Task,
  ): Promise<{ cancel: true; reason: string } | undefined> {
    if (task.completed) {
      return undefined;
    }
    const meta = this.host.meta.get<GitHubTaskMeta>("task", task.id, META_KEY_GITHUB);
    if (!meta || meta.kind !== "issue" || meta.state === "closed" || !meta.autoClose) {
      return undefined;
    }

    const settings = readSettings(this.host);
    if (!settings.closeIssueOnComplete || !settings.confirmBeforeClose) {
      return undefined;
    }

    if (!hasAuthCredentials(this.host, settings)) {
      return undefined;
    }

    const confirmed = await this.host.ui.confirm(
      "Close GitHub Issue?",
      `Completing "${task.title}" will also close ${meta.repo}#${meta.number} on GitHub.`,
    );
    if (!confirmed) {
      return {
        cancel: true,
        reason: `Cancelled completing task to keep ${meta.repo}#${meta.number} open.`,
      };
    }

    const comment = await this.host.ui.prompt(
      `Closing comment for ${meta.repo}#${meta.number}`,
      "Optional closing comment (Cancel or leave empty to skip)",
      "",
    );
    if (typeof comment === "string" && comment.trim().length > 0) {
      this.store.setPendingCloseComment(task.id, comment.trim());
    } else {
      this.store.consumePendingCloseComment(task.id);
    }

    return undefined;
  }

  async handleTaskCompleted(taskId: string): Promise<void> {
    const meta = this.host.meta.get<GitHubTaskMeta>("task", taskId, META_KEY_GITHUB);
    if (!meta || meta.kind !== "issue" || meta.state === "closed" || !meta.autoClose) {
      return;
    }

    const pendingComment = this.store.consumePendingCloseComment(taskId);
    const settings = readSettings(this.host);
    if (!settings.closeIssueOnComplete) {
      return;
    }

    if (!hasAuthCredentials(this.host, settings)) {
      this.host.ui.toast(
        `Completed locally, but GitHub is not configured to close ${meta.repo}#${meta.number}.`,
        "warning",
      );
      return;
    }

    try {
      if (pendingComment) {
        await this.client.postComment(
          settings,
          meta.owner,
          meta.repoName,
          meta.number,
          pendingComment,
        );
      }
      const updatedRemote = await this.client.setIssueState(
        settings,
        meta.owner,
        meta.repoName,
        meta.number,
        "closed",
      );

      this.host.meta.set("task", taskId, META_KEY_GITHUB, {
        ...meta,
        state: "closed",
        updatedAt: updatedRemote?.updatedAt ?? meta.updatedAt,
        syncedAt: Date.now(),
      } satisfies GitHubTaskMeta);

      this.locallyClosedAt.set(meta.key, Date.now());

      this.store.update((cache) => {
        cache.issues = cache.issues.filter((i) => i.key !== meta.key);
        const preview = cache.subjectPreviews[meta.key];
        if (preview) {
          preview.state = "closed";
        }
        delete cache.etags["assigned_issues"];
      });

      this.host.ui.toast(
        pendingComment
          ? `Commented & closed ${meta.repo}#${meta.number} on GitHub`
          : `Closed ${meta.repo}#${meta.number} on GitHub`,
        "success",
      );
      this.host.views.refresh("workspace");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      console.error(`Failed closing ${meta.repo}#${meta.number}:`, msg);
      this.host.ui.toast(
        `Failed to close ${meta.repo}#${meta.number} on GitHub: ${msg}`,
        "error",
      );
    }
  }

  async handleTaskReopened(taskId: string): Promise<void> {
    const meta = this.host.meta.get<GitHubTaskMeta>("task", taskId, META_KEY_GITHUB);
    if (!meta || meta.kind !== "issue" || meta.state !== "closed") {
      return;
    }

    const settings = readSettings(this.host);
    if (!settings.reopenIssueOnReopen || !hasAuthCredentials(this.host, settings)) {
      return;
    }

    try {
      const updatedRemote = await this.client.setIssueState(
        settings,
        meta.owner,
        meta.repoName,
        meta.number,
        "open",
      );
      this.host.meta.set("task", taskId, META_KEY_GITHUB, {
        ...meta,
        state: "open",
        updatedAt: updatedRemote?.updatedAt ?? meta.updatedAt,
        syncedAt: Date.now(),
      } satisfies GitHubTaskMeta);

      this.locallyClosedAt.delete(meta.key);

      this.store.update((cache) => {
        if (updatedRemote) {
          const viewerLower = cache.viewer?.login?.toLowerCase();
          const assignedToViewer =
            meta.source === "assigned_issue" &&
            (!viewerLower ||
              updatedRemote.assignees.length === 0 ||
              updatedRemote.assignees.some((a) => a.toLowerCase() === viewerLower));
          if (assignedToViewer) {
            const idx = cache.issues.findIndex((i) => i.key === meta.key);
            if (idx >= 0) {
              cache.issues[idx] = updatedRemote;
            } else {
              cache.issues.unshift(updatedRemote);
            }
          }
        }
        const preview = cache.subjectPreviews[meta.key];
        if (preview) {
          preview.state = "open";
        }
        delete cache.etags["assigned_issues"];
      });

      this.host.ui.toast(`Reopened ${meta.repo}#${meta.number} on GitHub`, "info");
      this.host.views.refresh("workspace");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      console.error(`Failed reopening ${meta.repo}#${meta.number}:`, msg);
      this.host.ui.toast(
        `Failed to reopen ${meta.repo}#${meta.number} on GitHub: ${msg}`,
        "error",
      );
    }
  }
}
