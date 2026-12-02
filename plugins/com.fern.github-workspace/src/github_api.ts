import type { HttpResponse, OAuthTokenSummary } from "fern";
import { truncateText } from "./markdown.ts";
import {
  OAUTH_ACCESS_TOKEN_KEY,
  OAUTH_CLIENT_SECRET_KEY,
  OAUTH_REFRESH_TOKEN_KEY,
  canRefreshOAuthToken,
  hasAuthCredentials,
  resolveAuthHeaderValue,
} from "./settings.ts";
import type { WorkspaceStore } from "./storage.ts";
import type {
  CiCheckEntry,
  CiOverallState,
  CiSummary,
  FernHost,
  GitHubComment,
  GitHubItemKind,
  GitHubLabel,
  GitHubNotificationItem,
  GitHubViewer,
  GitHubWorkItem,
  PluginSettings,
  PullRequestDetails,
  RateLimitInfo,
} from "./types.ts";

const API_BASE = "https://api.github.com";
const GITHUB_API_VERSION = "2022-11-28";
const GITHUB_OAUTH_AUTHORIZE_URL = "https://github.com/login/oauth/authorize";
const GITHUB_OAUTH_TOKEN_URL = "https://github.com/login/oauth/access_token";
const GITHUB_OAUTH_SCOPES = ["repo", "notifications", "read:user"];
const MAX_STORED_BODY_CHARS = 24_000;
const MAX_ISSUES_PAGES = 3;
const MAX_SEARCH_PAGES = 2;
const MAX_NOTIFICATIONS_PAGES = 2;
const MAX_CHECK_RUNS_PAGES = 2;
const MAX_SEARCH_REPO_QUALIFIERS = 10;

/**
 * Parses an RFC 8288 GitHub `Link` header and retains only links targeting `https://api.github.com/`.
 */
export function parseLinkHeader(header: string | undefined): Record<string, string> {
  const links: Record<string, string> = {};
  if (!header) {
    return links;
  }
  const re = /<([^>]+)>\s*;\s*rel="([^"]+)"/g;
  let match: RegExpExecArray | null;
  while ((match = re.exec(header)) !== null) {
    const url = match[1].trim();
    const rel = match[2].trim().toLowerCase();
    if (rel && url.startsWith(`${API_BASE}/`)) {
      links[rel] = url;
    }
  }
  return links;
}

export class GitHubApiError extends Error {
  readonly status: number;
  readonly isRateLimit: boolean;
  readonly isAuthError: boolean;

  constructor(message: string, status: number, isRateLimit = false) {
    super(message);
    this.name = "GitHubApiError";
    this.status = status;
    this.isRateLimit = isRateLimit;
    this.isAuthError = status === 401;
  }
}

export interface ConditionalResult<T> {
  notModified: boolean;
  data: T | null;
  status: number;
  headers: Record<string, string>;
}

interface RawGitHubUser {
  login?: string;
  name?: string | null;
  html_url?: string;
}

interface RawGitHubLabel {
  name?: string;
  color?: string;
}

interface RawGitHubIssue {
  number?: number;
  title?: string;
  body?: string | null;
  state?: string;
  draft?: boolean;
  html_url?: string;
  repository_url?: string;
  repository?: {
    full_name?: string;
  };
  pull_request?: Record<string, unknown>;
  user?: { login?: string } | null;
  assignees?: Array<{ login?: string }>;
  labels?: Array<RawGitHubLabel | string>;
  comments?: number;
  milestone?: { title?: string } | null;
  created_at?: string;
  updated_at?: string;
}

interface RawGitHubSearchResponse {
  total_count?: number;
  items?: RawGitHubIssue[];
}

interface RawGitHubNotification {
  id?: string;
  reason?: string;
  unread?: boolean;
  updated_at?: string;
  repository?: {
    full_name?: string;
    html_url?: string;
  };
  subject?: {
    title?: string;
    url?: string | null;
    type?: string;
  };
}

interface RawGitHubPullRequest {
  head?: { sha?: string; ref?: string };
  base?: { ref?: string };
  draft?: boolean;
  merged?: boolean;
  mergeable_state?: string | null;
  additions?: number;
  deletions?: number;
  changed_files?: number;
  review_comments?: number;
}

interface RawCheckRun {
  id?: number;
  name?: string;
  status?: string;
  conclusion?: string | null;
  html_url?: string | null;
}

interface RawCheckRunsResponse {
  check_runs?: RawCheckRun[];
}

interface RawCommitStatusItem {
  context?: string;
  state?: string;
  description?: string | null;
  target_url?: string | null;
}

interface RawCombinedStatusResponse {
  state?: string;
  statuses?: RawCommitStatusItem[];
}

interface RawGitHubComment {
  id?: number;
  user?: { login?: string } | null;
  body?: string | null;
  created_at?: string;
  updated_at?: string;
  html_url?: string;
}

