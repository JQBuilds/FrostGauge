#!/usr/bin/env node
/**
 * Render ALL FrostGauge brand assets from the single unified vector master
 * (`assets/brand/frostgauge-mark-master.svg`):
 *   - ui/icons/frostgauge-mark.svg (transparent currentColor mark)
 *   - assets/brand/frostgauge-tray-template.svg (44x44 @2x #000000 template SVG)
 *   - assets/brand/frostgauge-app-icon.svg (1024x1024 stark monochrome macOS squircle)
 *   - src-tauri/icons/{32x32,128x128,128x128@2x,icon}.png, icon.icns, icon.ico
 *   - src-tauri/icons/tray-icon.png (44x44 @2x macOS menu bar template PNG)
 *   - ui/replay/frostgauge.png (128x128 transparent crisp white mark for dark Replay header)
 *   - assets/readme/app-icon.png (256x256 README app icon)
 *
 * Uses the project-local Playwright Chromium under tests/e2e/node_modules.
 */

import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const requireFromE2e = createRequire(path.join(ROOT, "tests/e2e/package.json"));
const { chromium } = requireFromE2e("playwright");

const MASTER_SVG_PATH = path.join(ROOT, "assets/brand/frostgauge-mark-master.svg");
const UI_MARK_SVG_PATH = path.join(ROOT, "ui/icons/frostgauge-mark.svg");
const APP_SVG_PATH = path.join(ROOT, "assets/brand/frostgauge-app-icon.svg");
const TRAY_SVG_PATH = path.join(ROOT, "assets/brand/frostgauge-tray-template.svg");
const ICONS_DIR = path.join(ROOT, "src-tauri/icons");
const REPLAY_ICON_PATH = path.join(ROOT, "ui/replay/frostgauge.png");
const README_ICON_PATH = path.join(ROOT, "assets/readme/app-icon.png");

function extractInnerGeometry(masterSvg) {
  const withoutComments = masterSvg.replace(/<!--[\s\S]*?-->/g, "");
  const match = withoutComments.match(/<svg[^>]*>([\s\S]*?)<\/svg>/i);
  if (!match) {
    throw new Error("Could not extract SVG geometry from frostgauge-mark-master.svg");
  }
  // Strip per-shape fill="currentColor" so wrapper <g fill="..."> controls monochrome ink cleanly.
  return match[1].replace(/\s+fill="currentColor"/g, "").trim();
}

function buildIcns(pngBySize) {
  const chunkSpec = [
    ["icp4", 16],
    ["icp5", 32],
    ["ic11", 32],
    ["icp6", 64],
    ["ic12", 64],
    ["ic07", 128],
    ["ic13", 256],
    ["ic08", 256],
    ["ic14", 512],
    ["ic09", 512],
    ["ic10", 1024],
  ];
  const blocks = [];
  let totalLen = 8;
  for (const [tag, size] of chunkSpec) {
    const png = pngBySize.get(size);
    const hdr = Buffer.alloc(8);
    hdr.write(tag, 0, 4, "ascii");
    hdr.writeUInt32BE(8 + png.length, 4);
    blocks.push(hdr, png);
    totalLen += 8 + png.length;
  }
  const fileHdr = Buffer.alloc(8);
  fileHdr.write("icns", 0, 4, "ascii");
  fileHdr.writeUInt32BE(totalLen, 4);
  return Buffer.concat([fileHdr, ...blocks]);
}

function buildIco(entries) {
  const count = entries.length;
  const headerSize = 6 + count * 16;
  let offset = headerSize;

  const header = Buffer.alloc(headerSize);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(count, 4);

  const chunks = [header];
  entries.forEach(({ size, png }, idx) => {
    const pos = 6 + idx * 16;
    header.writeUInt8(size >= 256 ? 0 : size, pos);
    header.writeUInt8(size >= 256 ? 0 : size, pos + 1);
    header.writeUInt8(0, pos + 2);
    header.writeUInt8(0, pos + 3);
    header.writeUInt16LE(1, pos + 4);
    header.writeUInt16LE(32, pos + 6);
    header.writeUInt32LE(png.length, pos + 8);
    header.writeUInt32LE(offset, pos + 12);
    offset += png.length;
    chunks.push(png);
  });

  return Buffer.concat(chunks);
}

