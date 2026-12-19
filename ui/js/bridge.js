/**
 * Thin IPC bridge between the web UI and `crates/shell-tauri`.
 *
 * Inside Tauri v2 (`withGlobalTauri: true`), calls go directly over
 * `window.__TAURI__.core.invoke` and `window.__TAURI__.event.listen`.
 * When opened directly in a browser for quick RTL layout inspection,
 * falls back seamlessly to an in-browser simulator matching `launcher-core`.
 */

const isTauri = () => Boolean(window.__TAURI__ && window.__TAURI__.core);

/** Invokes a Rust Tauri command (or browser mock fallback). */
export async function invokeCommand(command, args = {}) {
  if (isTauri()) {
    return window.__TAURI__.core.invoke(command, args);
  }
  return browserFallbackInvoke(command, args);
}

/** Subscribes to `launcher:event` push notifications from Rust. */
export async function listenLauncherEvents(handler) {
  if (isTauri()) {
    return window.__TAURI__.event.listen("launcher:event", (evt) => {
      handler(evt.payload);
    });
  }
  browserListeners.add(handler);
  return () => browserListeners.delete(handler);
}

/* ============================================================================
 * Standalone Browser Preview Fallback (only used when running outside Tauri)
 * ============================================================================ */

const browserListeners = new Set();
const browserState = {
  settings: {
    download_dir: "C:\\Users\\Demo\\Downloads\\MediaHub",
    weak_pc_mode: true,
    max_concurrent_downloads: 2,
    avoid_av1: true,
    default_format: "video720p",
    engine_hl: "ar",
    engine_gl: "EG",
    ad_dismissed: false,
    ui_language: "ar",
  },
  jobs: [],
  library: [],
  timers: new Map(),
};

function emitBrowserEvent(event) {
  for (const fn of browserListeners) {
    fn(event);
  }
}

function stopBrowserTimer(jobId) {
  const existing = browserState.timers.get(jobId);
  if (existing) {
    clearInterval(existing);
    browserState.timers.delete(jobId);
  }
}

function computeBrowserSummary() {
  let active = 0;
  let queued = 0;
  let paused = 0;
  let completed = 0;
  let failed = 0;
  let dl = 0;
  let total = 0;
  let speed = 0;
  for (const j of browserState.jobs) {
    if (j.status === "downloading") {
      active += 1;
      speed += j.speed_bytes_per_sec;
    } else if (j.status === "queued") queued += 1;
    else if (j.status === "paused") paused += 1;
    else if (j.status === "completed") completed += 1;
    else if (j.status === "failed") failed += 1;
    if (j.status !== "canceled") {
      dl += j.bytes_downloaded;
      total += j.total_bytes;
    }
  }
  return {
    total_jobs: browserState.jobs.length,
    active_jobs: active,
    queued_jobs: queued,
    paused_jobs: paused,
    completed_jobs: completed,
    failed_jobs: failed,
    total_bytes_downloaded: dl,
    total_bytes_expected: total,
    overall_percent: total > 0 ? Math.min(100, (dl / total) * 100) : 0,
    aggregate_speed_bytes_per_sec: speed,
  };
}

function startBrowserJob(job) {
  stopBrowserTimer(job.job_id);
  job.status = "downloading";
  const timer = setInterval(() => {
    if (job.status !== "downloading") {
      stopBrowserTimer(job.job_id);
      return;
    }
    const step = 3_200_000;
    job.bytes_downloaded = Math.min(job.total_bytes, job.bytes_downloaded + step);
    job.speed_bytes_per_sec = 3_600_000;
    job.progress_percent = job.total_bytes > 0 ? (job.bytes_downloaded / job.total_bytes) * 100 : 100;

    if (job.bytes_downloaded >= job.total_bytes) {
      job.status = "completed";
      job.speed_bytes_per_sec = 0;
      job.output_path = `${browserState.settings.download_dir}\\${job.media_id}.mp4`;
      stopBrowserTimer(job.job_id);

      browserState.library = browserState.library.filter((i) => i.file_path !== job.output_path);
      browserState.library.unshift({
        item_id: `lib_${job.job_id}`,
        media_id: job.media_id,
        title: job.title,
        channel: job.channel,
        format: job.format,
        file_size_bytes: job.total_bytes,
        file_path: job.output_path,
        added_at_epoch_ms: Date.now(),
      });
      emitBrowserEvent({ type: "library_changed", payload: [...browserState.library] });
    }

    emitBrowserEvent({
      type: "job_updated",
      payload: { job: { ...job }, summary: computeBrowserSummary() },
    });
  }, 250);
  browserState.timers.set(job.job_id, timer);
}

