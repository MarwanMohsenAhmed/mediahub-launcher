/**
 * Search screen: query form, per-item format selector, and "Add to queue" action.
 */

import { S, formatBytes, formatDuration, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";
import { escapeHtml, safeHexColor, safeHttpsUrl } from "../utils.js";

export function mountSearchView(container, ctx) {
  let results = [];
  let isLoading = false;
  let hasSearched = false;
  let reqSeq = 0;

  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${escapeHtml(S.search.title)}</h1>
        <p class="view-subtitle">${escapeHtml(S.search.subtitle)}</p>
      </div>
    </div>

    <form id="search-form" class="search-bar">
      <input
        id="search-input"
        class="input"
        type="search"
        placeholder="${escapeHtml(S.search.placeholder)}"
        autocomplete="off"
      />
      <button id="search-submit" class="btn btn-primary" type="submit">${escapeHtml(S.search.submit)}</button>
    </form>

    <div id="search-results" class="card-list"></div>
  `;

  const form = container.querySelector("#search-form");
  const input = container.querySelector("#search-input");
  const submitBtn = container.querySelector("#search-submit");
  const listEl = container.querySelector("#search-results");

  function renderResults() {
    if (isLoading) {
      listEl.innerHTML = `<div class="empty-state">${escapeHtml(S.search.loading)}</div>`;
      return;
    }
    if (results.length === 0) {
      const msg = hasSearched ? S.search.noResults : S.search.emptyHint;
      listEl.innerHTML = `<div class="empty-state">${escapeHtml(msg)}</div>`;
      return;
    }

    const defaultFmt = ctx.getSettings()?.default_format || "video720p";

    listEl.innerHTML = "";
    for (const item of results) {
      const card = document.createElement("article");
      card.className = "media-card";

      const formats = Array.isArray(item.available_formats) && item.available_formats.length > 0
        ? item.available_formats
        : ["video720p"];

      const optionsHtml = formats
        .map((fmt) => {
          const safeFmt = escapeHtml(fmt);
          const selected = fmt === defaultFmt ? "selected" : "";
          const label = escapeHtml(S.formats[fmt] || fmt);
          return `<option value="${safeFmt}" ${selected}>${label}</option>`;
        })
        .join("");

      const thumbUrl = safeHttpsUrl(item.thumbnail_accent);

      card.innerHTML = `
        <div class="media-thumb">
          <span class="ltr-isolate${thumbUrl ? " media-thumb-badge" : ""}">${escapeHtml(formatDuration(item.duration_secs))}</span>
        </div>
        <div class="media-meta">
          <h3 class="media-title" title="${escapeHtml(item.title)}">${escapeHtml(item.title)}</h3>
          <div class="media-sub">
            <span>${escapeHtml(item.channel)}</span>
            <span class="ltr-isolate">${escapeHtml(formatBytes(item.estimated_size_bytes))}</span>
          </div>
        </div>
        <div class="media-actions">
          <select class="select format-select" aria-label="${escapeHtml(S.search.formatAriaLabel)}">${optionsHtml}</select>
          <button class="btn btn-primary btn-sm enqueue-btn" type="button">${escapeHtml(S.search.addToQueue)}</button>
        </div>
      `;

      // Apply thumbnail image or validated hex accent via DOM/CSSOM (zero inline style attributes).
      const thumbEl = card.querySelector(".media-thumb");
      if (thumbUrl) {
        const img = document.createElement("img");
        img.className = "media-thumb-img";
        img.src = thumbUrl;
        img.alt = "";
        img.loading = "lazy";
        thumbEl.prepend(img);
      } else {
        thumbEl.style.backgroundColor = safeHexColor(item.thumbnail_accent, "#38bdf8");
      }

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
          ctx.showToast(S.search.addedToast);
        } catch (err) {
          ctx.showToast(translateError(err), { isError: true });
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
      ctx.showToast(S.errors.empty_query, { isError: true });
      return;
    }

    const mySeq = ++reqSeq;
    isLoading = true;
    hasSearched = true;
    submitBtn.disabled = true;
    renderResults();

    try {
      const hits = await invokeCommand("search_media", {
        query: { text, limit: 10 },
      });
      if (mySeq !== reqSeq) return;
      results = Array.isArray(hits) ? hits : [];
    } catch (err) {
      if (mySeq !== reqSeq) return;
      results = [];
      ctx.showToast(translateError(err), { isError: true });
    } finally {
      if (mySeq === reqSeq) {
        isLoading = false;
        submitBtn.disabled = false;
        renderResults();
      }
    }
  });

  renderResults();

  return {
    getState: () => ({
      query: input.value,
      results,
      hasSearched,
    }),
    restoreState: (prev) => {
      if (!prev) return;
      input.value = prev.query || "";
      results = Array.isArray(prev.results) ? prev.results : [];
      hasSearched = Boolean(prev.hasSearched);
      renderResults();
    },
  };
}
