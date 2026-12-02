import type fern from "fern";

export type FernHost = typeof fern;

export type AuthMode = "pat" | "oauth";

export type WorkspaceTab = "issues" | "reviews" | "prs" | "notifications";

export type GitHubItemKind = "issue" | "pr";

export type GitHubItemSource =
  | "assigned_issue"
  | "review_request"
  | "my_pr"
  | "manual";

export interface PluginSettings {
  authMode: AuthMode;
  oauthClientId: string;
  reposFilter: string[];
  syncEnabled: boolean;
  syncIntervalMin: number;
  syncIssuesToTasks: boolean;
  syncReviewsToTasks: boolean;
  syncMyPrsToTasks: boolean;
  autoCreateRepoLists: boolean;
  listNamePrefix: string;
  syncLabelsToTags: boolean;
  labelTagPrefix: string;
  syncChecklist: boolean;
  closeIssueOnComplete: boolean;
  confirmBeforeClose: boolean;
  reopenIssueOnReopen: boolean;
}

export interface GitHubViewer {
  login: string;
  name: string | null;
  htmlUrl: string;
}

export interface GitHubLabel {
  name: string;
  color: string;
}

export interface GitHubChecklistItem {
  title: string;
  completed: boolean;
}

export interface GitHubWorkItem {
  /** Stable unique key: `"issue:owner/repo#123"` or `"pr:owner/repo#45"`. */
  key: string;
  kind: GitHubItemKind;
  repo: string;
  owner: string;
  repoName: string;
  number: number;
  title: string;
  body: string;
  state: "open" | "closed";
  draft: boolean;
  htmlUrl: string;
  author: string;
  assignees: string[];
  labels: GitHubLabel[];
  commentsCount: number;
  milestone: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface GitHubNotificationItem {
  /** Stable key: `"notif:<threadId>"`. */
  key: string;
  threadId: string;
  repo: string;
  owner: string;
  repoName: string;
  reason: string;
  unread: boolean;
  updatedAt: string;
  subjectType: string;
  subjectTitle: string;
  subjectApiUrl: string | null;
  subjectNumber: number | null;
  htmlUrl: string;
}

export type CiOverallState = "passing" | "failing" | "pending" | "neutral" | "none";

export interface CiCheckEntry {
  name: string;
  source: "check_run" | "commit_status";
  state: "passing" | "failing" | "pending" | "neutral";
  detail: string;
  url: string | null;
}

export interface CiSummary {
  overall: CiOverallState;
  passed: number;
  failed: number;
  pending: number;
  neutral: number;
  total: number;
  checks: CiCheckEntry[];
  warning: string | null;
}

export interface PullRequestDetails {
  key: string;
  headSha: string;
  headRef: string;
  baseRef: string;
  draft: boolean;
  merged: boolean;
  mergeableState: string | null;
  additions: number;
  deletions: number;
  changedFiles: number;
  reviewComments: number;
  ci: CiSummary;
  fetchedAt: number;
}

export interface GitHubComment {
  id: number;
  author: string;
  body: string;
  createdAt: string;
  updatedAt: string;
  htmlUrl: string;
}

export interface RateLimitInfo {
  limit: number;
  remaining: number;
  resetAtSec: number;
  updatedAt: number;
}

export interface GitHubTaskMeta {
  version: 1;
  key: string;
  kind: GitHubItemKind;
  source: GitHubItemSource;
  repo: string;
  owner: string;
  repoName: string;
  number: number;
  htmlUrl: string;
  state: "open" | "closed";
  updatedAt: string;
  syncedAt: number;
  syncedLabels: string[];
  syncedChecklistHash: string;
  syncedChecklist?: GitHubChecklistItem[];
  syncedTitle?: string;
  syncedBodyHash?: string;
  managedListId?: string | null;
  autoClose: boolean;
}

export interface GitHubListMeta {
  version: 1;
  repo: string;
  managed: boolean;
}

export interface PendingCloseComment {
  taskId: string;
  comment: string;
  createdAt: number;
}

export interface WorkspaceCache {
  viewer: GitHubViewer | null;
  issues: GitHubWorkItem[];
  reviews: GitHubWorkItem[];
  myPrs: GitHubWorkItem[];
  notifications: GitHubNotificationItem[];
  etags: Record<string, string>;
  rateLimit: RateLimitInfo | null;
  searchRateLimit: RateLimitInfo | null;
  rateLimitBlockedUntilMs: number;
  notificationsPollIntervalSec: number;
  notificationsLastFetchAt: number;
  lastSyncAt: number | null;
  lastSyncNotModified: boolean;
  lastError: string | null;
  /** Maps `ghKey` (e.g. `issue:owner/repo#12`) -> Fern `taskId`. */
  taskIndex: Record<string, string>;
  /** Maps lowercase `owner/repo` -> Fern `listId`. */
  repoListIndex: Record<string, string>;
  /** On-demand PR details + CI checks keyed by `pr:owner/repo#N`. */
  prDetails: Record<string, PullRequestDetails>;
  /** On-demand issue/PR previews fetched for notifications, keyed by `issue/pr key`. */
  subjectPreviews: Record<string, GitHubWorkItem>;
  /** Pending optional closing comments captured during `beforeTaskComplete`. */
  pendingCloseComments: Record<string, PendingCloseComment>;
}

export interface SyncSummary {
  ok: boolean;
  skipped: boolean;
  reason?: string;
  viewer: string | null;
  issuesCount: number;
  reviewsCount: number;
  myPrsCount: number;
  notificationsCount: number;
  tasksCreated: number;
  tasksUpdated: number;
  tasksCompletedRemotely: number;
  notModifiedEndpoints: number;
  fetchedEndpoints: number;
  error?: string;
}
