/**
 * Library view: displays completed downloads with instant client-side filtering.
 */

import { S as AR, formatBytes, translateError } from "../i18n/index.js";
import { invokeCommand } from "../bridge.js";

export function mountLibraryView(container, ctx) {
  let items = [];
  let filterText = "";

  container.innerHTML = `
    <div class="view-header">
      <div>
        <h1 class="view-title">${AR.library.title}</h1>
        <p class="view-subtitle">${AR.library.subtitle}</p>
      </div>
    </div>

    <div class="search-bar">
      <input
        id="library-filter"
        class="input"
        type="search"
        placeholder="${AR.library.filterPlaceholder}"
        autocomplete="off"
      />
    </div>

    <div id="library-list" class="card-list"></div>
  `;

  const filterInput = container.querySelector("#library-filter");
  const listEl = container.querySelector("#library-list");

  filterInput.addEventListener("input", () => {
    filterText = filterInput.value.trim().toLowerCase();
    render(items);
  });

  function render(nextItems) {
    items = nextItems || [];
    const visible = filterText
      ? items.filter(
          (i) =>
            i.title.toLowerCase().includes(filterText) ||
            i.channel.toLowerCase().includes(filterText),
        )
      : items;

    if (visible.length === 0) {
      listEl.innerHTML = `<div class="empty-state">${AR.library.empty}</div>`;
      return;
    }

    listEl.innerHTML = "";
    for (const item of visible) {
      const card = document.createElement("article");
      card.className = "media-card";
      card.innerHTML = `
        <div class="media-thumb" style="background: #22c55e">
          <span class="ltr-isolate">✓</span>
        </div>
        <div class="media-meta">
          <h3 class="media-title">${escapeHtml(item.title)}</h3>
          <div class="media-sub">
            <span>${escapeHtml(item.channel)}</span>
            <span>${AR.formats[item.format] || item.format}</span>
            <span class="ltr-isolate">${formatBytes(item.file_size_bytes)}</span>
            <span class="ltr-isolate">${escapeHtml(item.file_path)}</span>
          </div>
        </div>
        <div class="media-actions">
          <button class="btn btn-danger btn-sm remove-btn" type="button">${AR.library.remove}</button>
        </div>
      `;

      card.querySelector(".remove-btn").addEventListener("click", async () => {
        try {
          await invokeCommand("remove_library_item", { itemId: item.item_id });
        } catch (err) {
          ctx.showToast(translateError(err));
        }
      });

      listEl.appendChild(card);
    }
  }

  return { render };
}

function escapeHtml(str) {
  return String(str ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}
