import type { AuthMode, FernHost, PluginSettings } from "./types.ts";

export const PAT_SECRET_KEY = "token";
export const OAUTH_ACCESS_TOKEN_KEY = "oauth_access_token";
export const OAUTH_REFRESH_TOKEN_KEY = "oauth_refresh_token";
export const OAUTH_CLIENT_SECRET_KEY = "oauth_client_secret";

export const GITHUB_OAUTH_REDIRECT_URI = "http://127.0.0.1:18481/callback";

function readString(raw: unknown, fallback = ""): string {
  return typeof raw === "string" ? raw : fallback;
}

function readBool(raw: unknown, fallback: boolean): boolean {
  return typeof raw === "boolean" ? raw : fallback;
}

function readNumber(raw: unknown, fallback: number, min: number, max: number): number {
  const num = typeof raw === "number" && Number.isFinite(raw) ? raw : fallback;
  return Math.min(max, Math.max(min, num));
}

export function parseReposFilter(raw: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of raw.split(/[\n,;]+/)) {
    const clean = part.trim().replace(/^\/+|\/+$/g, "").toLowerCase();
    if (!clean || !clean.includes("/")) {
      continue;
    }
    const segments = clean.split("/");
    if (segments.length !== 2 || !segments[0] || !segments[1]) {
      continue;
    }
    if (!seen.has(clean)) {
      seen.add(clean);
      out.push(clean);
    }
  }
  return out;
}

export function matchesRepoFilter(repo: string, allowlist: readonly string[]): boolean {
  if (allowlist.length === 0) {
    return true;
  }
  return allowlist.includes(repo.trim().toLowerCase());
}

export function readSettings(
  host: Pick<FernHost, "settings">,
  overrideAll?: Record<string, unknown>,
): PluginSettings {
  const all = overrideAll ?? host.settings.all();
  const rawAuthMode = readString(all.auth_mode, "pat").trim().toLowerCase();
  const authMode: AuthMode = rawAuthMode === "oauth" ? "oauth" : "pat";

  return {
    authMode,
    oauthClientId: readString(all.oauth_client_id, "").trim(),
    reposFilter: parseReposFilter(readString(all.repos_filter, "")),
    syncEnabled: readBool(all.sync_enabled, true),
    syncIntervalMin: Math.round(readNumber(all.sync_interval_min, 5, 1, 1440)),
    syncIssuesToTasks: readBool(all.sync_issues_to_tasks, true),
    syncReviewsToTasks: readBool(all.sync_reviews_to_tasks, false),
    syncMyPrsToTasks: readBool(all.sync_my_prs_to_tasks, false),
    autoCreateRepoLists: readBool(all.auto_create_repo_lists, true),
    listNamePrefix: readString(all.list_name_prefix, ""),
    syncLabelsToTags: readBool(all.sync_labels_to_tags, true),
    labelTagPrefix: readString(all.label_tag_prefix, ""),
    syncChecklist: readBool(all.sync_checklist, true),
    closeIssueOnComplete: readBool(all.close_issue_on_complete, true),
    confirmBeforeClose: readBool(all.confirm_before_close, true),
    reopenIssueOnReopen: readBool(all.reopen_issue_on_reopen, false),
  };
}

export function hasAuthCredentials(
  host: Pick<FernHost, "settings">,
  settings: PluginSettings,
): boolean {
  if (settings.authMode === "oauth") {
    return host.settings.hasSecret(OAUTH_ACCESS_TOKEN_KEY);
  }
  return host.settings.hasSecret(PAT_SECRET_KEY);
}

export function resolveAuthHeaderValue(settings: PluginSettings): string {
  if (settings.authMode === "oauth") {
    return `Bearer \${secret:${OAUTH_ACCESS_TOKEN_KEY}}`;
  }
  return `Bearer \${secret:${PAT_SECRET_KEY}}`;
}

export function canRefreshOAuthToken(
  host: Pick<FernHost, "settings">,
  settings: PluginSettings,
): boolean {
  return (
    settings.authMode === "oauth" &&
    settings.oauthClientId.length > 0 &&
    host.settings.hasSecret(OAUTH_REFRESH_TOKEN_KEY)
  );
}
