import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  MAX_EXTERNAL_URL_LEN,
  isAllowedGitHubUrl,
  isSafeHttpUrl,
  safeOpenExternal,
} from "../src/urls.ts";
import { createMockFernHost } from "./mock_fern.ts";

describe("external URL validation and safeOpenExternal", () => {
  it("validates strict https://github.com URLs", () => {
    assert.equal(isAllowedGitHubUrl("https://github.com/atabits/fern/issues/1"), true);
    assert.equal(isAllowedGitHubUrl("  https://gist.github.com/octocat/123  "), true);
    assert.equal(isAllowedGitHubUrl("HTTPS://GitHub.com/atabits/fern/pull/2?w=1#diff"), true);

    assert.equal(isAllowedGitHubUrl("http://github.com/atabits/fern"), false);
    assert.equal(isAllowedGitHubUrl("javascript:alert(1)"), false);
    assert.equal(isAllowedGitHubUrl("https://evil.example/github.com"), false);
    assert.equal(isAllowedGitHubUrl("https://evilgithub.com/atabits/fern"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com@evil.example/x"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com:443/x"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com\\@evil.example/x"), false);
    assert.equal(isAllowedGitHubUrl("https://.github.com/x"), false);
    assert.equal(isAllowedGitHubUrl("https://a..github.com/x"), false);
    assert.equal(isAllowedGitHubUrl("https://-.github.com/x"), false);
    assert.equal(isAllowedGitHubUrl("https://a-.github.com/x"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com/a\nb"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com/a\x85b"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com/has space"), false);
    assert.equal(isAllowedGitHubUrl('https://github.com/a"b'), false);
    assert.equal(isAllowedGitHubUrl("https://github.com/a\\b"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com/a<script>"), false);
    assert.equal(isAllowedGitHubUrl("https://github.com/a\u202eb"), false);
    assert.equal(isAllowedGitHubUrl(`https://github.com/${"я".repeat(1100)}`), false);
    assert.equal(
      isAllowedGitHubUrl(`https://github.com/${"a".repeat(MAX_EXTERNAL_URL_LEN)}`),
      false,
    );
    assert.equal(isAllowedGitHubUrl(""), false);
    assert.equal(isAllowedGitHubUrl(null), false);
    assert.equal(isAllowedGitHubUrl(undefined), false);
  });

  it("validates third-party http/https CI URLs with length, control-char, and authority guards", () => {
    assert.equal(isSafeHttpUrl("https://ci.example.com/builds/42?branch=main#log"), true);
    assert.equal(isSafeHttpUrl("http://jenkins.internal:8080/job/fern/1"), true);
    assert.equal(isSafeHttpUrl("https://github.com/atabits/fern/actions/runs/1"), true);
    assert.equal(isSafeHttpUrl("https://ci.example.com/builds/тест"), true);

    const exactLimit = `https://ci.example.com/${"x".repeat(MAX_EXTERNAL_URL_LEN - "https://ci.example.com/".length)}`;
    assert.equal(exactLimit.length, MAX_EXTERNAL_URL_LEN);
    assert.equal(isSafeHttpUrl(exactLimit), true);
    assert.equal(isSafeHttpUrl(`${exactLimit}y`), false);

    // UTF-8 byte limit (2-byte Cyrillic chars push bytes > 2048 even when JS .length <= 2048)
    const utf8OverLimit = `https://ci.example.com/${"я".repeat(1024)}`;
    assert.ok(utf8OverLimit.length <= MAX_EXTERNAL_URL_LEN);
    assert.equal(isSafeHttpUrl(utf8OverLimit), false);

    assert.equal(isSafeHttpUrl("javascript:alert(1)"), false);
    assert.equal(isSafeHttpUrl("file:///etc/passwd"), false);
    assert.equal(isSafeHttpUrl("data:text/html,hi"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\nbar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\rbar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\x00bar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\x7fbar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\x85bar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo bar"), false);
    assert.equal(isSafeHttpUrl('https://ci.example.com/foo"bar'), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo<bar>"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\\bar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo`bar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo{bar}"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\u202ebar"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com/foo\ud800bar"), false);
    assert.equal(isSafeHttpUrl("https://user@ci.example.com/1"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com\\@evil.example/1"), false);
    assert.equal(isSafeHttpUrl("https:///missing-host"), false);
    assert.equal(isSafeHttpUrl("https://-/1"), false);
    assert.equal(isSafeHttpUrl("https://-bad.example.com/1"), false);
    assert.equal(isSafeHttpUrl("https://bad-.example.com/1"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com:0/1"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com:65536/1"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com:abc/1"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com:/1"), false);
    assert.equal(isSafeHttpUrl("https://ci.example.com:80:80/1"), false);
    assert.equal(isSafeHttpUrl("https://.example.com/1"), false);
    assert.equal(isSafeHttpUrl(""), false);
    assert.equal(isSafeHttpUrl(null), false);
  });

  it("opens valid URLs, blocks invalid URLs with warning toast, and catches thrown host errors", () => {
    const mock = createMockFernHost();

    // Valid GitHub URL
    assert.equal(
      safeOpenExternal(mock.host, " https://github.com/atabits/fern/issues/1 ", { githubOnly: true }),
      true,
    );
    assert.deepEqual(mock.openedExternal, ["https://github.com/atabits/fern/issues/1"]);
    assert.equal(mock.toasts.length, 0);

    // Non-GitHub URL rejected when githubOnly=true, accepted when githubOnly=false
    assert.equal(
      safeOpenExternal(mock.host, "https://app.circleci.com/pipelines/1", { githubOnly: true }),
      false,
    );
    assert.equal(mock.openedExternal.length, 1);
    assert.equal(mock.toasts[0]?.level, "warning");

    assert.equal(
      safeOpenExternal(mock.host, "https://app.circleci.com/pipelines/1", { githubOnly: false }),
      true,
    );
    assert.deepEqual(mock.openedExternal, [
      "https://github.com/atabits/fern/issues/1",
      "https://app.circleci.com/pipelines/1",
    ]);

    // Malformed third-party CI URL blocked before calling host
    assert.equal(
      safeOpenExternal(mock.host, "https://ci.example.com/bad\nurl", { githubOnly: false }),
      false,
    );
    assert.equal(mock.openedExternal.length, 2);
    assert.equal(mock.toasts.at(-1)?.level, "warning");

    // Host throws (e.g. openExternal rate limit exceeded) -> caught cleanly with warning toast
    mock.host.system.openExternal = () => {
      throw new Error("openExternal rate limit exceeded (max 3 per 5s)");
    };
    assert.equal(
      safeOpenExternal(mock.host, "https://github.com/atabits/fern/issues/2", { githubOnly: true }),
      false,
    );
    assert.equal(mock.toasts.at(-1)?.level, "warning");
    assert.ok(mock.toasts.at(-1)?.message.includes("rate limit exceeded"));
  });
});
