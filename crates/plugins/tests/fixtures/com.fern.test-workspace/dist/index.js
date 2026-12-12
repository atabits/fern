import fern from "fern";
import * as ui from "fern:ui";

const CACHE_KEY = "workspace_cache_v1";

let activeTab = "issues";
let searchQuery = "";
let commentDraft = "";
const linkedTasks = Object.create(null);

function loadCache() {
  const raw = fern.storage.get(CACHE_KEY);
  if (raw && typeof raw === "object") {
    return raw;
  }
  return {
    issues: [],
    reviews: [],
    myPrs: [],
    notifications: [],
    prDetails: {},
  };
}

function parseChecklist(markdown) {
  const items = [];
  for (const line of String(markdown || "").split("\n")) {
    const match = line.match(/^\s*-\s*\[( |x|X)\]\s+(.+?)\s*$/);
    if (match) {
      items.push({ title: match[2], completed: match[1].toLowerCase() === "x" });
    }
  }
  return items;
}

function slugTag(name) {
  return String(name).trim().toLowerCase().replace(/\s+/g, "-");
}

function sendIssueToToday(item) {
  const existingLists = fern.lists.all();
  let targetList = existingLists.find((l) => l.name === item.repo);
  if (!targetList) {
    targetList = fern.lists.create({ name: item.repo });
  }
  const today = new Date().toISOString().slice(0, 10);
  const created = fern.tasks.create({
    title: `#${item.number} ${item.title}`,
    notes: item.body || "",
    listId: targetList.id,
    dueDate: today,
    tags: (item.labels || []).map((l) => slugTag(l.name)),
    checklist: parseChecklist(item.body),
  });
  fern.meta.set("task", created.id, "workspace", {
    key: item.key,
    repo: item.repo,
    number: item.number,
    autoClose: true,
  });
  linkedTasks[item.key] = created.id;
}

function openCommentModal(targetRef) {
  commentDraft = "";
  const modalTree = ui.vstack({ gap: 10, padding: 12 }, [
    ui.text({ text: `Add a quick comment on ${targetRef}`, muted: true }),
    ui.textArea({
      key: "ws-quick-comment-textarea",
      value: commentDraft,
      rows: 4,
      placeholder: "Write a comment...",
      onChange: (nextVal) => {
        commentDraft = nextVal;
      },
    }),
    ui.hstack({ gap: 8, justify: "end" }, [
      ui.button({
        label: "Cancel",
        variant: "ghost",
        onClick: () => fern.ui.closeModal(),
      }),
      ui.button({
        label: "Post Comment",
        variant: "primary",
        onClick: () => fern.ui.closeModal(),
      }),
    ]),
  ]);
  fern.ui.openModal(`Comment on ${targetRef}`, modalTree);
}

function renderCheckRuns(prDetail) {
  if (!prDetail || !prDetail.ci) {
    return [];
  }
  const summaryLabel =
    prDetail.ci.failed > 0
      ? `CI: ${prDetail.ci.failed} failed`
      : `CI: ${prDetail.ci.passed} passed`;
  const summaryColor = prDetail.ci.failed > 0 ? "error" : "success";
  const rows = [
    ui.hstack({ gap: 8, align: "center" }, [
      ui.badge({ label: summaryLabel, color: summaryColor }),
      ui.text({
        text: `${prDetail.headRef} -> ${prDetail.baseRef}`,
        muted: true,
      }),
    ]),
  ];
  for (const check of prDetail.ci.checks || []) {
    rows.push(
      ui.hstack({ gap: 8, align: "center", justify: "between" }, [
        ui.text(check.name),
        ui.badge({
          label: check.detail,
          color: check.state === "failing" ? "error" : "success",
        }),
        ui.iconButton({
          icon: "external-link",
          tooltip: `Open ${check.name}`,
          onClick: () => {},
        }),
      ]),
    );
  }
  return rows;
}

