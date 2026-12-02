import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  GitHubApiError,
  GitHubClient,
  aggregateCiSummary,
  parseLinkHeader,
  parseNotificationSubjectTarget,
} from "../src/github_api.ts";
import {
  OAUTH_ACCESS_TOKEN_KEY,
  OAUTH_REFRESH_TOKEN_KEY,
  PAT_SECRET_KEY,
  readSettings,
} from "../src/settings.ts";
import { WorkspaceStore } from "../src/storage.ts";
import { createMockFernHost } from "./mock_fern.ts";

describe("GitHubClient HTTP, ETag 304, OAuth, and CI checks", () => {
  it("uses ${secret:token} in PAT mode, caches ETags, and handles 304 Not Modified", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "github_pat_secret_123");

    let callCount = 0;
    mock.setHttpHandler((req) => {
      callCount += 1;
      if (callCount === 1) {
        assert.equal(req.headers["Authorization"], "Bearer ${secret:token}");
        assert.equal(req.headers["If-None-Match"], undefined);
        return {
          status: 200,
          headers: {
            ETag: 'W/"etag-v1"',
            "X-RateLimit-Limit": "5000",
            "X-RateLimit-Remaining": "4999",
            "X-RateLimit-Reset": "1900000000",
          },
          body: [
            {
              number: 10,
              title: "Fix sync bug",
              body: "- [ ] Step 1",
              state: "open",
              html_url: "https://github.com/acme/app/issues/10",
              repository: { full_name: "acme/app" },
              user: { login: "alice" },
              labels: [{ name: "bug", color: "d73a4a" }],
              comments: 2,
              updated_at: "2026-05-01T10:00:00Z",
            },
            {
              number: 11,
              title: "PR that should be filtered out of assigned issues",
              state: "open",
              pull_request: { url: "https://api.github.com/repos/acme/app/pulls/11" },
              repository: { full_name: "acme/app" },
            },
          ],
        };
      }
      assert.equal(req.headers["If-None-Match"], 'W/"etag-v1"');
      return {
        status: 304,
        headers: {
          "X-RateLimit-Limit": "5000",
          "X-RateLimit-Remaining": "4999",
          "X-RateLimit-Reset": "1900000000",
        },
      };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const settings = readSettings(mock.host);

    const first = await client.fetchAssignedIssues(settings);
    assert.equal(first.notModified, false);
    assert.equal(first.data?.length, 1);
    assert.equal(first.data?.[0].key, "issue:acme/app#10");
    assert.equal(store.getState().etags["assigned_issues"], 'W/"etag-v1"');
    assert.equal(store.getState().rateLimit?.remaining, 4999);

    const second = await client.fetchAssignedIssues(settings);
    assert.equal(second.notModified, true);
    assert.equal(second.data, null);
  });

  it("refreshes OAuth token once on 401 and retries with ${secret:oauth_access_token}", async () => {
    const mock = createMockFernHost({
      auth_mode: "oauth",
      oauth_client_id: "Ov23liTestClient",
    });
    mock.secrets.set(OAUTH_ACCESS_TOKEN_KEY, "expired_token");
    mock.secrets.set(OAUTH_REFRESH_TOKEN_KEY, "valid_refresh_token");

    let attempts = 0;
    mock.setHttpHandler((req) => {
      attempts += 1;
      assert.equal(req.headers["Authorization"], "Bearer ${secret:oauth_access_token}");
      if (attempts === 1) {
        return { status: 401, body: { message: "Bad credentials" } };
      }
      return {
        status: 200,
        body: { login: "octocat", name: "The Octocat", html_url: "https://github.com/octocat" },
      };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const settings = readSettings(mock.host);

    const viewer = await client.fetchViewer(settings);
    assert.equal(attempts, 2);
    assert.equal(mock.oauthCalls.length, 1);
    assert.equal(mock.oauthCalls[0].kind, "refresh");
    assert.equal(viewer.data?.login, "octocat");
  });

  it("runs OAuth authorize with loopback 127.0.0.1:18481 and logs out without deleting PAT", async () => {
    const mock = createMockFernHost({
      auth_mode: "oauth",
      oauth_client_id: "Ov23liTestClient",
    });
    mock.secrets.set(PAT_SECRET_KEY, "keep_my_pat");

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const settings = readSettings(mock.host);

    const summary = await client.authorizeOAuth(settings);
    assert.equal(summary.ok, true);
    assert.equal(mock.secrets.has(OAUTH_ACCESS_TOKEN_KEY), true);
    const authArg = mock.oauthCalls[0].arg as Record<string, unknown>;
    assert.equal(authArg.redirectHost, "127.0.0.1");
    assert.equal(authArg.redirectPort, 18481);
    assert.equal(authArg.tokenAuth, "body");
    assert.equal(authArg.pkce, true);

    const removed = client.logoutOAuth();
    assert.equal(removed, 2);
    assert.equal(mock.secrets.has(OAUTH_ACCESS_TOKEN_KEY), false);
    assert.equal(mock.secrets.has(PAT_SECRET_KEY), true);
  });

  it("aggregates check runs (deduplicating re-runs) and legacy commit statuses", () => {
    const ci = aggregateCiSummary(
      [
        { id: 1, name: "build", status: "completed", conclusion: "failure" },
        { id: 2, name: "build", status: "completed", conclusion: "success" }, // newer re-run succeeded!
        { id: 3, name: "clippy", status: "completed", conclusion: "failure" },
        { id: 4, name: "e2e", status: "in_progress", conclusion: null },
        { id: 5, name: "docs", status: "completed", conclusion: "skipped" },
      ],
      [
        { context: "build", state: "success" }, // duplicate of check run -> skipped
        { context: "vercel/preview", state: "success", description: "Deployed" },
      ],
    );

    assert.equal(ci.overall, "failing");
    assert.equal(ci.total, 5);
    assert.equal(ci.passed, 2);
    assert.equal(ci.failed, 1);
    assert.equal(ci.pending, 1);
    assert.equal(ci.neutral, 1);
    // Failing checks sorted first, then pending
    assert.equal(ci.checks[0].name, "clippy");
    assert.equal(ci.checks[1].name, "e2e");
  });

  it("handles missing checks:read permission gracefully when fetching PR details", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_limited");

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/pulls/42")) {
        return {
          status: 200,
          body: {
            head: { sha: "abc1234", ref: "feat/github-plugin" },
            base: { ref: "main" },
            draft: false,
            merged: false,
            mergeable_state: "clean",
            additions: 120,
            deletions: 15,
            changed_files: 6,
            review_comments: 3,
          },
        };
      }
      if (req.url.includes("/check-runs")) {
        return { status: 403, body: { message: "Resource not accessible by personal access token" } };
      }
      if (req.url.includes("/status")) {
        return {
          status: 200,
          body: {
            state: "success",
            statuses: [{ context: "ci/tests", state: "success", description: "All passed" }],
          },
        };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const details = await client.fetchPullRequestDetails(
      readSettings(mock.host),
      "acme",
      "fern",
      42,
    );

    assert.equal(details.headSha, "abc1234");
    assert.equal(details.ci.overall, "passing");
    assert.equal(details.ci.passed, 1);
    assert.ok(details.ci.warning?.includes("checks:read"));
  });

  it("converts GitHub notification API subject URLs to browser URLs and numbers", () => {
    assert.deepEqual(
      parseNotificationSubjectTarget(
        "https://api.github.com/repos/atabits/fern/issues/88",
        "https://github.com/atabits/fern",
        "Issue",
      ),
      { htmlUrl: "https://github.com/atabits/fern/issues/88", subjectNumber: 88 },
    );
    assert.deepEqual(
      parseNotificationSubjectTarget(
        "https://api.github.com/repos/atabits/fern/pulls/99",
        "https://github.com/atabits/fern",
        "PullRequest",
      ),
      { htmlUrl: "https://github.com/atabits/fern/pull/99", subjectNumber: 99 },
    );
    assert.deepEqual(
      parseNotificationSubjectTarget(
        "https://api.github.com/repos/atabits/fern/releases/12345",
        "https://github.com/atabits/fern",
        "Release",
      ),
      { htmlUrl: "https://github.com/atabits/fern/releases", subjectNumber: null },
    );
  });

  it("throws GitHubApiError with isRateLimit=true on 403 rate limit exhaustion", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_token");
    mock.setHttpHandler(() => ({
      status: 403,
      headers: {
        "X-RateLimit-Limit": "5000",
        "X-RateLimit-Remaining": "0",
        "X-RateLimit-Reset": "1900000000",
      },
      body: { message: "API rate limit exceeded" },
    }));

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    await assert.rejects(
      () => client.fetchViewer(readSettings(mock.host)),
      (err: unknown) => err instanceof GitHubApiError && err.status === 403 && err.isRateLimit,
    );
  });

  it("keeps core and search rate-limit buckets separate and handles HTTP 429 Retry-After", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_token");

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/user")) {
        return {
          status: 200,
          headers: {
            "X-RateLimit-Resource": "core",
            "X-RateLimit-Limit": "5000",
            "X-RateLimit-Remaining": "4995",
            "X-RateLimit-Reset": "1900000000",
          },
          body: { login: "dev" },
        };
      }
      if (req.url.includes("/search/issues")) {
        return {
          status: 200,
          headers: {
            "X-RateLimit-Resource": "search",
            "X-RateLimit-Limit": "30",
            "X-RateLimit-Remaining": "28",
            "X-RateLimit-Reset": "1900000060",
          },
          body: { items: [] },
        };
      }
      if (req.url.includes("/notifications")) {
        return {
          status: 429,
          headers: { "Retry-After": "90" },
          body: { message: "You have exceeded a secondary rate limit" },
        };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const settings = readSettings(mock.host);

    await client.fetchViewer(settings);
    await client.fetchReviewRequests(settings, "dev");

    // Search bucket (28/30) must NOT clobber core bucket (4995/5000)!
    assert.equal(store.getState().rateLimit?.limit, 5000);
    assert.equal(store.getState().rateLimit?.remaining, 4995);
    assert.equal(store.getState().searchRateLimit?.limit, 30);
    assert.equal(store.getState().searchRateLimit?.remaining, 28);

    await assert.rejects(
      () => client.fetchNotifications(settings),
      (err: unknown) => err instanceof GitHubApiError && err.status === 429 && err.isRateLimit,
    );
    assert.ok(store.getState().rateLimitBlockedUntilMs > Date.now());
  });

  it("follows Link rel=last/prev in fetchComments to return truly most recent comments and paginates issues safely", async () => {
    const mock = createMockFernHost({
      auth_mode: "pat",
      repos_filter: "acme/app, acme/lib",
    });
    mock.secrets.set(PAT_SECRET_KEY, "pat_token");

    assert.deepEqual(
      parseLinkHeader(
        '<https://api.github.com/repos/acme/app/issues/1/comments?page=3>; rel="last", <https://evil.example/pwn>; rel="next"',
      ),
      { last: "https://api.github.com/repos/acme/app/issues/1/comments?page=3" },
    );

    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/issues/1/comments?per_page=100")) {
        return {
          status: 200,
          headers: {
            Link: '<https://api.github.com/repos/acme/app/issues/1/comments?per_page=100&page=3>; rel="last"',
          },
          body: [{ id: 1, body: "Oldest comment #1", user: { login: "a" } }],
        };
      }
      if (req.url.includes("/comments") && req.url.endsWith("page=3")) {
        return {
          status: 200,
          headers: {
            Link: '<https://api.github.com/repos/acme/app/issues/1/comments?per_page=100&page=2>; rel="prev"',
          },
          body: [
            { id: 201, body: "Newest #201", user: { login: "b" } },
            { id: 202, body: "Newest #202", user: { login: "c" } },
          ],
        };
      }
      if (req.url.includes("/comments") && req.url.endsWith("page=2")) {
        return {
          status: 200,
          body: [
            { id: 198, body: "Recent #198", user: { login: "d" } },
            { id: 199, body: "Recent #199", user: { login: "e" } },
            { id: 200, body: "Recent #200", user: { login: "f" } },
          ],
        };
      }
      if (req.url.includes("/issues?filter=assigned") && !req.url.includes("page=2")) {
        return {
          status: 200,
          headers: {
            ETag: '"p1-etag"',
            Link: '<https://api.github.com/issues?filter=assigned&state=open&page=2>; rel="next"',
          },
          body: [
            { number: 1, title: "Page 1 issue", state: "open", repository: { full_name: "acme/app" } },
          ],
        };
      }
      if (req.url.includes("/issues?filter=assigned&state=open&page=2")) {
        return {
          status: 200,
          body: [
            { number: 2, title: "Page 2 issue", state: "open", repository: { full_name: "acme/lib" } },
          ],
        };
      }
      if (req.url.includes("/search/issues")) {
        assert.ok(req.url.includes(encodeURIComponent("repo:acme/app")));
        assert.ok(req.url.includes(encodeURIComponent("repo:acme/lib")));
        return { status: 200, body: { items: [] } };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const settings = readSettings(mock.host);

    const comments = await client.fetchComments(settings, "acme", "app", 1);
    assert.deepEqual(
      comments.slice(-5).map((c) => c.id),
      [198, 199, 200, 201, 202],
    );

    const issues = await client.fetchAssignedIssues(settings);
    assert.deepEqual(
      issues.data?.map((i) => i.number),
      [1, 2],
    );

    await client.fetchReviewRequests(settings, "dev");

    // CheckSuite notification maps to repo Actions page
    assert.deepEqual(
      parseNotificationSubjectTarget(
        "https://api.github.com/repos/atabits/fern/check-suites/42",
        "https://github.com/atabits/fern",
        "CheckSuite",
      ),
      { htmlUrl: "https://github.com/atabits/fern/actions", subjectNumber: null },
    );
  });

  it("recovers cleanly if /pulls/:n returns 304 after prDetails cache eviction", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_token");
    // Seed an orphan pr_meta ETag directly in storage (simulating cache loaded from disk before save/prune)
    mock.host.storage.set("workspace_cache_v1", {
      etags: { "pr_meta:acme/app#9": '"stale-etag"' },
      prDetails: {},
    });
    const store = new WorkspaceStore(mock.host);

    let prCalls = 0;
    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/pulls/9")) {
        prCalls += 1;
        if (req.headers["If-None-Match"]) {
          return { status: 304 };
        }
        return {
          status: 200,
          headers: { ETag: '"fresh-etag"' },
          body: {
            head: { sha: "cafebabe", ref: "feat/x" },
            base: { ref: "main" },
            additions: 10,
            deletions: 2,
            changed_files: 1,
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
    const details = await client.fetchPullRequestDetails(readSettings(mock.host), "acme", "app", 9);
    assert.equal(prCalls, 2);
    assert.equal(details.headSha, "cafebabe");
    assert.equal(details.additions, 10);
  });

  it("propagates 403 rate-limit errors in fetchPullRequestDetails instead of turning them into permission warnings", async () => {
    const mock = createMockFernHost({ auth_mode: "pat" });
    mock.secrets.set(PAT_SECRET_KEY, "pat_token");

    let rateLimitOnChecks = true;
    mock.setHttpHandler((req) => {
      if (req.url.endsWith("/pulls/12")) {
        return {
          status: 200,
          body: {
            head: { sha: "deadbeef", ref: "feat/rl" },
            base: { ref: "main" },
          },
        };
      }
      if (req.url.includes("/check-runs")) {
        if (rateLimitOnChecks) {
          return {
            status: 403,
            headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": "1900000000" },
            body: { message: "API rate limit exceeded" },
          };
        }
        return { status: 200, body: { check_runs: [] } };
      }
      if (req.url.includes("/status")) {
        return {
          status: 403,
          headers: { "X-RateLimit-Remaining": "0", "X-RateLimit-Reset": "1900000000" },
          body: { message: "API rate limit exceeded" },
        };
      }
      return { status: 404 };
    });

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const settings = readSettings(mock.host);

    await assert.rejects(
      () => client.fetchPullRequestDetails(settings, "acme", "app", 12),
      (err: unknown) => err instanceof GitHubApiError && err.status === 403 && err.isRateLimit,
    );

    rateLimitOnChecks = false;
    await assert.rejects(
      () => client.fetchPullRequestDetails(settings, "acme", "app", 12),
      (err: unknown) => err instanceof GitHubApiError && err.status === 403 && err.isRateLimit,
    );
  });

  it("clears OAuth tokens on permanent refresh revocation (transient === false) but keeps them on transient errors", async () => {
    const mock = createMockFernHost({
      auth_mode: "oauth",
      oauth_client_id: "Ov23liTestClient",
    });
    mock.secrets.set(OAUTH_ACCESS_TOKEN_KEY, "expired_access");
    mock.secrets.set(OAUTH_REFRESH_TOKEN_KEY, "revoked_refresh");

    mock.setHttpHandler(() => ({
      status: 401,
      body: { message: "Bad credentials" },
    }));

    const store = new WorkspaceStore(mock.host);
    const client = new GitHubClient(mock.host, store);
    const settings = readSettings(mock.host);

    // 1. Transient refresh failure must NOT clear tokens.
    mock.host.oauth.refresh = async () => {
      const err = Object.assign(new Error("Temporary network error"), { transient: true });
      throw err;
    };
    await assert.rejects(
      () => client.fetchViewer(settings),
      (err: unknown) => err instanceof GitHubApiError && err.status === 401,
    );
    assert.equal(mock.secrets.has(OAUTH_ACCESS_TOKEN_KEY), true);
    assert.equal(mock.secrets.has(OAUTH_REFRESH_TOKEN_KEY), true);

    // 2. Permanent revocation (transient === false) MUST clear stored OAuth tokens.
    mock.host.oauth.refresh = async () => {
      const err = Object.assign(new Error("invalid_grant"), { transient: false });
      throw err;
    };
    await assert.rejects(
      () => client.fetchViewer(settings),
      (err: unknown) => err instanceof GitHubApiError && err.status === 401,
    );
    assert.equal(mock.secrets.has(OAUTH_ACCESS_TOKEN_KEY), false);
    assert.equal(mock.secrets.has(OAUTH_REFRESH_TOKEN_KEY), false);
    assert.equal(
      mock.oauthCalls.some((c) => c.kind === "clearTokens"),
      true,
    );
  });
});
