/**
 * MediaHub Launcher — Frontend Application Shell Controller.
 *
 * Purely event-driven: zero polling timers, zero framework overhead.
 * State lives in `launcher-core`; this file mirrors snapshots and applies
 * incremental `launcher:event` updates to the active DOM nodes.
 */

import { formatBytes, translateError } from "./i18n/ar.js";
import { invokeCommand, listenLauncherEvents } from "./bridge.js";
import { mountSearchView } from "./views/search.js";
import { mountQueueView } from "./views/queue.js";
import { mountLibraryView } from "./views/library.js";
import { mountSettingsView } from "./views/settings.js";

const shellEl = document.getElementById("app-shell");
const navButtons = Array.from(document.querySelectorAll(".nav-btn"));
const panels = {
  search: document.getElementById("view-search"),
  queue: document.getElementById("view-queue"),
  library: document.getElementById("view-library"),
  settings: document.getElementById("view-settings"),
};

const queueBadge = document.getElementById("nav-queue-badge");
const libraryBadge = document.getElementById("nav-library-badge");
const weakPcPillText = document.getElementById("weak-pc-pill-text");
const engineMetaEl = document.getElementById("engine-meta");
const overallBarEl = document.getElementById("overall-progress-bar");
const overallLabelEl = document.getElementById("overall-strip-label");
const overallStatsEl = document.getElementById("overall-strip-stats");
const overallFillEl = document.getElementById("overall-strip-fill");
const toastEl = document.getElementById("toast");

const state = {
  settings: null,
  queueSnapshot: { summary: {}, jobs: [] },
  library: [],
  toastTimer: null,
};

function showToast(message) {
  toastEl.textContent = message;
  toastEl.hidden = false;
  if (state.toastTimer) clearTimeout(state.toastTimer);
  state.toastTimer = setTimeout(() => {
    toastEl.hidden = true;
  }, 3200);
}

const viewContext = {
  getSettings: () => state.settings,
  getQueueSnapshot: () => state.queueSnapshot,
  showToast,
};

// Mount all four screens once on startup.
mountSearchView(panels.search, viewContext);
const queueView = mountQueueView(panels.queue, viewContext);
const libraryView = mountLibraryView(panels.library, viewContext);
const settingsView = mountSettingsView(panels.settings, viewContext);

function switchView(targetView) {
  for (const btn of navButtons) {
    const active = btn.dataset.view === targetView;
    btn.classList.toggle("is-active", active);
    btn.setAttribute("aria-selected", String(active));
  }
  for (const [key, panel] of Object.entries(panels)) {
    const active = key === targetView;
    panel.hidden = !active;
    panel.classList.toggle("is-active", active);
  }
}

for (const btn of navButtons) {
  btn.addEventListener("click", () => switchView(btn.dataset.view));
}

function applySettings(settings) {
  state.settings = settings;
  shellEl.classList.toggle("is-ad-dismissed", Boolean(settings.ad_dismissed));
  weakPcPillText.textContent = settings.weak_pc_mode
    ? "وضع الأداء الخفيف مفعّل"
    : "الوضع القياسي للأداء";
  settingsView.render(settings);
}

function applyOverallSummary(summary) {
  const total = summary?.total_jobs || 0;
  const activeOrQueued = (summary?.active_jobs || 0) + (summary?.queued_jobs || 0);

  queueBadge.hidden = activeOrQueued === 0;
  queueBadge.textContent = String(activeOrQueued);

  if (total === 0) {
    overallBarEl.hidden = true;
    return;
  }

  overallBarEl.hidden = false;
  const pct = Math.min(100, Math.max(0, summary.overall_percent || 0));
  overallFillEl.style.width = `${pct.toFixed(1)}%`;
  overallFillEl.classList.toggle("is-completed", pct >= 100 && activeOrQueued === 0);

  if (summary.active_jobs > 0) {
    overallLabelEl.textContent = `جاري تنزيل ${summary.active_jobs} من ${total} عناصر`;
  } else if (summary.paused_jobs > 0) {
    overallLabelEl.textContent = `التنزيل متوقف مؤقتاً (${summary.completed_jobs}/${total} مكتمل)`;
  } else {
    overallLabelEl.textContent = `اكتمل ${summary.completed_jobs} من ${total} عناصر`;
  }

  const speedText =
    summary.aggregate_speed_bytes_per_sec > 0
      ? ` • ${formatBytes(summary.aggregate_speed_bytes_per_sec)}/s`
      : "";
  overallStatsEl.textContent = `${pct.toFixed(1)}%${speedText}`;
}

function applyLibrary(items) {
  state.library = items || [];
  libraryBadge.hidden = state.library.length === 0;
  libraryBadge.textContent = String(state.library.length);
  libraryView.render(state.library);
}

async function dismissSideAd() {
  if (!state.settings) return;
  try {
    await invokeCommand("update_settings", {
      settings: { ...state.settings, ad_dismissed: true },
    });
  } catch (err) {
    showToast(translateError(err));
  }
}

document.getElementById("btn-dismiss-ad")?.addEventListener("click", dismissSideAd);
document.getElementById("btn-dismiss-ad-secondary")?.addEventListener("click", dismissSideAd);

async function bootstrap() {
  // Subscribe to Rust push events before initial snapshot fetch.
  await listenLauncherEvents((event) => {
    if (!event || !event.type) return;
    switch (event.type) {
      case "job_updated": {
        const { job, summary } = event.payload;
        const idx = state.queueSnapshot.jobs.findIndex((j) => j.job_id === job.job_id);
        if (idx >= 0) {
          state.queueSnapshot.jobs[idx] = job;
        }
        state.queueSnapshot.summary = summary;
        applyOverallSummary(summary);
        queueView.patchJob(job);
        break;
      }
      case "queue_changed": {
        state.queueSnapshot = event.payload;
        applyOverallSummary(event.payload.summary);
        queueView.renderFull(event.payload);
        break;
      }
      case "library_changed": {
        applyLibrary(event.payload);
        break;
      }
      case "settings_changed": {
        applySettings(event.payload);
        break;
      }
    }
  });

  // Load initial state in parallel for minimal cold-start latency.
  const [info, settings, snapshot, library] = await Promise.all([
    invokeCommand("get_app_info"),
    invokeCommand("get_settings"),
    invokeCommand("get_queue_snapshot"),
    invokeCommand("get_library"),
  ]);

  engineMetaEl.textContent = `${info.engine_name} • v${info.app_version}`;
  applySettings(settings);
  state.queueSnapshot = snapshot;
  applyOverallSummary(snapshot.summary);
  queueView.renderFull(snapshot);
  applyLibrary(library);
}

bootstrap().catch((err) => {
  showToast(translateError(err));
});
