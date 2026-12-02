import fern, { type Task } from "fern";
import {
  Badge,
  Button,
  Card,
  Divider,
  EmptyState,
  HStack,
  Heading,
  IconButton,
  Input,
  KeyValue,
  ListItem,
  Markdown,
  Progress,
  Scroll,
  Section,
  SegmentedTabs,
  Select,
  Spacer,
  Svg,
  Text,
  VStack,
  defineView,
  useEffect,
  useRef,
  useState,
  type ViewDefinition,
} from "@fern/sdk";
import { makeWorkItemKey, type GitHubClient } from "../github_api.ts";
import {
  extractMarkdownChecklist,
  formatRelativeTime,
  normalizeHexColor,
  todayLocalIso,
  truncateText,
} from "../markdown.ts";
import {
  GITHUB_OAUTH_REDIRECT_URI,
  hasAuthCredentials,
  matchesRepoFilter,
  readSettings,
} from "../settings.ts";
import type { WorkspaceStore } from "../storage.ts";
import type { GitHubSyncEngine } from "../sync.ts";
import type {
  CiOverallState,
  GitHubItemSource,
  GitHubNotificationItem,
  GitHubWorkItem,
  PullRequestDetails,
  WorkspaceTab,
} from "../types.ts";
import { isSafeHttpUrl, safeOpenExternal } from "../urls.ts";
import { openQuickCommentModal } from "./CommentModal.tsx";

interface InFlightDetail {
  promise: Promise<void>;
  refreshOnDone: boolean;
  notifyOnError: boolean;
}

const GITHUB_MARK_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.477 2 2 6.484 2 12.017c0 4.425 2.865 8.18 6.839 9.504.5.092.682-.217.682-.483 0-.237-.008-.868-.013-1.703-2.782.605-3.369-1.343-3.369-1.343-.454-1.158-1.11-1.466-1.11-1.466-.908-.62.069-.608.069-.608 1.003.07 1.53 1.032 1.53 1.032.892 1.53 2.341 1.088 2.91.832.092-.647.35-1.088.636-1.338-2.22-.253-4.555-1.113-4.555-4.951 0-1.093.39-1.988 1.029-2.688-.103-.253-.446-1.272.098-2.65 0 0 .84-.27 2.75 1.026A9.564 9.564 0 0 1 12 6.844a9.59 9.59 0 0 1 2.504.337c1.909-1.296 2.747-1.027 2.747-1.027.546 1.379.202 2.398.1 2.651.64.7 1.028 1.595 1.028 2.688 0 3.848-2.339 4.695-4.566 4.943.359.309.678.92.678 1.855 0 1.338-.012 2.419-.012 2.747 0 .268.18.58.688.482A10.02 10.02 0 0 0 22 12.017C22 6.484 17.522 2 12 2Z"/></svg>`;

const PR_DETAIL_STALE_MS = 2 * 60 * 1000;
const MAX_MARKDOWN_PREVIEW_CHARS = 8_000;
const ALL_REPOS_VALUE = "__all__";

export interface WorkspaceViewDeps {
  store: WorkspaceStore;
  client: GitHubClient;
  syncEngine: GitHubSyncEngine;
  onAuthChanged: () => void;
}

function ciBadgeColor(state: CiOverallState): string {
  switch (state) {
    case "passing":
      return "success";
    case "failing":
      return "error";
    case "pending":
      return "warning";
    case "neutral":
    case "none":
      return "muted";
  }
}

function ciBadgeLabel(details: PullRequestDetails): string {
  const { ci } = details;
  if (ci.total === 0) {
    return ci.warning ? "CI: N/A" : "CI: none";
  }
  if (ci.overall === "failing") {
    return `CI: ${ci.failed} failed`;
  }
  if (ci.overall === "pending") {
    return `CI: ${ci.pending} running`;
  }
  if (ci.overall === "passing") {
    return `CI: ${ci.passed}/${ci.total} passing`;
  }
  return `CI: ${ci.total} neutral`;
}

function formatNotificationReason(reason: string): string {
  switch (reason) {
    case "review_requested":
      return "Review";
    case "approval_requested":
      return "Approval";
    case "assign":
      return "Assigned";
    case "mention":
      return "Mention";
    case "team_mention":
      return "Team";
    case "author":
      return "Author";
    case "comment":
      return "Comment";
    case "state_change":
      return "State";
    case "ci_activity":
      return "CI";
    case "security_alert":
      return "Security";
    case "subscribed":
      return "Subscribed";
    case "manual":
      return "Manual";
    default:
      return reason || "Update";
  }
}

function matchesSearchWorkItem(item: GitHubWorkItem, q: string): boolean {
  if (!q) return true;
  if (item.title.toLowerCase().includes(q)) return true;
  if (item.repo.toLowerCase().includes(q)) return true;
  if (`#${item.number}`.includes(q) || String(item.number) === q) return true;
  if (item.author.toLowerCase().includes(q)) return true;
  return item.labels.some((lbl) => lbl.name.toLowerCase().includes(q));
}

function matchesSearchNotification(item: GitHubNotificationItem, q: string): boolean {
  if (!q) return true;
  if (item.subjectTitle.toLowerCase().includes(q)) return true;
  if (item.repo.toLowerCase().includes(q)) return true;
  if (item.reason.toLowerCase().includes(q)) return true;
  if (item.subjectType.toLowerCase().includes(q)) return true;
  if (item.subjectNumber !== null && `#${item.subjectNumber}`.includes(q)) return true;
  return false;
}

