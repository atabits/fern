// src/index.tsx
import fern4 from "fern";

// ../../sdk/fern-sdk/src/index.ts
import fern from "fern";
import * as ui2 from "fern:ui";

// ../../sdk/fern-sdk/src/jsx-runtime.ts
import * as ui from "fern:ui";
var FRAGMENT_REGISTRY_SYM = Symbol.for("@fern/sdk/fragmentRegistry");
var globalStore = globalThis;
var fragmentRegistry = globalStore[FRAGMENT_REGISTRY_SYM] ?? (globalStore[FRAGMENT_REGISTRY_SYM] = /* @__PURE__ */ new WeakMap());
function unwrapFragment(node) {
  return fragmentRegistry.get(node);
}
function normalizeChildren(children) {
  const out = [];
  let textBuffer = "";
  let hasBufferedText = false;
  const flushText = () => {
    if (hasBufferedText) {
      out.push(ui.text({ text: textBuffer }));
      textBuffer = "";
      hasBufferedText = false;
    }
  };
  const visit = (item) => {
    if (item === null || item === void 0 || typeof item === "boolean") {
      return;
    }
    if (Array.isArray(item)) {
      for (const child of item) {
        visit(child);
      }
      return;
    }
    if (typeof item === "string" || typeof item === "number") {
      textBuffer += String(item);
      hasBufferedText = true;
      return;
    }
    if (typeof item === "object") {
      const fragChildren = fragmentRegistry.get(item);
      if (fragChildren) {
        flushText();
        out.push(...fragChildren);
        return;
      }
      flushText();
      out.push(item);
    }
  };
  visit(children);
  flushText();
  return out;
}
function joinTextChildren(children) {
  let result = "";
  let seen = false;
  const visit = (item) => {
    if (item === null || item === void 0 || typeof item === "boolean") {
      return;
    }
    if (Array.isArray(item)) {
      for (const child of item) {
        visit(child);
      }
      return;
    }
    if (typeof item === "string" || typeof item === "number") {
      result += String(item);
      seen = true;
    }
  };
  visit(children);
  return seen ? result : void 0;
}
function pickDefined(source, keys) {
  const out = {};
  for (const key of keys) {
    const val = source[key];
    if (val !== void 0) {
      out[key] = val;
    }
  }
  return out;
}
function Fragment(props) {
  const flat = normalizeChildren(props?.children);
  const node = ui.vstack({ gap: flat.length === 0 ? 0 : 8 }, flat);
  fragmentRegistry.set(node, flat);
  return node;
}
function makeLayoutBuilder(fn, allowedKeys) {
  return (props) => {
    const clean = pickDefined(props, allowedKeys);
    const children = normalizeChildren(props.children);
    return fn(clean, children);
  };
}
function makeSimpleBuilder(fn, allowedKeys) {
  return (props) => fn(pickDefined(props, allowedKeys));
}
function makeTextLikeBuilder(fn, primaryKey, extraKeys) {
  return (props) => {
    const clean = pickDefined(props, extraKeys);
    const explicit = props[primaryKey];
    const resolved = explicit !== void 0 ? String(explicit) : joinTextChildren(props.children) ?? "";
    clean[primaryKey] = resolved;
    return fn(clean);
  };
}
var uiBuilders = {
  vstack: makeLayoutBuilder(ui.vstack, ["gap", "padding", "align"]),
  hstack: makeLayoutBuilder(ui.hstack, ["gap", "padding", "align", "justify", "wrap"]),
  grid: makeLayoutBuilder(ui.grid, ["cols", "gap"]),
  scroll: makeLayoutBuilder(
    ui.scroll,
    ["key", "maxHeight", "child"]
  ),
  card: makeLayoutBuilder(ui.card, ["title", "subtitle", "padding"]),
  section: makeLayoutBuilder(
    ui.section,
    ["title", "subtitle"]
  ),
  divider: () => ui.divider(),
  spacer: (props) => ui.spacer(props.size !== void 0 ? { size: Number(props.size) } : void 0),
  heading: makeTextLikeBuilder(ui.heading, "text", ["level"]),
  text: makeTextLikeBuilder(ui.text, "text", ["muted", "weight", "color", "size"]),
  markdown: makeTextLikeBuilder(ui.markdown, "content", []),
  keyValue: makeSimpleBuilder(ui.keyValue, ["label", "value", "muted"]),
  badge: makeTextLikeBuilder(ui.badge, "label", ["color"]),
  progress: makeSimpleBuilder(ui.progress, ["value", "label", "color"]),
  donut: makeSimpleBuilder(ui.donut, ["value", "label", "size", "color"]),
  emptyState: makeSimpleBuilder(ui.emptyState, [
    "icon",
    "title",
    "subtitle",
    "actionLabel",
    "onAction"
  ]),
  svg: makeSimpleBuilder(ui.svg, ["content", "width", "height"]),
  button: makeTextLikeBuilder(ui.button, "label", [
    "variant",
    "size",
    "icon",
    "disabled",
    "loading",
    "onClick"
  ]),
  iconButton: makeSimpleBuilder(ui.iconButton, ["icon", "tooltip", "disabled", "onClick"]),
  input: (props) => {
    const clean = pickDefined(props, [
      "key",
      "value",
      "revision",
      "placeholder",
      "disabled",
      "onChange",
      "onSubmit"
    ]);
    if (clean.value === void 0) {
      clean.value = "";
    }
    return ui.input(clean);
  },
  textArea: (props) => {
    const clean = pickDefined(props, [
      "key",
      "value",
      "revision",
      "rows",
      "placeholder",
      "disabled",
      "onChange"
    ]);
    if (clean.value === void 0) {
      clean.value = "";
    }
    return ui.textArea(clean);
  },
  select: (props) => {
    const clean = pickDefined(props, ["key", "value", "options", "disabled", "onChange"]);
    if (clean.value === void 0) {
      clean.value = "";
    }
    return ui.select(clean);
  },
  checkbox: makeSimpleBuilder(ui.checkbox, ["key", "checked", "label", "disabled", "onChange"]),
  switch: makeSimpleBuilder(ui.toggle, ["key", "checked", "label", "disabled", "onChange"]),
  segmentedTabs: makeSimpleBuilder(ui.segmentedTabs, ["key", "value", "options", "onChange"]),
  listItem: makeSimpleBuilder(ui.listItem, [
    "key",
    "title",
    "subtitle",
    "badge",
    "trailing",
    "selected",
    "onClick"
  ])
};
var INTRINSIC_BUILDERS = {
  vstack: uiBuilders.vstack,
  hstack: uiBuilders.hstack,
  grid: uiBuilders.grid,
  scroll: uiBuilders.scroll,
  card: uiBuilders.card,
  section: uiBuilders.section,
  divider: uiBuilders.divider,
  spacer: uiBuilders.spacer,
  heading: uiBuilders.heading,
  text: uiBuilders.text,
  markdown: uiBuilders.markdown,
  keyValue: uiBuilders.keyValue,
  key_value: uiBuilders.keyValue,
  badge: uiBuilders.badge,
  progress: uiBuilders.progress,
  donut: uiBuilders.donut,
  emptyState: uiBuilders.emptyState,
  empty_state: uiBuilders.emptyState,
  svg: uiBuilders.svg,
  button: uiBuilders.button,
  iconButton: uiBuilders.iconButton,
  icon_button: uiBuilders.iconButton,
  input: uiBuilders.input,
  textArea: uiBuilders.textArea,
  text_area: uiBuilders.textArea,
  select: uiBuilders.select,
  checkbox: uiBuilders.checkbox,
  switch: uiBuilders.switch,
  toggle: uiBuilders.switch,
  segmentedTabs: uiBuilders.segmentedTabs,
  segmented_tabs: uiBuilders.segmentedTabs,
  listItem: uiBuilders.listItem,
  list_item: uiBuilders.listItem
};
function jsx(type, props, key) {
  const rawProps = props ?? {};
  const mergedProps = key !== void 0 && key !== null && rawProps.key === void 0 ? { ...rawProps, key: String(key) } : rawProps;
  if (typeof type === "function") {
    const rendered = type(mergedProps);
    if (rendered === null || rendered === void 0 || typeof rendered === "boolean") {
      return Fragment({ children: [] });
    }
    return rendered;
  }
  if (typeof type === "string") {
    const builder = INTRINSIC_BUILDERS[type];
    if (!builder) {
      throw new Error(
        `Unknown Fern UI element "<${type}>". Fern QuickJS plugins have no browser DOM; use Fern components such as <VStack>, <Text>, or <Button>.`
      );
    }
    return builder(mergedProps);
  }
  throw new Error(`Unsupported JSX element type: ${String(type)}`);
}
var jsxs = jsx;

// ../../sdk/fern-sdk/src/index.ts
function VStack(props) {
  return uiBuilders.vstack(props);
}
function HStack(props) {
  return uiBuilders.hstack(props);
}
function Scroll(props) {
  return uiBuilders.scroll(props);
}
function Card(props) {
  return uiBuilders.card(props);
}
function Section(props) {
  return uiBuilders.section(props);
}
function Divider(_props) {
  return uiBuilders.divider();
}
function Spacer(props) {
  return uiBuilders.spacer(props ?? {});
}
function Heading(props) {
  return uiBuilders.heading(props);
}
function Text(props) {
  return uiBuilders.text(props);
}
function Markdown(props) {
  return uiBuilders.markdown(props);
}
function KeyValue(props) {
  return uiBuilders.keyValue(props);
}
function Badge(props) {
  return uiBuilders.badge(props);
}
function Progress(props) {
  return uiBuilders.progress(props);
}
function EmptyState(props) {
  return uiBuilders.emptyState(props);
}
function Svg(props) {
  return uiBuilders.svg(props);
}
function Button(props) {
  return uiBuilders.button(props);
}
function IconButton(props) {
  return uiBuilders.iconButton(props);
}
function Input(props) {
  return uiBuilders.input(props);
}
function TextArea(props) {
  return uiBuilders.textArea(props);
}
function Select(props) {
  return uiBuilders.select(props);
}
function Checkbox(props) {
  return uiBuilders.checkbox(props);
}
function SegmentedTabs(props) {
  return uiBuilders.segmentedTabs(props);
}
function ListItem(props) {
  return uiBuilders.listItem(props);
}
var MAX_RENDER_PASSES = 25;
var hookContextStack = [];
function currentContext(hookName) {
  const ctx = hookContextStack[hookContextStack.length - 1];
  if (!ctx) {
    throw new Error(
      `${hookName}() must be called synchronously inside a component wrapped by defineView().`
    );
  }
  return ctx;
}
function depsEqual(prev, next) {
  if (prev === void 0 || next === void 0 || prev.length !== next.length) {
    return false;
  }
  for (let i = 0; i < prev.length; i += 1) {
    if (!Object.is(prev[i], next[i])) {
      return false;
    }
  }
  return true;
}
function claimSlot(ctx, expectedKind, init) {
  const idx = ctx.hookIndex;
  ctx.hookIndex += 1;
  if (idx >= ctx.hooks.length) {
    const slot = init();
    ctx.hooks.push(slot);
    return slot;
  }
  const existing = ctx.hooks[idx];
  if (existing.kind !== expectedKind) {
    throw new Error(
      `Hook order changed between renders: expected "${existing.kind}" at slot ${idx}, got "${expectedKind}". Do not call hooks conditionally or inside loops.`
    );
  }
  return existing;
}
function useState(initialValue) {
  const ctx = currentContext("useState");
  const slot = claimSlot(ctx, "state", () => {
    const slotGeneration = ctx.generation;
    const resolved = typeof initialValue === "function" ? initialValue() : initialValue;
    const created = {
      kind: "state",
      value: resolved,
      setter: (action) => {
        if (!ctx.mounted || ctx.generation !== slotGeneration) {
          return;
        }
        const next = typeof action === "function" ? action(created.value) : action;
        if (Object.is(created.value, next)) {
          return;
        }
        created.value = next;
        ctx.dirty = true;
        if (!ctx.isRendering && !ctx.isFlushingEffects) {
          ctx.onInvalidate?.();
        }
      }
    };
    return created;
  });
  return [slot.value, slot.setter];
}
function useEffect(effect, deps) {
  const ctx = currentContext("useEffect");
  const isFirst = ctx.hookIndex >= ctx.hooks.length;
  const slot = claimSlot(ctx, "effect", () => ({
    kind: "effect",
    deps: void 0,
    cleanup: void 0
  }));
  if (isFirst || !depsEqual(slot.deps, deps)) {
    ctx.pendingEffects.push({ slot, effect, deps });
  }
}
function useRef(initialValue) {
  const ctx = currentContext("useRef");
  const slot = claimSlot(ctx, "ref", () => ({
    kind: "ref",
    ref: { current: initialValue }
  }));
  return slot.ref;
}
function finalizeRootNode(raw) {
  if (!raw || typeof raw !== "object") {
    return ui2.vstack({ gap: 0 }, []);
  }
  const fragChildren = unwrapFragment(raw);
  if (fragChildren) {
    if (fragChildren.length === 0) {
      return ui2.vstack({ gap: 0 }, []);
    }
    if (fragChildren.length === 1) {
      return fragChildren[0];
    }
    return ui2.vstack({ gap: 8 }, fragChildren);
  }
  return raw;
}
function cleanupAllEffects(ctx) {
  let firstError;
  let hasError = false;
  for (const slot of ctx.hooks) {
    if (slot.kind === "effect" && slot.cleanup) {
      const cleanup = slot.cleanup;
      slot.cleanup = void 0;
      try {
        cleanup();
      } catch (err) {
        if (!hasError) {
          firstError = err;
          hasError = true;
        }
      }
    }
  }
  if (hasError) {
    throw firstError;
  }
}
function defineView(component, options) {
  const ctx = {
    hooks: [],
    hookIndex: 0,
    pendingEffects: [],
    dirty: false,
    isRendering: false,
    isFlushingEffects: false,
    mounted: false,
    generation: 0,
    onInvalidate: options?.onInvalidate
  };
  return {
    mount() {
      ctx.mounted = false;
      ctx.generation += 1;
      try {
        cleanupAllEffects(ctx);
      } finally {
        ctx.hooks = [];
        ctx.pendingEffects = [];
        ctx.dirty = false;
        ctx.mounted = true;
      }
    },
    render() {
      if (!ctx.mounted) {
        ctx.generation += 1;
        ctx.mounted = true;
      }
      let result;
      for (let pass = 0; pass < MAX_RENDER_PASSES; pass += 1) {
        ctx.dirty = false;
        ctx.hookIndex = 0;
        ctx.pendingEffects = [];
        ctx.isRendering = true;
        hookContextStack.push(ctx);
        try {
          result = component();
        } finally {
          hookContextStack.pop();
          ctx.isRendering = false;
        }
        const effects = ctx.pendingEffects;
        ctx.pendingEffects = [];
        if (effects.length > 0) {
          ctx.isFlushingEffects = true;
          try {
            for (const item of effects) {
              if (!ctx.mounted) {
                break;
              }
              if (item.slot.cleanup) {
                const prevCleanup = item.slot.cleanup;
                item.slot.cleanup = void 0;
                prevCleanup();
              }
              const nextCleanup = item.effect();
              item.slot.deps = item.deps;
              if (typeof nextCleanup === "function") {
                if (ctx.mounted) {
                  item.slot.cleanup = nextCleanup;
                } else {
                  nextCleanup();
                }
              }
            }
          } finally {
            ctx.isFlushingEffects = false;
          }
        }
        if (!ctx.dirty || !ctx.mounted) {
          return finalizeRootNode(result);
        }
      }
      throw new Error(
        `Too many re-renders in defineView (exceeded ${MAX_RENDER_PASSES} passes). Check for unconditional state updates during render or useEffect.`
      );
    },
    unmount() {
      ctx.mounted = false;
      ctx.generation += 1;
      try {
        cleanupAllEffects(ctx);
      } finally {
        ctx.hooks = [];
        ctx.pendingEffects = [];
        ctx.dirty = false;
      }
    }
  };
}
var activeModalSession = null;
function closeModalView() {
  if (activeModalSession) {
    activeModalSession.close(true);
  } else {
    fern.ui.closeModal();
  }
}
function openModalView(title, component) {
  if (activeModalSession) {
    activeModalSession.close(false);
  }
  let closed = false;
  let view;
  const pushRender = () => {
    if (closed) {
      return;
    }
    const tree = view.render();
    if (!closed) {
      fern.ui.openModal(title, tree);
    }
  };
  const close = (notifyHost = true) => {
    if (closed) {
      return;
    }
    closed = true;
    if (activeModalSession === session) {
      activeModalSession = null;
    }
    try {
      view.unmount();
    } finally {
      if (notifyHost) {
        fern.ui.closeModal();
      }
    }
  };
  const controls = { close: () => close(true) };
  view = defineView(() => component(controls), {
    onInvalidate: () => {
      pushRender();
    }
  });
  const session = { close };
  activeModalSession = session;
  try {
    view.mount();
    pushRender();
  } catch (err) {
    close(false);
    throw err;
  }
  return {
    refresh: pushRender,
    close: () => close(true)
  };
}

