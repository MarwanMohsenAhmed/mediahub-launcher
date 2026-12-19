/**
 * Shared frontend security & UI utilities.
 * Single source of truth for HTML escaping, color/URL sanitization, and debouncing.
 */

const VALID_JOB_STATUSES = new Set([
  "queued",
  "downloading",
  "paused",
  "completed",
  "failed",
  "canceled",
]);

/** Escapes all 5 HTML-sensitive characters for safe text or attribute interpolation. */
export function escapeHtml(str) {
  return String(str ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

/** Returns a validated CSS hex color (#RGB or #RRGGBB) or the safe fallback. */
export function safeHexColor(value, fallback = "#38bdf8") {
  const s = String(value ?? "").trim();
  return /^#([0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/.test(s) ? s : fallback;
}

/** Returns a validated https:// image URL or null if not a safe HTTPS URL. */
export function safeHttpsUrl(value) {
  const s = String(value ?? "").trim();
  if (!s.startsWith("https://")) return null;
  try {
    const parsed = new URL(s);
    return parsed.protocol === "https:" ? parsed.href : null;
  } catch {
    return null;
  }
}

/** Validates a job status against the strict allowlist before using it as a CSS class. */
export function safeStatusClass(status) {
  return VALID_JOB_STATUSES.has(status) ? status : "queued";
}

/** Standard trailing-edge debounce for search/filter inputs. */
export function debounce(fn, delayMs = 150) {
  let timer = null;
  return (...args) => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      fn(...args);
    }, delayMs);
  };
}