function renderWorkspaceView() {
  if (!fern.settings.hasSecret("token")) {
    return ui.vstack({ gap: 12, padding: 16 }, [
      ui.card({ title: "Connect Your Workspace Account" }, [
        ui.text({
          text: "Configure an access token in Settings to view synced issues and reviews.",
          muted: true,
        }),
        ui.button({
          label: "Open Settings",
          variant: "primary",
          onClick: () => fern.ui.openSettings(),
        }),
      ]),
    ]);
  }

  const cache = loadCache();
  const issues = cache.issues || [];
  const reviews = cache.reviews || [];
  const myPrs = cache.myPrs || [];
  const notifications = cache.notifications || [];
  const prDetails = cache.prDetails || {};

  const listNodes = [];
  const detailNodes = [];
  if (activeTab === "issues") {
    for (const item of issues) {
      const linked = Boolean(linkedTasks[item.key]);
      listNodes.push(
        ui.listItem({
          key: item.key,
          title: item.title,
          subtitle: `${item.repo}#${item.number}`,
          badge: linked ? "In Today" : "Open",
          selected: true,
          onClick: () => {},
        }),
      );
      const actionRow = [
        linked
          ? ui.badge({ label: "In Today", color: "success" })
          : ui.button({
              label: "To Today",
              variant: "primary",
              size: "sm",
              onClick: () => sendIssueToToday(item),
            }),
        ui.button({
          label: "Comment",
          variant: "secondary",
          size: "sm",
          onClick: () => openCommentModal(`${item.repo}#${item.number}`),
        }),
      ];
      const labelBadges = (item.labels || []).map((l) =>
        ui.badge({ label: l.name, color: "accent" }),
      );
      detailNodes.push(
        ui.card({ title: `#${item.number} ${item.title}`, subtitle: item.repo }, [
          ui.hstack({ gap: 6, wrap: true }, labelBadges),
          ui.markdown(item.body || ""),
          ui.hstack({ gap: 8, align: "center" }, actionRow),
        ]),
      );
    }
  } else if (activeTab === "reviews") {
    for (const pr of reviews) {
      listNodes.push(
        ui.listItem({
          key: pr.key,
          title: pr.title,
          subtitle: `${pr.repo}#${pr.number}`,
          badge: "Review",
          selected: true,
          onClick: () => {},
        }),
      );
      detailNodes.push(
        ui.card({ title: `#${pr.number} ${pr.title}`, subtitle: pr.repo }, [
          ui.markdown(pr.body || ""),
          ...renderCheckRuns(prDetails[pr.key]),
          ui.hstack({ gap: 8 }, [
            ui.button({
              label: "Comment",
              variant: "secondary",
              size: "sm",
              onClick: () => openCommentModal(`${pr.repo}#${pr.number}`),
            }),
          ]),
        ]),
      );
    }
  } else if (activeTab === "prs") {
    for (const pr of myPrs) {
      listNodes.push(
        ui.listItem({
          key: pr.key,
          title: pr.title,
          subtitle: `${pr.repo}#${pr.number}`,
          badge: pr.draft ? "Draft" : "Open",
          selected: true,
          onClick: () => {},
        }),
      );
      detailNodes.push(
        ui.card({ title: `#${pr.number} ${pr.title}`, subtitle: pr.repo }, [
          ui.hstack({ gap: 6 }, [
            ui.badge({ label: pr.draft ? "Draft" : "Ready", color: "muted" }),
          ]),
          ui.markdown(pr.body || ""),
        ]),
      );
    }
  } else if (activeTab === "notifications") {
    for (const notif of notifications) {
      const targetRef = notif.subjectNumber
        ? `${notif.repo}#${notif.subjectNumber}`
        : notif.repo;
      listNodes.push(
        ui.listItem({
          key: notif.key,
          title: notif.subjectTitle,
          subtitle: `${notif.repo} · ${notif.reason}`,
          badge: notif.unread ? "Unread" : "Read",
          selected: true,
          onClick: () => {},
        }),
      );
      detailNodes.push(
        ui.card({ title: notif.subjectTitle, subtitle: notif.repo }, [
          ui.hstack({ gap: 8 }, [
            ui.button({
              label: "Mark Read",
              variant: "secondary",
              size: "sm",
              onClick: () => {},
            }),
            ui.button({
              label: "Comment",
              variant: "secondary",
              size: "sm",
              onClick: () => openCommentModal(targetRef),
            }),
          ]),
        ]),
      );
    }
  }

  return ui.vstack({ gap: 10, padding: 12 }, [
    ui.hstack({ gap: 8, align: "center", justify: "between" }, [
      ui.heading({ text: "Workspace", level: 2 }),
      ui.input({
        key: "ws-workspace-search",
        value: searchQuery,
        placeholder: "Filter workspace...",
        onChange: (nextVal) => {
          searchQuery = nextVal;
        },
      }),
      ui.iconButton({
        icon: "refresh",
        tooltip: "Sync",
        onClick: () => {},
      }),
    ]),
    ui.segmentedTabs({
      key: "ws-workspace-tabs",
      value: activeTab,
      options: [
        { label: `Assigned Issues (${issues.length})`, value: "issues" },
        { label: `Review Requests (${reviews.length})`, value: "reviews" },
        { label: `My PRs (${myPrs.length})`, value: "prs" },
        { label: `Notifications (${notifications.length})`, value: "notifications" },
      ],
      onChange: (nextTab) => {
        activeTab = nextTab;
      },
    }),
    ui.scroll({ key: "ws-workspace-scroll", maxHeight: 240 }, listNodes),
    ...detailNodes,
  ]);
}

function searchWorkspace(rawQuery) {
  const trimmed = String(rawQuery || "").trim();
  if (!trimmed) return [];
  const hasPrefix = trimmed.toLowerCase().startsWith("ws:");
  const q = (hasPrefix ? trimmed.slice(3) : trimmed).trim().toLowerCase();
  if (!hasPrefix && q.length < 2) {
    return [];
  }
  const cache = loadCache();
  const hits = [];
  for (const item of cache.issues || []) {
    if (
      !q ||
      item.title.toLowerCase().includes(q) ||
      item.repo.toLowerCase().includes(q) ||
      `#${item.number}`.includes(q)
    ) {
      const taskId = linkedTasks[item.key];
      hits.push({
        id: item.key,
        title: `#${item.number} ${item.title}`,
        subtitle: item.repo,
        badge: taskId ? "Issue · Task" : "Issue",
        taskId: taskId || undefined,
      });
    }
  }
  return hits;
}

export function activate() {
  fern.views.register("workspace", {
    render: renderWorkspaceView,
  });

  fern.commands.register("sync", () => ({ ok: true }));

  fern.commands.register("open_item", (urlArg) => {
    if (typeof urlArg !== "string" || !urlArg.trim()) {
      return false;
    }
    try {
      fern.system.openExternal(urlArg);
      return true;
    } catch {
      return false;
    }
  });

  fern.search.registerProvider("test-workspace", (query) => searchWorkspace(query));

  fern.hooks.beforeTaskComplete(async (task) => {
    const meta = fern.meta.get("task", task.id, "workspace");
    if (!meta || !meta.autoClose) {
      return { cancel: false };
    }
    const confirmed = await fern.ui.confirm(
      "Close Linked Item?",
      `Also close ${meta.repo}#${meta.number}?`,
    );
    if (!confirmed) {
      return { cancel: true, reason: "User declined closing linked item" };
    }
    return { cancel: false };
  });
}

export function deactivate() {}
