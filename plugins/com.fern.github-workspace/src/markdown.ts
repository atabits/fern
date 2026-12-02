import type { GitHubChecklistItem } from "./types.ts";

const MAX_CHECKLIST_ITEMS = 50;
const MAX_CHECKLIST_TITLE_LEN = 240;

const FENCE_OPEN_RE = /^\s{0,3}(`{3,}|~{3,})/;
const CHECKBOX_LINE_RE = /^\s*(?:[-*+]|\d+[.)])\s+\[([ xX])\]\s+(.+?)\s*$/;

/**
 * Strips HTML comments from a single line outside fenced code blocks while tracking
 * multi-line `<!-- ... -->` comment state and ignoring `<!--` inside inline code spans.
 */
function stripHtmlCommentsFromLine(
  line: string,
  inHtmlComment: boolean,
): { cleaned: string; inHtmlComment: boolean } {
  let out = "";
  let i = 0;
  let insideComment = inHtmlComment;

  while (i < line.length) {
    if (insideComment) {
      const endIdx = line.indexOf("-->", i);
      if (endIdx < 0) {
        return { cleaned: out, inHtmlComment: true };
      }
      i = endIdx + 3;
      insideComment = false;
      continue;
    }

    // Preserve inline code spans verbatim so `` `<!--` `` never opens a comment.
    if (line[i] === "`") {
      let ticks = 1;
      while (i + ticks < line.length && line[i + ticks] === "`") {
        ticks += 1;
      }
      const delim = "`".repeat(ticks);
      const closeIdx = line.indexOf(delim, i + ticks);
      if (closeIdx >= 0) {
        out += line.slice(i, closeIdx + ticks);
        i = closeIdx + ticks;
        continue;
      }
      out += delim;
      i += ticks;
      continue;
    }

    if (line.startsWith("<!--", i)) {
      const endIdx = line.indexOf("-->", i + 4);
      if (endIdx < 0) {
        return { cleaned: out, inHtmlComment: true };
      }
      i = endIdx + 3;
      continue;
    }

    out += line[i];
    i += 1;
  }

  return { cleaned: out, inHtmlComment: insideComment };
}

/**
 * Extracts Markdown task list items (`- [ ] ...`, `- [x] ...`, `* [ ] ...`, `1. [ ] ...`)
 * from a GitHub Issue or PR description while ignoring fenced code blocks and HTML comments.
 */
export function extractMarkdownChecklist(body: string): GitHubChecklistItem[] {
  if (!body || !body.includes("[")) {
    return [];
  }

  const lines = body.split(/\r?\n/);
  const items: GitHubChecklistItem[] = [];

  let activeFenceChar: "`" | "~" | null = null;
  let activeFenceLen = 0;
  let inHtmlComment = false;

  for (const rawLine of lines) {
    // When not inside a multi-line HTML comment, handle fenced code blocks first so
    // HTML comments inside fenced code blocks cannot corrupt fence boundaries.
    if (!inHtmlComment) {
      const fenceMatch = FENCE_OPEN_RE.exec(rawLine);
      if (fenceMatch) {
        const marker = fenceMatch[1];
        const ch = marker[0] as "`" | "~";
        const len = marker.length;
        const rest = rawLine.slice(fenceMatch[0].length);
        if (activeFenceChar === null) {
          // CommonMark §4.5: backtick fence info strings cannot contain backticks
          // (so single-line inline code like ```const x = 1``` does not open a fence).
          if (ch === "~" || !rest.includes("`")) {
            activeFenceChar = ch;
            activeFenceLen = len;
            continue;
          }
        } else if (ch === activeFenceChar && len >= activeFenceLen && rest.trim().length === 0) {
          activeFenceChar = null;
          activeFenceLen = 0;
          continue;
        }
      }
    }

    if (activeFenceChar !== null) {
      continue;
    }

    const stripped = stripHtmlCommentsFromLine(rawLine, inHtmlComment);
    inHtmlComment = stripped.inHtmlComment;
    const line = stripped.cleaned;

    const match = CHECKBOX_LINE_RE.exec(line);
    if (!match) {
      continue;
    }

    const completed = match[1].toLowerCase() === "x";
    const cleanedTitle = normalizeChecklistTitle(match[2]);
    if (!cleanedTitle) {
      continue;
    }

    items.push({ title: cleanedTitle, completed });
    if (items.length >= MAX_CHECKLIST_ITEMS) {
      break;
    }
  }

  return items;
}

/** Deterministic compact fingerprint (length + FNV-1a 32-bit hex) for change detection. */
export function hashText(text: string): string {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return `${text.length}:${(hash >>> 0).toString(16)}`;
}

