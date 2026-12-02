import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  extractMarkdownChecklist,
  formatRelativeTime,
  hashChecklist,
  mergeSyncedTags,
  normalizeHexColor,
  normalizeLabelToTag,
  pickRepoColor,
  todayLocalIso,
} from "../src/markdown.ts";
import { matchesRepoFilter, parseReposFilter } from "../src/settings.ts";

describe("markdown checklist extraction", () => {
  it("extracts unchecked and checked items across list styles and indentation", () => {
    const body = [
      "## Acceptance Criteria",
      "- [ ] Implement OAuth loopback flow",
      "- [x] Add ETag conditional requests",
      "  * [X] Handle 304 responses cleanly",
      "  + [ ] Respect X-Poll-Interval header",
      "1. [ ] Write unit tests",
      "2) [x] Update README",
      "- Regular bullet without checkbox",
    ].join("\n");

    const items = extractMarkdownChecklist(body);
    assert.deepEqual(items, [
      { title: "Implement OAuth loopback flow", completed: false },
      { title: "Add ETag conditional requests", completed: true },
      { title: "Handle 304 responses cleanly", completed: true },
      { title: "Respect X-Poll-Interval header", completed: false },
      { title: "Write unit tests", completed: false },
      { title: "Update README", completed: true },
    ]);
  });

  it("ignores checkboxes inside fenced code blocks and HTML comments", () => {
    const body = [
      "<!--",
      "- [ ] Commented out template item",
      "-->",
      "- [ ] Real item before fence",
      "```markdown",
      "- [ ] Inside backtick code block",
      "~~~",
      "- [x] Still inside backtick fence",
      "```",
      "~~~",
      "- [ ] Inside tilde fence",
      "~~~",
      "- [x] Real item after fence",
    ].join("\n");

    const items = extractMarkdownChecklist(body);
    assert.deepEqual(items, [
      { title: "Real item before fence", completed: false },
      { title: "Real item after fence", completed: true },
    ]);
  });

  it("caps count at 50 items and truncates overlong titles cleanly", () => {
    const longText = "a".repeat(300);
    const lines = [`- [ ] ${longText}`];
    for (let i = 0; i < 60; i += 1) {
      lines.push(`- [ ] Task ${i}`);
    }
    const items = extractMarkdownChecklist(lines.join("\n"));
    assert.equal(items.length, 50);
    assert.equal(items[0].title.length, 240);
    assert.ok(items[0].title.endsWith("…"));
  });

  it("returns empty array for empty or non-checkbox markdown", () => {
    assert.deepEqual(extractMarkdownChecklist(""), []);
    assert.deepEqual(extractMarkdownChecklist("Just a paragraph [link](https://example.com)"), []);
    assert.equal(hashChecklist([]), "");
  });

  it("does not let inline triple-backtick code or HTML comments inside fences swallow checkboxes", () => {
    const body = [
      "```const x = 1```",
      "- [ ] Item after inline triple backticks",
      "```html",
      "<!-- unclosed comment inside code block",
      "```",
      "- [ ] Item between code blocks <!-- trailing comment -->",
      "```html",
      "closing comment inside code block -->",
      "```",
      "Use `<!--` syntax carefully before `-->`",
      "- [x] Item after inline code comment literal",
    ].join("\n");

    const items = extractMarkdownChecklist(body);
    assert.deepEqual(items, [
      { title: "Item after inline triple backticks", completed: false },
      { title: "Item between code blocks", completed: false },
      { title: "Item after inline code comment literal", completed: true },
    ]);
  });
});

describe("tag & repo helpers", () => {
  it("normalizes GitHub labels to Fern tags with optional prefix", () => {
    assert.equal(normalizeLabelToTag("good first issue"), "good-first-issue");
    assert.equal(normalizeLabelToTag("  bug  ", "gh/"), "gh/bug");
    assert.equal(normalizeLabelToTag("#priority: high", "gh:"), "gh:priority:-high");
    assert.equal(normalizeLabelToTag("   "), "");
  });

  it("merges synced labels while preserving personal Fern tags", () => {
    const merged = mergeSyncedTags(
      ["focus", "gh/bug", "gh/old-label", "sprint"],
      ["gh/bug", "gh/old-label"],
      ["gh/bug", "gh/urgent"],
    );
    assert.deepEqual(merged, ["focus", "sprint", "gh/bug", "gh/urgent"]);
  });

  it("parses and matches repository allowlist filters", () => {
    const parsed = parseReposFilter(" OctoCat/Hello-World, invalid-entry ;\nfoo/bar\noctocat/hello-world ");
    assert.deepEqual(parsed, ["octocat/hello-world", "foo/bar"]);
    assert.equal(matchesRepoFilter("Octocat/Hello-World", parsed), true);
    assert.equal(matchesRepoFilter("other/repo", parsed), false);
    assert.equal(matchesRepoFilter("anything/repo", []), true);
  });

  it("formats local dates, relative time, and hex colors safely without Intl", () => {
    assert.equal(todayLocalIso(new Date(2026, 0, 5, 23, 55, 0)), "2026-01-05");
    const now = Date.parse("2026-05-10T12:00:00Z");
    assert.equal(formatRelativeTime("2026-05-10T11:59:40Z", now), "just now");
    assert.equal(formatRelativeTime("2026-05-10T11:45:00Z", now), "15m ago");
    assert.equal(formatRelativeTime("2026-05-10T09:00:00Z", now), "3h ago");
    assert.equal(formatRelativeTime("2026-05-05T12:00:00Z", now), "5d ago");
    assert.equal(formatRelativeTime(null, now), "never");

    assert.equal(normalizeHexColor("d73a4a"), "#d73a4a");
    assert.equal(normalizeHexColor("#0e8a16"), "#0e8a16");
    assert.equal(normalizeHexColor("not-hex"), undefined);
    assert.match(pickRepoColor("atabits/fern"), /^#[0-9a-f]{6}$/);
  });
});
