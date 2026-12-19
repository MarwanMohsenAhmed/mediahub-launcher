/**
 * Settings screen: weak-PC profile, concurrency cap, AV1 avoidance, output folder,
 * interface language, engine part-update controls, and side ad toggle.
 */

import { S, LANGUAGES, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";
import { escapeHtml } from "../utils.js";

export function mountSettingsView(container, ctx) {
  const languageOptions = Object.entries(LANGUAGES)
    .map(([code, meta]) => `<option value="${escapeHtml(code)}">${escapeHtml(meta.label)}</option>`)
    .join("");

  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${escapeHtml(S.settings.title)}</h1>
        <p class="view-subtitle">${escapeHtml(S.settings.subtitle)}</p>
      </div>
    </div>

    <form id="settings-form" class="settings-grid">
      <div class="setting-card is-stacked">
        <div>
          <label class="setting-label" for="cfg-download-dir">${escapeHtml(S.settings.downloadDir)}</label>
          <div class="setting-desc">${escapeHtml(S.settings.downloadDirDesc)}</div>
        </div>
        <input id="cfg-download-dir" class="input ltr-isolate" type="text" required />
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-weak-pc">${escapeHtml(S.settings.weakPcMode)}</label>
          <div class="setting-desc">${escapeHtml(S.settings.weakPcModeDesc)}</div>
        </div>
        <input id="cfg-weak-pc" type="checkbox" />
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-concurrency">${escapeHtml(S.settings.maxConcurrency)}</label>
          <div class="setting-desc">${escapeHtml(S.settings.maxConcurrencyDesc)}</div>
        </div>
        <select id="cfg-concurrency" class="select">
          <option value="1">1</option>
          <option value="2">2</option>
          <option value="3">3</option>
          <option value="4">4</option>
        </select>
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-avoid-av1">${escapeHtml(S.settings.avoidAv1)}</label>
          <div class="setting-desc">${escapeHtml(S.settings.avoidAv1Desc)}</div>
        </div>
        <input id="cfg-avoid-av1" type="checkbox" />
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-default-format">${escapeHtml(S.settings.defaultFormat)}</label>
          <div class="setting-desc">${escapeHtml(S.settings.defaultFormatDesc)}</div>
        </div>
        <select id="cfg-default-format" class="select">
          <option value="video1080p">${escapeHtml(S.formats.video1080p)}</option>
          <option value="video720p">${escapeHtml(S.formats.video720p)}</option>
          <option value="video480p">${escapeHtml(S.formats.video480p)}</option>
          <option value="audio_opus">${escapeHtml(S.formats.audio_opus)}</option>
          <option value="audio_mp3">${escapeHtml(S.formats.audio_mp3)}</option>
        </select>
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-show-ad">${escapeHtml(S.settings.showAd)}</label>
          <div class="setting-desc">${escapeHtml(S.settings.showAdDesc)}</div>
        </div>
        <input id="cfg-show-ad" type="checkbox" />
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-language">${escapeHtml(S.settings.language)}</label>
          <div class="setting-desc">${escapeHtml(S.settings.languageDesc)}</div>
        </div>
        <select id="cfg-language" class="select">${languageOptions}</select>
      </div>

      <div class="setting-card is-stacked">
        <div>
          <div class="setting-label">${escapeHtml(S.settings.engineUpdate)}</div>
          <div class="setting-desc">${escapeHtml(S.settings.engineUpdateDesc)}</div>
          <div id="engine-status" class="setting-desc" aria-live="polite"></div>
        </div>
        <div class="engine-actions">
          <button id="engine-check-btn" class="btn" type="button">${escapeHtml(S.settings.engineCheck)}</button>
          <button id="engine-apply-btn" class="btn btn-primary" type="button" disabled>${escapeHtml(S.settings.engineApply)}</button>
          <button id="engine-rollback-btn" class="btn" type="button" disabled>${escapeHtml(S.settings.engineRollback)}</button>
        </div>
      </div>

      <div>
        <button id="cfg-save-btn" class="btn btn-primary" type="submit">${escapeHtml(S.settings.save)}</button>
      </div>
    </form>
  `;

  const form = container.querySelector("#settings-form");
  const downloadDirEl = container.querySelector("#cfg-download-dir");
  const weakPcEl = container.querySelector("#cfg-weak-pc");
  const concurrencyEl = container.querySelector("#cfg-concurrency");
  const avoidAv1El = container.querySelector("#cfg-avoid-av1");
  const defaultFmtEl = container.querySelector("#cfg-default-format");
  const showAdEl = container.querySelector("#cfg-show-ad");
  const languageEl = container.querySelector("#cfg-language");
  const saveBtn = container.querySelector("#cfg-save-btn");

  let current = null;
  let lastEngineStatus = null;

  const engineStatusEl = container.querySelector("#engine-status");
  const engineCheckBtn = container.querySelector("#engine-check-btn");
  const engineApplyBtn = container.querySelector("#engine-apply-btn");
  const engineRollbackBtn = container.querySelector("#engine-rollback-btn");

  function renderEngine(st, note) {
    if (!st) return;
    lastEngineStatus = st;
    let text = S.settings.engineInstalled(st.installed_version);
    if (st.available_version) {
      text +=
        " — " +
        (st.update_available
          ? S.settings.engineAvailable(st.available_version)
          : S.settings.engineUpToDate);
    }
    if (note) text += " — " + note;
    engineStatusEl.textContent = text;
    engineApplyBtn.disabled = !st.update_available;
    engineRollbackBtn.disabled = !st.rollback_available;
  }

  async function engineAction(cmd, busy, done) {
    engineCheckBtn.disabled = true;
    engineApplyBtn.disabled = true;
    engineRollbackBtn.disabled = true;
    engineStatusEl.textContent = busy;
    try {
      const st = await invokeCommand(cmd);
      renderEngine(st, done);
      if (done) ctx.showToast(done);
    } catch (err) {
      const msg = translateError(err);
      ctx.showToast(msg, { isError: true });
      try {
        renderEngine(await invokeCommand("get_engine_update_status"));
      } catch {
        if (lastEngineStatus) {
          renderEngine(lastEngineStatus);
        } else {
          engineStatusEl.textContent = msg;
        }
      }
    } finally {
      engineCheckBtn.disabled = false;
    }
  }

  engineCheckBtn.addEventListener("click", () =>
    engineAction("check_engine_update", S.settings.engineChecking),
  );
  engineApplyBtn.addEventListener("click", () =>
    engineAction("apply_engine_update", S.settings.engineApplying, S.settings.engineApplied),
  );
  engineRollbackBtn.addEventListener("click", () =>
    engineAction(
      "rollback_engine_update",
      S.settings.engineRollingBack,
      S.settings.engineRolledBack,
    ),
  );

  invokeCommand("get_engine_update_status")
    .then(renderEngine)
    .catch((err) => {
      engineStatusEl.textContent = translateError(err);
    });

  function syncConcurrencyConstraint() {
    const isWeak = weakPcEl.checked;
    for (const opt of concurrencyEl.options) {
      opt.disabled = isWeak && Number(opt.value) > 2;
    }
    if (isWeak && Number(concurrencyEl.value) > 2) {
      concurrencyEl.value = "2";
    }
  }

  weakPcEl.addEventListener("change", syncConcurrencyConstraint);

  function render(settings) {
    if (!settings) return;
    current = settings;
    downloadDirEl.value = settings.download_dir || "";
    weakPcEl.checked = Boolean(settings.weak_pc_mode);
    concurrencyEl.value = String(settings.max_concurrent_downloads || 2);
    avoidAv1El.checked = Boolean(settings.avoid_av1);
    defaultFmtEl.value = settings.default_format || "video720p";
    showAdEl.checked = !settings.ad_dismissed;
    languageEl.value = settings.ui_language || "ar";
    syncConcurrencyConstraint();
  }

  form.addEventListener("submit", async (evt) => {
    evt.preventDefault();
    if (!current) return;

    const payload = {
      ...current,
      download_dir: downloadDirEl.value.trim(),
      weak_pc_mode: weakPcEl.checked,
      max_concurrent_downloads: Number(concurrencyEl.value),
      avoid_av1: avoidAv1El.checked,
      default_format: defaultFmtEl.value,
      ad_dismissed: !showAdEl.checked,
      ui_language: languageEl.value,
    };

    saveBtn.disabled = true;
    try {
      await invokeCommand("update_settings", { settings: payload });
      ctx.showToast(S.settings.savedToast);
    } catch (err) {
      ctx.showToast(translateError(err), { isError: true });
    } finally {
      saveBtn.disabled = false;
    }
  });

  return { render };
}
