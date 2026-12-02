import type {
  FernHost,
  GitHubNotificationItem,
  GitHubViewer,
  GitHubWorkItem,
  PendingCloseComment,
  PullRequestDetails,
  RateLimitInfo,
  WorkspaceCache,
} from "./types.ts";

const STORAGE_KEY_CACHE = "workspace_cache_v1";
const MAX_CACHED_PR_DETAILS = 60;
const MAX_CACHED_SUBJECT_PREVIEWS = 40;
const MAX_CACHED_ITEM_ETAGS = 100;
const PENDING_COMMENT_TTL_MS = 10 * 60 * 1000;

export function createEmptyCache(): WorkspaceCache {
  return {
    viewer: null,
    issues: [],
    reviews: [],
    myPrs: [],
    notifications: [],
    etags: {},
    rateLimit: null,
    searchRateLimit: null,
    rateLimitBlockedUntilMs: 0,
    notificationsPollIntervalSec: 60,
    notificationsLastFetchAt: 0,
    lastSyncAt: null,
    lastSyncNotModified: false,
    lastError: null,
    taskIndex: {},
    repoListIndex: {},
    prDetails: {},
    subjectPreviews: {},
    pendingCloseComments: {},
  };
}

function asRecord<T>(val: unknown): Record<string, T> {
  if (val && typeof val === "object" && !Array.isArray(val)) {
    return val as Record<string, T>;
  }
  return {};
}

function asArray<T>(val: unknown): T[] {
  return Array.isArray(val) ? (val as T[]) : [];
}

export class WorkspaceStore {
  private readonly host: Pick<FernHost, "storage">;
  private cache: WorkspaceCache;

  constructor(host: Pick<FernHost, "storage">) {
    this.host = host;
    this.cache = this.loadFromStorage();
  }

  private loadFromStorage(): WorkspaceCache {
    const raw = this.host.storage.get<Partial<WorkspaceCache>>(STORAGE_KEY_CACHE);
    const empty = createEmptyCache();
    if (!raw || typeof raw !== "object") {
      return empty;
    }
    return {
      viewer: (raw.viewer as GitHubViewer | null) ?? null,
      issues: asArray<GitHubWorkItem>(raw.issues),
      reviews: asArray<GitHubWorkItem>(raw.reviews),
      myPrs: asArray<GitHubWorkItem>(raw.myPrs),
      notifications: asArray<GitHubNotificationItem>(raw.notifications),
      etags: asRecord<string>(raw.etags),
      rateLimit: (raw.rateLimit as RateLimitInfo | null) ?? null,
      searchRateLimit: (raw.searchRateLimit as RateLimitInfo | null) ?? null,
      rateLimitBlockedUntilMs:
        typeof raw.rateLimitBlockedUntilMs === "number" &&
        Number.isFinite(raw.rateLimitBlockedUntilMs)
          ? raw.rateLimitBlockedUntilMs
          : 0,
      notificationsPollIntervalSec:
        typeof raw.notificationsPollIntervalSec === "number" &&
        Number.isFinite(raw.notificationsPollIntervalSec)
          ? Math.max(10, raw.notificationsPollIntervalSec)
          : 60,
      notificationsLastFetchAt:
        typeof raw.notificationsLastFetchAt === "number" ? raw.notificationsLastFetchAt : 0,
      lastSyncAt: typeof raw.lastSyncAt === "number" ? raw.lastSyncAt : null,
      lastSyncNotModified: Boolean(raw.lastSyncNotModified),
      lastError: typeof raw.lastError === "string" ? raw.lastError : null,
      taskIndex: asRecord<string>(raw.taskIndex),
      repoListIndex: asRecord<string>(raw.repoListIndex),
      prDetails: asRecord<PullRequestDetails>(raw.prDetails),
      subjectPreviews: asRecord<GitHubWorkItem>(raw.subjectPreviews),
      pendingCloseComments: asRecord<PendingCloseComment>(raw.pendingCloseComments),
    };
  }

  getState(): WorkspaceCache {
    return this.cache;
  }

