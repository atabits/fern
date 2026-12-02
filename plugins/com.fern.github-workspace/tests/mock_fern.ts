import type {
  HttpResponse,
  ListDraft,
  OAuthTokenSummary,
  Task,
  TaskDraft,
  TaskFilter,
  TaskList,
  TaskPatch,
} from "fern";
import type { FernHost } from "../src/types.ts";

export interface RecordedFetch {
  url: string;
  method: string;
  headers: Record<string, string>;
  body?: unknown;
}

export interface MockHttpReply {
  status: number;
  headers?: Record<string, string>;
  body?: unknown;
  url?: string;
}

export interface MockHostControllers {
  host: FernHost;
  settingsValues: Record<string, unknown>;
  secrets: Map<string, string>;
  secretSettingKeys: Set<string>;
  fetches: RecordedFetch[];
  toasts: Array<{ message: string; level: string }>;
  refreshedViews: string[];
  openedTasks: string[];
  openedExternal: string[];
  clipboard: string[];
  oauthCalls: Array<{ kind: "authorize" | "refresh" | "clearTokens"; arg: unknown }>;
  setHttpHandler(fn: (req: RecordedFetch) => MockHttpReply | Promise<MockHttpReply>): void;
  setConfirmHandler(fn: (title: string, body: string) => boolean | Promise<boolean>): void;
  setPromptHandler(
    fn: (title: string, placeholder?: string | null, def?: string | null) => string | null | Promise<string | null>,
  ): void;
  getChecklist(taskId: string): Array<{ id: string; taskId: string; title: string; completed: boolean }>;
}

const DEFAULT_SETTINGS: Record<string, unknown> = {
  auth_mode: "pat",
  oauth_client_id: "",
  repos_filter: "",
  sync_enabled: true,
  sync_interval_min: 5,
  sync_issues_to_tasks: true,
  sync_reviews_to_tasks: false,
  sync_my_prs_to_tasks: false,
  auto_create_repo_lists: true,
  list_name_prefix: "",
  sync_labels_to_tags: true,
  label_tag_prefix: "",
  sync_checklist: true,
  close_issue_on_complete: true,
  confirm_before_close: true,
  reopen_issue_on_reopen: false,
};

