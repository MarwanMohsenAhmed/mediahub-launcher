/**
 * Automated UI verification test suite for MediaHub Launcher.
 * Runs under Node.js (v18+) with zero external dependencies.
 */
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";

import { AR, formatBytes, formatDuration } from "../js/i18n/ar.js";
import { EN } from "../js/i18n/en.js";
import { S, setLanguage, currentLanguage, translateError } from "../js/i18n/index.js";
import { escapeHtml, safeHexColor, safeHttpsUrl, safeStatusClass } from "../js/utils.js";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const UI_ROOT = path.resolve(__dirname, "..");

let passed = 0;
function test(name, fn) {
  fn();
  passed += 1;
  console.log(`  ok - ${name}`);
}

function walkFiles(dir, ext) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name === "tests") continue;
      out.push(...walkFiles(full, ext));
    } else if (full.endsWith(ext)) {
      out.push(full);
    }
  }
  return out;
}

function flattenKeys(obj, prefix = "") {
  const map = new Map();
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object" && !Array.isArray(v)) {
      for (const [ck, cv] of flattenKeys(v, key)) map.set(ck, cv);
    } else {
      map.set(key, typeof v);
    }
  }
  return map;
}

function hexToRgb(hex) {
  const h = hex.replace("#", "");
  return [
    parseInt(h.slice(0, 2), 16),
    parseInt(h.slice(2, 4), 16),
    parseInt(h.slice(4, 6), 16),
  ];
}

function relativeLuminance([r, g, b]) {
  const srgb = [r, g, b].map((c) => {
    const v = c / 255;
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * srgb[0] + 0.7152 * srgb[1] + 0.0722 * srgb[2];
}

function contrastRatio(hexA, hexB) {
  const l1 = relativeLuminance(hexToRgb(hexA));
  const l2 = relativeLuminance(hexToRgb(hexB));
  const [hi, lo] = l1 >= l2 ? [l1, l2] : [l2, l1];
  return (hi + 0.05) / (lo + 0.05);
}

console.log("Running MediaHub Launcher UI verification tests...");

test("all JS modules pass Node syntax check", () => {
  const jsFiles = walkFiles(path.join(UI_ROOT, "js"), ".js");
  assert.ok(jsFiles.length >= 10, `expected >= 10 JS files, got ${jsFiles.length}`);
  for (const file of jsFiles) {
    execFileSync(process.execPath, ["--check", file], { stdio: "pipe" });
  }
});

test("AR and EN dictionaries have 100% key and type parity", () => {
  const arKeys = flattenKeys(AR);
  const enKeys = flattenKeys(EN);
  for (const [k, t] of arKeys) {
    assert.ok(enKeys.has(k), `EN missing key: ${k}`);
    assert.equal(enKeys.get(k), t, `Type mismatch on key ${k}: AR=${t} EN=${enKeys.get(k)}`);
  }
  for (const [k] of enKeys) {
    assert.ok(arKeys.has(k), `AR missing key: ${k}`);
  }
  assert.ok(arKeys.size >= 90, `expected >= 90 i18n keys, got ${arKeys.size}`);
});

test("zero inline style= attributes in index.html and JS templates (CSP style-src 'self')", () => {
  const files = [path.join(UI_ROOT, "index.html"), ...walkFiles(path.join(UI_ROOT, "js"), ".js")];
  for (const file of files) {
    const src = fs.readFileSync(file, "utf8");
    const match = src.match(/\bstyle\s*=\s*["'`]/);
    assert.equal(match, null, `Inline style attribute found in ${path.relative(UI_ROOT, file)}`);
  }
});

test("zero hardcoded Arabic characters in index.html and view modules", () => {
  const files = [
    path.join(UI_ROOT, "index.html"),
    ...walkFiles(path.join(UI_ROOT, "js/views"), ".js"),
  ];
  for (const file of files) {
    const src = fs.readFileSync(file, "utf8");
    const match = src.match(/[\u0600-\u06FF]/);
    assert.equal(match, null, `Hardcoded Arabic found in ${path.relative(UI_ROOT, file)}`);
  }
});

test("tokens.css text colors pass WCAG AA (>= 4.5:1) on all surfaces", () => {
  const css = fs.readFileSync(path.join(UI_ROOT, "css/tokens.css"), "utf8");
  const vars = {};
  for (const m of css.matchAll(/--([a-z0-9-]+):\s*(#[0-9a-fA-F]{6})\s*;/g)) {
    vars[m[1]] = m[2];
  }
  const surfaces = ["bg-canvas", "bg-surface", "bg-elevated"];
  const texts = ["text-primary", "text-secondary", "text-muted"];
  for (const s of surfaces) {
    for (const t of texts) {
      const ratio = contrastRatio(vars[t], vars[s]);
      assert.ok(
        ratio >= 4.5,
        `Contrast failure: --${t} (${vars[t]}) on --${s} (${vars[s]}) = ${ratio.toFixed(2)}:1`,
      );
    }
  }
});

test("escapeHtml, safeHexColor, safeHttpsUrl, safeStatusClass block XSS/CSS injection", () => {
  assert.equal(
    escapeHtml(`<img src=x onerror="alert('xss')">&`),
    "&lt;img src=x onerror=&quot;alert(&#39;xss&#39;)&quot;&gt;&amp;",
  );
  assert.equal(safeHexColor("#0ea5e9"), "#0ea5e9");
  assert.equal(safeHexColor("#fff"), "#fff");
  assert.equal(safeHexColor("red; background:url(javascript:alert(1))", "#38bdf8"), "#38bdf8");
  assert.equal(safeHttpsUrl("https://i.ytimg.com/vi/abc/hqdefault.jpg"), "https://i.ytimg.com/vi/abc/hqdefault.jpg");
  assert.equal(safeHttpsUrl("javascript:alert(1)"), null);
  assert.equal(safeHttpsUrl("http://insecure.example/x.jpg"), null);
  assert.equal(safeStatusClass("downloading"), "downloading");
  assert.equal(safeStatusClass(`failed" onclick="alert(1)`), "queued");
});

test("i18n setLanguage and translateError handle language switch and duplicate_job", () => {
  setLanguage("en");
  assert.equal(currentLanguage(), "en");
  assert.equal(S.shell.brand, "MediaHub");
  assert.equal(translateError({ code: "duplicate_job" }), EN.errors.duplicate_job);
  setLanguage("ar");
  assert.equal(currentLanguage(), "ar");
  assert.equal(S.shell.brand, "ميديا هب");
  assert.equal(translateError({ code: "duplicate_job" }), AR.errors.duplicate_job);
});

test("formatBytes and formatDuration handle edge cases and multi-hour durations", () => {
  assert.equal(formatBytes(0), "0 B");
  assert.equal(formatBytes(-5), "0 B");
  assert.equal(formatBytes(1536), "1.5 KB");
  assert.equal(formatDuration(65), "1:05");
  assert.equal(formatDuration(3661), "1:01:01");
});

console.log(`PASS: ${passed}/${passed} UI verification tests passed.`);