function tabSource(tab: WorkspaceTab): GitHubItemSource {
  if (tab === "issues") return "assigned_issue";
  if (tab === "reviews") return "review_request";
  if (tab === "prs") return "my_pr";
  return "manual";
}

function itemBadge(
  item: GitHubWorkItem,
  linkedTask: Task | null,
  prDetail: PullRequestDetails | undefined,
  today: string,
): string | undefined {
  if (item.kind === "pr" && prDetail && prDetail.ci.total > 0) {
    if (prDetail.ci.overall === "failing") return "CI fail";
    if (prDetail.ci.overall === "pending") return "CI run";
    if (prDetail.ci.overall === "passing") return "CI pass";
  }
  if (item.draft) return "Draft";
  if (linkedTask) {
    if (linkedTask.completed) return "Done";
    if (linkedTask.dueDate === today) return "Today";
    return "Task";
  }
  return undefined;
}

function getNotificationPreviewTarget(
  notif: GitHubNotificationItem,
): { kind: "issue" | "pr"; previewKey: string; subjectNumber: number } | null {
  if (!notif.subjectNumber || !notif.owner || !notif.repoName) return null;
  const lowerType = notif.subjectType.toLowerCase();
  if (lowerType !== "issue" && lowerType !== "pullrequest") return null;
  const kind = lowerType === "pullrequest" ? "pr" : "issue";
  return {
    kind,
    previewKey: makeWorkItemKey(kind, notif.repo, notif.subjectNumber),
    subjectNumber: notif.subjectNumber,
  };
}

