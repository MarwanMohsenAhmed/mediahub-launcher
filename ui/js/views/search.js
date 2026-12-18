/**
 * Search screen: query form, per-item format selector, and "Add to queue" action.
 */

import { S as AR, formatBytes, formatDuration, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";

export function mountSearchView(container, ctx) {
  let results = [];
  let isLoading = false;

  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${AR.search.title}</h1>
        <p class="view-subtitle">${AR.search.subtitle}</p>
      </div>
    </div>

    <form id="search-form" class="search-bar">
      <input
        id="search-input"
        class="input"
        type="search"
        placeholder="${AR.search.placeholder}"
        autocomplete="off"
      />
      <button id="search-submit" class="btn btn-primary" type="submit">${AR.search.submit}</button>
    </form>

    <div id="search-results" class="card-list"></div>
  `;

  const form = container.querySelector("#search-form");
  const input = container.querySelector("#search-input");
  const submitBtn = container.querySelector("#search-submit");
  const listEl = container.querySelector("#search-results");

  function renderResults() {
    if (isLoading) {
      listEl.innerHTML = `<div class="empty-state">جاري البحث...</div>`;
      return;
    }
    if (results.length === 0) {
      listEl.innerHTML = `<div class="empty-state">${AR.search.emptyHint}</div>`;
      return;
    }

    const defaultFmt = ctx.getSettings()?.default_format || "video720p";

    listEl.innerHTML = "";
    for (const item of results) {
      const card = document.createElement("article");
      card.className = "media-card";

      const optionsHtml = (item.available_formats || ["video720p"])
        .map((fmt) => {
          const selected = fmt === defaultFmt ? "selected" : "";
          return `<option value="${fmt}" ${selected}>${AR.formats[fmt] || fmt}</option>`;
        })
        .join("");

      card.innerHTML = `
        <div class="media-thumb" style="background: ${item.thumbnail_accent || "#38bdf8"}">
          <span class="ltr-isolate">${formatDuration(item.duration_secs)}</span>
        </div>
        <div class="media-meta">
          <h3 class="media-title" title="${escapeAttr(item.title)}">${escapeHtml(item.title)}</h3>
          <div class="media-sub">
            <span>${escapeHtml(item.channel)}</span>
            <span class="ltr-isolate">${formatBytes(item.estimated_size_bytes)}</span>
          </div>
        </div>
        <div class="media-actions">
          <select class="select format-select" aria-label="اختيار الصيغة">${optionsHtml}</select>
          <button class="btn btn-primary btn-sm enqueue-btn" type="button">${AR.search.addToQueue}</button>
        </div>
      `;

      const selectEl = card.querySelector(".format-select");
      const addBtn = card.querySelector(".enqueue-btn");
      addBtn.addEventListener("click", async () => {
        addBtn.disabled = true;
        try {
          await invokeCommand("enqueue_download", {
            request: {
              media_id: item.media_id,
              title: item.title,
              channel: item.channel,
              source_url: item.source_url,
              format: selectEl.value,
              estimated_size_bytes: item.estimated_size_bytes,
            },
          });
          ctx.showToast(AR.search.addedToast);
        } catch (err) {
          ctx.showToast(translateError(err));
        } finally {
          addBtn.disabled = false;
        }
      });

      listEl.appendChild(card);
    }
  }

  form.addEventListener("submit", async (evt) => {
    evt.preventDefault();
    const text = input.value.trim();
    if (!text) {
      ctx.showToast(AR.errors.empty_query);
      return;
    }

    isLoading = true;
    submitBtn.disabled = true;
    renderResults();

    try {
      results = await invokeCommand("search_media", {
        query: { text, limit: 10 },
      });
    } catch (err) {
      results = [];
      ctx.showToast(translateError(err));
    } finally {
      isLoading = false;
      submitBtn.disabled = false;
      renderResults();
    }
  });

  renderResults();
}

function escapeHtml(str) {
  return String(str ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

function escapeAttr(str) {
  return escapeHtml(str).replaceAll('"', "&quot;");
}
