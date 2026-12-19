/**
 * Library view: displays completed downloads with debounced client-side filtering
 * and safe "Open folder" integration.
 */

import { S, formatBytes, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";
import { debounce, escapeHtml } from "../utils.js";

export function mountLibraryView(container, ctx) {
  let items = [];
  let filterText = "";

  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${escapeHtml(S.library.title)}</h1>
        <p class="view-subtitle">${escapeHtml(S.library.subtitle)}</p>
      </div>
    </div>

    <div class="search-bar">
      <input
        id="library-filter"
        class="input"
        type="search"
        placeholder="${escapeHtml(S.library.filterPlaceholder)}"
        autocomplete="off"
      />
    </div>

    <div id="library-list" class="card-list"></div>
  `;

  const filterInput = container.querySelector("#library-filter");
  const listEl = container.querySelector("#library-list");

  const onFilterChange = debounce(() => {
    filterText = filterInput.value.trim().toLowerCase();
    render(items);
  }, 150);

  filterInput.addEventListener("input", onFilterChange);

  function render(nextItems) {
    items = nextItems || [];
    const visible = filterText
      ? items.filter(
          (i) =>
            String(i.title || "").toLowerCase().includes(filterText) ||
            String(i.channel || "").toLowerCase().includes(filterText),
        )
      : items;

    if (visible.length === 0) {
      const msg = items.length > 0 && filterText ? S.library.noMatches : S.library.empty;
      listEl.innerHTML = `<div class="empty-state">${escapeHtml(msg)}</div>`;
      return;
    }

    listEl.innerHTML = "";
    for (const item of visible) {
      const card = document.createElement("article");
      card.className = "media-card";
      card.innerHTML = `
        <div class="media-thumb is-library">
          <span class="ltr-isolate" aria-hidden="true">✓</span>
        </div>
        <div class="media-meta">
          <h3 class="media-title" title="${escapeHtml(item.title)}">${escapeHtml(item.title)}</h3>
          <div class="media-sub">
            <span>${escapeHtml(item.channel)}</span>
            <span>${escapeHtml(S.formats[item.format] || item.format)}</span>
            <span class="ltr-isolate">${escapeHtml(formatBytes(item.file_size_bytes))}</span>
            <span class="ltr-isolate">${escapeHtml(item.file_path)}</span>
          </div>
        </div>
        <div class="media-actions">
          <button class="btn btn-sm open-folder-btn" type="button">${escapeHtml(S.library.openFolder)}</button>
          <button class="btn btn-danger btn-sm remove-btn" type="button">${escapeHtml(S.library.remove)}</button>
        </div>
      `;

      const openBtn = card.querySelector(".open-folder-btn");
      openBtn.addEventListener("click", async () => {
        openBtn.disabled = true;
        try {
          await invokeCommand("open_file_folder", { itemId: item.item_id });
        } catch (err) {
          ctx.showToast(translateError(err), { isError: true });
        } finally {
          openBtn.disabled = false;
        }
      });

      const removeBtn = card.querySelector(".remove-btn");
      removeBtn.addEventListener("click", async () => {
        removeBtn.disabled = true;
        try {
          await invokeCommand("remove_library_item", { itemId: item.item_id });
        } catch (err) {
          ctx.showToast(translateError(err), { isError: true });
          removeBtn.disabled = false;
        }
      });

      listEl.appendChild(card);
    }
  }

  return { render };
}