// src/markdown.ts
var MAX_CHECKLIST_ITEMS = 50;
var MAX_CHECKLIST_TITLE_LEN = 240;
var FENCE_OPEN_RE = /^\s{0,3}(`{3,}|~{3,})/;
var CHECKBOX_LINE_RE = /^\s*(?:[-*+]|\d+[.)])\s+\[([ xX])\]\s+(.+?)\s*$/;
function stripHtmlCommentsFromLine(line, inHtmlComment) {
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
function extractMarkdownChecklist(body) {
  if (!body || !body.includes("[")) {
    return [];
  }
  const lines = body.split(/\r?\n/);
  const items = [];
  let activeFenceChar = null;
  let activeFenceLen = 0;
  let inHtmlComment = false;
  for (const rawLine of lines) {
    if (!inHtmlComment) {
      const fenceMatch = FENCE_OPEN_RE.exec(rawLine);
      if (fenceMatch) {
        const marker = fenceMatch[1];
        const ch = marker[0];
        const len = marker.length;
        const rest = rawLine.slice(fenceMatch[0].length);
        if (activeFenceChar === null) {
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
function hashText(text2) {
  let hash = 2166136261;
  for (let i = 0; i < text2.length; i += 1) {
    hash ^= text2.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return `${text2.length}:${(hash >>> 0).toString(16)}`;
}
function truncateText(text2, maxChars, suffix = "\u2026") {
  if (text2.length <= maxChars) {
    return text2;
  }
  const budget = Math.max(0, maxChars - suffix.length);
  return `${text2.slice(0, budget).trimEnd()}${suffix}`;
}
function normalizeChecklistTitle(raw) {
  const collapsed = raw.replace(/\s+/g, " ").trim();
  if (!collapsed) {
    return "";
  }
  if (collapsed.length <= MAX_CHECKLIST_TITLE_LEN) {
    return collapsed;
  }
  return `${collapsed.slice(0, MAX_CHECKLIST_TITLE_LEN - 1).trimEnd()}\u2026`;
}
function hashChecklist(items) {
  if (items.length === 0) {
    return "";
  }
  return items.map((item) => `${item.completed ? "1" : "0"}:${item.title}`).join("\n");
}
function normalizeLabelToTag(labelName, prefix = "") {
  const cleaned = labelName.trim().replace(/\s+/g, "-").replace(/^#+/, "");
  if (!cleaned) {
    return "";
  }
  const cleanPrefix = prefix.trim();
  return cleanPrefix ? `${cleanPrefix}${cleaned}` : cleaned;
}
function mergeSyncedTags(existingTags, previousSyncedLabels, nextSyncedLabels) {
  const prevLower = new Set(previousSyncedLabels.map((t) => t.toLowerCase()));
  const result = [];
  const seen = /* @__PURE__ */ new Set();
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
function todayLocalIso(now = /* @__PURE__ */ new Date()) {
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}
function formatRelativeTime(isoOrMs, nowMs = Date.now()) {
  if (isoOrMs === null || isoOrMs === void 0 || isoOrMs === "") {
    return "never";
  }
  const ts = typeof isoOrMs === "number" ? isoOrMs : Date.parse(isoOrMs);
  if (!Number.isFinite(ts)) {
    return "";
  }
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1e3));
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
var REPO_COLORS = [
  "#2563eb",
  "#7c3aed",
  "#0891b2",
  "#059669",
  "#d97706",
  "#dc2626",
  "#db2777",
  "#4f46e5"
];
function pickRepoColor(repo) {
  let hash = 2166136261;
  const lower = repo.trim().toLowerCase();
  for (let i = 0; i < lower.length; i += 1) {
    hash ^= lower.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return REPO_COLORS[(hash >>> 0) % REPO_COLORS.length];
}
function normalizeHexColor(raw) {
  if (!raw) return void 0;
  const clean = raw.trim().replace(/^#/, "");
  if (/^[0-9a-fA-F]{6}$/.test(clean) || /^[0-9a-fA-F]{3}$/.test(clean)) {
    return `#${clean}`;
  }
  return void 0;
}

// src/settings.ts
var PAT_SECRET_KEY = "token";
var OAUTH_ACCESS_TOKEN_KEY = "oauth_access_token";
var OAUTH_REFRESH_TOKEN_KEY = "oauth_refresh_token";
var OAUTH_CLIENT_SECRET_KEY = "oauth_client_secret";
var GITHUB_OAUTH_REDIRECT_URI = "http://127.0.0.1:18481/callback";
function readString(raw, fallback = "") {
  return typeof raw === "string" ? raw : fallback;
}
function readBool(raw, fallback) {
  return typeof raw === "boolean" ? raw : fallback;
}
function readNumber(raw, fallback, min, max) {
  const num = typeof raw === "number" && Number.isFinite(raw) ? raw : fallback;
  return Math.min(max, Math.max(min, num));
}
function parseReposFilter(raw) {
  const seen = /* @__PURE__ */ new Set();
  const out = [];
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
function matchesRepoFilter(repo, allowlist) {
  if (allowlist.length === 0) {
    return true;
  }
  return allowlist.includes(repo.trim().toLowerCase());
}
function readSettings(host, overrideAll) {
  const all = overrideAll ?? host.settings.all();
  const rawAuthMode = readString(all.auth_mode, "pat").trim().toLowerCase();
  const authMode = rawAuthMode === "oauth" ? "oauth" : "pat";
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
    reopenIssueOnReopen: readBool(all.reopen_issue_on_reopen, false)
  };
}
function hasAuthCredentials(host, settings) {
  if (settings.authMode === "oauth") {
    return host.settings.hasSecret(OAUTH_ACCESS_TOKEN_KEY);
  }
  return host.settings.hasSecret(PAT_SECRET_KEY);
}
function resolveAuthHeaderValue(settings) {
  if (settings.authMode === "oauth") {
    return `Bearer \${secret:${OAUTH_ACCESS_TOKEN_KEY}}`;
  }
  return `Bearer \${secret:${PAT_SECRET_KEY}}`;
}
function canRefreshOAuthToken(host, settings) {
  return settings.authMode === "oauth" && settings.oauthClientId.length > 0 && host.settings.hasSecret(OAUTH_REFRESH_TOKEN_KEY);
}