export function makeWorkItemKey(kind: GitHubItemKind, repo: string, number: number): string {
  return `${kind}:${repo.toLowerCase()}#${number}`;
}

export function splitRepoFullName(repo: string): { owner: string; repoName: string } {
  const clean = repo.trim().replace(/^\/+|\/+$/g, "");
  const slash = clean.indexOf("/");
  if (slash <= 0 || slash === clean.length - 1) {
    return { owner: clean, repoName: "" };
  }
  return {
    owner: clean.slice(0, slash),
    repoName: clean.slice(slash + 1),
  };
}

export function extractRepoFullName(raw: RawGitHubIssue): string {
  if (raw.repository?.full_name) {
    return raw.repository.full_name;
  }
  if (raw.repository_url) {
    const match = /\/repos\/([^/]+\/[^/?#]+)/i.exec(raw.repository_url);
    if (match) {
      return match[1];
    }
  }
  if (raw.html_url) {
    const match = /https?:\/\/github\.com\/([^/]+\/[^/?#]+)\/(?:issues|pull)\//i.exec(raw.html_url);
    if (match) {
      return match[1];
    }
  }
  return "unknown/repo";
}

export function parseNotificationSubjectTarget(
  subjectApiUrl: string | null | undefined,
  repoHtmlUrl: string,
  subjectType: string,
): { htmlUrl: string; subjectNumber: number | null } {
  const fallbackUrl =
    repoHtmlUrl && /^https?:\/\//i.test(repoHtmlUrl) ? repoHtmlUrl : "https://github.com/notifications";
  if (!subjectApiUrl) {
    return { htmlUrl: fallbackUrl, subjectNumber: null };
  }

  const issueMatch = /\/repos\/([^/]+\/[^/]+)\/issues\/(\d+)(?:$|\?)/i.exec(subjectApiUrl);
  if (issueMatch) {
    const num = Number(issueMatch[2]);
    return {
      htmlUrl: `https://github.com/${issueMatch[1]}/issues/${num}`,
      subjectNumber: Number.isFinite(num) ? num : null,
    };
  }

  const prMatch = /\/repos\/([^/]+\/[^/]+)\/pulls\/(\d+)(?:$|\?)/i.exec(subjectApiUrl);
  if (prMatch) {
    const num = Number(prMatch[2]);
    return {
      htmlUrl: `https://github.com/${prMatch[1]}/pull/${num}`,
      subjectNumber: Number.isFinite(num) ? num : null,
    };
  }

  const commitMatch = /\/repos\/([^/]+\/[^/]+)\/commits\/([0-9a-fA-F]+)(?:$|\?)/i.exec(subjectApiUrl);
  if (commitMatch) {
    return {
      htmlUrl: `https://github.com/${commitMatch[1]}/commit/${commitMatch[2]}`,
      subjectNumber: null,
    };
  }

  const discussionMatch = /\/repos\/([^/]+\/[^/]+)\/discussions\/(\d+)(?:$|\?)/i.exec(subjectApiUrl);
  if (discussionMatch) {
    const num = Number(discussionMatch[2]);
    return {
      htmlUrl: `https://github.com/${discussionMatch[1]}/discussions/${num}`,
      subjectNumber: Number.isFinite(num) ? num : null,
    };
  }

  if (subjectType.toLowerCase() === "release") {
    const relMatch = /\/repos\/([^/]+\/[^/]+)\/releases\//i.exec(subjectApiUrl);
    if (relMatch) {
      return {
        htmlUrl: `https://github.com/${relMatch[1]}/releases`,
        subjectNumber: null,
      };
    }
  }

  if (subjectType.toLowerCase() === "checksuite") {
    const csMatch = /\/repos\/([^/]+\/[^/]+)\//i.exec(subjectApiUrl);
    if (csMatch) {
      return {
        htmlUrl: `https://github.com/${csMatch[1]}/actions`,
        subjectNumber: null,
      };
    }
  }

  return { htmlUrl: fallbackUrl, subjectNumber: null };
}

export function normalizeGitHubWorkItem(
  raw: RawGitHubIssue,
  kindOverride?: GitHubItemKind,
): GitHubWorkItem | null {
  const num = typeof raw.number === "number" ? raw.number : Number(raw.number);
  if (!Number.isFinite(num) || num <= 0) {
    return null;
  }
  const kind: GitHubItemKind = kindOverride ?? (raw.pull_request ? "pr" : "issue");
  const repo = extractRepoFullName(raw);
  const { owner, repoName } = splitRepoFullName(repo);
  const labels: GitHubLabel[] = [];
  if (Array.isArray(raw.labels)) {
    for (const lbl of raw.labels) {
      if (typeof lbl === "string") {
        if (lbl.trim()) labels.push({ name: lbl.trim(), color: "" });
      } else if (lbl && typeof lbl.name === "string" && lbl.name.trim()) {
        labels.push({
          name: lbl.name.trim(),
          color: typeof lbl.color === "string" ? lbl.color.trim() : "",
        });
      }
    }
  }

  const assignees: string[] = Array.isArray(raw.assignees)
    ? raw.assignees
        .map((a) => (typeof a?.login === "string" ? a.login : ""))
        .filter((s) => s.length > 0)
    : [];

  const state = raw.state === "closed" ? "closed" : "open";
  const htmlUrl =
    typeof raw.html_url === "string" && /^https?:\/\//i.test(raw.html_url)
      ? raw.html_url
      : `https://github.com/${repo}/${kind === "pr" ? "pull" : "issues"}/${num}`;

  return {
    key: makeWorkItemKey(kind, repo, num),
    kind,
    repo,
    owner,
    repoName,
    number: num,
    title: typeof raw.title === "string" && raw.title.trim() ? raw.title.trim() : `#${num}`,
    body: typeof raw.body === "string" ? truncateText(raw.body, MAX_STORED_BODY_CHARS) : "",
    state,
    draft: Boolean(raw.draft),
    htmlUrl,
    author: typeof raw.user?.login === "string" ? raw.user.login : "unknown",
    assignees,
    labels,
    commentsCount: typeof raw.comments === "number" ? raw.comments : 0,
    milestone: typeof raw.milestone?.title === "string" ? raw.milestone.title : null,
    createdAt: typeof raw.created_at === "string" ? raw.created_at : "",
    updatedAt: typeof raw.updated_at === "string" ? raw.updated_at : "",
  };
}

export function normalizeGitHubNotification(raw: RawGitHubNotification): GitHubNotificationItem | null {
  const threadId = typeof raw.id === "string" ? raw.id.trim() : "";
  if (!threadId) {
    return null;
  }
  const repo = raw.repository?.full_name?.trim() || "unknown/repo";
  const { owner, repoName } = splitRepoFullName(repo);
  const subjectType = raw.subject?.type?.trim() || "Notification";
  const subjectTitle = raw.subject?.title?.trim() || "(Untitled notification)";
  const subjectApiUrl =
    typeof raw.subject?.url === "string" && raw.subject.url.trim().length > 0
      ? raw.subject.url.trim()
      : null;
  const repoHtmlUrl = raw.repository?.html_url?.trim() || `https://github.com/${repo}`;
  const { htmlUrl, subjectNumber } = parseNotificationSubjectTarget(
    subjectApiUrl,
    repoHtmlUrl,
    subjectType,
  );

  return {
    key: `notif:${threadId}`,
    threadId,
    repo,
    owner,
    repoName,
    reason: raw.reason?.trim() || "subscribed",
    unread: raw.unread !== false,
    updatedAt: raw.updated_at?.trim() || "",
    subjectType,
    subjectTitle,
    subjectApiUrl,
    subjectNumber,
    htmlUrl,
  };
}

export interface ParsedRateLimit {
  resource: string;
  info: RateLimitInfo;
}

export function parseRateLimitHeaders(
  headers: Record<string, string>,
  nowMs = Date.now(),
): RateLimitInfo | null {
  return parseRateLimitWithResource(headers, nowMs)?.info ?? null;
}

export function parseRateLimitWithResource(
  headers: Record<string, string>,
  nowMs = Date.now(),
): ParsedRateLimit | null {
  const limitRaw = headers["x-ratelimit-limit"];
  const remainingRaw = headers["x-ratelimit-remaining"];
  const resetRaw = headers["x-ratelimit-reset"];
  if (!limitRaw || !remainingRaw || !resetRaw) {
    return null;
  }
  const limit = Number(limitRaw);
  const remaining = Number(remainingRaw);
  const resetAtSec = Number(resetRaw);
  if (!Number.isFinite(limit) || !Number.isFinite(remaining) || !Number.isFinite(resetAtSec)) {
    return null;
  }
  const rawResource = (headers["x-ratelimit-resource"] ?? "").trim().toLowerCase();
  const resource = rawResource || "core";
  return {
    resource,
    info: {
      limit,
      remaining,
      resetAtSec,
      updatedAt: nowMs,
    },
  };
}

export function aggregateCiSummary(
  checkRuns: readonly RawCheckRun[],
  commitStatuses: readonly RawCommitStatusItem[],
  warning: string | null = null,
): CiSummary {
  // Deduplicate check runs by name keeping the highest ID (latest re-run).
  const latestByName = new Map<string, RawCheckRun>();
  for (const run of checkRuns) {
    const name = run.name?.trim();
    if (!name) continue;
    const prev = latestByName.get(name);
    if (!prev || (run.id ?? 0) >= (prev.id ?? 0)) {
      latestByName.set(name, run);
    }
  }

  const checks: CiCheckEntry[] = [];

  for (const run of latestByName.values()) {
    const name = run.name?.trim() || "check";
    const status = (run.status ?? "").toLowerCase();
    const conclusion = (run.conclusion ?? "").toLowerCase();
    let state: CiCheckEntry["state"];
    let detail: string;

    if (status !== "completed") {
      state = "pending";
      detail = status || "queued";
    } else if (conclusion === "success") {
      state = "passing";
      detail = "success";
    } else if (
      conclusion === "failure" ||
      conclusion === "timed_out" ||
      conclusion === "action_required" ||
      conclusion === "cancelled" ||
      conclusion === "startup_failure"
    ) {
      state = "failing";
      detail = conclusion;
    } else {
      state = "neutral";
      detail = conclusion || "neutral";
    }

    checks.push({
      name,
      source: "check_run",
      state,
      detail,
      url: typeof run.html_url === "string" ? run.html_url : null,
    });
  }

  // Add legacy commit statuses if not already represented by an identically named check run.
  const seenNames = new Set(checks.map((c) => c.name.toLowerCase()));
  for (const st of commitStatuses) {
    const context = st.context?.trim();
    if (!context || seenNames.has(context.toLowerCase())) {
      continue;
    }
    const rawState = (st.state ?? "").toLowerCase();
    let state: CiCheckEntry["state"];
    if (rawState === "success") {
      state = "passing";
    } else if (rawState === "pending") {
      state = "pending";
    } else if (rawState === "failure" || rawState === "error") {
      state = "failing";
    } else {
      state = "neutral";
    }
    checks.push({
      name: context,
      source: "commit_status",
      state,
      detail: st.description?.trim() || rawState || "status",
      url: typeof st.target_url === "string" ? st.target_url : null,
    });
  }

  let passed = 0;
  let failed = 0;
  let pending = 0;
  let neutral = 0;

  for (const c of checks) {
    if (c.state === "passing") passed += 1;
    else if (c.state === "failing") failed += 1;
    else if (c.state === "pending") pending += 1;
    else neutral += 1;
  }

  let overall: CiOverallState;
  if (failed > 0) overall = "failing";
  else if (pending > 0) overall = "pending";
  else if (passed > 0) overall = "passing";
  else if (neutral > 0) overall = "neutral";
  else overall = "none";

  // Sort failures first, then pending, then passing, then neutral.
  const order: Record<CiCheckEntry["state"], number> = {
    failing: 0,
    pending: 1,
    passing: 2,
    neutral: 3,
  };
  checks.sort((a, b) => order[a.state] - order[b.state] || a.name.localeCompare(b.name));

  return {
    overall,
    passed,
    failed,
    pending,
    neutral,
    total: checks.length,
    checks,
    warning,
  };
}

function encodeRepoPath(owner: string, repoName: string): string {
  return `${encodeURIComponent(owner)}/${encodeURIComponent(repoName)}`;
}

function parseErrorMessage(resp: HttpResponse): string {
  try {
    const parsed = resp.json<{ message?: string; errors?: Array<{ message?: string }> }>();
    if (parsed && typeof parsed.message === "string" && parsed.message.trim()) {
      const extra =
        Array.isArray(parsed.errors) && parsed.errors[0]?.message
          ? ` (${parsed.errors[0].message})`
          : "";
      return `${parsed.message.trim()}${extra}`;
    }
  } catch {
    // Non-JSON error body
  }
  const text = resp.text().trim();
  if (text) {
    return text.slice(0, 180);
  }
  return `GitHub API returned HTTP ${resp.status}`;
}

export class GitHubClient {
  private readonly host: Pick<FernHost, "http" | "oauth" | "settings">;
  private readonly store: WorkspaceStore;

  constructor(
    host: Pick<FernHost, "http" | "oauth" | "settings">,
    store: WorkspaceStore,
  ) {
    this.host = host;
    this.store = store;
  }

  private async requestJson<T>(
    settings: PluginSettings,
    url: string,
    options: {
      method?: string;
      body?: unknown;
      etagKey?: string;
      allowRetryRefresh?: boolean;
    } = {},
  ): Promise<ConditionalResult<T>> {
    if (!hasAuthCredentials(this.host, settings)) {
      throw new GitHubApiError(
        settings.authMode === "oauth"
          ? "Not signed in with GitHub OAuth 2.0."
          : "GitHub Personal Access Token (PAT) is not configured in plugin settings.",
        401,
      );
    }

    const method = (options.method ?? "GET").toUpperCase();
    const headers: Record<string, string> = {
      Accept: "application/vnd.github+json",
      "X-GitHub-Api-Version": GITHUB_API_VERSION,
      Authorization: resolveAuthHeaderValue(settings),
    };

    if (options.body !== undefined) {
      headers["Content-Type"] = "application/json";
    }

    if (method === "GET" && options.etagKey) {
      const cachedEtag = this.store.getState().etags[options.etagKey];
      if (cachedEtag) {
        headers["If-None-Match"] = cachedEtag;
      }
    }

    const resp = await this.host.http.fetch(url, {
      method,
      headers,
      body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
      timeoutMs: 15_000,
    });

    const parsedRate = parseRateLimitWithResource(resp.headers);
    if (parsedRate) {
      this.store.update((cache) => {
        if (parsedRate.resource === "search") {
          cache.searchRateLimit = parsedRate.info;
        } else if (parsedRate.resource === "core") {
          cache.rateLimit = parsedRate.info;
        }
      });
    }

    if (resp.status === 304) {
      return {
        notModified: true,
        data: null,
        status: 304,
        headers: resp.headers,
      };
    }

    // Attempt automatic one-shot OAuth refresh on HTTP 401 when refresh token is available.
    if (
      resp.status === 401 &&
      options.allowRetryRefresh !== false &&
      canRefreshOAuthToken(this.host, settings)
    ) {
      try {
        await this.refreshOAuthToken(settings);
        return this.requestJson<T>(settings, url, {
          ...options,
          allowRetryRefresh: false,
        });
      } catch (err) {
        if ((err as { transient?: boolean } | null | undefined)?.transient === false) {
          this.host.oauth.clearTokens([OAUTH_ACCESS_TOKEN_KEY, OAUTH_REFRESH_TOKEN_KEY]);
        }
        // Fall through and surface original 401 error
      }
    }

    if (!resp.ok) {
      const msg = parseErrorMessage(resp);
      const retryAfterRaw = resp.headers["retry-after"];
      const retryAfterSec = retryAfterRaw ? Number(retryAfterRaw) : NaN;
      const isRateLimit =
        resp.status === 429 ||
        (resp.status === 403 &&
          (resp.headers["x-ratelimit-remaining"] === "0" ||
            msg.toLowerCase().includes("rate limit") ||
            Number.isFinite(retryAfterSec)));
      if (isRateLimit) {
        const waitSec =
          Number.isFinite(retryAfterSec) && retryAfterSec > 0
            ? Math.min(3600, retryAfterSec)
            : 60;
        const blockedUntil =
          parsedRate && parsedRate.info.remaining === 0 && parsedRate.info.resetAtSec > 0
            ? parsedRate.info.resetAtSec * 1000
            : Date.now() + waitSec * 1000;
        this.store.update((cache) => {
          cache.rateLimitBlockedUntilMs = Math.max(cache.rateLimitBlockedUntilMs, blockedUntil);
        });
      }
      throw new GitHubApiError(`HTTP ${resp.status}: ${msg}`, resp.status, isRateLimit);
    }

    if (method === "GET" && options.etagKey && resp.headers["etag"]) {
      const nextEtag = resp.headers["etag"];
      this.store.update((cache) => {
        cache.etags[options.etagKey!] = nextEtag;
      });
    }

    if (resp.status === 204 || resp.status === 205 || !resp.body.trim()) {
      return {
        notModified: false,
        data: null,
        status: resp.status,
        headers: resp.headers,
      };
    }

    return {
      notModified: false,
      data: resp.json<T>(),
      status: resp.status,
      headers: resp.headers,
    };
  }

  async authorizeOAuth(settings: PluginSettings): Promise<OAuthTokenSummary> {
    if (!settings.oauthClientId) {
      throw new Error("Configure OAuth Client ID in plugin settings before signing in.");
    }
    const hasClientSecret = this.host.settings.hasSecret(OAUTH_CLIENT_SECRET_KEY);
    return this.host.oauth.authorize({
      authorizeUrl: GITHUB_OAUTH_AUTHORIZE_URL,
      tokenUrl: GITHUB_OAUTH_TOKEN_URL,
      clientId: settings.oauthClientId,
      clientSecretKey: hasClientSecret ? OAUTH_CLIENT_SECRET_KEY : undefined,
      scopes: GITHUB_OAUTH_SCOPES,
      redirectHost: "127.0.0.1",
      redirectPort: 18481,
      redirectPath: "/callback",
      tokenAuth: "body",
      pkce: true,
      saveAccessTokenAs: OAUTH_ACCESS_TOKEN_KEY,
      saveRefreshTokenAs: OAUTH_REFRESH_TOKEN_KEY,
      timeoutSec: 180,
    });
  }

  async refreshOAuthToken(settings: PluginSettings): Promise<OAuthTokenSummary> {
    const hasClientSecret = this.host.settings.hasSecret(OAUTH_CLIENT_SECRET_KEY);
    // GitHub App refresh tokens do not take an OAuth `scope` parameter.
    return this.host.oauth.refresh({
      tokenUrl: GITHUB_OAUTH_TOKEN_URL,
      clientId: settings.oauthClientId,
      clientSecretKey: hasClientSecret ? OAUTH_CLIENT_SECRET_KEY : undefined,
      refreshTokenKey: OAUTH_REFRESH_TOKEN_KEY,
      tokenAuth: "body",
      saveAccessTokenAs: OAUTH_ACCESS_TOKEN_KEY,
      saveRefreshTokenAs: OAUTH_REFRESH_TOKEN_KEY,
    });
  }

  logoutOAuth(): number {
    const removed = this.host.oauth.clearTokens([
      OAUTH_ACCESS_TOKEN_KEY,
      OAUTH_REFRESH_TOKEN_KEY,
    ]);
    this.store.resetAccountData();
    return removed;
  }

  async fetchViewer(settings: PluginSettings): Promise<ConditionalResult<GitHubViewer>> {
    const res = await this.requestJson<RawGitHubUser>(settings, `${API_BASE}/user`, {
      etagKey: "viewer",
    });
    if (res.notModified || !res.data) {
      return { ...res, data: null };
    }
    const login = res.data.login?.trim();
    if (!login) {
      throw new GitHubApiError("GitHub /user response missing login", 500);
    }
    return {
      ...res,
      data: {
        login,
        name: typeof res.data.name === "string" && res.data.name.trim() ? res.data.name.trim() : null,
        htmlUrl: res.data.html_url || `https://github.com/${login}`,
      },
    };
  }

  async fetchAssignedIssues(settings: PluginSettings): Promise<ConditionalResult<GitHubWorkItem[]>> {
    const url = `${API_BASE}/issues?filter=assigned&state=open&sort=updated&direction=desc&per_page=100`;
    const first = await this.requestJson<RawGitHubIssue[]>(settings, url, {
      etagKey: "assigned_issues",
    });
    if (first.notModified || !first.data) {
      return { ...first, data: null };
    }

    const allRaw: RawGitHubIssue[] = [...first.data];
    let nextUrl = parseLinkHeader(first.headers["link"]).next;
    for (let page = 2; nextUrl && page <= MAX_ISSUES_PAGES; page += 1) {
      const pageRes = await this.requestJson<RawGitHubIssue[]>(settings, nextUrl);
      if (pageRes.data && pageRes.data.length > 0) {
        allRaw.push(...pageRes.data);
      }
      nextUrl = parseLinkHeader(pageRes.headers["link"]).next;
    }

    const items: GitHubWorkItem[] = [];
    const seen = new Set<string>();
    for (const raw of allRaw) {
      // `/issues` includes PRs assigned to the user; keep pure issues in Assigned Issues.
      if (raw.pull_request) {
        continue;
      }
      const norm = normalizeGitHubWorkItem(raw, "issue");
      if (norm && !seen.has(norm.key)) {
        seen.add(norm.key);
        items.push(norm);
      }
    }
    return { ...first, data: items };
  }

  private buildSearchRepoQualifiers(reposFilter: readonly string[]): {
    qualifier: string;
    etagSuffix: string;
  } {
    if (reposFilter.length === 0 || reposFilter.length > MAX_SEARCH_REPO_QUALIFIERS) {
      return { qualifier: "", etagSuffix: "" };
    }
    const sorted = [...reposFilter].sort();
    return {
      qualifier: ` ${sorted.map((r) => `repo:${r}`).join(" ")}`,
      etagSuffix: `:${sorted.join(",")}`,
    };
  }

  private async fetchSearchPrs(
    settings: PluginSettings,
    baseQuery: string,
    etagBase: string,
  ): Promise<ConditionalResult<GitHubWorkItem[]>> {
    const { qualifier, etagSuffix } = this.buildSearchRepoQualifiers(settings.reposFilter);
    const q = encodeURIComponent(`${baseQuery}${qualifier}`);
    const url = `${API_BASE}/search/issues?q=${q}&sort=updated&order=desc&per_page=50`;
    const first = await this.requestJson<RawGitHubSearchResponse>(settings, url, {
      etagKey: `${etagBase}${etagSuffix}`,
    });
    if (first.notModified || !first.data) {
      return { ...first, data: null };
    }

    const allRaw: RawGitHubIssue[] = [...(first.data.items ?? [])];
    let nextUrl = parseLinkHeader(first.headers["link"]).next;
    for (let page = 2; nextUrl && page <= MAX_SEARCH_PAGES; page += 1) {
      const pageRes = await this.requestJson<RawGitHubSearchResponse>(settings, nextUrl);
      if (pageRes.data?.items && pageRes.data.items.length > 0) {
        allRaw.push(...pageRes.data.items);
      }
      nextUrl = parseLinkHeader(pageRes.headers["link"]).next;
    }

    const items: GitHubWorkItem[] = [];
    const seen = new Set<string>();
    for (const raw of allRaw) {
      const norm = normalizeGitHubWorkItem(raw, "pr");
      if (norm && !seen.has(norm.key)) {
        seen.add(norm.key);
        items.push(norm);
      }
    }
    return { ...first, data: items };
  }

  async fetchReviewRequests(
    settings: PluginSettings,
    login: string,
  ): Promise<ConditionalResult<GitHubWorkItem[]>> {
    return this.fetchSearchPrs(
      settings,
      `is:pr is:open review-requested:${login} archived:false`,
      `review_requests:${login.toLowerCase()}`,
    );
  }

  async fetchMyPrs(
    settings: PluginSettings,
    login: string,
  ): Promise<ConditionalResult<GitHubWorkItem[]>> {
    return this.fetchSearchPrs(
      settings,
      `is:pr is:open author:${login} archived:false`,
      `my_prs:${login.toLowerCase()}`,
    );
  }

  async fetchNotifications(
    settings: PluginSettings,
  ): Promise<ConditionalResult<GitHubNotificationItem[]>> {
    const url = `${API_BASE}/notifications?all=false&per_page=100`;
    const first = await this.requestJson<RawGitHubNotification[]>(settings, url, {
      etagKey: "notifications",
    });

    const pollIntervalRaw = first.headers["x-poll-interval"];
    if (pollIntervalRaw) {
      const parsed = Number(pollIntervalRaw);
      if (Number.isFinite(parsed) && parsed >= 10) {
        this.store.update((cache) => {
          cache.notificationsPollIntervalSec = Math.round(parsed);
        });
      }
    }

    if (first.notModified || !first.data) {
      return { ...first, data: null };
    }

    const allRaw: RawGitHubNotification[] = [...first.data];
    let nextUrl = parseLinkHeader(first.headers["link"]).next;
    for (let page = 2; nextUrl && page <= MAX_NOTIFICATIONS_PAGES; page += 1) {
      const pageRes = await this.requestJson<RawGitHubNotification[]>(settings, nextUrl);
      if (pageRes.data && pageRes.data.length > 0) {
        allRaw.push(...pageRes.data);
      }
      nextUrl = parseLinkHeader(pageRes.headers["link"]).next;
    }

    const items: GitHubNotificationItem[] = [];
    const seen = new Set<string>();
    for (const raw of allRaw) {
      const norm = normalizeGitHubNotification(raw);
      if (norm && !seen.has(norm.key)) {
        seen.add(norm.key);
        items.push(norm);
      }
    }
    return { ...first, data: items };
  }

  async fetchSingleIssue(
    settings: PluginSettings,
    owner: string,
    repoName: string,
    number: number,
    options: { useEtag?: boolean } = {},
  ): Promise<ConditionalResult<GitHubWorkItem>> {
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}`;
    const res = await this.requestJson<RawGitHubIssue>(settings, url, {
      etagKey:
        options.useEtag === false
          ? undefined
          : `issue:${owner.toLowerCase()}/${repoName.toLowerCase()}#${number}`,
    });
    if (res.notModified || !res.data) {
      return { ...res, data: null };
    }
    return {
      ...res,
      data: normalizeGitHubWorkItem(res.data),
    };
  }

  async fetchPullRequestDetails(
    settings: PluginSettings,
    owner: string,
    repoName: string,
    number: number,
  ): Promise<PullRequestDetails> {
    const repo = `${owner}/${repoName}`;
    const key = makeWorkItemKey("pr", repo, number);
    const etagKey = `pr_meta:${repo.toLowerCase()}#${number}`;
    const repoPath = encodeRepoPath(owner, repoName);
    const prUrl = `${API_BASE}/repos/${repoPath}/pulls/${number}`;
    let prRes = await this.requestJson<RawGitHubPullRequest>(settings, prUrl, { etagKey });

    const cached = this.store.getState().prDetails[key];
    if (prRes.notModified && !cached) {
      this.store.update((cache) => {
        delete cache.etags[etagKey];
      });
      prRes = await this.requestJson<RawGitHubPullRequest>(settings, prUrl, { etagKey });
    }

    const pr = prRes.notModified ? null : prRes.data;
    const headSha = pr?.head?.sha ?? cached?.headSha ?? "";
    const headRef = pr?.head?.ref ?? cached?.headRef ?? "";
    const baseRef = pr?.base?.ref ?? cached?.baseRef ?? "";

    const checkRuns: RawCheckRun[] = [];
    let commitStatuses: RawCommitStatusItem[] = [];
    const warnings: string[] = [];

    if (headSha) {
      const checksUrl = `${API_BASE}/repos/${repoPath}/commits/${encodeURIComponent(headSha)}/check-runs?per_page=100`;
      const statusUrl = `${API_BASE}/repos/${repoPath}/commits/${encodeURIComponent(headSha)}/status`;

      try {
        let nextChecksUrl: string | undefined = checksUrl;
        for (let page = 1; nextChecksUrl && page <= MAX_CHECK_RUNS_PAGES; page += 1) {
          const checksRes: ConditionalResult<RawCheckRunsResponse> =
            await this.requestJson<RawCheckRunsResponse>(settings, nextChecksUrl);
          if (checksRes.data?.check_runs) {
            checkRuns.push(...checksRes.data.check_runs);
          }
          nextChecksUrl = parseLinkHeader(checksRes.headers["link"]).next;
        }
      } catch (err) {
        if (err instanceof GitHubApiError && !err.isRateLimit && (err.status === 403 || err.status === 404)) {
          warnings.push("Checks API unavailable (add checks:read permission)");
        } else {
          throw err;
        }
      }

      try {
        const statusRes = await this.requestJson<RawCombinedStatusResponse>(settings, statusUrl);
        if (statusRes.data?.statuses) {
          commitStatuses = statusRes.data.statuses;
        }
      } catch (err) {
        if (err instanceof GitHubApiError && !err.isRateLimit && (err.status === 403 || err.status === 404)) {
          warnings.push("Commit statuses unavailable (add statuses:read permission)");
        } else {
          throw err;
        }
      }
    }

    const ci = aggregateCiSummary(
      checkRuns,
      commitStatuses,
      warnings.length > 0 ? warnings.join("; ") : null,
    );

    const details: PullRequestDetails = {
      key,
      headSha,
      headRef,
      baseRef,
      draft: pr?.draft ?? cached?.draft ?? false,
      merged: pr?.merged ?? cached?.merged ?? false,
      mergeableState: pr?.mergeable_state ?? cached?.mergeableState ?? null,
      additions: pr?.additions ?? cached?.additions ?? 0,
      deletions: pr?.deletions ?? cached?.deletions ?? 0,
      changedFiles: pr?.changed_files ?? cached?.changedFiles ?? 0,
      reviewComments: pr?.review_comments ?? cached?.reviewComments ?? 0,
      ci,
      fetchedAt: Date.now(),
    };

    this.store.update((cache) => {
      cache.prDetails[key] = details;
    });

    return details;
  }

  private mapRawComments(raw: readonly RawGitHubComment[]): GitHubComment[] {
    return raw
      .filter((c) => typeof c.id === "number")
      .map((c) => ({
        id: c.id!,
        author: c.user?.login ?? "unknown",
        body: typeof c.body === "string" ? c.body : "",
        createdAt: c.created_at ?? "",
        updatedAt: c.updated_at ?? "",
        htmlUrl: c.html_url ?? "",
      }));
  }

  async fetchComments(
    settings: PluginSettings,
    owner: string,
    repoName: string,
    number: number,
  ): Promise<GitHubComment[]> {
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}/comments?per_page=100`;
    const first = await this.requestJson<RawGitHubComment[]>(settings, url);
    if (!first.data) {
      return [];
    }
    const links = parseLinkHeader(first.headers["link"]);
    if (!links.last) {
      return this.mapRawComments(first.data);
    }
    // GitHub always returns issue comments oldest-first; jump directly to the last page
    // so threads with >100 comments still return the truly most recent comments.
    const lastRes = await this.requestJson<RawGitHubComment[]>(settings, links.last);
    const lastItems = lastRes.data ? this.mapRawComments(lastRes.data) : [];
    if (lastItems.length >= 5) {
      return lastItems;
    }
    const lastLinks = parseLinkHeader(lastRes.headers["link"]);
    if (lastLinks.prev) {
      const prevRes = await this.requestJson<RawGitHubComment[]>(settings, lastLinks.prev);
      const prevItems = prevRes.data ? this.mapRawComments(prevRes.data) : [];
      return [...prevItems, ...lastItems];
    }
    return lastItems;
  }

  async postComment(
    settings: PluginSettings,
    owner: string,
    repoName: string,
    number: number,
    body: string,
  ): Promise<GitHubComment> {
    const trimmed = body.trim();
    if (!trimmed) {
      throw new Error("Comment body cannot be empty.");
    }
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}/comments`;
    const res = await this.requestJson<RawGitHubComment>(settings, url, {
      method: "POST",
      body: { body: trimmed },
    });
    const raw = res.data;
    return {
      id: raw?.id ?? Date.now(),
      author: raw?.user?.login ?? this.store.getState().viewer?.login ?? "me",
      body: raw?.body ?? trimmed,
      createdAt: raw?.created_at ?? new Date().toISOString(),
      updatedAt: raw?.updated_at ?? new Date().toISOString(),
      htmlUrl: raw?.html_url ?? "",
    };
  }

  async setIssueState(
    settings: PluginSettings,
    owner: string,
    repoName: string,
    number: number,
    state: "open" | "closed",
  ): Promise<GitHubWorkItem | null> {
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}`;
    const payload =
      state === "closed"
        ? { state: "closed", state_reason: "completed" }
        : { state: "open" };
    const res = await this.requestJson<RawGitHubIssue>(settings, url, {
      method: "PATCH",
      body: payload,
    });
    return res.data ? normalizeGitHubWorkItem(res.data) : null;
  }

  async markNotificationRead(settings: PluginSettings, threadId: string): Promise<void> {
    const url = `${API_BASE}/notifications/threads/${encodeURIComponent(threadId)}`;
    await this.requestJson<null>(settings, url, { method: "PATCH" });
  }

  async markAllNotificationsRead(settings: PluginSettings): Promise<void> {
    const url = `${API_BASE}/notifications`;
    await this.requestJson<null>(settings, url, {
      method: "PUT",
      body: { last_read_at: new Date().toISOString() },
    });
  }
}
