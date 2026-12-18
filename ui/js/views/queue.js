/**
 * Download Queue screen with per-item progress patching (no full-list DOM rebuild on ticks).
 */

import { S as AR, formatBytes, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";

export function mountQueueView(container, ctx) {
  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${AR.queue.title}</h1>
        <p class="view-subtitle">${AR.queue.subtitle}</p>
      </div>
      <button id="btn-clear-finished" class="btn btn-ghost btn-sm" type="button">
        ${AR.queue.clearFinished}
      </button>
    </div>

    <div id="queue-list" class="card-list"></div>
  `;

  const listEl = container.querySelector("#queue-list");
  const clearBtn = container.querySelector("#btn-clear-finished");

  clearBtn.addEventListener("click", async () => {
    try {
      await invokeCommand("clear_finished_downloads");
    } catch (err) {
      ctx.showToast(translateError(err));
    }
  });

  function renderFull(snapshot) {
    const jobs = snapshot?.jobs || [];
    if (jobs.length === 0) {
      listEl.innerHTML = `<div class="empty-state">${AR.queue.empty}</div>`;
      return;
    }

    listEl.innerHTML = "";
    for (const job of jobs) {
      listEl.appendChild(createJobRow(job));
    }
  }

  /**
   * Fast-path DOM patch for 4 Hz progress events: updates only the targeted row's
   * progress bar, byte counter, and status chip without rebuilding sibling rows.
   */
  function patchJob(job) {
    const existing = listEl.querySelector(`[data-job-id="${CSS.escape(job.job_id)}"]`);
    if (!existing) {
      // Fallback: if row doesn't exist yet, request full re-render from app state.
      renderFull(ctx.getQueueSnapshot());
      return;
    }

    const prevStatus = existing.dataset.status;
    if (prevStatus !== job.status) {
      // Status changed (e.g. downloading -> paused/completed): replace only this row so buttons match.
      existing.replaceWith(createJobRow(job));
      return;
    }

    const pct = Math.min(100, Math.max(0, job.progress_percent || 0));
    const fill = existing.querySelector(".progress-fill");
    const stats = existing.querySelector(".queue-stats");
    if (fill) fill.style.width = `${pct.toFixed(1)}%`;
    if (stats) stats.textContent = formatJobStats(job);
  }

  function createJobRow(job) {
    const row = document.createElement("article");
    row.className = "queue-row";
    row.dataset.jobId = job.job_id;
    row.dataset.status = job.status;

    const pct = Math.min(100, Math.max(0, job.progress_percent || 0));
    const statusLabel = AR.statuses[job.status] || job.status;
    const formatLabel = AR.formats[job.format] || job.format;

    const canPause = job.status === "downloading" || job.status === "queued";
    const canResume = job.status === "paused" || job.status === "failed";
    const canCancel = job.status === "queued" || job.status === "downloading" || job.status === "paused";

    row.innerHTML = `
      <div class="queue-row-top">
        <div class="media-meta">
          <h3 class="media-title">${escapeHtml(job.title)}</h3>
          <div class="media-sub">
            <span class="status-chip is-${job.status}">${statusLabel}</span>
            <span>${formatLabel}</span>
            <span class="queue-stats ltr-isolate">${formatJobStats(job)}</span>
          </div>
        </div>
        <div class="queue-row-actions">
          ${canPause ? `<button class="btn btn-sm action-pause" type="button">${AR.queue.pause}</button>` : ""}
          ${canResume ? `<button class="btn btn-primary btn-sm action-resume" type="button">${AR.queue.resume}</button>` : ""}
          ${canCancel ? `<button class="btn btn-danger btn-sm action-cancel" type="button">${AR.queue.cancel}</button>` : ""}
        </div>
      </div>
      <div class="progress-track">
        <div class="progress-fill is-${job.status}" style="width: ${pct.toFixed(1)}%"></div>
      </div>
    `;

    row.querySelector(".action-pause")?.addEventListener("click", async () => {
      try {
        await invokeCommand("pause_download", { jobId: job.job_id });
      } catch (err) {
        ctx.showToast(translateError(err));
      }
    });

    row.querySelector(".action-resume")?.addEventListener("click", async () => {
      try {
        await invokeCommand("resume_download", { jobId: job.job_id });
      } catch (err) {
        ctx.showToast(translateError(err));
      }
    });

    row.querySelector(".action-cancel")?.addEventListener("click", async () => {
      try {
        await invokeCommand("cancel_download", { jobId: job.job_id });
      } catch (err) {
        ctx.showToast(translateError(err));
      }
    });

    return row;
  }

  return { renderFull, patchJob };
}

function formatJobStats(job) {
  const pct = (job.progress_percent || 0).toFixed(1);
  const done = formatBytes(job.bytes_downloaded);
  const total = formatBytes(job.total_bytes);
  const speed = job.speed_bytes_per_sec > 0 ? ` • ${formatBytes(job.speed_bytes_per_sec)}/s` : "";
  return `${pct}% (${done} / ${total})${speed}`;
}

function escapeHtml(str) {
  return String(str ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}