// src/github_api.ts
var API_BASE = "https://api.github.com";
var GITHUB_API_VERSION = "2022-11-28";
var GITHUB_OAUTH_AUTHORIZE_URL = "https://github.com/login/oauth/authorize";
var GITHUB_OAUTH_TOKEN_URL = "https://github.com/login/oauth/access_token";
var GITHUB_OAUTH_SCOPES = ["repo", "notifications", "read:user"];
var MAX_STORED_BODY_CHARS = 24e3;
var MAX_ISSUES_PAGES = 3;
var MAX_SEARCH_PAGES = 2;
var MAX_NOTIFICATIONS_PAGES = 2;
var MAX_CHECK_RUNS_PAGES = 2;
var MAX_SEARCH_REPO_QUALIFIERS = 10;
function parseLinkHeader(header) {
  const links = {};
  if (!header) {
    return links;
  }
  const re = /<([^>]+)>\s*;\s*rel="([^"]+)"/g;
  let match;
  while ((match = re.exec(header)) !== null) {
    const url = match[1].trim();
    const rel = match[2].trim().toLowerCase();
    if (rel && url.startsWith(`${API_BASE}/`)) {
      links[rel] = url;
    }
  }
  return links;
}
var GitHubApiError = class extends Error {
  status;
  isRateLimit;
  isAuthError;
  constructor(message, status, isRateLimit = false) {
    super(message);
    this.name = "GitHubApiError";
    this.status = status;
    this.isRateLimit = isRateLimit;
    this.isAuthError = status === 401;
  }
};
function makeWorkItemKey(kind, repo, number) {
  return `${kind}:${repo.toLowerCase()}#${number}`;
}
function splitRepoFullName(repo) {
  const clean = repo.trim().replace(/^\/+|\/+$/g, "");
  const slash = clean.indexOf("/");
  if (slash <= 0 || slash === clean.length - 1) {
    return { owner: clean, repoName: "" };
  }
  return {
    owner: clean.slice(0, slash),
    repoName: clean.slice(slash + 1)
  };
}
function extractRepoFullName(raw) {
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
function parseNotificationSubjectTarget(subjectApiUrl, repoHtmlUrl, subjectType) {
  const fallbackUrl = repoHtmlUrl && /^https?:\/\//i.test(repoHtmlUrl) ? repoHtmlUrl : "https://github.com/notifications";
  if (!subjectApiUrl) {
    return { htmlUrl: fallbackUrl, subjectNumber: null };
  }
  const issueMatch = /\/repos\/([^/]+\/[^/]+)\/issues\/(\d+)(?:$|\?)/i.exec(subjectApiUrl);
  if (issueMatch) {
    const num = Number(issueMatch[2]);
    return {
      htmlUrl: `https://github.com/${issueMatch[1]}/issues/${num}`,
      subjectNumber: Number.isFinite(num) ? num : null
    };
  }
  const prMatch = /\/repos\/([^/]+\/[^/]+)\/pulls\/(\d+)(?:$|\?)/i.exec(subjectApiUrl);
  if (prMatch) {
    const num = Number(prMatch[2]);
    return {
      htmlUrl: `https://github.com/${prMatch[1]}/pull/${num}`,
      subjectNumber: Number.isFinite(num) ? num : null
    };
  }
  const commitMatch = /\/repos\/([^/]+\/[^/]+)\/commits\/([0-9a-fA-F]+)(?:$|\?)/i.exec(subjectApiUrl);
  if (commitMatch) {
    return {
      htmlUrl: `https://github.com/${commitMatch[1]}/commit/${commitMatch[2]}`,
      subjectNumber: null
    };
  }
  const discussionMatch = /\/repos\/([^/]+\/[^/]+)\/discussions\/(\d+)(?:$|\?)/i.exec(subjectApiUrl);
  if (discussionMatch) {
    const num = Number(discussionMatch[2]);
    return {
      htmlUrl: `https://github.com/${discussionMatch[1]}/discussions/${num}`,
      subjectNumber: Number.isFinite(num) ? num : null
    };
  }
  if (subjectType.toLowerCase() === "release") {
    const relMatch = /\/repos\/([^/]+\/[^/]+)\/releases\//i.exec(subjectApiUrl);
    if (relMatch) {
      return {
        htmlUrl: `https://github.com/${relMatch[1]}/releases`,
        subjectNumber: null
      };
    }
  }
  if (subjectType.toLowerCase() === "checksuite") {
    const csMatch = /\/repos\/([^/]+\/[^/]+)\//i.exec(subjectApiUrl);
    if (csMatch) {
      return {
        htmlUrl: `https://github.com/${csMatch[1]}/actions`,
        subjectNumber: null
      };
    }
  }
  return { htmlUrl: fallbackUrl, subjectNumber: null };
}
function normalizeGitHubWorkItem(raw, kindOverride) {
  const num = typeof raw.number === "number" ? raw.number : Number(raw.number);
  if (!Number.isFinite(num) || num <= 0) {
    return null;
  }
  const kind = kindOverride ?? (raw.pull_request ? "pr" : "issue");
  const repo = extractRepoFullName(raw);
  const { owner, repoName } = splitRepoFullName(repo);
  const labels = [];
  if (Array.isArray(raw.labels)) {
    for (const lbl of raw.labels) {
      if (typeof lbl === "string") {
        if (lbl.trim()) labels.push({ name: lbl.trim(), color: "" });
      } else if (lbl && typeof lbl.name === "string" && lbl.name.trim()) {
        labels.push({
          name: lbl.name.trim(),
          color: typeof lbl.color === "string" ? lbl.color.trim() : ""
        });
      }
    }
  }
  const assignees = Array.isArray(raw.assignees) ? raw.assignees.map((a) => typeof a?.login === "string" ? a.login : "").filter((s) => s.length > 0) : [];
  const state = raw.state === "closed" ? "closed" : "open";
  const htmlUrl = typeof raw.html_url === "string" && /^https?:\/\//i.test(raw.html_url) ? raw.html_url : `https://github.com/${repo}/${kind === "pr" ? "pull" : "issues"}/${num}`;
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
    updatedAt: typeof raw.updated_at === "string" ? raw.updated_at : ""
  };
}
function normalizeGitHubNotification(raw) {
  const threadId = typeof raw.id === "string" ? raw.id.trim() : "";
  if (!threadId) {
    return null;
  }
  const repo = raw.repository?.full_name?.trim() || "unknown/repo";
  const { owner, repoName } = splitRepoFullName(repo);
  const subjectType = raw.subject?.type?.trim() || "Notification";
  const subjectTitle = raw.subject?.title?.trim() || "(Untitled notification)";
  const subjectApiUrl = typeof raw.subject?.url === "string" && raw.subject.url.trim().length > 0 ? raw.subject.url.trim() : null;
  const repoHtmlUrl = raw.repository?.html_url?.trim() || `https://github.com/${repo}`;
  const { htmlUrl, subjectNumber } = parseNotificationSubjectTarget(
    subjectApiUrl,
    repoHtmlUrl,
    subjectType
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
    htmlUrl
  };
}
function parseRateLimitWithResource(headers, nowMs = Date.now()) {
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
      updatedAt: nowMs
    }
  };
}
function aggregateCiSummary(checkRuns, commitStatuses, warning = null) {
  const latestByName = /* @__PURE__ */ new Map();
  for (const run of checkRuns) {
    const name = run.name?.trim();
    if (!name) continue;
    const prev = latestByName.get(name);
    if (!prev || (run.id ?? 0) >= (prev.id ?? 0)) {
      latestByName.set(name, run);
    }
  }
  const checks = [];
  for (const run of latestByName.values()) {
    const name = run.name?.trim() || "check";
    const status = (run.status ?? "").toLowerCase();
    const conclusion = (run.conclusion ?? "").toLowerCase();
    let state;
    let detail;
    if (status !== "completed") {
      state = "pending";
      detail = status || "queued";
    } else if (conclusion === "success") {
      state = "passing";
      detail = "success";
    } else if (conclusion === "failure" || conclusion === "timed_out" || conclusion === "action_required" || conclusion === "cancelled" || conclusion === "startup_failure") {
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
      url: typeof run.html_url === "string" ? run.html_url : null
    });
  }
  const seenNames = new Set(checks.map((c) => c.name.toLowerCase()));
  for (const st of commitStatuses) {
    const context = st.context?.trim();
    if (!context || seenNames.has(context.toLowerCase())) {
      continue;
    }
    const rawState = (st.state ?? "").toLowerCase();
    let state;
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
      url: typeof st.target_url === "string" ? st.target_url : null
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
  let overall;
  if (failed > 0) overall = "failing";
  else if (pending > 0) overall = "pending";
  else if (passed > 0) overall = "passing";
  else if (neutral > 0) overall = "neutral";
  else overall = "none";
  const order = {
    failing: 0,
    pending: 1,
    passing: 2,
    neutral: 3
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
    warning
  };
}
function encodeRepoPath(owner, repoName) {
  return `${encodeURIComponent(owner)}/${encodeURIComponent(repoName)}`;
}
function parseErrorMessage(resp) {
  try {
    const parsed = resp.json();
    if (parsed && typeof parsed.message === "string" && parsed.message.trim()) {
      const extra = Array.isArray(parsed.errors) && parsed.errors[0]?.message ? ` (${parsed.errors[0].message})` : "";
      return `${parsed.message.trim()}${extra}`;
    }
  } catch {
  }
  const text2 = resp.text().trim();
  if (text2) {
    return text2.slice(0, 180);
  }
  return `GitHub API returned HTTP ${resp.status}`;
}
var GitHubClient = class {
  host;
  store;
  constructor(host, store) {
    this.host = host;
    this.store = store;
  }
  async requestJson(settings, url, options = {}) {
    if (!hasAuthCredentials(this.host, settings)) {
      throw new GitHubApiError(
        settings.authMode === "oauth" ? "Not signed in with GitHub OAuth 2.0." : "GitHub Personal Access Token (PAT) is not configured in plugin settings.",
        401
      );
    }
    const method = (options.method ?? "GET").toUpperCase();
    const headers = {
      Accept: "application/vnd.github+json",
      "X-GitHub-Api-Version": GITHUB_API_VERSION,
      Authorization: resolveAuthHeaderValue(settings)
    };
    if (options.body !== void 0) {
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
      body: options.body !== void 0 ? JSON.stringify(options.body) : void 0,
      timeoutMs: 15e3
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
        headers: resp.headers
      };
    }
    if (resp.status === 401 && options.allowRetryRefresh !== false && canRefreshOAuthToken(this.host, settings)) {
      try {
        await this.refreshOAuthToken(settings);
        return this.requestJson(settings, url, {
          ...options,
          allowRetryRefresh: false
        });
      } catch (err) {
        if (err?.transient === false) {
          this.host.oauth.clearTokens([OAUTH_ACCESS_TOKEN_KEY, OAUTH_REFRESH_TOKEN_KEY]);
        }
      }
    }
    if (!resp.ok) {
      const msg = parseErrorMessage(resp);
      const retryAfterRaw = resp.headers["retry-after"];
      const retryAfterSec = retryAfterRaw ? Number(retryAfterRaw) : NaN;
      const isRateLimit = resp.status === 429 || resp.status === 403 && (resp.headers["x-ratelimit-remaining"] === "0" || msg.toLowerCase().includes("rate limit") || Number.isFinite(retryAfterSec));
      if (isRateLimit) {
        const waitSec = Number.isFinite(retryAfterSec) && retryAfterSec > 0 ? Math.min(3600, retryAfterSec) : 60;
        const blockedUntil = parsedRate && parsedRate.info.remaining === 0 && parsedRate.info.resetAtSec > 0 ? parsedRate.info.resetAtSec * 1e3 : Date.now() + waitSec * 1e3;
        this.store.update((cache) => {
          cache.rateLimitBlockedUntilMs = Math.max(cache.rateLimitBlockedUntilMs, blockedUntil);
        });
      }
      throw new GitHubApiError(`HTTP ${resp.status}: ${msg}`, resp.status, isRateLimit);
    }
    if (method === "GET" && options.etagKey && resp.headers["etag"]) {
      const nextEtag = resp.headers["etag"];
      this.store.update((cache) => {
        cache.etags[options.etagKey] = nextEtag;
      });
    }
    if (resp.status === 204 || resp.status === 205 || !resp.body.trim()) {
      return {
        notModified: false,
        data: null,
        status: resp.status,
        headers: resp.headers
      };
    }
    return {
      notModified: false,
      data: resp.json(),
      status: resp.status,
      headers: resp.headers
    };
  }
  async authorizeOAuth(settings) {
    if (!settings.oauthClientId) {
      throw new Error("Configure OAuth Client ID in plugin settings before signing in.");
    }
    const hasClientSecret = this.host.settings.hasSecret(OAUTH_CLIENT_SECRET_KEY);
    return this.host.oauth.authorize({
      authorizeUrl: GITHUB_OAUTH_AUTHORIZE_URL,
      tokenUrl: GITHUB_OAUTH_TOKEN_URL,
      clientId: settings.oauthClientId,
      clientSecretKey: hasClientSecret ? OAUTH_CLIENT_SECRET_KEY : void 0,
      scopes: GITHUB_OAUTH_SCOPES,
      redirectHost: "127.0.0.1",
      redirectPort: 18481,
      redirectPath: "/callback",
      tokenAuth: "body",
      pkce: true,
      saveAccessTokenAs: OAUTH_ACCESS_TOKEN_KEY,
      saveRefreshTokenAs: OAUTH_REFRESH_TOKEN_KEY,
      timeoutSec: 180
    });
  }
  async refreshOAuthToken(settings) {
    const hasClientSecret = this.host.settings.hasSecret(OAUTH_CLIENT_SECRET_KEY);
    return this.host.oauth.refresh({
      tokenUrl: GITHUB_OAUTH_TOKEN_URL,
      clientId: settings.oauthClientId,
      clientSecretKey: hasClientSecret ? OAUTH_CLIENT_SECRET_KEY : void 0,
      refreshTokenKey: OAUTH_REFRESH_TOKEN_KEY,
      tokenAuth: "body",
      saveAccessTokenAs: OAUTH_ACCESS_TOKEN_KEY,
      saveRefreshTokenAs: OAUTH_REFRESH_TOKEN_KEY
    });
  }
  logoutOAuth() {
    const removed = this.host.oauth.clearTokens([
      OAUTH_ACCESS_TOKEN_KEY,
      OAUTH_REFRESH_TOKEN_KEY
    ]);
    this.store.resetAccountData();
    return removed;
  }
  async fetchViewer(settings) {
    const res = await this.requestJson(settings, `${API_BASE}/user`, {
      etagKey: "viewer"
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
        htmlUrl: res.data.html_url || `https://github.com/${login}`
      }
    };
  }
  async fetchAssignedIssues(settings) {
    const url = `${API_BASE}/issues?filter=assigned&state=open&sort=updated&direction=desc&per_page=100`;
    const first = await this.requestJson(settings, url, {
      etagKey: "assigned_issues"
    });
    if (first.notModified || !first.data) {
      return { ...first, data: null };
    }
    const allRaw = [...first.data];
    let nextUrl = parseLinkHeader(first.headers["link"]).next;
    for (let page = 2; nextUrl && page <= MAX_ISSUES_PAGES; page += 1) {
      const pageRes = await this.requestJson(settings, nextUrl);
      if (pageRes.data && pageRes.data.length > 0) {
        allRaw.push(...pageRes.data);
      }
      nextUrl = parseLinkHeader(pageRes.headers["link"]).next;
    }
    const items = [];
    const seen = /* @__PURE__ */ new Set();
    for (const raw of allRaw) {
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
  buildSearchRepoQualifiers(reposFilter) {
    if (reposFilter.length === 0 || reposFilter.length > MAX_SEARCH_REPO_QUALIFIERS) {
      return { qualifier: "", etagSuffix: "" };
    }
    const sorted = [...reposFilter].sort();
    return {
      qualifier: ` ${sorted.map((r) => `repo:${r}`).join(" ")}`,
      etagSuffix: `:${sorted.join(",")}`
    };
  }
  async fetchSearchPrs(settings, baseQuery, etagBase) {
    const { qualifier, etagSuffix } = this.buildSearchRepoQualifiers(settings.reposFilter);
    const q = encodeURIComponent(`${baseQuery}${qualifier}`);
    const url = `${API_BASE}/search/issues?q=${q}&sort=updated&order=desc&per_page=50`;
    const first = await this.requestJson(settings, url, {
      etagKey: `${etagBase}${etagSuffix}`
    });
    if (first.notModified || !first.data) {
      return { ...first, data: null };
    }
    const allRaw = [...first.data.items ?? []];
    let nextUrl = parseLinkHeader(first.headers["link"]).next;
    for (let page = 2; nextUrl && page <= MAX_SEARCH_PAGES; page += 1) {
      const pageRes = await this.requestJson(settings, nextUrl);
      if (pageRes.data?.items && pageRes.data.items.length > 0) {
        allRaw.push(...pageRes.data.items);
      }
      nextUrl = parseLinkHeader(pageRes.headers["link"]).next;
    }
    const items = [];
    const seen = /* @__PURE__ */ new Set();
    for (const raw of allRaw) {
      const norm = normalizeGitHubWorkItem(raw, "pr");
      if (norm && !seen.has(norm.key)) {
        seen.add(norm.key);
        items.push(norm);
      }
    }
    return { ...first, data: items };
  }
  async fetchReviewRequests(settings, login) {
    return this.fetchSearchPrs(
      settings,
      `is:pr is:open review-requested:${login} archived:false`,
      `review_requests:${login.toLowerCase()}`
    );
  }
  async fetchMyPrs(settings, login) {
    return this.fetchSearchPrs(
      settings,
      `is:pr is:open author:${login} archived:false`,
      `my_prs:${login.toLowerCase()}`
    );
  }
  async fetchNotifications(settings) {
    const url = `${API_BASE}/notifications?all=false&per_page=100`;
    const first = await this.requestJson(settings, url, {
      etagKey: "notifications"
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
    const allRaw = [...first.data];
    let nextUrl = parseLinkHeader(first.headers["link"]).next;
    for (let page = 2; nextUrl && page <= MAX_NOTIFICATIONS_PAGES; page += 1) {
      const pageRes = await this.requestJson(settings, nextUrl);
      if (pageRes.data && pageRes.data.length > 0) {
        allRaw.push(...pageRes.data);
      }
      nextUrl = parseLinkHeader(pageRes.headers["link"]).next;
    }
    const items = [];
    const seen = /* @__PURE__ */ new Set();
    for (const raw of allRaw) {
      const norm = normalizeGitHubNotification(raw);
      if (norm && !seen.has(norm.key)) {
        seen.add(norm.key);
        items.push(norm);
      }
    }
    return { ...first, data: items };
  }
  async fetchSingleIssue(settings, owner, repoName, number, options = {}) {
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}`;
    const res = await this.requestJson(settings, url, {
      etagKey: options.useEtag === false ? void 0 : `issue:${owner.toLowerCase()}/${repoName.toLowerCase()}#${number}`
    });
    if (res.notModified || !res.data) {
      return { ...res, data: null };
    }
    return {
      ...res,
      data: normalizeGitHubWorkItem(res.data)
    };
  }
  async fetchPullRequestDetails(settings, owner, repoName, number) {
    const repo = `${owner}/${repoName}`;
    const key = makeWorkItemKey("pr", repo, number);
    const etagKey = `pr_meta:${repo.toLowerCase()}#${number}`;
    const repoPath = encodeRepoPath(owner, repoName);
    const prUrl = `${API_BASE}/repos/${repoPath}/pulls/${number}`;
    let prRes = await this.requestJson(settings, prUrl, { etagKey });
    const cached = this.store.getState().prDetails[key];
    if (prRes.notModified && !cached) {
      this.store.update((cache) => {
        delete cache.etags[etagKey];
      });
      prRes = await this.requestJson(settings, prUrl, { etagKey });
    }
    const pr = prRes.notModified ? null : prRes.data;
    const headSha = pr?.head?.sha ?? cached?.headSha ?? "";
    const headRef = pr?.head?.ref ?? cached?.headRef ?? "";
    const baseRef = pr?.base?.ref ?? cached?.baseRef ?? "";
    const checkRuns = [];
    let commitStatuses = [];
    const warnings = [];
    if (headSha) {
      const checksUrl = `${API_BASE}/repos/${repoPath}/commits/${encodeURIComponent(headSha)}/check-runs?per_page=100`;
      const statusUrl = `${API_BASE}/repos/${repoPath}/commits/${encodeURIComponent(headSha)}/status`;
      try {
        let nextChecksUrl = checksUrl;
        for (let page = 1; nextChecksUrl && page <= MAX_CHECK_RUNS_PAGES; page += 1) {
          const checksRes = await this.requestJson(settings, nextChecksUrl);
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
        const statusRes = await this.requestJson(settings, statusUrl);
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
      warnings.length > 0 ? warnings.join("; ") : null
    );
    const details = {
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
      fetchedAt: Date.now()
    };
    this.store.update((cache) => {
      cache.prDetails[key] = details;
    });
    return details;
  }
  mapRawComments(raw) {
    return raw.filter((c) => typeof c.id === "number").map((c) => ({
      id: c.id,
      author: c.user?.login ?? "unknown",
      body: typeof c.body === "string" ? c.body : "",
      createdAt: c.created_at ?? "",
      updatedAt: c.updated_at ?? "",
      htmlUrl: c.html_url ?? ""
    }));
  }
  async fetchComments(settings, owner, repoName, number) {
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}/comments?per_page=100`;
    const first = await this.requestJson(settings, url);
    if (!first.data) {
      return [];
    }
    const links = parseLinkHeader(first.headers["link"]);
    if (!links.last) {
      return this.mapRawComments(first.data);
    }
    const lastRes = await this.requestJson(settings, links.last);
    const lastItems = lastRes.data ? this.mapRawComments(lastRes.data) : [];
    if (lastItems.length >= 5) {
      return lastItems;
    }
    const lastLinks = parseLinkHeader(lastRes.headers["link"]);
    if (lastLinks.prev) {
      const prevRes = await this.requestJson(settings, lastLinks.prev);
      const prevItems = prevRes.data ? this.mapRawComments(prevRes.data) : [];
      return [...prevItems, ...lastItems];
    }
    return lastItems;
  }
  async postComment(settings, owner, repoName, number, body) {
    const trimmed = body.trim();
    if (!trimmed) {
      throw new Error("Comment body cannot be empty.");
    }
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}/comments`;
    const res = await this.requestJson(settings, url, {
      method: "POST",
      body: { body: trimmed }
    });
    const raw = res.data;
    return {
      id: raw?.id ?? Date.now(),
      author: raw?.user?.login ?? this.store.getState().viewer?.login ?? "me",
      body: raw?.body ?? trimmed,
      createdAt: raw?.created_at ?? (/* @__PURE__ */ new Date()).toISOString(),
      updatedAt: raw?.updated_at ?? (/* @__PURE__ */ new Date()).toISOString(),
      htmlUrl: raw?.html_url ?? ""
    };
  }
  async setIssueState(settings, owner, repoName, number, state) {
    const repoPath = encodeRepoPath(owner, repoName);
    const url = `${API_BASE}/repos/${repoPath}/issues/${number}`;
    const payload = state === "closed" ? { state: "closed", state_reason: "completed" } : { state: "open" };
    const res = await this.requestJson(settings, url, {
      method: "PATCH",
      body: payload
    });
    return res.data ? normalizeGitHubWorkItem(res.data) : null;
  }
  async markNotificationRead(settings, threadId) {
    const url = `${API_BASE}/notifications/threads/${encodeURIComponent(threadId)}`;
    await this.requestJson(settings, url, { method: "PATCH" });
  }
  async markAllNotificationsRead(settings) {
    const url = `${API_BASE}/notifications`;
    await this.requestJson(settings, url, {
      method: "PUT",
      body: { last_read_at: (/* @__PURE__ */ new Date()).toISOString() }
    });
  }
};

// src/storage.ts
var STORAGE_KEY_CACHE = "workspace_cache_v1";
var MAX_CACHED_PR_DETAILS = 60;
var MAX_CACHED_SUBJECT_PREVIEWS = 40;
var MAX_CACHED_ITEM_ETAGS = 100;
var PENDING_COMMENT_TTL_MS = 10 * 60 * 1e3;
function createEmptyCache() {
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
    pendingCloseComments: {}
  };
}
function asRecord(val) {
  if (val && typeof val === "object" && !Array.isArray(val)) {
    return val;
  }
  return {};
}
function asArray(val) {
  return Array.isArray(val) ? val : [];
}
var WorkspaceStore = class {
  host;
  cache;
  constructor(host) {
    this.host = host;
    this.cache = this.loadFromStorage();
  }
  loadFromStorage() {
    const raw = this.host.storage.get(STORAGE_KEY_CACHE);
    const empty = createEmptyCache();
    if (!raw || typeof raw !== "object") {
      return empty;
    }
    return {
      viewer: raw.viewer ?? null,
      issues: asArray(raw.issues),
      reviews: asArray(raw.reviews),
      myPrs: asArray(raw.myPrs),
      notifications: asArray(raw.notifications),
      etags: asRecord(raw.etags),
      rateLimit: raw.rateLimit ?? null,
      searchRateLimit: raw.searchRateLimit ?? null,
      rateLimitBlockedUntilMs: typeof raw.rateLimitBlockedUntilMs === "number" && Number.isFinite(raw.rateLimitBlockedUntilMs) ? raw.rateLimitBlockedUntilMs : 0,
      notificationsPollIntervalSec: typeof raw.notificationsPollIntervalSec === "number" && Number.isFinite(raw.notificationsPollIntervalSec) ? Math.max(10, raw.notificationsPollIntervalSec) : 60,
      notificationsLastFetchAt: typeof raw.notificationsLastFetchAt === "number" ? raw.notificationsLastFetchAt : 0,
      lastSyncAt: typeof raw.lastSyncAt === "number" ? raw.lastSyncAt : null,
      lastSyncNotModified: Boolean(raw.lastSyncNotModified),
      lastError: typeof raw.lastError === "string" ? raw.lastError : null,
      taskIndex: asRecord(raw.taskIndex),
      repoListIndex: asRecord(raw.repoListIndex),
      prDetails: asRecord(raw.prDetails),
      subjectPreviews: asRecord(raw.subjectPreviews),
      pendingCloseComments: asRecord(raw.pendingCloseComments)
    };
  }
  getState() {
    return this.cache;
  }
  save() {
    this.pruneBoundedCaches();
    this.host.storage.set(STORAGE_KEY_CACHE, this.cache);
  }
  update(mutator) {
    mutator(this.cache);
    this.save();
    return this.cache;
  }
  resetAccountData() {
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
  setPendingCloseComment(taskId, comment, nowMs = Date.now()) {
    const trimmed = comment.trim();
    if (!trimmed) {
      delete this.cache.pendingCloseComments[taskId];
    } else {
      this.cache.pendingCloseComments[taskId] = {
        taskId,
        comment: trimmed,
        createdAt: nowMs
      };
    }
    this.save();
  }
  consumePendingCloseComment(taskId, nowMs = Date.now()) {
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
  pruneBoundedCaches(nowMs = Date.now()) {
    for (const [taskId, entry] of Object.entries(this.cache.pendingCloseComments)) {
      if (!entry || nowMs - entry.createdAt > PENDING_COMMENT_TTL_MS) {
        delete this.cache.pendingCloseComments[taskId];
      }
    }
    const prEntries = Object.entries(this.cache.prDetails);
    if (prEntries.length > MAX_CACHED_PR_DETAILS) {
      prEntries.sort((a, b) => b[1].fetchedAt - a[1].fetchedAt);
      this.cache.prDetails = Object.fromEntries(prEntries.slice(0, MAX_CACHED_PR_DETAILS));
    }
    const previewKeys = Object.keys(this.cache.subjectPreviews);
    if (previewKeys.length > MAX_CACHED_SUBJECT_PREVIEWS) {
      const keep = previewKeys.slice(previewKeys.length - MAX_CACHED_SUBJECT_PREVIEWS);
      const next = {};
      for (const k of keep) {
        next[k] = this.cache.subjectPreviews[k];
      }
      this.cache.subjectPreviews = next;
    }
    const activePrMetaKeys = /* @__PURE__ */ new Set();
    for (const prKey of Object.keys(this.cache.prDetails)) {
      if (prKey.startsWith("pr:")) {
        activePrMetaKeys.add(`pr_meta:${prKey.slice(3)}`);
      }
    }
    const itemEtagKeys = [];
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
};

// src/sync.ts
var META_KEY_GITHUB = "github";
var MAX_REMOTE_CLOSE_CHECKS_PER_SYNC = 10;
var NOTIFICATION_POLL_JITTER_MS = 2e3;
function formatTaskTitle(item, source) {
  if (item.kind === "pr") {
    const prefix = source === "review_request" ? "[Review]" : "[PR]";
    return `${prefix} #${item.number} ${item.title}`;
  }
  return `#${item.number} ${item.title}`;
}
function sameStringArray(a, b) {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}
function sameTagSet(a, b) {
  const setA = new Set(a.map((t) => t.trim().toLowerCase()).filter((t) => t.length > 0));
  const setB = new Set(b.map((t) => t.trim().toLowerCase()).filter((t) => t.length > 0));
  if (setA.size !== setB.size) return false;
  for (const tag of setB) {
    if (!setA.has(tag)) return false;
  }
  return true;
}
function deduplicateTags(tags) {
  const out = [];
  const seen = /* @__PURE__ */ new Set();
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
function mergeChecklistPreservingLocal(remoteItems, prevRemoteItems, localItems) {
  const localByTitle = /* @__PURE__ */ new Map();
  for (const item of localItems) {
    const key = item.title.trim().toLowerCase();
    const queue = localByTitle.get(key) ?? [];
    queue.push(item.completed);
    localByTitle.set(key, queue);
  }
  const prevRemoteByTitle = /* @__PURE__ */ new Map();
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
      return { title: remote.title, completed: false };
    }
    return {
      title: remote.title,
      completed: Boolean(localDone)
    };
  });
}
function isStaleAgainstLocalMeta(item, prevMeta, syncStartedAt) {
  if (syncStartedAt !== void 0 && prevMeta.syncedAt && prevMeta.syncedAt >= syncStartedAt) {
    return true;
  }
  const itemUpdatedMs = Date.parse(item.updatedAt);
  const prevUpdatedMs = Date.parse(prevMeta.updatedAt);
  if (Number.isFinite(itemUpdatedMs) && Number.isFinite(prevUpdatedMs) && itemUpdatedMs <= prevUpdatedMs) {
    return true;
  }
  return false;
}
var GitHubSyncEngine = class {
  host;
  store;
  client;
  inFlight = null;
  locallyClosedAt = /* @__PURE__ */ new Map();
  constructor(host, store, client) {
    this.host = host;
    this.store = store;
    this.client = client;
  }
  isSyncing() {
    return this.inFlight !== null;
  }
  getLinkedTask(itemKey) {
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
  countActiveLinkedTasks() {
    let count = 0;
    for (const key of Object.keys(this.store.getState().taskIndex)) {
      if (this.getLinkedTask(key) !== null) {
        count += 1;
      }
    }
    return count;
  }
  async syncWorkspace(options = {}) {
    if (this.inFlight) {
      return this.inFlight;
    }
    const run = this.executeSync(options).finally(() => {
      this.inFlight = null;
    });
    this.inFlight = run;
    return run;
  }
  async executeSync(options) {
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
        fetchedEndpoints: 0
      };
    }
    const nowMs = Date.now();
    const coreExhausted = cache.rateLimit !== null && cache.rateLimit.remaining === 0 && cache.rateLimit.resetAtSec * 1e3 > nowMs;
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
        fetchedEndpoints: 0
      };
    }
    let fetchedEndpoints = 0;
    let notModifiedEndpoints = 0;
    try {
      const prevViewerLogin = cache.viewer?.login?.toLowerCase() ?? null;
      let accountSwitched = false;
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
      const syncStartedAt = Date.now();
      const issuesRes = await this.client.fetchAssignedIssues(settings);
      fetchedEndpoints += 1;
      let issues = accountSwitched ? [] : cache.issues;
      if (issuesRes.notModified) {
        notModifiedEndpoints += 1;
      } else if (issuesRes.data) {
        issues = issuesRes.data;
      }
      const reviewsRes = await this.client.fetchReviewRequests(settings, viewer.login);
      fetchedEndpoints += 1;
      let reviews = accountSwitched ? [] : cache.reviews;
      if (reviewsRes.notModified) {
        notModifiedEndpoints += 1;
      } else if (reviewsRes.data) {
        reviews = reviewsRes.data;
      }
      const myPrsRes = await this.client.fetchMyPrs(settings, viewer.login);
      fetchedEndpoints += 1;
      let myPrs = accountSwitched ? [] : cache.myPrs;
      if (myPrsRes.notModified) {
        notModifiedEndpoints += 1;
      } else if (myPrsRes.data) {
        myPrs = myPrsRes.data;
      }
      let notifications = accountSwitched ? [] : cache.notifications;
      const pollWaitMs = Math.max(
        1e4,
        cache.notificationsPollIntervalSec * 1e3 - NOTIFICATION_POLL_JITTER_MS
      );
      const shouldPollNotifications = Boolean(options.force) || accountSwitched || nowMs - cache.notificationsLastFetchAt >= pollWaitMs;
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
          if (err instanceof GitHubApiError && (err.status === 403 || err.status === 404)) {
            console.warn("GitHub notifications unavailable:", err.message);
          } else {
            throw err;
          }
        }
      }
      const currentTaskIndex = this.store.getState().taskIndex;
      issues = issues.filter((item) => {
        const closedAt = this.locallyClosedAt.get(item.key);
        if (closedAt !== void 0 && closedAt >= syncStartedAt) {
          return false;
        }
        const linkedTaskId = currentTaskIndex[item.key];
        if (linkedTaskId) {
          const meta = this.host.meta.get("task", linkedTaskId, META_KEY_GITHUB);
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
        c.lastSyncNotModified = fetchedEndpoints > 0 && notModifiedEndpoints === fetchedEndpoints;
        c.lastError = null;
      });
      const activeOpenKeys = /* @__PURE__ */ new Set([
        ...issues.map((i) => i.key),
        ...reviews.map((r) => r.key),
        ...myPrs.map((p) => p.key)
      ]);
      const remoteCheck = await this.detectRemotelyClosedTasks(settings, activeOpenKeys);
      const itemsToSync = [];
      const seenKeys = /* @__PURE__ */ new Set();
      const enqueue = (list, source) => {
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
      const txTaskIndex = { ...this.store.getState().taskIndex };
      const txRepoListIndex = { ...this.store.getState().repoListIndex };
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
              syncStartedAt
            }
          );
          if (outcome.status === "created") tasksCreated += 1;
          else if (outcome.status === "updated") tasksUpdated += 1;
        }
        const checkedNow = Date.now();
        const boundedMaxSyncedAt = Math.min(
          remoteCheck.maxCandidateSyncedAt,
          checkedNow + 1e4
        );
        const bumpedSyncedAt = Math.max(checkedNow, boundedMaxSyncedAt + 1);
        for (const openChecked of remoteCheck.checkedStillOpen) {
          const task = this.host.tasks.get(openChecked.taskId);
          if (!task || task.completed || task.deletedAt !== null) {
            continue;
          }
          const latestMeta = this.host.meta.get(
            "task",
            openChecked.taskId,
            META_KEY_GITHUB
          );
          if (!latestMeta || latestMeta.state !== "open") {
            continue;
          }
          this.host.meta.set("task", openChecked.taskId, META_KEY_GITHUB, {
            ...latestMeta,
            syncedAt: bumpedSyncedAt
          });
        }
        for (const closed of remoteCheck.closed) {
          const task = this.host.tasks.get(closed.taskId);
          if (task && !task.completed && task.deletedAt === null) {
            this.host.tasks.complete(closed.taskId);
            this.host.meta.set("task", closed.taskId, META_KEY_GITHUB, {
              ...closed.meta,
              state: "closed",
              updatedAt: closed.updatedAt || closed.meta.updatedAt,
              syncedAt: checkedNow
            });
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
        fetchedEndpoints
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
        error: msg
      };
    }
  }
  async detectRemotelyClosedTasks(settings, activeOpenKeys) {
    const cache = this.store.getState();
    const candidates = [];
    const prunedKeys = [];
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
      const meta = this.host.meta.get("task", taskId, META_KEY_GITHUB);
      if (!meta || meta.state !== "open" || !meta.owner || !meta.repoName) {
        continue;
      }
      candidates.push({ taskId, meta });
    }
    candidates.sort((a, b) => (a.meta.syncedAt || 0) - (b.meta.syncedAt || 0));
    const maxCandidateSyncedAt = candidates.reduce(
      (max, c) => Math.max(max, c.meta.syncedAt || 0),
      0
    );
    const batch = candidates.slice(0, MAX_REMOTE_CLOSE_CHECKS_PER_SYNC);
    const closed = [];
    const checkedStillOpen = [];
    const clearedEtagKeys = [];
    for (const cand of batch) {
      try {
        const res = await this.client.fetchSingleIssue(
          settings,
          cand.meta.owner,
          cand.meta.repoName,
          cand.meta.number
        );
        if (!res.notModified && res.data && res.data.state === "closed") {
          closed.push({
            taskId: cand.taskId,
            meta: cand.meta,
            updatedAt: res.data.updatedAt
          });
        } else {
          checkedStillOpen.push(cand);
        }
      } catch (err) {
        if (err instanceof GitHubApiError) {
          if (err.isRateLimit || err.isAuthError) {
            console.warn(
              `Stopping remote-status probe due to ${err.isAuthError ? "auth error" : "rate limit"} on ${cand.meta.repo}#${cand.meta.number}:`,
              err
            );
            break;
          }
          if (err.status === 404 || err.status === 410 || err.status === 403) {
            checkedStillOpen.push(cand);
            clearedEtagKeys.push(
              `issue:${cand.meta.owner.toLowerCase()}/${cand.meta.repoName.toLowerCase()}#${cand.meta.number}`
            );
          }
        }
        console.warn(`Could not verify remote status of ${cand.meta.repo}#${cand.meta.number}:`, err);
      }
    }
    return { closed, checkedStillOpen, prunedKeys, clearedEtagKeys, maxCandidateSyncedAt };
  }
  rebuildTaskIndexIfEmpty(txTaskIndex) {
    if (Object.keys(txTaskIndex).length > 0) {
      return;
    }
    const existingTasks = this.host.tasks.list({ includeDeleted: true });
    const bestByKey = /* @__PURE__ */ new Map();
    for (const task of existingTasks) {
      const meta = this.host.meta.get("task", task.id, META_KEY_GITHUB);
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
      if (!prevLive && curLive || prevLive === curLive && task.createdAt > prev.createdAt) {
        bestByKey.set(meta.key, task);
      }
    }
    for (const [key, task] of bestByKey.entries()) {
      txTaskIndex[key] = task.id;
    }
  }
  ensureRepoListInTx(repo, settings, existingLists, txRepoListIndex) {
    if (!settings.autoCreateRepoLists) {
      return void 0;
    }
    const repoLower = repo.trim().toLowerCase();
    const cachedId = txRepoListIndex[repoLower];
    if (cachedId) {
      const found = existingLists.find((l) => l.id === cachedId && !l.archived);
      if (found) {
        return found.id;
      }
    }
    for (const list of existingLists) {
      if (list.archived) continue;
      const meta = this.host.meta.get("list", list.id, META_KEY_GITHUB);
      if (meta && meta.repo.toLowerCase() === repoLower) {
        txRepoListIndex[repoLower] = list.id;
        return list.id;
      }
    }
    const desiredName = `${settings.listNamePrefix}${repo}`.trim() || repo;
    const byName = existingLists.find(
      (l) => !l.archived && l.name.trim().toLowerCase() === desiredName.toLowerCase()
    );
    if (byName) {
      this.host.meta.set("list", byName.id, META_KEY_GITHUB, {
        version: 1,
        repo,
        managed: false
      });
      txRepoListIndex[repoLower] = byName.id;
      return byName.id;
    }
    const created = this.host.lists.create({
      name: desiredName,
      color: pickRepoColor(repo)
    });
    this.host.meta.set("list", created.id, META_KEY_GITHUB, {
      version: 1,
      repo,
      managed: true
    });
    existingLists.push(created);
    txRepoListIndex[repoLower] = created.id;
    return created.id;
  }
  upsertTaskInTx(item, source, settings, existingLists, txTaskIndex, txRepoListIndex, options) {
    const listId = this.ensureRepoListInTx(item.repo, settings, existingLists, txRepoListIndex);
    const notes = item.body;
    const bodyHash = hashText(notes);
    const checklist = settings.syncChecklist ? extractMarkdownChecklist(item.body) : [];
    const checklistHash = hashChecklist(checklist);
    const syncedLabels = settings.syncLabelsToTags ? deduplicateTags(
      item.labels.map((lbl) => normalizeLabelToTag(lbl.name, settings.labelTagPrefix)).filter((t) => t.length > 0)
    ) : [];
    const existingId = txTaskIndex[item.key];
    let existingTask = existingId ? this.host.tasks.get(existingId) : null;
    if (existingTask && existingTask.deletedAt !== null) {
      if (!options.allowRecreateDeleted) {
        return { status: "skipped", task: null };
      }
      this.host.meta.delete("task", existingTask.id, META_KEY_GITHUB);
      existingTask = null;
    }
    const nowMs = Date.now();
    const today = options.scheduleToday ? todayLocalIso() : void 0;
    if (!existingTask) {
      const title2 = formatTaskTitle(item, source);
      const created = this.host.tasks.create({
        title: title2,
        notes,
        listId: listId ?? null,
        tags: syncedLabels,
        checklist: settings.syncChecklist && checklist.length > 0 ? checklist : void 0,
        dueDate: today ?? null,
        scheduleBucket: options.scheduleToday ? "none" : void 0
      });
      const meta = {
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
        syncedTitle: title2,
        syncedBodyHash: bodyHash,
        managedListId: listId ?? null,
        autoClose: item.kind === "issue"
      };
      this.host.meta.set("task", created.id, META_KEY_GITHUB, meta);
      txTaskIndex[item.key] = created.id;
      return { status: "created", task: created };
    }
    const prevMeta = this.host.meta.get("task", existingTask.id, META_KEY_GITHUB);
    const effectiveSource = prevMeta && prevMeta.source !== "manual" ? prevMeta.source : source;
    const title = formatTaskTitle(item, effectiveSource);
    const patch = {};
    let mutated = false;
    const remoteTitleChanged = prevMeta?.syncedTitle === void 0 ? existingTask.title !== title : prevMeta.syncedTitle !== title;
    if (remoteTitleChanged && existingTask.title !== title) {
      patch.title = title;
      mutated = true;
    }
    const remoteBodyChanged = prevMeta?.syncedBodyHash === void 0 ? existingTask.notes !== notes : prevMeta.syncedBodyHash !== bodyHash;
    if (remoteBodyChanged && existingTask.notes !== notes) {
      patch.notes = notes;
      mutated = true;
    }
    const canManageList = existingTask.listId === null || prevMeta?.managedListId === void 0 || existingTask.listId === prevMeta.managedListId;
    if (settings.autoCreateRepoLists && listId && canManageList && existingTask.listId !== listId) {
      patch.listId = listId;
      mutated = true;
    }
    if (settings.syncChecklist && checklistHash !== (prevMeta?.syncedChecklistHash ?? "")) {
      const localChecklist = this.host.tasks.checklist(existingTask.id);
      patch.checklist = mergeChecklistPreservingLocal(
        checklist,
        prevMeta?.syncedChecklist,
        localChecklist
      );
      mutated = true;
    }
    if (options.scheduleToday && (existingTask.dueDate !== today || existingTask.scheduleBucket !== "none")) {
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
        syncedLabels
      );
      if (!sameTagSet(updatedTask.tags, mergedTags)) {
        this.host.tags.setTaskTags(existingTask.id, mergedTags);
        mutated = true;
      }
    }
    const isStaleStateSnapshot = prevMeta !== null && isStaleAgainstLocalMeta(item, prevMeta, options.syncStartedAt);
    if (!isStaleStateSnapshot) {
      if (item.state === "open" && prevMeta?.state === "closed" && updatedTask.completed) {
        updatedTask = this.host.tasks.reopen(existingTask.id);
        mutated = true;
      } else if (item.state === "closed" && !updatedTask.completed) {
        updatedTask = this.host.tasks.complete(existingTask.id);
        mutated = true;
      }
    }
    const nextMeta = {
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
      syncedLabels: settings.syncLabelsToTags ? syncedLabels : prevMeta?.syncedLabels ?? [],
      syncedChecklistHash: settings.syncChecklist ? checklistHash : prevMeta?.syncedChecklistHash ?? "",
      syncedChecklist: settings.syncChecklist ? checklist : prevMeta?.syncedChecklist,
      syncedTitle: title,
      syncedBodyHash: bodyHash,
      managedListId: settings.autoCreateRepoLists ? listId ?? prevMeta?.managedListId ?? null : prevMeta?.managedListId ?? null,
      autoClose: item.kind === "issue"
    };
    const metaChanged = !prevMeta || prevMeta.state !== nextMeta.state || prevMeta.updatedAt !== nextMeta.updatedAt || prevMeta.source !== nextMeta.source || prevMeta.syncedTitle !== nextMeta.syncedTitle || prevMeta.syncedBodyHash !== nextMeta.syncedBodyHash || prevMeta.syncedChecklistHash !== nextMeta.syncedChecklistHash || !sameStringArray(prevMeta.syncedLabels, nextMeta.syncedLabels);
    if (mutated || metaChanged) {
      this.host.meta.set("task", existingTask.id, META_KEY_GITHUB, nextMeta);
    }
    txTaskIndex[item.key] = existingTask.id;
    return { status: mutated ? "updated" : "unchanged", task: updatedTask };
  }
  ensureTaskForItem(item, source, options = {}) {
    const settings = readSettings(this.host);
    const txTaskIndex = { ...this.store.getState().taskIndex };
    const txRepoListIndex = { ...this.store.getState().repoListIndex };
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
          allowRecreateDeleted: true
        }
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
  scheduleItemForToday(item, source, options = {}) {
    const task = this.ensureTaskForItem(item, source, {
      scheduleToday: true,
      refreshView: options.refreshView
    });
    this.host.ui.toast(`Scheduled ${item.repo}#${item.number} for Today`, "success");
    return task;
  }
  async postCommentAndMaybeClose(item, commentBody, alsoCloseIssue) {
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
  async setIssueStateAndSyncLocal(item, targetState, options = {}) {
    const settings = readSettings(this.host);
    const updatedRemote = await this.client.setIssueState(
      settings,
      item.owner,
      item.repoName,
      item.number,
      targetState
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
          const prevMeta = this.host.meta.get(
            "task",
            linkedTaskId,
            META_KEY_GITHUB
          );
          if (prevMeta) {
            this.host.meta.set("task", linkedTaskId, META_KEY_GITHUB, {
              ...prevMeta,
              state: targetState,
              updatedAt: updatedRemote?.updatedAt ?? prevMeta.updatedAt,
              syncedAt: Date.now()
            });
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
  async handleBeforeTaskComplete(task) {
    if (task.completed) {
      return void 0;
    }
    const meta = this.host.meta.get("task", task.id, META_KEY_GITHUB);
    if (!meta || meta.kind !== "issue" || meta.state === "closed" || !meta.autoClose) {
      return void 0;
    }
    const settings = readSettings(this.host);
    if (!settings.closeIssueOnComplete || !settings.confirmBeforeClose) {
      return void 0;
    }
    if (!hasAuthCredentials(this.host, settings)) {
      return void 0;
    }
    const confirmed = await this.host.ui.confirm(
      "Close GitHub Issue?",
      `Completing "${task.title}" will also close ${meta.repo}#${meta.number} on GitHub.`
    );
    if (!confirmed) {
      return {
        cancel: true,
        reason: `Cancelled completing task to keep ${meta.repo}#${meta.number} open.`
      };
    }
    const comment = await this.host.ui.prompt(
      `Closing comment for ${meta.repo}#${meta.number}`,
      "Optional closing comment (Cancel or leave empty to skip)",
      ""
    );
    if (typeof comment === "string" && comment.trim().length > 0) {
      this.store.setPendingCloseComment(task.id, comment.trim());
    } else {
      this.store.consumePendingCloseComment(task.id);
    }
    return void 0;
  }
  async handleTaskCompleted(taskId) {
    const meta = this.host.meta.get("task", taskId, META_KEY_GITHUB);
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
        "warning"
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
          pendingComment
        );
      }
      const updatedRemote = await this.client.setIssueState(
        settings,
        meta.owner,
        meta.repoName,
        meta.number,
        "closed"
      );
      this.host.meta.set("task", taskId, META_KEY_GITHUB, {
        ...meta,
        state: "closed",
        updatedAt: updatedRemote?.updatedAt ?? meta.updatedAt,
        syncedAt: Date.now()
      });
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
        pendingComment ? `Commented & closed ${meta.repo}#${meta.number} on GitHub` : `Closed ${meta.repo}#${meta.number} on GitHub`,
        "success"
      );
      this.host.views.refresh("workspace");
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      console.error(`Failed closing ${meta.repo}#${meta.number}:`, msg);
      this.host.ui.toast(
        `Failed to close ${meta.repo}#${meta.number} on GitHub: ${msg}`,
        "error"
      );
    }
  }
  async handleTaskReopened(taskId) {
    const meta = this.host.meta.get("task", taskId, META_KEY_GITHUB);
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
        "open"
      );
      this.host.meta.set("task", taskId, META_KEY_GITHUB, {
        ...meta,
        state: "open",
        updatedAt: updatedRemote?.updatedAt ?? meta.updatedAt,
        syncedAt: Date.now()
      });
      this.locallyClosedAt.delete(meta.key);
      this.store.update((cache) => {
        if (updatedRemote) {
          const viewerLower = cache.viewer?.login?.toLowerCase();
          const assignedToViewer = meta.source === "assigned_issue" && (!viewerLower || updatedRemote.assignees.length === 0 || updatedRemote.assignees.some((a) => a.toLowerCase() === viewerLower));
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
        "error"
      );
    }
  }
};