  save(): void {
    this.pruneBoundedCaches();
    this.host.storage.set(STORAGE_KEY_CACHE, this.cache);
  }

  update(mutator: (cache: WorkspaceCache) => void): WorkspaceCache {
    mutator(this.cache);
    this.save();
    return this.cache;
  }

  resetAccountData(): void {
    this.cache.viewer = null;
    this.cache.issues = [];
    this.cache.reviews = [];
    this.cache.myPrs = [];
    this.cache.notifications = [];
    this.cache.etags = {};
    this.cache.rateLimit = null;
    this.cache.searchRateLimit = null;
    this.cache.rateLimitBlockedUntilMs = 0;
    this.cache.notificationsLastFetchAt = 0;
    this.cache.lastSyncAt = null;
    this.cache.lastSyncNotModified = false;
    this.cache.prDetails = {};
    this.cache.subjectPreviews = {};
    this.cache.lastError = null;
    this.save();
  }

  setPendingCloseComment(taskId: string, comment: string, nowMs = Date.now()): void {
    const trimmed = comment.trim();
    if (!trimmed) {
      delete this.cache.pendingCloseComments[taskId];
    } else {
      this.cache.pendingCloseComments[taskId] = {
        taskId,
        comment: trimmed,
        createdAt: nowMs,
      };
    }
    this.save();
  }

  consumePendingCloseComment(taskId: string, nowMs = Date.now()): string | null {
    const entry = this.cache.pendingCloseComments[taskId];
    if (!entry) {
      return null;
    }
    delete this.cache.pendingCloseComments[taskId];
    this.save();
    if (nowMs - entry.createdAt > PENDING_COMMENT_TTL_MS) {
      return null;
    }
    return entry.comment;
  }

  private pruneBoundedCaches(nowMs = Date.now()): void {
    // Prune expired pending closing comments
    for (const [taskId, entry] of Object.entries(this.cache.pendingCloseComments)) {
      if (!entry || nowMs - entry.createdAt > PENDING_COMMENT_TTL_MS) {
        delete this.cache.pendingCloseComments[taskId];
      }
    }

    // Keep PR details cache bounded by newest fetchedAt
    const prEntries = Object.entries(this.cache.prDetails);
    if (prEntries.length > MAX_CACHED_PR_DETAILS) {
      prEntries.sort((a, b) => b[1].fetchedAt - a[1].fetchedAt);
      this.cache.prDetails = Object.fromEntries(prEntries.slice(0, MAX_CACHED_PR_DETAILS));
    }

    // Keep subject preview cache bounded
    const previewKeys = Object.keys(this.cache.subjectPreviews);
    if (previewKeys.length > MAX_CACHED_SUBJECT_PREVIEWS) {
      const keep = previewKeys.slice(previewKeys.length - MAX_CACHED_SUBJECT_PREVIEWS);
      const next: Record<string, GitHubWorkItem> = {};
      for (const k of keep) {
        next[k] = this.cache.subjectPreviews[k];
      }
      this.cache.subjectPreviews = next;
    }

    // Keep per-item ETags bounded while preserving core workspace feed ETags
    const activePrMetaKeys = new Set<string>();
    for (const prKey of Object.keys(this.cache.prDetails)) {
      if (prKey.startsWith("pr:")) {
        activePrMetaKeys.add(`pr_meta:${prKey.slice(3)}`);
      }
    }
    const itemEtagKeys: string[] = [];
    for (const key of Object.keys(this.cache.etags)) {
      if (key.startsWith("pr_meta:") && !activePrMetaKeys.has(key)) {
        delete this.cache.etags[key];
      } else if (key.startsWith("issue:")) {
        itemEtagKeys.push(key);
      }
    }
    if (itemEtagKeys.length > MAX_CACHED_ITEM_ETAGS) {
      const stale = itemEtagKeys.slice(0, itemEtagKeys.length - MAX_CACHED_ITEM_ETAGS);
      for (const k of stale) {
        delete this.cache.etags[k];
      }
    }
  }
}