async function renderSvgToPng(page, svgMarkup, size) {
  await page.setViewportSize({ width: size, height: size });
  await page.setContent(
    `<!doctype html>
    <html>
      <head>
        <style>
          html, body {
            margin: 0;
            padding: 0;
            width: ${size}px;
            height: ${size}px;
            background: transparent;
            overflow: hidden;
          }
          svg {
            display: block;
            width: ${size}px;
            height: ${size}px;
          }
        </style>
      </head>
      <body>${svgMarkup}</body>
    </html>`,
    { waitUntil: "load" },
  );
  return page.screenshot({ type: "png", omitBackground: true });
}

async function main() {
  const masterSvg = fs.readFileSync(MASTER_SVG_PATH, "utf8");
  const inner = extractInnerGeometry(masterSvg);

  // Derive ALL SVGs from the single canonical master geometry
  const uiMarkSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none">
  <g fill="currentColor">
    ${inner}
  </g>
</svg>
`;
  const appSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024" fill="none">
  <!-- Generated from assets/brand/frostgauge-mark-master.svg
       Stark matte monochrome macOS squircle: zero blue, zero gradients, zero border stroke. -->
  <rect x="92" y="92" width="840" height="840" rx="196" fill="#0B0C0E" />
  <g transform="translate(204, 204) scale(6.16)" fill="#F5F6F8">
    ${inner}
  </g>
</svg>
`;
  const traySvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 44 44" width="44" height="44" fill="none">
  <!-- Generated from assets/brand/frostgauge-mark-master.svg (pure #000000 macOS menu bar template, 44x44 @2x) -->
  <g transform="translate(2, 2) scale(0.4)" fill="#000000">
    ${inner}
  </g>
</svg>
`;
  const replayMarkSvg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128" width="128" height="128" fill="none">
  <g transform="translate(8, 8) scale(1.12)" fill="#F5F6F8">
    ${inner}
  </g>
</svg>
`;

  fs.writeFileSync(UI_MARK_SVG_PATH, uiMarkSvg);
  fs.writeFileSync(APP_SVG_PATH, appSvg);
  fs.writeFileSync(TRAY_SVG_PATH, traySvg);

  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ deviceScaleFactor: 1 });

    // Render all required sizes for app icon
    const sizes = [16, 32, 64, 128, 256, 512, 1024];
    const pngBySize = new Map();
    for (const s of sizes) {
      pngBySize.set(s, await renderSvgToPng(page, appSvg, s));
    }

    fs.writeFileSync(path.join(ICONS_DIR, "32x32.png"), pngBySize.get(32));
    fs.writeFileSync(path.join(ICONS_DIR, "128x128.png"), pngBySize.get(128));
    fs.writeFileSync(path.join(ICONS_DIR, "128x128@2x.png"), pngBySize.get(256));
    fs.writeFileSync(path.join(ICONS_DIR, "icon.png"), pngBySize.get(512));

    // Transparent crisp white mark for dark Replay dialog header & video film
    const replayPng = await renderSvgToPng(page, replayMarkSvg, 128);
    fs.writeFileSync(REPLAY_ICON_PATH, replayPng);

    // README brand icon
    if (fs.existsSync(path.dirname(README_ICON_PATH))) {
      fs.writeFileSync(README_ICON_PATH, pngBySize.get(256));
    }

    // Windows ICO
    const icoBuf = buildIco(
      [16, 32, 64, 128, 256].map((size) => ({ size, png: pngBySize.get(size) })),
    );
    fs.writeFileSync(path.join(ICONS_DIR, "icon.ico"), icoBuf);

    // macOS ICNS
    const icnsBuf = buildIcns(pngBySize);
    fs.writeFileSync(path.join(ICONS_DIR, "icon.icns"), icnsBuf);

    // 44x44 @2x macOS menu bar template icon
    const trayPng = await renderSvgToPng(page, traySvg, 44);
    fs.writeFileSync(path.join(ICONS_DIR, "tray-icon.png"), trayPng);

    console.log("Generated all FrostGauge monochrome brand assets from frostgauge-mark-master.svg.");
  } finally {
    await browser.close();
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
