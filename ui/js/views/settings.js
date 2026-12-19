/**
 * Settings screen: weak-PC profile, concurrency cap, AV1 avoidance, output folder,
 * and toggle to restore/hide the closable side ad placeholder.
 */

import { S as AR, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";

export function mountSettingsView(container, ctx) {
  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${AR.settings.title}</h1>
        <p class="view-subtitle">${AR.settings.subtitle}</p>
      </div>
    </div>

    <form id="settings-form" class="settings-grid">
      <div class="setting-card is-stacked">
        <div>
          <label class="setting-label" for="cfg-download-dir">${AR.settings.downloadDir}</label>
          <div class="setting-desc">${AR.settings.downloadDirDesc}</div>
        </div>
        <input id="cfg-download-dir" class="input ltr-isolate" type="text" required />
      </div>

      <div class="setting-card">
        <div>
          <div class="setting-label">${AR.settings.weakPcMode}</div>
          <div class="setting-desc">${AR.settings.weakPcModeDesc}</div>
        </div>
        <input id="cfg-weak-pc" type="checkbox" />
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-concurrency">${AR.settings.maxConcurrency}</label>
          <div class="setting-desc">${AR.settings.maxConcurrencyDesc}</div>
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
          <div class="setting-label">${AR.settings.avoidAv1}</div>
          <div class="setting-desc">${AR.settings.avoidAv1Desc}</div>
        </div>
        <input id="cfg-avoid-av1" type="checkbox" />
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-default-format">${AR.settings.defaultFormat}</label>
          <div class="setting-desc">${AR.settings.defaultFormatDesc}</div>
        </div>
        <select id="cfg-default-format" class="select">
          <option value="video1080p">${AR.formats.video1080p}</option>
          <option value="video720p">${AR.formats.video720p}</option>
          <option value="video480p">${AR.formats.video480p}</option>
          <option value="audio_opus">${AR.formats.audio_opus}</option>
          <option value="audio_mp3">${AR.formats.audio_mp3}</option>
        </select>
      </div>

      <div class="setting-card">
        <div>
          <div class="setting-label">${AR.settings.showAd}</div>
          <div class="setting-desc">${AR.settings.showAdDesc}</div>
        </div>
        <input id="cfg-show-ad" type="checkbox" />
      </div>

      <div class="setting-card">
        <div>
          <label class="setting-label" for="cfg-language">${AR.settings.language}</label>
          <div class="setting-desc">${AR.settings.languageDesc}</div>
        </div>
        <select id="cfg-language" class="select">
          <option value="ar">العربية</option>
          <option value="en">English</option>
        </select>
      </div>

      <div class="setting-card is-stacked">
        <div>
          <div class="setting-label">${AR.settings.engineUpdate}</div>
          <div class="setting-desc">${AR.settings.engineUpdateDesc}</div>
          <div id="engine-status" class="setting-desc"></div>
        </div>
        <div>
          <button id="engine-check-btn" class="btn" type="button">${AR.settings.engineCheck}</button>
          <button id="engine-apply-btn" class="btn btn-primary" type="button" disabled>${AR.settings.engineApply}</button>
          <button id="engine-rollback-btn" class="btn" type="button" disabled>${AR.settings.engineRollback}</button>
        </div>
      </div>

      <div>
        <button id="cfg-save-btn" class="btn btn-primary" type="submit">${AR.settings.save}</button>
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

  let current = null;
  const engineStatusEl = container.querySelector("#engine-status");
  const engineCheckBtn = container.querySelector("#engine-check-btn");
  const engineApplyBtn = container.querySelector("#engine-apply-btn");
  const engineRollbackBtn = container.querySelector("#engine-rollback-btn");
  function renderEngine(st, note) {
    if (!st) return;
    let text = AR.settings.engineInstalled(st.installed_version);
    if (st.available_version) text += " — " + (st.update_available ? AR.settings.engineAvailable(st.available_version) : AR.settings.engineUpToDate);
    if (note) text += " — " + note;
    engineStatusEl.textContent = text;
    engineApplyBtn.disabled = !st.update_available;
    engineRollbackBtn.disabled = !st.rollback_available;
  }
  async function engineAction(cmd, busy, done) {
    engineCheckBtn.disabled = engineApplyBtn.disabled = engineRollbackBtn.disabled = true;
    engineStatusEl.textContent = busy;
    try { const st = await invokeCommand(cmd); renderEngine(st, done); if (done) ctx.showToast(done); }
    catch (err) { ctx.showToast(translateError(err)); try { renderEngine(await invokeCommand("get_engine_update_status")); } catch {} }
    finally { engineCheckBtn.disabled = false; }
  }
  engineCheckBtn.addEventListener("click", () => engineAction("check_engine_update", AR.settings.engineChecking));
  engineApplyBtn.addEventListener("click", () => engineAction("apply_engine_update", AR.settings.engineApplying, AR.settings.engineApplied));
  engineRollbackBtn.addEventListener("click", () => engineAction("rollback_engine_update", AR.settings.engineRollingBack, AR.settings.engineRolledBack));
  invokeCommand("get_engine_update_status").then(renderEngine).catch(() => {});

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

    try {
      await invokeCommand("update_settings", { settings: payload });
      ctx.showToast(AR.settings.savedToast);
    } catch (err) {
      ctx.showToast(translateError(err));
    }
  });

  return { render };
}