async function browserFallbackInvoke(command, args) {
  switch (command) {
    case "get_app_info":
      return { app_version: "0.1.2", engine_name: "browser-preview-mock", shell_name: "browser" };
    case "get_settings":
      return { ...browserState.settings };
    case "update_settings": {
      const next = { ...args.settings };
      if (next.weak_pc_mode && next.max_concurrent_downloads > 2) {
        next.max_concurrent_downloads = 2;
      }
      browserState.settings = next;
      emitBrowserEvent({ type: "settings_changed", payload: { ...next } });
      return { ...next };
    }
    case "patch_settings": {
      const next = { ...browserState.settings, ...(args.patch || {}) };
      if (next.weak_pc_mode && next.max_concurrent_downloads > 2) {
        next.max_concurrent_downloads = 2;
      }
      browserState.settings = next;
      emitBrowserEvent({ type: "settings_changed", payload: { ...next } });
      return { ...next };
    }
    case "search_media": {
      const text = (args.query?.text || "").trim();
      if (!text) throw { code: "empty_query", detail: "empty query" };
      return [
        {
          media_id: "mh_rust_001",
          title: `${text} — Rust Systems Architecture (1080p)`,
          channel: "Systems Lab",
          duration_secs: 1485,
          estimated_size_bytes: 42_000_000,
          thumbnail_accent: "#0ea5e9",
          source_url: "https://youtube.com/watch?v=mh_rust_001",
          available_formats: ["video1080p", "video720p", "video480p", "audio_opus", "audio_mp3"],
        },
        {
          media_id: "mh_tauri_002",
          title: `${text} — Tauri v2 Weak-PC Tuning`,
          channel: "Native Desktop Weekly",
          duration_secs: 980,
          estimated_size_bytes: 28_000_000,
          thumbnail_accent: "#14b8a6",
          source_url: "https://youtube.com/watch?v=mh_tauri_002",
          available_formats: ["video1080p", "video720p", "audio_opus"],
        },
      ];
    }
    case "enqueue_download": {
      const req = args.request;
      const dup = browserState.jobs.some(
        (j) =>
          (j.status === "queued" || j.status === "downloading" || j.status === "paused") &&
          j.source_url === req.source_url &&
          j.format === req.format,
      );
      if (dup) throw { code: "duplicate_job", detail: "duplicate active job" };

      const job = {
        job_id: `job_${Date.now()}_${Math.floor(Math.random() * 1000)}`,
        media_id: req.media_id,
        title: req.title,
        channel: req.channel,
        source_url: req.source_url,
        format: req.format,
        status: "queued",
        bytes_downloaded: 0,
        total_bytes: req.estimated_size_bytes || 24_000_000,
        progress_percent: 0,
        speed_bytes_per_sec: 0,
        output_path: null,
        error_detail: null,
        created_at_epoch_ms: Date.now(),
      };
      browserState.jobs.unshift(job);
      emitBrowserEvent({
        type: "queue_changed",
        payload: { summary: computeBrowserSummary(), jobs: [...browserState.jobs] },
      });
      startBrowserJob(job);
      return { ...job };
    }
    case "pause_download": {
      const job = browserState.jobs.find((j) => j.job_id === args.jobId);
      if (!job) throw { code: "job_not_found", detail: "not found" };
      if (job.status !== "queued" && job.status !== "downloading") {
        throw { code: "invalid_state_transition", detail: "cannot pause" };
      }
      stopBrowserTimer(job.job_id);
      job.status = "paused";
      job.speed_bytes_per_sec = 0;
      emitBrowserEvent({
        type: "job_updated",
        payload: { job: { ...job }, summary: computeBrowserSummary() },
      });
      return { ...job };
    }
    case "resume_download": {
      const job = browserState.jobs.find((j) => j.job_id === args.jobId);
      if (!job) throw { code: "job_not_found", detail: "not found" };
      if (job.status !== "paused" && job.status !== "failed") {
        throw { code: "invalid_state_transition", detail: "cannot resume" };
      }
      startBrowserJob(job);
      return { ...job };
    }
    case "cancel_download": {
      const job = browserState.jobs.find((j) => j.job_id === args.jobId);
      if (!job) throw { code: "job_not_found", detail: "not found" };
      if (job.status !== "queued" && job.status !== "downloading" && job.status !== "paused") {
        throw { code: "invalid_state_transition", detail: "cannot cancel" };
      }
      stopBrowserTimer(job.job_id);
      job.status = "canceled";
      job.speed_bytes_per_sec = 0;
      emitBrowserEvent({
        type: "job_updated",
        payload: { job: { ...job }, summary: computeBrowserSummary() },
      });
      return { ...job };
    }
    case "clear_finished_downloads": {
      browserState.jobs = browserState.jobs.filter(
        (j) => j.status === "queued" || j.status === "downloading" || j.status === "paused",
      );
      const snap = { summary: computeBrowserSummary(), jobs: [...browserState.jobs] };
      emitBrowserEvent({ type: "queue_changed", payload: snap });
      return snap;
    }
    case "get_queue_snapshot":
      return { summary: computeBrowserSummary(), jobs: [...browserState.jobs] };
    case "get_library":
      return [...browserState.library];
    case "remove_library_item":
      browserState.library = browserState.library.filter((i) => i.item_id !== args.itemId);
      emitBrowserEvent({ type: "library_changed", payload: [...browserState.library] });
      return [...browserState.library];
    case "open_file_folder":
      return null;
    case "get_engine_update_status":
      return {
        installed_version: null,
        available_version: null,
        update_available: false,
        rollback_available: false,
        asset_size_bytes: null,
      };
    case "check_engine_update":
      return {
        installed_version: null,
        available_version: "0.2.0-beta.1",
        update_available: true,
        rollback_available: false,
        asset_size_bytes: 3689458,
      };
    case "apply_engine_update":
      return {
        installed_version: "0.2.0-beta.1",
        available_version: "0.2.0-beta.1",
        update_available: false,
        rollback_available: true,
        asset_size_bytes: 3689458,
      };
    case "rollback_engine_update":
      return {
        installed_version: "0.1.0",
        available_version: null,
        update_available: false,
        rollback_available: true,
        asset_size_bytes: null,
      };
    default:
      throw new Error(`Unknown command: ${command}`);
  }
}