/** Truncates overly long text cleanly while keeping the result bounded. */
export function truncateText(text: string, maxChars: number, suffix = "…"): string {
  if (text.length <= maxChars) {
    return text;
  }
  const budget = Math.max(0, maxChars - suffix.length);
  return `${text.slice(0, budget).trimEnd()}${suffix}`;
}

function normalizeChecklistTitle(raw: string): string {
  const collapsed = raw.replace(/\s+/g, " ").trim();
  if (!collapsed) {
    return "";
  }
  if (collapsed.length <= MAX_CHECKLIST_TITLE_LEN) {
    return collapsed;
  }
  return `${collapsed.slice(0, MAX_CHECKLIST_TITLE_LEN - 1).trimEnd()}…`;
}

/**
 * Computes a deterministic string fingerprint for a checklist so re-syncs only
 * overwrite a Fern task's native checklist when the GitHub checklist actually changed.
 */
export function hashChecklist(items: readonly GitHubChecklistItem[]): string {
  if (items.length === 0) {
    return "";
  }
  return items.map((item) => `${item.completed ? "1" : "0"}:${item.title}`).join("\n");
}

/**
 * Normalizes a GitHub label name into a Fern-friendly tag name with optional prefix.
 */
export function normalizeLabelToTag(labelName: string, prefix = ""): string {
  const cleaned = labelName
    .trim()
    .replace(/\s+/g, "-")
    .replace(/^#+/, "");
  if (!cleaned) {
    return "";
  }
  const cleanPrefix = prefix.trim();
  return cleanPrefix ? `${cleanPrefix}${cleaned}` : cleaned;
}

/**
 * Merges GitHub label tags into a task's existing tags while preserving user-defined
 * personal tags that were not previously managed by GitHub sync.
 */
export function mergeSyncedTags(
  existingTags: readonly string[],
  previousSyncedLabels: readonly string[],
  nextSyncedLabels: readonly string[],
): string[] {
  const prevLower = new Set(previousSyncedLabels.map((t) => t.toLowerCase()));
  const result: string[] = [];
  const seen = new Set<string>();

  for (const tag of existingTags) {
    const trimmed = tag.trim();
    if (!trimmed) continue;
    const lower = trimmed.toLowerCase();
    if (prevLower.has(lower)) {
      continue;
    }
    if (!seen.has(lower)) {
      seen.add(lower);
      result.push(trimmed);
    }
  }

  for (const tag of nextSyncedLabels) {
    const trimmed = tag.trim();
    if (!trimmed) continue;
    const lower = trimmed.toLowerCase();
    if (!seen.has(lower)) {
      seen.add(lower);
      result.push(trimmed);
    }
  }

  return result;
}

/** Returns local calendar date formatted as `YYYY-MM-DD`. */
export function todayLocalIso(now: Date = new Date()): string {
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

/** Formats an ISO timestamp or epoch ms into a compact relative age (`just now`, `4m ago`, `2h ago`, `3d ago`). */
export function formatRelativeTime(isoOrMs: string | number | null | undefined, nowMs = Date.now()): string {
  if (isoOrMs === null || isoOrMs === undefined || isoOrMs === "") {
    return "never";
  }
  const ts = typeof isoOrMs === "number" ? isoOrMs : Date.parse(isoOrMs);
  if (!Number.isFinite(ts)) {
    return "";
  }
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 45) return "just now";
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHours = Math.floor(diffMin / 60);
  if (diffHours < 24) return `${diffHours}h ago`;
  const diffDays = Math.floor(diffHours / 24);
  if (diffDays < 30) return `${diffDays}d ago`;
  const d = new Date(ts);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** Picks a deterministic accent hex color for a repository list. */
const REPO_COLORS = [
  "#2563eb",
  "#7c3aed",
  "#0891b2",
  "#059669",
  "#d97706",
  "#dc2626",
  "#db2777",
  "#4f46e5",
] as const;

export function pickRepoColor(repo: string): string {
  let hash = 2166136261;
  const lower = repo.trim().toLowerCase();
  for (let i = 0; i < lower.length; i += 1) {
    hash ^= lower.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return REPO_COLORS[(hash >>> 0) % REPO_COLORS.length];
}

export function normalizeHexColor(raw: string | null | undefined): string | undefined {
  if (!raw) return undefined;
  const clean = raw.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{6}$/.test(clean) || /^[0-9a-fA-F]{3}$/.test(clean)) {
    return `#${clean}`;
  }
  return undefined;
}