export function createMockFernHost(initialSettings: Record<string, unknown> = {}): MockHostControllers {
  let seq = 1;
  const nextId = (prefix: string) => `${prefix}-${seq++}`;

  const settingsValues: Record<string, unknown> = { ...DEFAULT_SETTINGS, ...initialSettings };
  const secrets = new Map<string, string>();
  const secretSettingKeys = new Set<string>(["token", "oauth_client_secret"]);

  let tasksMap = new Map<string, Task>();
  let checklistsMap = new Map<
    string,
    Array<{ id: string; taskId: string; title: string; completed: boolean }>
  >();
  let listsMap = new Map<string, TaskList>();
  let storageMap = new Map<string, unknown>();
  let metaMap = new Map<string, unknown>();

  const fetches: RecordedFetch[] = [];
  const toasts: Array<{ message: string; level: string }> = [];
  const refreshedViews: string[] = [];
  const openedTasks: string[] = [];
  const openedExternal: string[] = [];
  const clipboard: string[] = [];
  const oauthCalls: Array<{ kind: "authorize" | "refresh" | "clearTokens"; arg: unknown }> = [];

  let httpHandler: (req: RecordedFetch) => MockHttpReply | Promise<MockHttpReply> = () => ({
    status: 404,
    body: { message: "unhandled mock endpoint" },
  });
  let confirmHandler: (title: string, body: string) => boolean | Promise<boolean> = () => true;
  let promptHandler: (
    title: string,
    placeholder?: string | null,
    def?: string | null,
  ) => string | null | Promise<string | null> = () => "";

  const metaKey = (type: string, id: string, key: string) => `${type}:${id}:${key}`;

  const clone = <T>(val: T): T => JSON.parse(JSON.stringify(val)) as T;

  const parsePriority = (p: unknown): Task["priority"] => {
    if (p === "low" || p === "medium" || p === "high" || p === "none") return p;
    return "none";
  };

  const updateChecklist = (
    taskId: string,
    raw: Array<string | { title: string; completed?: boolean }>,
  ) => {
    const items = raw
      .map((entry) => {
        if (typeof entry === "string") {
          return {
            id: nextId("chk"),
            taskId,
            title: entry,
            completed: false,
          };
        }
        return {
          id: nextId("chk"),
          taskId,
          title: entry.title,
          completed: Boolean(entry.completed),
        };
      })
      .filter((i) => i.title.trim().length > 0);
    checklistsMap.set(taskId, items);
    const task = tasksMap.get(taskId);
    if (task) {
      task.checklist =
        items.length > 0
          ? { done: items.filter((i) => i.completed).length, total: items.length }
          : null;
    }
  };

  const host = {
    tasks: {
      list(filter?: TaskFilter): Task[] {
        let out = Array.from(tasksMap.values());
        if (!filter?.includeDeleted) {
          out = out.filter((t) => t.deletedAt === null);
        }
        if (typeof filter?.completed === "boolean") {
          out = out.filter((t) => t.completed === filter.completed);
        }
        if (filter?.listId) {
          out = out.filter((t) => t.listId === filter.listId);
        }
        if (filter?.tag) {
          const want = filter.tag.toLowerCase();
          out = out.filter((t) => t.tags.some((tg) => tg.toLowerCase() === want));
        }
        return out.map((t) => clone(t));
      },
      get(id: string): Task | null {
        const t = tasksMap.get(id);
        return t ? clone(t) : null;
      },
      create(draft: string | TaskDraft): Task {
        const d: TaskDraft = typeof draft === "string" ? { title: draft } : draft;
        const id = nextId("task");
        const now = Date.now();
        const task: Task = {
          id,
          title: d.title.trim(),
          notes: d.notes ?? "",
          listId: d.listId ?? null,
          parentId: null,
          sectionId: d.sectionId ?? null,
          kind: d.kind ?? "task",
          priority: parsePriority(d.priority),
          dueDate: d.dueDate ?? null,
          dueTime: d.dueTime ?? null,
          deadline: d.deadline ?? null,
          endDate: d.endDate ?? null,
          endTime: d.endTime ?? null,
          startDate: d.startDate ?? null,
          scheduleBucket:
            d.scheduleBucket === "evening" || d.scheduleBucket === "someday"
              ? d.scheduleBucket
              : "none",
          horizon: d.horizon ?? null,
          repeat: d.repeat ?? null,
          tags: Array.isArray(d.tags) ? [...d.tags] : [],
          checklist: null,
          completed: false,
          completedAt: null,
          deletedAt: null,
          wontDoAt: null,
          inProgressAt: null,
          pinnedAt: null,
          createdAt: now,
          modifiedAt: now,
          location: d.location ?? null,
          timezone: d.timezone ?? null,
          isFloating: Boolean(d.isFloating),
          constantReminder: Boolean(d.constantReminder),
          reminders: d.reminders ? [...d.reminders] : [],
        };
        tasksMap.set(id, task);
        if (d.checklist) {
          updateChecklist(id, d.checklist);
        }
        return clone(tasksMap.get(id)!);
      },
      update(id: string, patch: TaskPatch): Task {
        const task = tasksMap.get(id);
        if (!task) throw new Error(`task not found: ${id}`);
        if (patch.title !== undefined) task.title = patch.title.trim();
        if (patch.notes !== undefined) task.notes = patch.notes;
        if (patch.listId !== undefined) task.listId = patch.listId ?? null;
        if (patch.dueDate !== undefined) task.dueDate = patch.dueDate ?? null;
        if (patch.scheduleBucket !== undefined) {
          task.scheduleBucket =
            patch.scheduleBucket === "evening" || patch.scheduleBucket === "someday"
              ? patch.scheduleBucket
              : "none";
        }
        if (patch.tags !== undefined) task.tags = [...patch.tags];
        if (patch.checklist !== undefined) updateChecklist(id, patch.checklist);
        if (patch.completed !== undefined) {
          task.completed = patch.completed;
          task.completedAt = patch.completed ? Date.now() : null;
        }
        task.modifiedAt = Date.now();
        return clone(task);
      },
      complete(id: string) {
        const task = tasksMap.get(id);
        if (!task) throw new Error(`task not found: ${id}`);
        task.completed = true;
        task.completedAt = Date.now();
        return clone(task);
      },
      reopen(id: string): Task {
        const task = tasksMap.get(id);
        if (!task) throw new Error(`task not found: ${id}`);
        task.completed = false;
        task.completedAt = null;
        return clone(task);
      },
      delete(id: string): boolean {
        const task = tasksMap.get(id);
        if (!task) return false;
        task.deletedAt = Date.now();
        return true;
      },
      subtasks(): Task[] {
        return [];
      },
      addSubtask(parentId: string, title: string): Task {
        const t = host.tasks.create({ title });
        const stored = tasksMap.get(t.id)!;
        stored.parentId = parentId;
        return clone(stored);
      },
      checklist(id: string) {
        return clone(checklistsMap.get(id) ?? []);
      },
    },
    lists: {
      all(): TaskList[] {
        return Array.from(listsMap.values()).map((l) => clone(l));
      },
      folders() {
        return [];
      },
      sections() {
        return [];
      },
      create(draft: string | ListDraft): TaskList {
        const d: ListDraft = typeof draft === "string" ? { name: draft } : draft;
        const id = nextId("list");
        const list: TaskList = {
          id,
          name: d.name.trim(),
          color: d.color ?? null,
          openCount: 0,
          icon: d.icon ?? null,
          folderId: d.folderId ?? null,
          kind: d.kind ?? "task",
          inSmartLists: d.inSmartLists ?? true,
          archived: false,
          notes: d.notes ?? "",
          deadline: d.deadline ?? null,
          completedAt: null,
        };
        listsMap.set(id, list);
        return clone(list);
      },
      rename(id: string, name: string): boolean {
        const list = listsMap.get(id);
        if (!list) return false;
        list.name = name;
        return true;
      },
    },
    tags: {
      all() {
        const counts = new Map<string, number>();
        for (const t of tasksMap.values()) {
          if (t.deletedAt !== null || t.completed) continue;
          for (const tag of t.tags) {
            counts.set(tag, (counts.get(tag) ?? 0) + 1);
          }
        }
        return Array.from(counts.entries()).map(([name, openCount]) => ({
          name,
          color: null,
          openCount,
          parent: null,
          pinned: false,
        }));
      },
      setTaskTags(taskId: string, tags: string[]): boolean {
        const t = tasksMap.get(taskId);
        if (!t) throw new Error(`task not found: ${taskId}`);
        t.tags = [...tags];
        return true;
      },
    },
    batch<T>(fn: () => T): T {
      const snapTasks = clone(Array.from(tasksMap.entries()));
      const snapChecklists = clone(Array.from(checklistsMap.entries()));
      const snapLists = clone(Array.from(listsMap.entries()));
      const snapMeta = clone(Array.from(metaMap.entries()));
      try {
        const res = fn();
        if (res && typeof (res as unknown as Promise<unknown>).then === "function") {
          throw new Error("fern.batch(fn) callback must be synchronous");
        }
        return res;
      } catch (err) {
        tasksMap = new Map(snapTasks);
        checklistsMap = new Map(snapChecklists);
        listsMap = new Map(snapLists);
        metaMap = new Map(snapMeta);
        throw err;
      }
    },
    storage: {
      get<T = unknown>(key: string): T | null {
        if (!storageMap.has(key)) return null;
        return clone(storageMap.get(key)) as T;
      },
      set(key: string, value: unknown): boolean {
        storageMap.set(key, clone(value));
        return true;
      },
      delete(key: string): boolean {
        return storageMap.delete(key);
      },
      keys(prefix?: string | null): string[] {
        const all = Array.from(storageMap.keys());
        return prefix ? all.filter((k) => k.startsWith(prefix)) : all;
      },
    },
    meta: {
      get<T = unknown>(entityType: string, entityId: string, key: string): T | null {
        const k = metaKey(entityType, entityId, key);
        if (!metaMap.has(k)) return null;
        return clone(metaMap.get(k)) as T;
      },
      set(entityType: string, entityId: string, key: string, value: unknown): boolean {
        metaMap.set(metaKey(entityType, entityId, key), clone(value));
        return true;
      },
      list(entityType: string, entityId: string): Record<string, unknown> {
        const prefix = `${entityType}:${entityId}:`;
        const out: Record<string, unknown> = {};
        for (const [k, v] of metaMap.entries()) {
          if (k.startsWith(prefix)) {
            out[k.slice(prefix.length)] = clone(v);
          }
        }
        return out;
      },
      delete(entityType: string, entityId: string, key: string): boolean {
        return metaMap.delete(metaKey(entityType, entityId, key));
      },
    },
    settings: {
      get<T = unknown>(key: string): T | null {
        if (secretSettingKeys.has(key)) {
          throw new Error("secret settings cannot be read directly from JS");
        }
        return (key in settingsValues ? clone(settingsValues[key]) : null) as T | null;
      },
      all(): Record<string, unknown> {
        return clone(settingsValues);
      },
      hasSecret(key: string): boolean {
        return secrets.has(key) && (secrets.get(key)?.length ?? 0) > 0;
      },
      onChange() {},
    },
    http: {
      async fetch(
        url: string,
        options?: { method?: string; headers?: Record<string, string>; body?: unknown; timeoutMs?: number },
      ): Promise<HttpResponse> {
        const rec: RecordedFetch = {
          url,
          method: (options?.method ?? "GET").toUpperCase(),
          headers: { ...(options?.headers ?? {}) },
          body: options?.body,
        };
        fetches.push(rec);

        // Verify `${secret:key}` references exist in vault (mirroring Rust SecretsVault::interpolate_secrets).
        for (const val of Object.values(rec.headers)) {
          const matches = val.matchAll(/\$\{secret:([^}]+)\}/g);
          for (const m of matches) {
            const secretKey = m[1];
            if (!secrets.has(secretKey)) {
              throw new Error(`missing secret "${secretKey}" in vault`);
            }
          }
        }

        const reply = await httpHandler(rec);
        const normalizedHeaders: Record<string, string> = {};
        for (const [k, v] of Object.entries(reply.headers ?? {})) {
          normalizedHeaders[k.toLowerCase()] = v;
        }
        const bodyStr =
          reply.body === undefined || reply.body === null
            ? ""
            : typeof reply.body === "string"
              ? reply.body
              : JSON.stringify(reply.body);
        return {
          ok: reply.status >= 200 && reply.status < 300,
          status: reply.status,
          url: reply.url ?? url,
          headers: normalizedHeaders,
          body: bodyStr,
          text: () => bodyStr,
          json: <T = unknown>() => JSON.parse(bodyStr) as T,
        };
      },
    },
    oauth: {
      async authorize(opts: Record<string, unknown>): Promise<OAuthTokenSummary> {
        oauthCalls.push({ kind: "authorize", arg: clone(opts) });
        const accessKey = String(opts.saveAccessTokenAs ?? "access_token");
        const refreshKey = opts.saveRefreshTokenAs ? String(opts.saveRefreshTokenAs) : null;
        secrets.set(accessKey, "gho_mock_access_token");
        if (refreshKey) {
          secrets.set(refreshKey, "ghr_mock_refresh_token");
        }
        return {
          ok: true,
          tokenType: "bearer",
          scope: "repo notifications read:user",
          expiresIn: 28800,
          hasRefreshToken: Boolean(refreshKey),
        };
      },
      async refresh(opts: Record<string, unknown>): Promise<OAuthTokenSummary> {
        oauthCalls.push({ kind: "refresh", arg: clone(opts) });
        const accessKey = String(opts.saveAccessTokenAs ?? "access_token");
        secrets.set(accessKey, "gho_refreshed_access_token");
        return {
          ok: true,
          tokenType: "bearer",
          scope: "repo notifications read:user",
          expiresIn: 28800,
          hasRefreshToken: true,
        };
      },
      clearTokens(keys?: string | string[] | null): number {
        oauthCalls.push({ kind: "clearTokens", arg: clone(keys) });
        const list = Array.isArray(keys)
          ? keys
          : typeof keys === "string"
            ? [keys]
            : ["access_token", "refresh_token"];
        let removed = 0;
        for (const k of list) {
          if (secrets.delete(k)) removed += 1;
        }
        return removed;
      },
    },
    views: {
      register() {},
      refresh(viewId: string) {
        refreshedViews.push(viewId);
      },
    },
    ui: {
      toast(message: string, level?: string | null) {
        toasts.push({ message, level: level ?? "info" });
      },
      async confirm(title: string, body: string): Promise<boolean> {
        return confirmHandler(title, body);
      },
      async prompt(
        title: string,
        placeholder?: string | null,
        defaultValue?: string | null,
      ): Promise<string | null> {
        return promptHandler(title, placeholder, defaultValue);
      },
      openModal() {},
      closeModal() {},
      openTask(taskId: string) {
        openedTasks.push(taskId);
      },
      openSettings() {},
    },
    system: {
      locale: () => "en",
      themeAppearance: () => "dark" as const,
      openExternal(url: string) {
        openedExternal.push(url);
      },
      clipboardWrite(text: string) {
        clipboard.push(text);
      },
    },
  } as unknown as FernHost;

  return {
    host,
    settingsValues,
    secrets,
    secretSettingKeys,
    fetches,
    toasts,
    refreshedViews,
    openedTasks,
    openedExternal,
    clipboard,
    oauthCalls,
    setHttpHandler(fn) {
      httpHandler = fn;
    },
    setConfirmHandler(fn) {
      confirmHandler = fn;
    },
    setPromptHandler(fn) {
      promptHandler = fn;
    },
    getChecklist(taskId: string) {
      return clone(checklistsMap.get(taskId) ?? []);
    },
  };
}