// src/ui/WorkspaceView.tsx
import fern3 from "fern";

// src/urls.ts
var MAX_EXTERNAL_URL_LEN = 2048;
function utf8ByteLength(str) {
  let bytes = 0;
  for (let i = 0; i < str.length; i += 1) {
    const code = str.charCodeAt(i);
    if (code <= 127) {
      bytes += 1;
    } else if (code <= 2047) {
      bytes += 2;
    } else if (code >= 55296 && code <= 56319) {
      const next = i + 1 < str.length ? str.charCodeAt(i + 1) : 0;
      if (next >= 56320 && next <= 57343) {
        bytes += 4;
        i += 1;
      } else {
        return Number.POSITIVE_INFINITY;
      }
    } else if (code >= 56320 && code <= 57343) {
      return Number.POSITIVE_INFINITY;
    } else {
      bytes += 3;
    }
  }
  return bytes;
}
function hasDisallowedUrlChar(url) {
  for (let i = 0; i < url.length; i += 1) {
    const code = url.charCodeAt(i);
    if (code <= 32 || code >= 127 && code <= 159 || code === 34 || // "
    code === 60 || // <
    code === 62 || // >
    code === 92 || // \
    code === 96 || // `
    code === 123 || // {
    code === 125 || // }
    code === 8232 || code === 8233 || code >= 8234 && code <= 8238 || code >= 8294 && code <= 8297 || code === 65279) {
      return true;
    }
  }
  return false;
}
function isValidHostname(host) {
  if (!host || host.length > 253 || host.startsWith(".") || host.endsWith(".") || host.includes("..")) {
    return false;
  }
  const labels = host.split(".");
  for (const label of labels) {
    if (!/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(label)) {
      return false;
    }
  }
  return true;
}
function isAllowedGitHubUrl(raw) {
  if (typeof raw !== "string") return false;
  const url = raw.trim();
  if (!url || utf8ByteLength(url) > MAX_EXTERNAL_URL_LEN || hasDisallowedUrlChar(url)) {
    return false;
  }
  const match = /^https:\/\/([^/?#\\]+)(?:[/?#]|$)/i.exec(url);
  if (!match) return false;
  const authority = match[1];
  if (authority.includes("@") || authority.includes(":")) {
    return false;
  }
  const host = authority.toLowerCase();
  if (!isValidHostname(host)) {
    return false;
  }
  return host === "github.com" || host.endsWith(".github.com");
}
function isSafeHttpUrl(raw) {
  if (typeof raw !== "string") return false;
  const url = raw.trim();
  if (!url || utf8ByteLength(url) > MAX_EXTERNAL_URL_LEN || hasDisallowedUrlChar(url)) {
    return false;
  }
  const match = /^https?:\/\/([^/?#\\]+)(?:[/?#]|$)/i.exec(url);
  if (!match) return false;
  const authority = match[1];
  if (authority.includes("@")) {
    return false;
  }
  const colonIdx = authority.indexOf(":");
  if (colonIdx >= 0) {
    if (authority.indexOf(":", colonIdx + 1) >= 0) {
      return false;
    }
    const host = authority.slice(0, colonIdx);
    const portStr = authority.slice(colonIdx + 1);
    if (!isValidHostname(host) || !/^\d{1,5}$/.test(portStr)) {
      return false;
    }
    const port = Number(portStr);
    return Number.isInteger(port) && port >= 1 && port <= 65535;
  }
  return isValidHostname(authority);
}
function safeOpenExternal(host, rawUrl, options = {}) {
  const url = typeof rawUrl === "string" ? rawUrl.trim() : "";
  const githubOnly = Boolean(options.githubOnly);
  const valid = githubOnly ? isAllowedGitHubUrl(url) : isSafeHttpUrl(url);
  if (!valid) {
    host.ui.toast(
      githubOnly ? "Only valid https://github.com URLs can be opened" : "Cannot open invalid external URL",
      "warning"
    );
    return false;
  }
  try {
    host.system.openExternal(url);
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    console.warn("Failed to open external URL:", msg);
    host.ui.toast(`Could not open external URL: ${msg}`, "warning");
    return false;
  }
}

// src/ui/CommentModal.tsx
import fern2 from "fern";
var MAX_COMMENT_PREVIEW_CHARS = 2e3;
function openQuickCommentModal(item, deps) {
  const modalTitle = `Comment on ${item.repo}#${item.number}`;
  openModalView(modalTitle, ({ close }) => {
    const mountedRef = useRef(true);
    const draftRef = useRef("");
    const [closeAfter, setCloseAfter] = useState(false);
    const [submitState, setSubmitState] = useState({
      submitting: false,
      error: null
    });
    const [commentsState, setCommentsState] = useState({
      loaded: false,
      loading: false,
      items: [],
      error: null
    });
    useEffect(() => {
      mountedRef.current = true;
      return () => {
        mountedRef.current = false;
      };
    }, []);
    async function handleLoadComments() {
      if (commentsState.loading) return;
      setCommentsState({
        loaded: commentsState.loaded,
        loading: true,
        items: commentsState.items,
        error: null
      });
      try {
        const settings = readSettings(fern2);
        const loaded = await deps.client.fetchComments(
          settings,
          item.owner,
          item.repoName,
          item.number
        );
        if (!mountedRef.current) return;
        setCommentsState({
          loaded: true,
          loading: false,
          items: loaded.slice(-5),
          error: null
        });
      } catch (err) {
        if (!mountedRef.current) return;
        const msg = err instanceof Error ? err.message : String(err);
        setCommentsState({
          loaded: true,
          loading: false,
          items: [],
          error: msg
        });
      }
    }
    async function handleSubmit() {
      if (submitState.submitting) {
        return;
      }
      const body = draftRef.current.trim();
      if (!body) {
        fern2.ui.toast("Write a comment before posting.", "warning");
        return;
      }
      setSubmitState({ submitting: true, error: null });
      try {
        await deps.syncEngine.postCommentAndMaybeClose(
          item,
          body,
          item.kind === "issue" && item.state === "open" && closeAfter
        );
        if (!mountedRef.current) return;
        draftRef.current = "";
        close();
      } catch (err) {
        if (!mountedRef.current) return;
        const msg = err instanceof Error ? err.message : String(err);
        setSubmitState({ submitting: false, error: msg });
      }
    }
    return /* @__PURE__ */ jsxs(VStack, { gap: 12, padding: 4, children: [
      /* @__PURE__ */ jsxs(HStack, { align: "center", gap: 8, wrap: true, children: [
        /* @__PURE__ */ jsxs(Badge, { color: "accent", children: [
          item.kind === "pr" ? "PR" : "Issue",
          " #",
          item.number
        ] }),
        /* @__PURE__ */ jsx(Text, { weight: "semibold", size: "sm", children: item.title }),
        /* @__PURE__ */ jsx(Spacer, {}),
        item.commentsCount > 0 && !commentsState.loaded ? /* @__PURE__ */ jsx(
          Button,
          {
            label: `Show recent (${item.commentsCount})`,
            variant: "ghost",
            size: "sm",
            icon: "eye",
            loading: commentsState.loading,
            onClick: () => handleLoadComments()
          }
        ) : null
      ] }),
      commentsState.error ? /* @__PURE__ */ jsxs(Text, { color: "warning", size: "xs", children: [
        "Could not load comments: ",
        commentsState.error
      ] }) : null,
      commentsState.loaded && commentsState.items.length > 0 ? /* @__PURE__ */ jsxs(Fragment, { children: [
        /* @__PURE__ */ jsxs(Text, { muted: true, size: "xs", weight: "semibold", children: [
          "Recent comments (",
          commentsState.items.length,
          ")"
        ] }),
        /* @__PURE__ */ jsx(Scroll, { maxHeight: 180, children: commentsState.items.map((c) => /* @__PURE__ */ jsxs(Card, { padding: 10, children: [
          /* @__PURE__ */ jsxs(HStack, { justify: "between", align: "center", children: [
            /* @__PURE__ */ jsxs(Text, { weight: "semibold", size: "xs", children: [
              "@",
              c.author
            ] }),
            /* @__PURE__ */ jsx(Text, { muted: true, size: "xs", children: formatRelativeTime(c.createdAt) })
          ] }),
          /* @__PURE__ */ jsx(
            Markdown,
            {
              content: c.body ? truncateText(c.body, MAX_COMMENT_PREVIEW_CHARS) : "_Empty comment_"
            }
          )
        ] }, `gh-comment-${c.id}`)) }, "gh-comment-history-scroll"),
        /* @__PURE__ */ jsx(Divider, {})
      ] }) : commentsState.loaded ? /* @__PURE__ */ jsx(Text, { muted: true, size: "xs", children: "No comments yet." }) : null,
      /* @__PURE__ */ jsx(Text, { size: "sm", weight: "medium", children: "New Comment (Markdown)" }),
      /* @__PURE__ */ jsx(
        TextArea,
        {
          value: draftRef.current,
          revision: 1,
          rows: 5,
          placeholder: "Write a comment in Markdown...",
          disabled: submitState.submitting,
          onChange: (val) => {
            draftRef.current = val;
          }
        },
        "gh-quick-comment-textarea"
      ),
      item.kind === "issue" && item.state === "open" ? /* @__PURE__ */ jsx(
        Checkbox,
        {
          checked: closeAfter,
          disabled: submitState.submitting,
          label: "Close this issue on GitHub after commenting",
          onChange: (checked) => setCloseAfter(checked)
        },
        "gh-comment-close-issue"
      ) : null,
      submitState.error ? /* @__PURE__ */ jsx(Text, { color: "error", size: "sm", children: submitState.error }) : null,
      /* @__PURE__ */ jsxs(HStack, { justify: "end", gap: 8, children: [
        /* @__PURE__ */ jsx(
          Button,
          {
            label: "Cancel",
            variant: "secondary",
            size: "sm",
            disabled: submitState.submitting,
            onClick: () => close()
          }
        ),
        /* @__PURE__ */ jsx(
          Button,
          {
            label: closeAfter ? "Comment & Close" : "Post Comment",
            variant: "primary",
            size: "sm",
            icon: "check",
            loading: submitState.submitting,
            disabled: submitState.submitting,
            onClick: () => handleSubmit()
          }
        )
      ] })
    ] });
  });
}

// src/ui/WorkspaceView.tsx
var GITHUB_MARK_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="currentColor"><path fill-rule="evenodd" clip-rule="evenodd" d="M12 2C6.477 2 2 6.484 2 12.017c0 4.425 2.865 8.18 6.839 9.504.5.092.682-.217.682-.483 0-.237-.008-.868-.013-1.703-2.782.605-3.369-1.343-3.369-1.343-.454-1.158-1.11-1.466-1.11-1.466-.908-.62.069-.608.069-.608 1.003.07 1.53 1.032 1.53 1.032.892 1.53 2.341 1.088 2.91.832.092-.647.35-1.088.636-1.338-2.22-.253-4.555-1.113-4.555-4.951 0-1.093.39-1.988 1.029-2.688-.103-.253-.446-1.272.098-2.65 0 0 .84-.27 2.75 1.026A9.564 9.564 0 0 1 12 6.844a9.59 9.59 0 0 1 2.504.337c1.909-1.296 2.747-1.027 2.747-1.027.546 1.379.202 2.398.1 2.651.64.7 1.028 1.595 1.028 2.688 0 3.848-2.339 4.695-4.566 4.943.359.309.678.92.678 1.855 0 1.338-.012 2.419-.012 2.747 0 .268.18.58.688.482A10.02 10.02 0 0 0 22 12.017C22 6.484 17.522 2 12 2Z"/></svg>`;
var PR_DETAIL_STALE_MS = 2 * 60 * 1e3;
var MAX_MARKDOWN_PREVIEW_CHARS = 8e3;
var ALL_REPOS_VALUE = "__all__";
function ciBadgeColor(state) {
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
function ciBadgeLabel(details) {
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
function formatNotificationReason(reason) {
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
function matchesSearchWorkItem(item, q) {
  if (!q) return true;
  if (item.title.toLowerCase().includes(q)) return true;
  if (item.repo.toLowerCase().includes(q)) return true;
  if (`#${item.number}`.includes(q) || String(item.number) === q) return true;
  if (item.author.toLowerCase().includes(q)) return true;
  return item.labels.some((lbl) => lbl.name.toLowerCase().includes(q));
}
function matchesSearchNotification(item, q) {
  if (!q) return true;
  if (item.subjectTitle.toLowerCase().includes(q)) return true;
  if (item.repo.toLowerCase().includes(q)) return true;
  if (item.reason.toLowerCase().includes(q)) return true;
  if (item.subjectType.toLowerCase().includes(q)) return true;
  if (item.subjectNumber !== null && `#${item.subjectNumber}`.includes(q)) return true;
  return false;
}
function tabSource(tab) {
  if (tab === "issues") return "assigned_issue";
  if (tab === "reviews") return "review_request";
  if (tab === "prs") return "my_pr";
  return "manual";
}
function itemBadge(item, linkedTask, prDetail, today) {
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
  return void 0;
}
function getNotificationPreviewTarget(notif) {
  if (!notif.subjectNumber || !notif.owner || !notif.repoName) return null;
  const lowerType = notif.subjectType.toLowerCase();
  if (lowerType !== "issue" && lowerType !== "pullrequest") return null;
  const kind = lowerType === "pullrequest" ? "pr" : "issue";
  return {
    kind,
    previewKey: makeWorkItemKey(kind, notif.repo, notif.subjectNumber),
    subjectNumber: notif.subjectNumber
  };
}
function createWorkspaceView(deps) {
  return defineView(function GitHubWorkspaceView() {
    const [activeTab, setActiveTab] = useState("issues");
    const [selectedKey, setSelectedKey] = useState(null);
    const [searchQuery, setSearchQuery] = useState("");
    const [searchRev, setSearchRev] = useState(1);
    const [repoFilter, setRepoFilter] = useState(ALL_REPOS_VALUE);
    const [syncing, setSyncing] = useState(false);
    const [oauthBusy, setOauthBusy] = useState(false);
    const [loadingDetailKey, setLoadingDetailKey] = useState(null);
    const [actionBusy, setActionBusy] = useState(null);
    const actionBusyRef = useRef(null);
    const autoSyncedRef = useRef(false);
    const attemptedPrAutoLoadRef = useRef(/* @__PURE__ */ new Set());
    const inFlightPrDetailsRef = useRef(/* @__PURE__ */ new Map());
    const inFlightNotifPreviewRef = useRef(/* @__PURE__ */ new Map());
    const mountedRef = useRef(true);
    const settings = readSettings(fern3);
    const authenticated = hasAuthCredentials(fern3, settings);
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
        deps.syncEngine.syncWorkspace({ force: true, silent: true }).finally(() => {
          setSyncing(false);
          if (mountedRef.current) {
            fern3.views.refresh("workspace");
          }
        });
      }
    }, [authenticated]);
    const allowedIssues = cache.issues.filter((i) => matchesRepoFilter(i.repo, settings.reposFilter));
    const allowedReviews = cache.reviews.filter((i) => matchesRepoFilter(i.repo, settings.reposFilter));
    const allowedMyPrs = cache.myPrs.filter((i) => matchesRepoFilter(i.repo, settings.reposFilter));
    const allowedNotifications = cache.notifications.filter(
      (n) => matchesRepoFilter(n.repo, settings.reposFilter)
    );
    const repoSet = /* @__PURE__ */ new Set();
    for (const item of [...allowedIssues, ...allowedReviews, ...allowedMyPrs]) {
      repoSet.add(item.repo);
    }
    for (const notif of allowedNotifications) {
      repoSet.add(notif.repo);
    }
    const sortedRepos = Array.from(repoSet).sort((a, b) => a.localeCompare(b));
    const effectiveRepoFilter = repoFilter !== ALL_REPOS_VALUE && repoSet.has(repoFilter) ? repoFilter : ALL_REPOS_VALUE;
    const repoOptions = [
      { label: "All repositories", value: ALL_REPOS_VALUE },
      ...sortedRepos.map((repo) => ({ label: repo, value: repo }))
    ];
    const q = searchQuery.trim().toLowerCase();
    const matchesRepoSelect = (repo) => effectiveRepoFilter === ALL_REPOS_VALUE || repo === effectiveRepoFilter;
    const visibleIssues = allowedIssues.filter(
      (i) => matchesRepoSelect(i.repo) && matchesSearchWorkItem(i, q)
    );
    const visibleReviews = allowedReviews.filter(
      (i) => matchesRepoSelect(i.repo) && matchesSearchWorkItem(i, q)
    );
    const visibleMyPrs = allowedMyPrs.filter(
      (i) => matchesRepoSelect(i.repo) && matchesSearchWorkItem(i, q)
    );
    const visibleNotifications = allowedNotifications.filter(
      (n) => matchesRepoSelect(n.repo) && matchesSearchNotification(n, q)
    );
    const activeWorkItems = activeTab === "issues" ? visibleIssues : activeTab === "reviews" ? visibleReviews : activeTab === "prs" ? visibleMyPrs : [];
    let selectedWorkItem = null;
    let selectedNotification = null;
    if (activeTab === "notifications") {
      selectedNotification = visibleNotifications.find((n) => n.key === selectedKey) ?? visibleNotifications[0] ?? null;
    } else {
      selectedWorkItem = activeWorkItems.find((i) => i.key === selectedKey) ?? activeWorkItems[0] ?? null;
    }
    const autoLoadPrKey = authenticated && selectedWorkItem && selectedWorkItem.kind === "pr" ? selectedWorkItem.key : null;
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
    async function handleSyncNow() {
      setSyncing(true);
      fern3.views.refresh("workspace");
      try {
        const summary = await deps.syncEngine.syncWorkspace({
          force: true,
          refreshView: false
        });
        if (summary.ok) {
          attemptedPrAutoLoadRef.current.clear();
          const all304 = summary.fetchedEndpoints > 0 && summary.notModifiedEndpoints === summary.fetchedEndpoints;
          if (all304 && summary.tasksCreated === 0 && summary.tasksUpdated === 0) {
            fern3.ui.toast("GitHub Workspace is up to date (304 Not Modified)", "info");
          } else {
            const parts = [];
            if (summary.tasksCreated > 0) parts.push(`+${summary.tasksCreated} tasks`);
            if (summary.tasksUpdated > 0) parts.push(`${summary.tasksUpdated} updated`);
            if (summary.tasksCompletedRemotely > 0) {
              parts.push(`${summary.tasksCompletedRemotely} closed`);
            }
            const suffix = parts.length > 0 ? ` (${parts.join(", ")})` : "";
            fern3.ui.toast(`GitHub synced${suffix}`, "success");
          }
        }
      } finally {
        setSyncing(false);
      }
    }
    async function handleOAuthLogin() {
      setOauthBusy(true);
      fern3.views.refresh("workspace");
      try {
        await deps.client.authorizeOAuth(settings);
        deps.onAuthChanged();
        fern3.ui.toast("Signed in to GitHub via OAuth 2.0", "success");
        await handleSyncNow();
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern3.ui.toast(`GitHub OAuth failed: ${msg}`, "error");
      } finally {
        setOauthBusy(false);
      }
    }
    function handleOAuthLogout() {
      deps.client.logoutOAuth();
      deps.onAuthChanged();
      attemptedPrAutoLoadRef.current.clear();
      setSelectedKey(null);
      fern3.ui.toast("Signed out of GitHub OAuth 2.0", "info");
    }
    function loadPrDetails(item, forceRefresh = false, refreshOnDone = true, silent = false) {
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
      const entry = {
        promise: Promise.resolve(),
        refreshOnDone,
        notifyOnError: !silent
      };
      const promise = Promise.resolve().then(async () => {
        try {
          await deps.client.fetchPullRequestDetails(
            settings,
            item.owner,
            item.repoName,
            item.number
          );
          attemptedPrAutoLoadRef.current.delete(item.key);
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          console.warn(`Failed loading PR details for ${item.repo}#${item.number}:`, msg);
          if (entry.notifyOnError) {
            fern3.ui.toast(`Could not load CI checks: ${msg}`, "warning");
          }
        } finally {
          if (inFlightPrDetailsRef.current.get(item.key) === entry) {
            inFlightPrDetailsRef.current.delete(item.key);
          }
          setLoadingDetailKey((cur) => cur === item.key ? null : cur);
          if (entry.refreshOnDone && mountedRef.current) {
            fern3.views.refresh("workspace");
          }
        }
      });
      entry.promise = promise;
      inFlightPrDetailsRef.current.set(item.key, entry);
      attemptedPrAutoLoadRef.current.add(item.key);
      setLoadingDetailKey(item.key);
      if (!refreshOnDone && mountedRef.current) {
        fern3.views.refresh("workspace");
      }
      return promise;
    }
    function loadNotificationPreview(notif, refreshOnDone = true, silent = refreshOnDone) {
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
      if (currentCache.subjectPreviews[previewKey] || currentCache.issues.some((i) => i.key === previewKey) || currentCache.reviews.some((i) => i.key === previewKey) || currentCache.myPrs.some((i) => i.key === previewKey)) {
        return Promise.resolve();
      }
      const entry = {
        promise: Promise.resolve(),
        refreshOnDone,
        notifyOnError: !silent
      };
      const promise = Promise.resolve().then(async () => {
        try {
          const res = await deps.client.fetchSingleIssue(
            settings,
            notif.owner,
            notif.repoName,
            subjectNumber,
            { useEtag: false }
          );
          if (res.data) {
            const previewItem = { ...res.data, kind, key: previewKey };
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
            fern3.ui.toast(`Could not load notification details: ${msg}`, "warning");
          }
        } finally {
          if (inFlightNotifPreviewRef.current.get(previewKey) === entry) {
            inFlightNotifPreviewRef.current.delete(previewKey);
          }
          setLoadingDetailKey((cur) => cur === notif.key ? null : cur);
          if (entry.refreshOnDone && mountedRef.current) {
            fern3.views.refresh("workspace");
          }
        }
      });
      entry.promise = promise;
      inFlightNotifPreviewRef.current.set(previewKey, entry);
      setLoadingDetailKey(notif.key);
      if (!refreshOnDone && mountedRef.current) {
        fern3.views.refresh("workspace");
      }
      return promise;
    }
    async function handleMarkNotificationRead(notif) {
      if (actionBusy) return;
      setActionBusy(notif.key);
      fern3.views.refresh("workspace");
      try {
        await deps.client.markNotificationRead(settings, notif.threadId);
        deps.store.update((c) => {
          c.notifications = c.notifications.filter((n) => n.threadId !== notif.threadId);
          delete c.etags["notifications"];
        });
        fern3.ui.toast("Marked notification as read", "success");
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern3.ui.toast(`Failed to mark notification read: ${msg}`, "error");
      } finally {
        setActionBusy(null);
      }
    }
    async function handleMarkAllRead() {
      if (actionBusy) return;
      setActionBusy("mark_all");
      fern3.views.refresh("workspace");
      try {
        await deps.client.markAllNotificationsRead(settings);
        deps.store.update((c) => {
          c.notifications = [];
          delete c.etags["notifications"];
        });
        fern3.ui.toast("All notifications marked as read", "success");
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern3.ui.toast(`Failed to mark all read: ${msg}`, "error");
      } finally {
        setActionBusy(null);
      }
    }
    async function handleToggleIssueState(item) {
      if (actionBusy || actionBusyRef.current) return;
      actionBusyRef.current = item.key;
      setActionBusy(item.key);
      fern3.views.refresh("workspace");
      try {
        const nextState = item.state === "open" ? "closed" : "open";
        if (nextState === "closed") {
          const ok = await fern3.ui.confirm(
            "Close GitHub Issue?",
            `Close ${item.repo}#${item.number} ("${item.title}") on GitHub and complete any linked Fern task?`
          );
          if (!ok) return;
        }
        await deps.syncEngine.setIssueStateAndSyncLocal(item, nextState, {
          refreshView: false
        });
        fern3.ui.toast(
          nextState === "closed" ? `Closed ${item.repo}#${item.number}` : `Reopened ${item.repo}#${item.number}`,
          "success"
        );
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        fern3.ui.toast(`Failed updating issue state: ${msg}`, "error");
      } finally {
        actionBusyRef.current = null;
        setActionBusy(null);
      }
    }
    function renderWorkItemDetail(item, source, notificationContext) {
      const linkedTask = deps.syncEngine.getLinkedTask(item.key);
      const prDetail = item.kind === "pr" ? cache.prDetails[item.key] : void 0;
      const checklistItems = extractMarkdownChecklist(item.body);
      const checklistDone = checklistItems.filter((c) => c.completed).length;
      const notifPreviewTarget = notificationContext ? getNotificationPreviewTarget(notificationContext) : null;
      const isLoadingPr = loadingDetailKey === item.key || inFlightPrDetailsRef.current.has(item.key);
      const isLoadingDetail = isLoadingPr || (notificationContext ? loadingDetailKey === notificationContext.key || notifPreviewTarget !== null && inFlightNotifPreviewRef.current.has(notifPreviewTarget.previewKey) : false);
      const isToday = linkedTask?.dueDate === today;
      return /* @__PURE__ */ jsxs(Card, { padding: 14, children: [
        /* @__PURE__ */ jsx(Heading, { level: 3, children: item.title }),
        /* @__PURE__ */ jsxs(Text, { muted: true, size: "xs", children: [
          item.repo,
          " #",
          item.number,
          " \xB7 @",
          item.author,
          " \xB7 updated",
          " ",
          formatRelativeTime(item.updatedAt),
          item.milestone ? ` \xB7 milestone: ${item.milestone}` : ""
        ] }),
        /* @__PURE__ */ jsxs(HStack, { gap: 6, wrap: true, align: "center", children: [
          /* @__PURE__ */ jsx(Badge, { color: item.state === "open" ? "success" : "muted", children: item.state === "open" ? "Open" : "Closed" }),
          item.draft ? /* @__PURE__ */ jsx(Badge, { color: "warning", children: "Draft" }) : null,
          linkedTask ? /* @__PURE__ */ jsx(Badge, { color: linkedTask.completed ? "muted" : isToday ? "accent" : "info", children: linkedTask.completed ? "Fern Task: Completed" : isToday ? "Fern Task: Today" : "Synced to Fern" }) : null,
          item.kind === "pr" ? prDetail ? /* @__PURE__ */ jsx(Badge, { color: ciBadgeColor(prDetail.ci.overall), children: ciBadgeLabel(prDetail) }) : /* @__PURE__ */ jsx(Badge, { color: "muted", children: isLoadingDetail ? "CI: Loading..." : "CI: Click Refresh" }) : null,
          item.labels.map((lbl) => /* @__PURE__ */ jsx(
            Badge,
            {
              color: normalizeHexColor(lbl.color) ?? "muted",
              children: lbl.name
            },
            `lbl-${item.key}-${lbl.name}`
          ))
        ] }),
        /* @__PURE__ */ jsxs(HStack, { gap: 8, wrap: true, align: "center", children: [
          /* @__PURE__ */ jsx(
            Button,
            {
              label: isToday ? "In Today" : "To Today",
              variant: isToday ? "secondary" : "primary",
              size: "sm",
              icon: "calendar",
              onClick: () => {
                deps.syncEngine.scheduleItemForToday(item, source);
              }
            }
          ),
          linkedTask ? /* @__PURE__ */ jsx(
            Button,
            {
              label: "Open Task",
              variant: "secondary",
              size: "sm",
              icon: "list_checks",
              onClick: () => fern3.ui.openTask(linkedTask.id)
            }
          ) : /* @__PURE__ */ jsx(
            Button,
            {
              label: "Create Task",
              variant: "secondary",
              size: "sm",
              icon: "plus",
              onClick: () => {
                const created = deps.syncEngine.ensureTaskForItem(item, source);
                fern3.ui.toast(`Linked ${item.repo}#${item.number} to Fern task`, "success");
                fern3.ui.openTask(created.id);
              }
            }
          ),
          /* @__PURE__ */ jsx(
            Button,
            {
              label: item.commentsCount > 0 ? `Comment (${item.commentsCount})` : "Comment",
              variant: "secondary",
              size: "sm",
              icon: "pencil",
              onClick: () => openQuickCommentModal(item, {
                client: deps.client,
                syncEngine: deps.syncEngine
              })
            }
          ),
          item.kind === "issue" ? /* @__PURE__ */ jsx(
            Button,
            {
              label: item.state === "open" ? "Close Issue" : "Reopen Issue",
              variant: "ghost",
              size: "sm",
              icon: item.state === "open" ? "circle_check" : "refresh_cw",
              loading: actionBusy === item.key,
              onClick: () => handleToggleIssueState(item)
            }
          ) : /* @__PURE__ */ jsx(
            Button,
            {
              label: "Refresh CI",
              variant: "ghost",
              size: "sm",
              icon: "refresh_cw",
              loading: isLoadingPr,
              onClick: () => loadPrDetails(item, true, false)
            }
          ),
          notificationContext ? /* @__PURE__ */ jsx(
            Button,
            {
              label: "Mark Read",
              variant: "secondary",
              size: "sm",
              icon: "check",
              loading: actionBusy === notificationContext.key,
              onClick: () => handleMarkNotificationRead(notificationContext)
            }
          ) : null,
          /* @__PURE__ */ jsx(
            Button,
            {
              label: "GitHub",
              variant: "ghost",
              size: "sm",
              icon: "link",
              onClick: () => {
                safeOpenExternal(fern3, item.htmlUrl, { githubOnly: true });
              }
            }
          ),
          /* @__PURE__ */ jsx(
            Button,
            {
              label: "Copy URL",
              variant: "ghost",
              size: "sm",
              icon: "copy",
              onClick: () => {
                fern3.system.clipboardWrite(item.htmlUrl);
                fern3.ui.toast("Copied GitHub URL", "info");
              }
            }
          )
        ] }),
        item.kind === "pr" && prDetail ? /* @__PURE__ */ jsxs(
          Section,
          {
            title: "Pull Request & CI Checks",
            subtitle: prDetail.headRef && prDetail.baseRef ? `${prDetail.headRef} -> ${prDetail.baseRef} \xB7 +${prDetail.additions} / -${prDetail.deletions} (${prDetail.changedFiles} files)` : `+${prDetail.additions} / -${prDetail.deletions} (${prDetail.changedFiles} files)`,
            children: [
              prDetail.mergeableState ? /* @__PURE__ */ jsx(
                KeyValue,
                {
                  label: "Merge status",
                  value: prDetail.merged ? "merged" : prDetail.mergeableState
                }
              ) : null,
              prDetail.ci.warning ? /* @__PURE__ */ jsx(Text, { color: "warning", size: "xs", children: prDetail.ci.warning }) : null,
              prDetail.ci.checks.length > 0 ? /* @__PURE__ */ jsxs(Fragment, { children: [
                prDetail.ci.checks.slice(0, 8).map((chk) => /* @__PURE__ */ jsxs(
                  HStack,
                  {
                    align: "center",
                    gap: 6,
                    children: [
                      /* @__PURE__ */ jsx(Text, { size: "xs", children: chk.name }),
                      /* @__PURE__ */ jsx(Spacer, {}),
                      /* @__PURE__ */ jsx(Badge, { color: ciBadgeColor(chk.state), children: chk.detail }),
                      chk.url && isSafeHttpUrl(chk.url) ? /* @__PURE__ */ jsx(
                        IconButton,
                        {
                          icon: "link",
                          tooltip: `Open ${chk.name} on GitHub`,
                          onClick: () => {
                            safeOpenExternal(fern3, chk.url, { githubOnly: false });
                          }
                        }
                      ) : null
                    ]
                  },
                  `ci-${item.key}-${chk.source}-${chk.name}`
                )),
                prDetail.ci.checks.length > 8 ? /* @__PURE__ */ jsxs(Text, { muted: true, size: "xs", children: [
                  "+",
                  prDetail.ci.checks.length - 8,
                  " more checks on GitHub"
                ] }) : null
              ] }) : /* @__PURE__ */ jsxs(Text, { muted: true, size: "xs", children: [
                "No CI check runs or commit statuses reported for commit",
                " ",
                prDetail.headSha ? prDetail.headSha.slice(0, 7) : "HEAD",
                "."
              ] })
            ]
          }
        ) : null,
        checklistItems.length > 0 ? /* @__PURE__ */ jsx(
          Progress,
          {
            value: checklistItems.length > 0 ? checklistDone / checklistItems.length : 0,
            label: `Markdown Checklist (${checklistDone}/${checklistItems.length})${settings.syncChecklist && linkedTask ? " \xB7 synced to task" : ""}`,
            color: "accent"
          }
        ) : null,
        /* @__PURE__ */ jsx(Divider, {}),
        /* @__PURE__ */ jsx(Section, { title: "Description", children: /* @__PURE__ */ jsx(
          Markdown,
          {
            content: item.body.trim() ? truncateText(
              item.body,
              MAX_MARKDOWN_PREVIEW_CHARS,
              "\n\n\u2026\n\n_(Description truncated \u2014 click **GitHub** to read the full text)_"
            ) : "_No description provided._"
          }
        ) })
      ] });
    }
    function renderNotificationDetail(notif) {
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
      const isLoadingPreview = loadingDetailKey === notif.key || previewTarget !== null && inFlightNotifPreviewRef.current.has(previewTarget.previewKey);
      return /* @__PURE__ */ jsxs(Card, { padding: 14, children: [
        /* @__PURE__ */ jsx(Heading, { level: 3, children: notif.subjectTitle }),
        /* @__PURE__ */ jsxs(HStack, { justify: "between", align: "center", gap: 8, wrap: true, children: [
          /* @__PURE__ */ jsxs(Text, { muted: true, size: "xs", children: [
            notif.repo,
            " \xB7 ",
            notif.subjectType,
            " \xB7 updated ",
            formatRelativeTime(notif.updatedAt)
          ] }),
          /* @__PURE__ */ jsx(Badge, { color: "info", children: formatNotificationReason(notif.reason) })
        ] }),
        /* @__PURE__ */ jsxs(HStack, { gap: 8, wrap: true, children: [
          /* @__PURE__ */ jsx(
            Button,
            {
              label: "Mark Read",
              variant: "primary",
              size: "sm",
              icon: "check",
              loading: actionBusy === notif.key,
              onClick: () => handleMarkNotificationRead(notif)
            }
          ),
          previewTarget ? /* @__PURE__ */ jsx(
            Button,
            {
              label: "Load Details",
              variant: "secondary",
              size: "sm",
              icon: "eye",
              loading: isLoadingPreview,
              onClick: () => loadNotificationPreview(notif, false)
            }
          ) : null,
          /* @__PURE__ */ jsx(
            Button,
            {
              label: "Open on GitHub",
              variant: "secondary",
              size: "sm",
              icon: "link",
              onClick: () => {
                safeOpenExternal(fern3, notif.htmlUrl, { githubOnly: true });
              }
            }
          ),
          /* @__PURE__ */ jsx(
            Button,
            {
              label: "Copy URL",
              variant: "ghost",
              size: "sm",
              icon: "copy",
              onClick: () => {
                fern3.system.clipboardWrite(notif.htmlUrl);
                fern3.ui.toast("Copied GitHub URL", "info");
              }
            }
          )
        ] })
      ] });
    }
    const rateBadgeText = cache.rateLimit ? `API ${cache.rateLimit.remaining}/${cache.rateLimit.limit}` : cache.lastSyncNotModified ? "304 cached" : null;
    const searchLimited = cache.searchRateLimit !== null && cache.searchRateLimit.remaining === 0 && cache.searchRateLimit.resetAtSec * 1e3 > Date.now();
    const syncedTaskCount = deps.syncEngine.countActiveLinkedTasks();
    return /* @__PURE__ */ jsxs(VStack, { gap: 12, padding: 16, children: [
      /* @__PURE__ */ jsxs(HStack, { justify: "between", align: "center", gap: 8, wrap: true, children: [
        /* @__PURE__ */ jsxs(HStack, { gap: 8, align: "center", wrap: true, children: [
          /* @__PURE__ */ jsx(Svg, { content: GITHUB_MARK_SVG, width: 20, height: 20 }),
          /* @__PURE__ */ jsx(Heading, { level: 2, children: "GitHub Workspace" }),
          cache.viewer ? /* @__PURE__ */ jsxs(Badge, { color: "accent", children: [
            "@",
            cache.viewer.login
          ] }) : null,
          rateBadgeText ? /* @__PURE__ */ jsx(
            Badge,
            {
              color: cache.rateLimit && cache.rateLimit.remaining < 100 ? "warning" : cache.lastSyncNotModified ? "success" : "muted",
              children: rateBadgeText
            }
          ) : null,
          searchLimited ? /* @__PURE__ */ jsx(Badge, { color: "warning", children: "Search limited" }) : null
        ] }),
        /* @__PURE__ */ jsxs(HStack, { gap: 6, align: "center", children: [
          authenticated ? /* @__PURE__ */ jsx(
            Button,
            {
              label: "Sync",
              variant: "primary",
              size: "sm",
              icon: "refresh_cw",
              loading: syncing || deps.syncEngine.isSyncing(),
              onClick: () => handleSyncNow()
            }
          ) : null,
          settings.authMode === "oauth" ? authenticated ? /* @__PURE__ */ jsx(
            Button,
            {
              label: "Sign Out",
              variant: "ghost",
              size: "sm",
              onClick: () => handleOAuthLogout()
            }
          ) : /* @__PURE__ */ jsx(
            Button,
            {
              label: "Sign in with GitHub",
              variant: "primary",
              size: "sm",
              icon: "link",
              loading: oauthBusy,
              onClick: () => handleOAuthLogin()
            }
          ) : null,
          /* @__PURE__ */ jsx(
            IconButton,
            {
              icon: "settings",
              tooltip: "GitHub Workspace Settings",
              onClick: () => fern3.ui.openSettings()
            }
          )
        ] })
      ] }),
      !authenticated ? /* @__PURE__ */ jsxs(
        Card,
        {
          title: "Connect Your GitHub Account",
          subtitle: "Two-way task sync, PR reviews, CI checks, and notifications",
          children: [
            /* @__PURE__ */ jsx(Text, { size: "sm", children: "Option 1 (Recommended): Open Plugin Settings and paste a Fine-Grained Personal Access Token (stored encrypted in Fern SecretsVault; never readable from JS)." }),
            /* @__PURE__ */ jsxs(Text, { muted: true, size: "xs", children: [
              "Option 2 (OAuth 2.0): Switch Authentication Mode to OAuth 2.0, enter your GitHub OAuth Client ID (callback URL: ",
              GITHUB_OAUTH_REDIRECT_URI,
              "), then click Sign in with GitHub."
            ] }),
            /* @__PURE__ */ jsxs(HStack, { gap: 8, wrap: true, children: [
              /* @__PURE__ */ jsx(
                Button,
                {
                  label: "Open Plugin Settings",
                  variant: "primary",
                  size: "sm",
                  icon: "settings",
                  onClick: () => fern3.ui.openSettings()
                }
              ),
              settings.authMode === "oauth" && settings.oauthClientId ? /* @__PURE__ */ jsx(
                Button,
                {
                  label: "Sign in with OAuth 2.0",
                  variant: "secondary",
                  size: "sm",
                  icon: "link",
                  loading: oauthBusy,
                  onClick: () => handleOAuthLogin()
                }
              ) : null
            ] })
          ]
        }
      ) : null,
      cache.lastError ? /* @__PURE__ */ jsx(Card, { padding: 10, children: /* @__PURE__ */ jsxs(HStack, { align: "center", gap: 6, wrap: true, children: [
        /* @__PURE__ */ jsxs(Text, { color: "error", size: "xs", children: [
          "Sync error: ",
          cache.lastError
        ] }),
        /* @__PURE__ */ jsx(Spacer, {}),
        /* @__PURE__ */ jsx(
          Button,
          {
            label: "Retry",
            variant: "secondary",
            size: "sm",
            onClick: () => handleSyncNow()
          }
        ),
        /* @__PURE__ */ jsx(
          IconButton,
          {
            icon: "x",
            tooltip: "Dismiss error",
            onClick: () => {
              deps.store.update((c) => {
                c.lastError = null;
              });
            }
          }
        )
      ] }) }) : null,
      authenticated ? /* @__PURE__ */ jsxs(Fragment, { children: [
        /* @__PURE__ */ jsxs(HStack, { justify: "between", align: "center", wrap: true, gap: 6, children: [
          /* @__PURE__ */ jsxs(Text, { muted: true, size: "xs", children: [
            "Last sync: ",
            formatRelativeTime(cache.lastSyncAt),
            cache.lastSyncNotModified ? " (304 Not Modified)" : "",
            " \xB7 Linked tasks:",
            " ",
            syncedTaskCount,
            settings.syncEnabled ? ` \xB7 Auto every ${settings.syncIntervalMin}m` : ""
          ] }),
          settings.reposFilter.length > 0 ? /* @__PURE__ */ jsxs(Badge, { color: "info", children: [
            "Filter: ",
            settings.reposFilter.length,
            " repo(s)"
          ] }) : null
        ] }),
        /* @__PURE__ */ jsx(
          SegmentedTabs,
          {
            value: activeTab,
            options: [
              { label: `Assigned Issues (${visibleIssues.length})`, value: "issues" },
              { label: `Review Requests (${visibleReviews.length})`, value: "reviews" },
              { label: `My PRs (${visibleMyPrs.length})`, value: "prs" },
              { label: `Notifications (${visibleNotifications.length})`, value: "notifications" }
            ],
            onChange: (val) => {
              setActiveTab(val);
              setSelectedKey(null);
            }
          },
          "gh-workspace-tabs"
        ),
        /* @__PURE__ */ jsxs(HStack, { gap: 8, align: "center", children: [
          /* @__PURE__ */ jsx(
            Input,
            {
              value: searchQuery,
              revision: searchRev,
              placeholder: "Filter by title, repo, #number, label...",
              onChange: (val) => setSearchQuery(val)
            },
            "gh-workspace-search"
          ),
          /* @__PURE__ */ jsx(
            Select,
            {
              value: effectiveRepoFilter,
              options: repoOptions,
              onChange: (val) => setRepoFilter(val)
            },
            "gh-workspace-repo-select"
          ),
          searchQuery || effectiveRepoFilter !== ALL_REPOS_VALUE ? /* @__PURE__ */ jsx(
            IconButton,
            {
              icon: "x",
              tooltip: "Clear filters",
              onClick: () => {
                setSearchQuery("");
                setSearchRev((r) => r + 1);
                setRepoFilter(ALL_REPOS_VALUE);
              }
            }
          ) : null,
          activeTab === "notifications" && visibleNotifications.length > 0 ? /* @__PURE__ */ jsx(
            Button,
            {
              label: "Mark All Read",
              variant: "ghost",
              size: "sm",
              icon: "check",
              loading: actionBusy === "mark_all",
              onClick: () => handleMarkAllRead()
            }
          ) : null
        ] }),
        activeTab === "notifications" ? visibleNotifications.length === 0 ? /* @__PURE__ */ jsx(
          EmptyState,
          {
            icon: "bell",
            title: "No unread notifications",
            subtitle: cache.lastSyncAt ? "You're all caught up on GitHub notifications." : "Click Sync to fetch your GitHub workspace.",
            actionLabel: "Sync Now",
            onAction: () => handleSyncNow()
          }
        ) : /* @__PURE__ */ jsx(Scroll, { maxHeight: 260, children: visibleNotifications.map((notif) => /* @__PURE__ */ jsx(
          ListItem,
          {
            title: notif.subjectTitle,
            subtitle: `${notif.repo} \xB7 ${notif.subjectType} \xB7 ${formatRelativeTime(notif.updatedAt)}`,
            badge: formatNotificationReason(notif.reason),
            trailing: notif.subjectNumber ? `#${notif.subjectNumber}` : void 0,
            selected: selectedNotification?.key === notif.key,
            onClick: () => {
              setSelectedKey(notif.key);
              void loadNotificationPreview(notif);
            }
          },
          notif.key
        )) }, "gh-notifications-scroll") : activeWorkItems.length === 0 ? /* @__PURE__ */ jsx(
          EmptyState,
          {
            icon: activeTab === "issues" ? "inbox" : "code",
            title: activeTab === "issues" ? "No assigned issues" : activeTab === "reviews" ? "No pending review requests" : "No open pull requests",
            subtitle: q || effectiveRepoFilter !== ALL_REPOS_VALUE ? "Try clearing your search or repository filter." : "Click Sync Now to check GitHub for updates.",
            actionLabel: q || effectiveRepoFilter !== ALL_REPOS_VALUE ? "Clear Filters" : "Sync Now",
            onAction: () => {
              if (q || effectiveRepoFilter !== ALL_REPOS_VALUE) {
                setSearchQuery("");
                setSearchRev((r) => r + 1);
                setRepoFilter(ALL_REPOS_VALUE);
              } else {
                return handleSyncNow();
              }
              return void 0;
            }
          }
        ) : /* @__PURE__ */ jsx(Scroll, { maxHeight: 260, children: activeWorkItems.map((item) => {
          const linked = deps.syncEngine.getLinkedTask(item.key);
          const prDet = item.kind === "pr" ? cache.prDetails[item.key] : void 0;
          const labelHint = item.labels.length > 0 ? ` \xB7 ${item.labels.slice(0, 2).map((l) => l.name).join(", ")}` : "";
          return /* @__PURE__ */ jsx(
            ListItem,
            {
              title: item.title,
              subtitle: `${item.repo} \xB7 @${item.author} \xB7 ${formatRelativeTime(item.updatedAt)}${labelHint}`,
              badge: itemBadge(item, linked, prDet, today),
              trailing: item.commentsCount > 0 ? `#${item.number} \xB7 ${item.commentsCount}` : `#${item.number}`,
              selected: selectedWorkItem?.key === item.key,
              onClick: () => {
                setSelectedKey(item.key);
              }
            },
            item.key
          );
        }) }, `gh-list-scroll-${activeTab}`),
        activeTab === "notifications" && selectedNotification ? renderNotificationDetail(selectedNotification) : null,
        activeTab !== "notifications" && selectedWorkItem ? renderWorkItemDetail(selectedWorkItem, tabSource(activeTab)) : null
      ] }) : null
    ] });
  });
}

