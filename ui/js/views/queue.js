/**
 * Download Queue screen with per-item GPU progress patching (no full-list DOM rebuild on ticks).
 */

import { S, formatBytes, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";
import { escapeHtml, safeStatusClass } from "../utils.js";

export function mountQueueView(container, ctx) {
  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${escapeHtml(S.queue.title)}</h1>
        <p class="view-subtitle">${escapeHtml(S.queue.subtitle)}</p>
      </div>
      <button id="btn-clear-finished" class="btn btn-ghost btn-sm" type="button">
        ${escapeHtml(S.queue.clearFinished)}
      </button>
    </div>

    <div id="queue-list" class="card-list"></div>
  `;

  const listEl = container.querySelector("#queue-list");
  const clearBtn = container.querySelector("#btn-clear-finished");

  clearBtn.addEventListener("click", async () => {
    clearBtn.disabled = true;
    try {
      await invokeCommand("clear_finished_downloads");
    } catch (err) {
      ctx.showToast(translateError(err), { isError: true });
    } finally {
      clearBtn.disabled = false;
    }
  });

  function renderFull(snapshot) {
    const jobs = snapshot?.jobs || [];
    if (jobs.length === 0) {
      listEl.innerHTML = `<div class="empty-state">${escapeHtml(S.queue.empty)}</div>`;
      return;
    }

    listEl.innerHTML = "";
    for (const job of jobs) {
      listEl.appendChild(createJobRow(job));
    }
  }

  /**
   * Fast-path DOM patch for 4 Hz progress events: updates only the targeted row's
   * GPU transform, ARIA progressbar value, and byte counter without rebuilding sibling rows.
   */
  function patchJob(job) {
    const existing = listEl.querySelector(`[data-job-id="${CSS.escape(job.job_id)}"]`);
    if (!existing) {
      renderFull(ctx.getQueueSnapshot());
      return;
    }

    const prevStatus = existing.dataset.status;
    if (prevStatus !== job.status) {
      existing.replaceWith(createJobRow(job));
      return;
    }

    const pct = Math.min(100, Math.max(0, job.progress_percent || 0));
    const fill = existing.querySelector(".progress-fill");
    const track = existing.querySelector(".progress-track");
    const stats = existing.querySelector(".queue-stats");
    if (fill) fill.style.transform = `scaleX(${(pct / 100).toFixed(4)})`;
    if (track) track.setAttribute("aria-valuenow", String(Math.round(pct)));
    if (stats) stats.textContent = formatJobStats(job);
  }

  function createJobRow(job) {
    const row = document.createElement("article");
    row.className = "queue-row";
    row.dataset.jobId = job.job_id;
    row.dataset.status = job.status;

    const pct = Math.min(100, Math.max(0, job.progress_percent || 0));
    const statusCls = safeStatusClass(job.status);
    const statusLabel = escapeHtml(S.statuses[job.status] || job.status);
    const formatLabel = escapeHtml(S.formats[job.format] || job.format);

    const canPause = job.status === "downloading" || job.status === "queued";
    const canResume = job.status === "paused" || job.status === "failed";
    const canCancel =
      job.status === "queued" || job.status === "downloading" || job.status === "paused";
    const errorHtml =
      job.status === "failed" && job.error_detail
        ? `<div class="queue-error-detail" role="alert">${escapeHtml(job.error_detail)}</div>`
        : "";

    row.innerHTML = `
      <div class="queue-row-top">
        <div class="media-meta">
          <h3 class="media-title">${escapeHtml(job.title)}</h3>
          <div class="media-sub">
            <span class="status-chip is-${statusCls}">${statusLabel}</span>
            <span>${formatLabel}</span>
            <span class="queue-stats ltr-isolate">${escapeHtml(formatJobStats(job))}</span>
          </div>
        </div>
        <div class="queue-row-actions">
          ${canPause ? `<button class="btn btn-sm action-pause" type="button">${escapeHtml(S.queue.pause)}</button>` : ""}
          ${canResume ? `<button class="btn btn-primary btn-sm action-resume" type="button">${escapeHtml(S.queue.resume)}</button>` : ""}
          ${canCancel ? `<button class="btn btn-danger btn-sm action-cancel" type="button">${escapeHtml(S.queue.cancel)}</button>` : ""}
        </div>
      </div>
      ${errorHtml}
      <div class="progress-track" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${Math.round(pct)}">
        <div class="progress-fill is-${statusCls}"></div>
      </div>
    `;

    const fill = row.querySelector(".progress-fill");
    if (fill) fill.style.transform = `scaleX(${(pct / 100).toFixed(4)})`;

    async function runRowAction(btn, command) {
      btn.disabled = true;
      try {
        await invokeCommand(command, { jobId: job.job_id });
      } catch (err) {
        ctx.showToast(translateError(err), { isError: true });
        btn.disabled = false;
      }
    }

    const pauseBtn = row.querySelector(".action-pause");
    if (pauseBtn) pauseBtn.addEventListener("click", () => runRowAction(pauseBtn, "pause_download"));

    const resumeBtn = row.querySelector(".action-resume");
    if (resumeBtn) resumeBtn.addEventListener("click", () => runRowAction(resumeBtn, "resume_download"));

    const cancelBtn = row.querySelector(".action-cancel");
    if (cancelBtn) cancelBtn.addEventListener("click", () => runRowAction(cancelBtn, "cancel_download"));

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