export function createWorkspaceView(deps: WorkspaceViewDeps): ViewDefinition {
  return defineView(function GitHubWorkspaceView() {
    const [activeTab, setActiveTab] = useState<WorkspaceTab>("issues");
    const [selectedKey, setSelectedKey] = useState<string | null>(null);
    const [searchQuery, setSearchQuery] = useState("");
    const [searchRev, setSearchRev] = useState(1);
    const [repoFilter, setRepoFilter] = useState<string>(ALL_REPOS_VALUE);
    const [syncing, setSyncing] = useState(false);
    const [oauthBusy, setOauthBusy] = useState(false);
    const [loadingDetailKey, setLoadingDetailKey] = useState<string | null>(null);
    const [actionBusy, setActionBusy] = useState<string | null>(null);
    const actionBusyRef = useRef<string | null>(null);
    const autoSyncedRef = useRef(false);
    const attemptedPrAutoLoadRef = useRef<Set<string>>(new Set());
    const inFlightPrDetailsRef = useRef<Map<string, InFlightDetail>>(new Map());
    const inFlightNotifPreviewRef = useRef<Map<string, InFlightDetail>>(new Map());
    const mountedRef = useRef(true);

    const settings = readSettings(fern);
    const authenticated = hasAuthCredentials(fern, settings);
    const cache = deps.store.getState();
    const today = todayLocalIso();

    useEffect(() => {
      mountedRef.current = true;
      return () => {
        mountedRef.current = false;
      };
    }, []);

    useEffect(() => {
      if (authenticated && cache.lastSyncAt === null && !autoSyncedRef.current && !deps.syncEngine.isSyncing()) {
        autoSyncedRef.current = true;
        setSyncing(true);
        deps.syncEngine
          .syncWorkspace({ force: true, silent: true })
          .finally(() => {
            setSyncing(false);
            if (mountedRef.current) {
              fern.views.refresh("workspace");
            }
          });
      }
    }, [authenticated]);

    // Filter cached items by settings repo allowlist first.
    const allowedIssues = cache.issues.filter((i) => matchesRepoFilter(i.repo, settings.reposFilter));
    const allowedReviews = cache.reviews.filter((i) => matchesRepoFilter(i.repo, settings.reposFilter));
    const allowedMyPrs = cache.myPrs.filter((i) => matchesRepoFilter(i.repo, settings.reposFilter));
    const allowedNotifications = cache.notifications.filter((n) =>
      matchesRepoFilter(n.repo, settings.reposFilter),
    );

    // Build repo filter select options across all tabs.
    const repoSet = new Set<string>();
    for (const item of [...allowedIssues, ...allowedReviews, ...allowedMyPrs]) {
      repoSet.add(item.repo);
    }
    for (const notif of allowedNotifications) {
      repoSet.add(notif.repo);
    }
    const sortedRepos = Array.from(repoSet).sort((a, b) => a.localeCompare(b));
    const effectiveRepoFilter =
      repoFilter !== ALL_REPOS_VALUE && repoSet.has(repoFilter) ? repoFilter : ALL_REPOS_VALUE;
    const repoOptions = [
      { label: "All repositories", value: ALL_REPOS_VALUE },
      ...sortedRepos.map((repo) => ({ label: repo, value: repo })),
    ];

    const q = searchQuery.trim().toLowerCase();
    const matchesRepoSelect = (repo: string): boolean =>
      effectiveRepoFilter === ALL_REPOS_VALUE || repo === effectiveRepoFilter;

    const visibleIssues = allowedIssues.filter(
      (i) => matchesRepoSelect(i.repo) && matchesSearchWorkItem(i, q),
    );
    const visibleReviews = allowedReviews.filter(
      (i) => matchesRepoSelect(i.repo) && matchesSearchWorkItem(i, q),
    );
    const visibleMyPrs = allowedMyPrs.filter(
      (i) => matchesRepoSelect(i.repo) && matchesSearchWorkItem(i, q),
    );
    const visibleNotifications = allowedNotifications.filter(
      (n) => matchesRepoSelect(n.repo) && matchesSearchNotification(n, q),
    );

    const activeWorkItems: GitHubWorkItem[] =
      activeTab === "issues"
        ? visibleIssues
        : activeTab === "reviews"
          ? visibleReviews
          : activeTab === "prs"
            ? visibleMyPrs
            : [];

    // Resolve active selection (default to first item in current tab if selection is empty/missing).
    let selectedWorkItem: GitHubWorkItem | null = null;
    let selectedNotification: GitHubNotificationItem | null = null;
    if (activeTab === "notifications") {
      selectedNotification =
        visibleNotifications.find((n) => n.key === selectedKey) ?? visibleNotifications[0] ?? null;
    } else {
      selectedWorkItem =
        activeWorkItems.find((i) => i.key === selectedKey) ?? activeWorkItems[0] ?? null;
    }

    // Auto-load CI checks silently when a PR becomes selected (including the first PR in a tab).
    const autoLoadPrKey =
      authenticated && selectedWorkItem && selectedWorkItem.kind === "pr"
        ? selectedWorkItem.key
        : null;
    useEffect(() => {
      if (!autoLoadPrKey || !selectedWorkItem || selectedWorkItem.kind !== "pr") {
        return;
      }
      if (inFlightPrDetailsRef.current.has(autoLoadPrKey)) {
        return;
      }
      const existing = deps.store.getState().prDetails[autoLoadPrKey];
      if (existing && Date.now() - existing.fetchedAt < PR_DETAIL_STALE_MS) {
        return;
      }
      if (attemptedPrAutoLoadRef.current.has(autoLoadPrKey)) {
        return;
      }
      attemptedPrAutoLoadRef.current.add(autoLoadPrKey);
      void loadPrDetails(selectedWorkItem, false, true, true);
    }, [autoLoadPrKey]);

    async function handleSyncNow(): Promise<void> {
      setSyncing(true);
      fern.views.refresh("workspace");
      try {
        const summary = await deps.syncEngine.syncWorkspace({
          force: true,
          refreshView: false,
        });
        if (summary.ok) {
          attemptedPrAutoLoadRef.current.clear();
          const all304 =
            summary.fetchedEndpoints > 0 &&
            summary.notModifiedEndpoints === summary.fetchedEndpoints;
          if (all304 && summary.tasksCreated === 0 && summary.tasksUpdated === 0) {
            fern.ui.toast("GitHub Workspace is up to date (304 Not Modified)", "info");
          } else {
            const parts: string[] = [];
            if (summary.tasksCreated > 0) parts.push(`+${summary.tasksCreated} tasks`);
            if (summary.tasksUpdated > 0) parts.push(`${summary.tasksUpdated} updated`);
            if (summary.tasksCompletedRemotely > 0) {
              parts.push(`${summary.tasksCompletedRemotely} closed`);
            }
            const suffix = parts.length > 0 ? ` (${parts.join(", ")})` : "";
            fern.ui.toast(`GitHub synced${suffix}`, "success");
          }
        }
      } finally {
        setSyncing(false);
      }
    }

    async function handleOAuthLogin(): Promise<void> {
      setOauthBusy(true);
      fern.views.refresh("workspace");
      try {
        await deps.client.authorizeOAuth(settings);
        deps.onAuthChanged();
        fern.ui.toast("Signed in to GitHub via OAuth 2.0", "success");
        await handleSyncNow();
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern.ui.toast(`GitHub OAuth failed: ${msg}`, "error");
      } finally {
        setOauthBusy(false);
      }
    }

    function handleOAuthLogout(): void {
      deps.client.logoutOAuth();
      deps.onAuthChanged();
      attemptedPrAutoLoadRef.current.clear();
      setSelectedKey(null);
      fern.ui.toast("Signed out of GitHub OAuth 2.0", "info");
    }

    function loadPrDetails(
      item: GitHubWorkItem,
      forceRefresh = false,
      refreshOnDone = true,
      silent = false,
    ): Promise<void> {
      if (item.kind !== "pr" || !item.owner || !item.repoName) {
        return Promise.resolve();
      }
      const existingInFlight = inFlightPrDetailsRef.current.get(item.key);
      if (existingInFlight) {
        if (refreshOnDone) {
          existingInFlight.refreshOnDone = true;
        }
        if (!silent) {
          existingInFlight.notifyOnError = true;
        }
        return existingInFlight.promise;
      }
      const cached = deps.store.getState().prDetails[item.key];
      if (!forceRefresh && cached && Date.now() - cached.fetchedAt < PR_DETAIL_STALE_MS) {
        return Promise.resolve();
      }

      const entry: InFlightDetail = {
        promise: Promise.resolve(),
        refreshOnDone,
        notifyOnError: !silent,
      };
      const promise = Promise.resolve().then(async () => {
        try {
          await deps.client.fetchPullRequestDetails(
            settings,
            item.owner,
            item.repoName,
            item.number,
          );
          // Allow future stale auto-refreshes once a load succeeds cleanly.
          attemptedPrAutoLoadRef.current.delete(item.key);
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          console.warn(`Failed loading PR details for ${item.repo}#${item.number}:`, msg);
          if (entry.notifyOnError) {
            fern.ui.toast(`Could not load CI checks: ${msg}`, "warning");
          }
        } finally {
          if (inFlightPrDetailsRef.current.get(item.key) === entry) {
            inFlightPrDetailsRef.current.delete(item.key);
          }
          setLoadingDetailKey((cur) => (cur === item.key ? null : cur));
          if (entry.refreshOnDone && mountedRef.current) {
            fern.views.refresh("workspace");
          }
        }
      });
      entry.promise = promise;
      inFlightPrDetailsRef.current.set(item.key, entry);
      attemptedPrAutoLoadRef.current.add(item.key);
      setLoadingDetailKey(item.key);
      if (!refreshOnDone && mountedRef.current) {
        fern.views.refresh("workspace");
      }
      return promise;
    }

    function loadNotificationPreview(
      notif: GitHubNotificationItem,
      refreshOnDone = true,
      silent = refreshOnDone,
    ): Promise<void> {
      const target = getNotificationPreviewTarget(notif);
      if (!target) {
        return Promise.resolve();
      }
      const { kind, previewKey, subjectNumber } = target;
      const existingInFlight = inFlightNotifPreviewRef.current.get(previewKey);
      if (existingInFlight) {
        if (refreshOnDone) {
          existingInFlight.refreshOnDone = true;
        }
        if (!silent) {
          existingInFlight.notifyOnError = true;
        }
        return existingInFlight.promise;
      }
      const currentCache = deps.store.getState();
      if (
        currentCache.subjectPreviews[previewKey] ||
        currentCache.issues.some((i) => i.key === previewKey) ||
        currentCache.reviews.some((i) => i.key === previewKey) ||
        currentCache.myPrs.some((i) => i.key === previewKey)
      ) {
        return Promise.resolve();
      }

      const entry: InFlightDetail = {
        promise: Promise.resolve(),
        refreshOnDone,
        notifyOnError: !silent,
      };
      const promise = Promise.resolve().then(async () => {
        try {
          const res = await deps.client.fetchSingleIssue(
            settings,
            notif.owner,
            notif.repoName,
            subjectNumber,
            { useEtag: false },
          );
          if (res.data) {
            const previewItem: GitHubWorkItem = { ...res.data, kind, key: previewKey };
            deps.store.update((c) => {
              c.subjectPreviews[previewKey] = previewItem;
            });
            if (kind === "pr") {
              await loadPrDetails(previewItem, false, false, true);
            }
          }
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          console.warn("Could not load notification preview:", msg);
          if (entry.notifyOnError) {
            fern.ui.toast(`Could not load notification details: ${msg}`, "warning");
          }
        } finally {
          if (inFlightNotifPreviewRef.current.get(previewKey) === entry) {
            inFlightNotifPreviewRef.current.delete(previewKey);
          }
          setLoadingDetailKey((cur) => (cur === notif.key ? null : cur));
          if (entry.refreshOnDone && mountedRef.current) {
            fern.views.refresh("workspace");
          }
        }
      });
      entry.promise = promise;
      inFlightNotifPreviewRef.current.set(previewKey, entry);
      setLoadingDetailKey(notif.key);
      if (!refreshOnDone && mountedRef.current) {
        fern.views.refresh("workspace");
      }
      return promise;
    }

    async function handleMarkNotificationRead(notif: GitHubNotificationItem): Promise<void> {
      if (actionBusy) return;
      setActionBusy(notif.key);
      fern.views.refresh("workspace");
      try {
        await deps.client.markNotificationRead(settings, notif.threadId);
        deps.store.update((c) => {
          c.notifications = c.notifications.filter((n) => n.threadId !== notif.threadId);
          delete c.etags["notifications"];
        });
        fern.ui.toast("Marked notification as read", "success");
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern.ui.toast(`Failed to mark notification read: ${msg}`, "error");
      } finally {
        setActionBusy(null);
      }
    }

    async function handleMarkAllRead(): Promise<void> {
      if (actionBusy) return;
      setActionBusy("mark_all");
      fern.views.refresh("workspace");
      try {
        await deps.client.markAllNotificationsRead(settings);
        deps.store.update((c) => {
          c.notifications = [];
          delete c.etags["notifications"];
        });
        fern.ui.toast("All notifications marked as read", "success");
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern.ui.toast(`Failed to mark all read: ${msg}`, "error");
      } finally {
        setActionBusy(null);
      }
    }

    async function handleToggleIssueState(item: GitHubWorkItem): Promise<void> {
      if (actionBusy || actionBusyRef.current) return;
      actionBusyRef.current = item.key;
      setActionBusy(item.key);
      fern.views.refresh("workspace");
      try {
        const nextState = item.state === "open" ? "closed" : "open";
        if (nextState === "closed") {
          const ok = await fern.ui.confirm(
            "Close GitHub Issue?",
            `Close ${item.repo}#${item.number} ("${item.title}") on GitHub and complete any linked Fern task?`,
          );
          if (!ok) return;
        }
        await deps.syncEngine.setIssueStateAndSyncLocal(item, nextState, {
          refreshView: false,
        });
        fern.ui.toast(
          nextState === "closed"
            ? `Closed ${item.repo}#${item.number}`
            : `Reopened ${item.repo}#${item.number}`,
          "success",
        );
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern.ui.toast(`Failed updating issue state: ${msg}`, "error");
      } finally {
        actionBusyRef.current = null;
        setActionBusy(null);
      }
    }

    function renderWorkItemDetail(
      item: GitHubWorkItem,
      source: GitHubItemSource,
      notificationContext?: GitHubNotificationItem,
    ) {
      const linkedTask = deps.syncEngine.getLinkedTask(item.key);
      const prDetail = item.kind === "pr" ? cache.prDetails[item.key] : undefined;
      const checklistItems = extractMarkdownChecklist(item.body);
      const checklistDone = checklistItems.filter((c) => c.completed).length;
      const notifPreviewTarget = notificationContext
        ? getNotificationPreviewTarget(notificationContext)
        : null;
      const isLoadingPr =
        loadingDetailKey === item.key || inFlightPrDetailsRef.current.has(item.key);
      const isLoadingDetail =
        isLoadingPr ||
        (notificationContext
          ? loadingDetailKey === notificationContext.key ||
            (notifPreviewTarget !== null &&
              inFlightNotifPreviewRef.current.has(notifPreviewTarget.previewKey))
          : false);
      const isToday = linkedTask?.dueDate === today;

      return (
        <Card padding={14}>
          <Heading level={3}>{item.title}</Heading>
          <Text muted size="xs">
            {item.repo} #{item.number} · @{item.author} · updated{" "}
            {formatRelativeTime(item.updatedAt)}
            {item.milestone ? ` · milestone: ${item.milestone}` : ""}
          </Text>

          <HStack gap={6} wrap align="center">
            <Badge color={item.state === "open" ? "success" : "muted"}>
              {item.state === "open" ? "Open" : "Closed"}
            </Badge>
            {item.draft ? <Badge color="warning">Draft</Badge> : null}
            {linkedTask ? (
              <Badge color={linkedTask.completed ? "muted" : isToday ? "accent" : "info"}>
                {linkedTask.completed
                  ? "Fern Task: Completed"
                  : isToday
                    ? "Fern Task: Today"
                    : "Synced to Fern"}
              </Badge>
            ) : null}

            {item.kind === "pr" ? (
              prDetail ? (
                <Badge color={ciBadgeColor(prDetail.ci.overall)}>
                  {ciBadgeLabel(prDetail)}
                </Badge>
              ) : (
                <Badge color="muted">
                  {isLoadingDetail ? "CI: Loading..." : "CI: Click Refresh"}
                </Badge>
              )
            ) : null}

            {item.labels.map((lbl) => (
              <Badge
                key={`lbl-${item.key}-${lbl.name}`}
                color={normalizeHexColor(lbl.color) ?? "muted"}
              >
                {lbl.name}
              </Badge>
            ))}
          </HStack>

          <HStack gap={8} wrap align="center">
            <Button
              label={isToday ? "In Today" : "To Today"}
              variant={isToday ? "secondary" : "primary"}
              size="sm"
              icon="calendar"
              onClick={() => {
                deps.syncEngine.scheduleItemForToday(item, source);
              }}
            />
            {linkedTask ? (
              <Button
                label="Open Task"
                variant="secondary"
                size="sm"
                icon="list_checks"
                onClick={() => fern.ui.openTask(linkedTask.id)}
              />
            ) : (
              <Button
                label="Create Task"
                variant="secondary"
                size="sm"
                icon="plus"
                onClick={() => {
                  const created = deps.syncEngine.ensureTaskForItem(item, source);
                  fern.ui.toast(`Linked ${item.repo}#${item.number} to Fern task`, "success");
                  fern.ui.openTask(created.id);
                }}
              />
            )}
            <Button
              label={item.commentsCount > 0 ? `Comment (${item.commentsCount})` : "Comment"}
              variant="secondary"
              size="sm"
              icon="pencil"
              onClick={() =>
                openQuickCommentModal(item, {
                  client: deps.client,
                  syncEngine: deps.syncEngine,
                })
              }
            />
            {item.kind === "issue" ? (
              <Button
                label={item.state === "open" ? "Close Issue" : "Reopen Issue"}
                variant="ghost"
                size="sm"
                icon={item.state === "open" ? "circle_check" : "refresh_cw"}
                loading={actionBusy === item.key}
                onClick={() => handleToggleIssueState(item)}
              />
            ) : (
              <Button
                label="Refresh CI"
                variant="ghost"
                size="sm"
                icon="refresh_cw"
                loading={isLoadingPr}
                onClick={() => loadPrDetails(item, true, false)}
              />
            )}
            {notificationContext ? (
              <Button
                label="Mark Read"
                variant="secondary"
                size="sm"
                icon="check"
                loading={actionBusy === notificationContext.key}
                onClick={() => handleMarkNotificationRead(notificationContext)}
              />
            ) : null}
            <Button
              label="GitHub"
              variant="ghost"
              size="sm"
              icon="link"
              onClick={() => {
                safeOpenExternal(fern, item.htmlUrl, { githubOnly: true });
              }}
            />
            <Button
              label="Copy URL"
              variant="ghost"
              size="sm"
              icon="copy"
              onClick={() => {
                fern.system.clipboardWrite(item.htmlUrl);
                fern.ui.toast("Copied GitHub URL", "info");
              }}
            />
          </HStack>

          {item.kind === "pr" && prDetail ? (
            <Section
              title="Pull Request & CI Checks"
              subtitle={
                prDetail.headRef && prDetail.baseRef
                  ? `${prDetail.headRef} -> ${prDetail.baseRef} · +${prDetail.additions} / -${prDetail.deletions} (${prDetail.changedFiles} files)`
                  : `+${prDetail.additions} / -${prDetail.deletions} (${prDetail.changedFiles} files)`
              }
            >
              {prDetail.mergeableState ? (
                <KeyValue
                  label="Merge status"
                  value={prDetail.merged ? "merged" : prDetail.mergeableState}
                />
              ) : null}
              {prDetail.ci.warning ? (
                <Text color="warning" size="xs">
                  {prDetail.ci.warning}
                </Text>
              ) : null}
              {prDetail.ci.checks.length > 0 ? (
                <>
                  {prDetail.ci.checks.slice(0, 8).map((chk) => (
                    <HStack
                      key={`ci-${item.key}-${chk.source}-${chk.name}`}
                      align="center"
                      gap={6}
                    >
                      <Text size="xs">{chk.name}</Text>
                      <Spacer />
                      <Badge color={ciBadgeColor(chk.state)}>{chk.detail}</Badge>
                      {chk.url && isSafeHttpUrl(chk.url) ? (
                        <IconButton
                          icon="link"
                          tooltip={`Open ${chk.name} on GitHub`}
                          onClick={() => {
                            safeOpenExternal(fern, chk.url, { githubOnly: false });
                          }}
                        />
                      ) : null}
                    </HStack>
                  ))}
                  {prDetail.ci.checks.length > 8 ? (
                    <Text muted size="xs">
                      +{prDetail.ci.checks.length - 8} more checks on GitHub
                    </Text>
                  ) : null}
                </>
              ) : (
                <Text muted size="xs">
                  No CI check runs or commit statuses reported for commit{" "}
                  {prDetail.headSha ? prDetail.headSha.slice(0, 7) : "HEAD"}.
                </Text>
              )}
            </Section>
          ) : null}

          {checklistItems.length > 0 ? (
            <Progress
              value={checklistItems.length > 0 ? checklistDone / checklistItems.length : 0}
              label={`Markdown Checklist (${checklistDone}/${checklistItems.length})${
                settings.syncChecklist && linkedTask ? " · synced to task" : ""
              }`}
              color="accent"
            />
          ) : null}

          <Divider />

          <Section title="Description">
            <Markdown
              content={
                item.body.trim()
                  ? truncateText(
                      item.body,
                      MAX_MARKDOWN_PREVIEW_CHARS,
                      "\n\n…\n\n_(Description truncated — click **GitHub** to read the full text)_",
                    )
                  : "_No description provided._"
              }
            />
          </Section>
        </Card>
      );
    }

    function renderNotificationDetail(notif: GitHubNotificationItem) {
      const previewTarget = getNotificationPreviewTarget(notif);
      if (previewTarget) {
        const { previewKey } = previewTarget;
        const fromIssues = cache.issues.find((i) => i.key === previewKey);
        if (fromIssues) {
          return renderWorkItemDetail(fromIssues, "assigned_issue", notif);
        }
        const fromReviews = cache.reviews.find((i) => i.key === previewKey);
        if (fromReviews) {
          return renderWorkItemDetail(fromReviews, "review_request", notif);
        }
        const fromMyPrs = cache.myPrs.find((i) => i.key === previewKey);
        if (fromMyPrs) {
          return renderWorkItemDetail(fromMyPrs, "my_pr", notif);
        }
        const fromPreview = cache.subjectPreviews[previewKey];
        if (fromPreview) {
          return renderWorkItemDetail(fromPreview, "manual", notif);
        }
      }

      const isLoadingPreview =
        loadingDetailKey === notif.key ||
        (previewTarget !== null && inFlightNotifPreviewRef.current.has(previewTarget.previewKey));

      return (
        <Card padding={14}>
          <Heading level={3}>{notif.subjectTitle}</Heading>
          <HStack justify="between" align="center" gap={8} wrap>
            <Text muted size="xs">
              {notif.repo} · {notif.subjectType} · updated {formatRelativeTime(notif.updatedAt)}
            </Text>
            <Badge color="info">{formatNotificationReason(notif.reason)}</Badge>
          </HStack>

          <HStack gap={8} wrap>
            <Button
              label="Mark Read"
              variant="primary"
              size="sm"
              icon="check"
              loading={actionBusy === notif.key}
              onClick={() => handleMarkNotificationRead(notif)}
            />
            {previewTarget ? (
              <Button
                label="Load Details"
                variant="secondary"
                size="sm"
                icon="eye"
                loading={isLoadingPreview}
                onClick={() => loadNotificationPreview(notif, false)}
              />
            ) : null}
            <Button
              label="Open on GitHub"
              variant="secondary"
              size="sm"
              icon="link"
              onClick={() => {
                safeOpenExternal(fern, notif.htmlUrl, { githubOnly: true });
              }}
            />
            <Button
              label="Copy URL"
              variant="ghost"
              size="sm"
              icon="copy"
              onClick={() => {
                fern.system.clipboardWrite(notif.htmlUrl);
                fern.ui.toast("Copied GitHub URL", "info");
              }}
            />
          </HStack>
        </Card>
      );
    }

    const rateBadgeText = cache.rateLimit
      ? `API ${cache.rateLimit.remaining}/${cache.rateLimit.limit}`
      : cache.lastSyncNotModified
        ? "304 cached"
        : null;
    const searchLimited =
      cache.searchRateLimit !== null &&
      cache.searchRateLimit.remaining === 0 &&
      cache.searchRateLimit.resetAtSec * 1000 > Date.now();

    const syncedTaskCount = deps.syncEngine.countActiveLinkedTasks();

    return (
      <VStack gap={12} padding={16}>
        {/* Header Bar */}
        <HStack justify="between" align="center" gap={8} wrap>
          <HStack gap={8} align="center" wrap>
            <Svg content={GITHUB_MARK_SVG} width={20} height={20} />
            <Heading level={2}>GitHub Workspace</Heading>
            {cache.viewer ? <Badge color="accent">@{cache.viewer.login}</Badge> : null}
            {rateBadgeText ? (
              <Badge
                color={
                  cache.rateLimit && cache.rateLimit.remaining < 100
                    ? "warning"
                    : cache.lastSyncNotModified
                      ? "success"
                      : "muted"
                }
              >
                {rateBadgeText}
              </Badge>
            ) : null}
            {searchLimited ? <Badge color="warning">Search limited</Badge> : null}
          </HStack>

          <HStack gap={6} align="center">
            {authenticated ? (
              <Button
                label="Sync"
                variant="primary"
                size="sm"
                icon="refresh_cw"
                loading={syncing || deps.syncEngine.isSyncing()}
                onClick={() => handleSyncNow()}
              />
            ) : null}
            {settings.authMode === "oauth" ? (
              authenticated ? (
                <Button
                  label="Sign Out"
                  variant="ghost"
                  size="sm"
                  onClick={() => handleOAuthLogout()}
                />
              ) : (
                <Button
                  label="Sign in with GitHub"
                  variant="primary"
                  size="sm"
                  icon="link"
                  loading={oauthBusy}
                  onClick={() => handleOAuthLogin()}
                />
              )
            ) : null}
            <IconButton
              icon="settings"
              tooltip="GitHub Workspace Settings"
              onClick={() => fern.ui.openSettings()}
            />
          </HStack>
        </HStack>

        {/* Unauthenticated Onboarding */}
        {!authenticated ? (
          <Card
            title="Connect Your GitHub Account"
            subtitle="Two-way task sync, PR reviews, CI checks, and notifications"
          >
            <Text size="sm">
              Option 1 (Recommended): Open Plugin Settings and paste a Fine-Grained Personal
              Access Token (stored encrypted in Fern SecretsVault; never readable from JS).
            </Text>
            <Text muted size="xs">
              Option 2 (OAuth 2.0): Switch Authentication Mode to OAuth 2.0, enter your GitHub
              OAuth Client ID (callback URL: {GITHUB_OAUTH_REDIRECT_URI}), then click Sign in
              with GitHub.
            </Text>
            <HStack gap={8} wrap>
              <Button
                label="Open Plugin Settings"
                variant="primary"
                size="sm"
                icon="settings"
                onClick={() => fern.ui.openSettings()}
              />
              {settings.authMode === "oauth" && settings.oauthClientId ? (
                <Button
                  label="Sign in with OAuth 2.0"
                  variant="secondary"
                  size="sm"
                  icon="link"
                  loading={oauthBusy}
                  onClick={() => handleOAuthLogin()}
                />
              ) : null}
            </HStack>
          </Card>
        ) : null}

        {/* Error Banner */}
        {cache.lastError ? (
          <Card padding={10}>
            <HStack align="center" gap={6} wrap>
              <Text color="error" size="xs">
                Sync error: {cache.lastError}
              </Text>
              <Spacer />
              <Button
                label="Retry"
                variant="secondary"
                size="sm"
                onClick={() => handleSyncNow()}
              />
              <IconButton
                icon="x"
                tooltip="Dismiss error"
                onClick={() => {
                  deps.store.update((c) => {
                    c.lastError = null;
                  });
                }}
              />
            </HStack>
          </Card>
        ) : null}

        {/* Workspace Controls & Tabs */}
        {authenticated ? (
          <>
            <HStack justify="between" align="center" wrap gap={6}>
              <Text muted size="xs">
                Last sync: {formatRelativeTime(cache.lastSyncAt)}
                {cache.lastSyncNotModified ? " (304 Not Modified)" : ""} · Linked tasks:{" "}
                {syncedTaskCount}
                {settings.syncEnabled ? ` · Auto every ${settings.syncIntervalMin}m` : ""}
              </Text>
              {settings.reposFilter.length > 0 ? (
                <Badge color="info">Filter: {settings.reposFilter.length} repo(s)</Badge>
              ) : null}
            </HStack>

            <SegmentedTabs
              key="gh-workspace-tabs"
              value={activeTab}
              options={[
                { label: `Assigned Issues (${visibleIssues.length})`, value: "issues" },
                { label: `Review Requests (${visibleReviews.length})`, value: "reviews" },
                { label: `My PRs (${visibleMyPrs.length})`, value: "prs" },
                { label: `Notifications (${visibleNotifications.length})`, value: "notifications" },
              ]}
              onChange={(val) => {
                setActiveTab(val as WorkspaceTab);
                setSelectedKey(null);
              }}
            />

            <HStack gap={8} align="center">
              <Input
                key="gh-workspace-search"
                value={searchQuery}
                revision={searchRev}
                placeholder="Filter by title, repo, #number, label..."
                onChange={(val) => setSearchQuery(val)}
              />
              <Select
                key="gh-workspace-repo-select"
                value={effectiveRepoFilter}
                options={repoOptions}
                onChange={(val) => setRepoFilter(val)}
              />
              {searchQuery || effectiveRepoFilter !== ALL_REPOS_VALUE ? (
                <IconButton
                  icon="x"
                  tooltip="Clear filters"
                  onClick={() => {
                    setSearchQuery("");
                    setSearchRev((r) => r + 1);
                    setRepoFilter(ALL_REPOS_VALUE);
                  }}
                />
              ) : null}
              {activeTab === "notifications" && visibleNotifications.length > 0 ? (
                <Button
                  label="Mark All Read"
                  variant="ghost"
                  size="sm"
                  icon="check"
                  loading={actionBusy === "mark_all"}
                  onClick={() => handleMarkAllRead()}
                />
              ) : null}
            </HStack>

            {/* Active Tab List */}
            {activeTab === "notifications" ? (
              visibleNotifications.length === 0 ? (
                <EmptyState
                  icon="bell"
                  title="No unread notifications"
                  subtitle={
                    cache.lastSyncAt
                      ? "You're all caught up on GitHub notifications."
                      : "Click Sync to fetch your GitHub workspace."
                  }
                  actionLabel="Sync Now"
                  onAction={() => handleSyncNow()}
                />
              ) : (
                <Scroll key="gh-notifications-scroll" maxHeight={260}>
                  {visibleNotifications.map((notif) => (
                    <ListItem
                      key={notif.key}
                      title={notif.subjectTitle}
                      subtitle={`${notif.repo} · ${notif.subjectType} · ${formatRelativeTime(notif.updatedAt)}`}
                      badge={formatNotificationReason(notif.reason)}
                      trailing={notif.subjectNumber ? `#${notif.subjectNumber}` : undefined}
                      selected={selectedNotification?.key === notif.key}
                      onClick={() => {
                        setSelectedKey(notif.key);
                        void loadNotificationPreview(notif);
                      }}
                    />
                  ))}
                </Scroll>
              )
            ) : activeWorkItems.length === 0 ? (
              <EmptyState
                icon={activeTab === "issues" ? "inbox" : "code"}
                title={
                  activeTab === "issues"
                    ? "No assigned issues"
                    : activeTab === "reviews"
                      ? "No pending review requests"
                      : "No open pull requests"
                }
                subtitle={
                  q || effectiveRepoFilter !== ALL_REPOS_VALUE
                    ? "Try clearing your search or repository filter."
                    : "Click Sync Now to check GitHub for updates."
                }
                actionLabel={
                  q || effectiveRepoFilter !== ALL_REPOS_VALUE ? "Clear Filters" : "Sync Now"
                }
                onAction={() => {
                  if (q || effectiveRepoFilter !== ALL_REPOS_VALUE) {
                    setSearchQuery("");
                    setSearchRev((r) => r + 1);
                    setRepoFilter(ALL_REPOS_VALUE);
                  } else {
                    return handleSyncNow();
                  }
                  return undefined;
                }}
              />
            ) : (
              <Scroll key={`gh-list-scroll-${activeTab}`} maxHeight={260}>
                {activeWorkItems.map((item) => {
                  const linked = deps.syncEngine.getLinkedTask(item.key);
                  const prDet = item.kind === "pr" ? cache.prDetails[item.key] : undefined;
                  const labelHint =
                    item.labels.length > 0
                      ? ` · ${item.labels
                          .slice(0, 2)
                          .map((l) => l.name)
                          .join(", ")}`
                      : "";
                  return (
                    <ListItem
                      key={item.key}
                      title={item.title}
                      subtitle={`${item.repo} · @${item.author} · ${formatRelativeTime(item.updatedAt)}${labelHint}`}
                      badge={itemBadge(item, linked, prDet, today)}
                      trailing={
                        item.commentsCount > 0
                          ? `#${item.number} · ${item.commentsCount}`
                          : `#${item.number}`
                      }
                      selected={selectedWorkItem?.key === item.key}
                      onClick={() => {
                        setSelectedKey(item.key);
                      }}
                    />
                  );
                })}
              </Scroll>
            )}

            {/* Detail Pane */}
            {activeTab === "notifications" && selectedNotification
              ? renderNotificationDetail(selectedNotification)
              : null}
            {activeTab !== "notifications" && selectedWorkItem
              ? renderWorkItemDetail(selectedWorkItem, tabSource(activeTab))
              : null}
          </>
        ) : null}
      </VStack>
    );
  });
}