// src/index.tsx
var SYNC_TIMER_ID = "github-workspace-sync";
var MIN_TIMER_MS = 6e4;
var MAX_TIMER_MS = 24 * 60 * 60 * 1e3;
var unsubCompleted = null;
var unsubReopened = null;
function configureSyncTimer(syncEngine) {
  const settings = readSettings(fern4);
  const authenticated = hasAuthCredentials(fern4, settings);
  if (!settings.syncEnabled || !authenticated) {
    fern4.timers.clearInterval(SYNC_TIMER_ID);
    return;
  }
  const intervalMs = Math.min(
    MAX_TIMER_MS,
    Math.max(MIN_TIMER_MS, settings.syncIntervalMin * 6e4)
  );
  fern4.timers.setInterval(SYNC_TIMER_ID, intervalMs, async () => {
    await syncEngine.syncWorkspace({ force: false, silent: true });
  });
}
function buildSearchHits(store, syncEngine, rawQuery) {
  const trimmed = rawQuery.trim();
  if (!trimmed) return [];
  const hasPrefix = trimmed.toLowerCase().startsWith("gh:");
  const withoutPrefix = hasPrefix ? trimmed.slice(3).trim() : trimmed;
  const q = withoutPrefix.toLowerCase();
  if (!hasPrefix && q.length < 2) {
    return [];
  }
  const settings = readSettings(fern4);
  const cache = store.getState();
  const hits = [];
  const seen = /* @__PURE__ */ new Set();
  const pushWorkItems = (items, badge2) => {
    for (const item of items) {
      if (seen.has(item.key)) continue;
      if (!matchesRepoFilter(item.repo, settings.reposFilter)) continue;
      const matches = !q || item.title.toLowerCase().includes(q) || item.repo.toLowerCase().includes(q) || `#${item.number}`.includes(q) || item.author.toLowerCase().includes(q) || item.labels.some((l) => l.name.toLowerCase().includes(q));
      if (!matches) continue;
      seen.add(item.key);
      const linkedTask = syncEngine.getLinkedTask(item.key);
      hits.push({
        id: item.key,
        title: `#${item.number} ${item.title}`,
        subtitle: `${item.repo} \xB7 @${item.author}`,
        badge: linkedTask ? `${badge2} \xB7 Task` : badge2,
        taskId: linkedTask?.id,
        commandId: linkedTask ? void 0 : "open_item",
        commandArg: linkedTask ? void 0 : item.htmlUrl
      });
      if (hits.length >= 20) return;
    }
  };
  pushWorkItems(cache.issues, "Issue");
  if (hits.length < 20) pushWorkItems(cache.reviews, "Review");
  if (hits.length < 20) pushWorkItems(cache.myPrs, "PR");
  if (hits.length < 20) {
    for (const notif of cache.notifications) {
      if (!matchesRepoFilter(notif.repo, settings.reposFilter)) continue;
      const matches = !q || notif.subjectTitle.toLowerCase().includes(q) || notif.repo.toLowerCase().includes(q) || notif.reason.toLowerCase().includes(q);
      if (!matches) continue;
      hits.push({
        id: notif.key,
        title: notif.subjectTitle,
        subtitle: `${notif.repo} \xB7 ${notif.subjectType}`,
        badge: "Notification",
        commandId: "open_item",
        commandArg: notif.htmlUrl
      });
      if (hits.length >= 20) break;
    }
  }
  return hits;
}
function activate() {
  const store = new WorkspaceStore(fern4);
  const client = new GitHubClient(fern4, store);
  const syncEngine = new GitHubSyncEngine(fern4, store, client);
  const initialSettings = readSettings(fern4);
  let lastAuthMode = initialSettings.authMode;
  let lastReposFilterKey = initialSettings.reposFilter.join(",");
  fern4.views.register(
    "workspace",
    createWorkspaceView({
      store,
      client,
      syncEngine,
      onAuthChanged: () => {
        configureSyncTimer(syncEngine);
      }
    })
  );
  fern4.commands.register("sync", async () => {
    const summary = await syncEngine.syncWorkspace({ force: true });
    if (summary.ok) {
      fern4.ui.toast(
        `GitHub synced: ${summary.issuesCount} issues, ${summary.reviewsCount} reviews, ${summary.myPrsCount} PRs, ${summary.notificationsCount} unread`,
        "success"
      );
    } else if (summary.skipped && summary.reason) {
      fern4.ui.toast(summary.reason, "warning");
    }
    return summary;
  });
  fern4.commands.register("oauth_login", async () => {
    const settings = readSettings(fern4);
    const result = await client.authorizeOAuth(settings);
    configureSyncTimer(syncEngine);
    fern4.ui.toast("Signed in to GitHub via OAuth 2.0", "success");
    fern4.views.refresh("workspace");
    await syncEngine.syncWorkspace({ force: true });
    return result;
  });
  fern4.commands.register("oauth_logout", () => {
    const removed = client.logoutOAuth();
    configureSyncTimer(syncEngine);
    fern4.ui.toast("Signed out of GitHub OAuth 2.0", "info");
    fern4.views.refresh("workspace");
    return { removed };
  });
  fern4.commands.register(
    "open_item",
    (urlArg) => safeOpenExternal(fern4, urlArg, { githubOnly: true })
  );
  fern4.search.registerProvider(
    "gh-workspace",
    (query) => buildSearchHits(store, syncEngine, query)
  );
  fern4.hooks.beforeTaskComplete(async (task) => syncEngine.handleBeforeTaskComplete(task));
  unsubCompleted = fern4.events.on("task.completed", async (ev) => {
    await syncEngine.handleTaskCompleted(ev.entityId);
  });
  unsubReopened = fern4.events.on("task.reopened", async (ev) => {
    await syncEngine.handleTaskReopened(ev.entityId);
  });
  fern4.settings.onChange((nextAll) => {
    const nextSettings = readSettings(fern4, nextAll);
    const nextReposKey = nextSettings.reposFilter.join(",");
    if (nextSettings.authMode !== lastAuthMode) {
      lastAuthMode = nextSettings.authMode;
      store.update((c) => {
        c.etags = {};
        c.notificationsLastFetchAt = 0;
        c.rateLimitBlockedUntilMs = 0;
      });
    } else if (nextReposKey !== lastReposFilterKey) {
      store.update((c) => {
        for (const k of Object.keys(c.etags)) {
          if (k.startsWith("review_requests:") || k.startsWith("my_prs:")) {
            delete c.etags[k];
          }
        }
      });
    }
    lastReposFilterKey = nextReposKey;
    configureSyncTimer(syncEngine);
    fern4.views.refresh("workspace");
  });
  configureSyncTimer(syncEngine);
}
function deactivate() {
  fern4.timers.clearInterval(SYNC_TIMER_ID);
  if (unsubCompleted) {
    unsubCompleted();
    unsubCompleted = null;
  }
  if (unsubReopened) {
    unsubReopened();
    unsubReopened = null;
  }
  try {
    closeModalView();
  } catch {
  }
}
export {
  activate,
  deactivate
};
