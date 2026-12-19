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
const navRailEl = document.getElementById("nav-rail");
const adRailEl = document.getElementById("side-ad-rail");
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
const overallTrackEl = document.getElementById("overall-strip-track");
const overallFillEl = document.getElementById("overall-strip-fill");
const bootstrapBannerEl = document.getElementById("bootstrap-banner");
const bootstrapBannerTextEl = document.getElementById("bootstrap-banner-text");
const bootstrapRetryBtn = document.getElementById("btn-bootstrap-retry");
const toastEl = document.getElementById("toast");
const toastMsgEl = document.getElementById("toast-message");
const toastCloseBtn = document.getElementById("toast-close");

const state = {
  settings: null,
  queueSnapshot: { summary: {}, jobs: [] },
  library: [],
  toastTimer: null,
  listening: false,
};

function hideToast() {
  toastEl.hidden = true;
  if (state.toastTimer) {
    clearTimeout(state.toastTimer);
    state.toastTimer = null;
  }
}

function showToast(message, { isError = false } = {}) {
  toastMsgEl.textContent = message;
  toastEl.classList.toggle("is-error", Boolean(isError));
  toastEl.setAttribute("role", isError ? "alert" : "status");
  toastEl.setAttribute("aria-live", isError ? "assertive" : "polite");
  toastEl.hidden = false;
  if (state.toastTimer) clearTimeout(state.toastTimer);
  state.toastTimer = setTimeout(hideToast, isError ? 5000 : 3200);
}

toastCloseBtn?.addEventListener("click", hideToast);

const viewContext = {
  getSettings: () => state.settings,
  getQueueSnapshot: () => state.queueSnapshot,
  showToast,
};

let searchView;
let queueView;
let libraryView;
let settingsView;

function mountAll() {
  const prevSearch = searchView ? searchView.getState() : null;
  searchView = mountSearchView(panels.search, viewContext);
  if (prevSearch) searchView.restoreState(prevSearch);
  queueView = mountQueueView(panels.queue, viewContext);
  libraryView = mountLibraryView(panels.library, viewContext);
  settingsView = mountSettingsView(panels.settings, viewContext);
}
mountAll();

function applyShellStrings() {
  const sh = S.shell;
  document.title = sh.pageTitle;
  if (navRailEl) navRailEl.setAttribute("aria-label", sh.navAriaLabel);
  if (adRailEl) adRailEl.setAttribute("aria-label", sh.adAriaLabel);
  document.querySelector(".brand-title").textContent = sh.brand;
  const labels = {
    search: sh.navSearch,
    queue: sh.navQueue,
    library: sh.navLibrary,
    settings: sh.navSettings,
  };
  for (const btn of navButtons) {
    btn.querySelector(".nav-label").textContent = labels[btn.dataset.view];
  }
  document.querySelector(".ad-tag").textContent = sh.adTag;
  document.querySelector(".ad-title").textContent = sh.adTitle;
  document.querySelector(".ad-body").textContent = sh.adBody;
  document.getElementById("btn-dismiss-ad-secondary").textContent = sh.adHide;
  const closeBtn = document.getElementById("btn-dismiss-ad");
  closeBtn.title = sh.adClose;
  closeBtn.setAttribute("aria-label", sh.adClose);
  if (toastCloseBtn) toastCloseBtn.setAttribute("aria-label", sh.closeToast);
  if (bootstrapBannerTextEl) bootstrapBannerTextEl.textContent = sh.bootstrapError;
  if (bootstrapRetryBtn) bootstrapRetryBtn.textContent = sh.retry;
}
applyShellStrings();

function switchView(targetView, { focusTab = false } = {}) {
  for (const btn of navButtons) {
    const active = btn.dataset.view === targetView;
    btn.classList.toggle("is-active", active);
    btn.setAttribute("aria-selected", String(active));
    btn.setAttribute("tabindex", active ? "0" : "-1");
    if (active && focusTab) btn.focus();
  }
  for (const [key, panel] of Object.entries(panels)) {
    const active = key === targetView;
    panel.hidden = !active;
    panel.classList.toggle("is-active", active);
  }
}

for (let i = 0; i < navButtons.length; i += 1) {
  const btn = navButtons[i];
  btn.addEventListener("click", () => switchView(btn.dataset.view));
  btn.addEventListener("keydown", (evt) => {
    let nextIdx = -1;
    if (evt.key === "ArrowDown") nextIdx = (i + 1) % navButtons.length;
    else if (evt.key === "ArrowUp") nextIdx = (i - 1 + navButtons.length) % navButtons.length;
    else if (evt.key === "Home") nextIdx = 0;
    else if (evt.key === "End") nextIdx = navButtons.length - 1;
    if (nextIdx >= 0) {
      evt.preventDefault();
      switchView(navButtons[nextIdx].dataset.view, { focusTab: true });
    }
  });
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
  overallFillEl.style.transform = `scaleX(${(pct / 100).toFixed(4)})`;
  if (overallTrackEl) overallTrackEl.setAttribute("aria-valuenow", String(Math.round(pct)));

  const hasFailed = (summary.failed_jobs || 0) > 0 && activeOrQueued === 0;
  const isPaused = (summary.paused_jobs || 0) > 0 && activeOrQueued === 0 && !hasFailed;
  const isCompleted = pct >= 100 && activeOrQueued === 0 && !hasFailed && !isPaused;

  overallFillEl.classList.toggle("is-failed", hasFailed);
  overallFillEl.classList.toggle("is-paused", isPaused);
  overallFillEl.classList.toggle("is-completed", isCompleted);

  if (summary.active_jobs > 0) {
    overallLabelEl.textContent = S.shell.downloading(summary.active_jobs, total);
  } else if (hasFailed) {
    overallLabelEl.textContent = S.shell.failed(summary.failed_jobs, total);
  } else if (isPaused) {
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
    await invokeCommand("patch_settings", {
      patch: { ad_dismissed: true },
    });
  } catch (err) {
    showToast(translateError(err), { isError: true });
  }
}

document.getElementById("btn-dismiss-ad")?.addEventListener("click", dismissSideAd);
document.getElementById("btn-dismiss-ad-secondary")?.addEventListener("click", dismissSideAd);

async function bootstrap() {
  if (bootstrapBannerEl) bootstrapBannerEl.hidden = true;

  if (!state.listening) {
    await listenLauncherEvents((event) => {
      if (!event || !event.type) return;
      switch (event.type) {
        case "job_updated": {
          const { job, summary } = event.payload;
          const idx = state.queueSnapshot.jobs.findIndex((j) => j.job_id === job.job_id);
          if (idx >= 0) {
            state.queueSnapshot.jobs[idx] = job;
            state.queueSnapshot.summary = summary;
            applyOverallSummary(summary);
            queueView.patchJob(job);
          } else {
            // Unknown job ID (e.g. missed queue_changed): resync full snapshot.
            invokeCommand("get_queue_snapshot")
              .then((snap) => {
                state.queueSnapshot = snap;
                applyOverallSummary(snap.summary);
                queueView.renderFull(snap);
              })
              .catch(() => {});
          }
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
    state.listening = true;
  }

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

function runBootstrap() {
  bootstrap().catch((err) => {
    if (bootstrapBannerEl) bootstrapBannerEl.hidden = false;
    showToast(translateError(err), { isError: true });
  });
}

bootstrapRetryBtn?.addEventListener("click", runBootstrap);
runBootstrap();
