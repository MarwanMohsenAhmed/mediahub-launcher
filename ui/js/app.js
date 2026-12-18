/**
 * MediaHub Launcher — Frontend Application Shell Controller.
 *
 * Purely event-driven: zero polling timers, zero framework overhead.
 * State lives in `launcher-core`; this file mirrors snapshots and applies
 * incremental `launcher:event` updates to the active DOM nodes.
 */

import { S, formatBytes, translateError, setLanguage, currentLanguage } from "./i18n/index.js";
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

let queueView, libraryView, settingsView;
function mountAll() {
  mountSearchView(panels.search, viewContext);
  queueView = mountQueueView(panels.queue, viewContext);
  libraryView = mountLibraryView(panels.library, viewContext);
  settingsView = mountSettingsView(panels.settings, viewContext);
}
mountAll();

function applyShellStrings() {
  const sh = S.shell;
  document.querySelector(".brand-title").textContent = sh.brand;
  const labels = { search: sh.navSearch, queue: sh.navQueue, library: sh.navLibrary, settings: sh.navSettings };
  for (const btn of navButtons) btn.querySelector(".nav-label").textContent = labels[btn.dataset.view];
  document.querySelector(".ad-tag").textContent = sh.adTag;
  document.querySelector(".ad-title").textContent = sh.adTitle;
  document.querySelector(".ad-body").textContent = sh.adBody;
  document.getElementById("btn-dismiss-ad-secondary").textContent = sh.adHide;
  const closeBtn = document.getElementById("btn-dismiss-ad");
  closeBtn.title = sh.adClose; closeBtn.setAttribute("aria-label", sh.adClose);
}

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
  const langChanged = (settings.ui_language || "ar") !== currentLanguage();
  state.settings = settings;
  if (langChanged) {
    setLanguage(settings.ui_language || "ar");
    mountAll();
    queueView.renderFull(state.queueSnapshot);
    libraryView.render(state.library);
  }
  applyShellStrings();
  shellEl.classList.toggle("is-ad-dismissed", Boolean(settings.ad_dismissed));
  weakPcPillText.textContent = settings.weak_pc_mode ? S.shell.weakPcOn : S.shell.weakPcOff;
  settingsView.render(settings);
  applyOverallSummary(state.queueSnapshot.summary);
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
    overallLabelEl.textContent = S.shell.downloading(summary.active_jobs, total);
  } else if (summary.paused_jobs > 0) {
    overallLabelEl.textContent = S.shell.paused(summary.completed_jobs, total);
  } else {
    overallLabelEl.textContent = S.shell.completed(summary.completed_jobs, total);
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
