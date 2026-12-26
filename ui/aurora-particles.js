// Aurora Flow particle field — ONE pre-rendered halftone dot layer.
// A single regular dot grid (no second grid, no stagger) has each dot's radius and
// brightness modulated by slow interference waves, so the grain forms flowing bands
// like a single-sheet halftone artwork. The bitmap is painted once; the drift is a
// pure CSS transform animation (compositor-only, zero per-frame JS work).
(() => {
  const container = document.getElementById("aurora-particles");
  if (!container) return;
  const root = document.documentElement;

  const OVERSCAN = 1.4; // layer covers 140% of the viewport so drift/rotation never shows edges
  const BASE_PITCH = 6.6; // CSS px — small, dense single grid
  const MAX_DOTS = 24000;
  const STATIC_ROTATION = "-1.2deg";

  const PALETTES = {
    dark: {
      cool: "218,230,255",
      violet: "228,216,255",
      warm: "255,210,230",
      maxAlpha: 0.95,
    },
    light: {
      cool: "56,98,220",
      violet: "112,92,232",
      warm: "216,62,126",
      maxAlpha: 0.66,
    },
  };

  let width = 0;
  let height = 0;
  let spriteCache = { light: null, dark: null };
  let resizeTimer = 0;
  let themeTimer = 0;
  let lastRender = { layers: 0, dots: 0, pitch: 0, width: 0, height: 0, theme: "light" };

  function makeSprite(rgb) {
    const c = document.createElement("canvas");
    c.width = 32;
    c.height = 32;
    const g = c.getContext("2d");
    if (!g) return c;
    const grad = g.createRadialGradient(16, 16, 0, 16, 16, 16);
    grad.addColorStop(0, `rgba(${rgb},1)`);
    grad.addColorStop(0.6, `rgba(${rgb},0.96)`);
    grad.addColorStop(0.85, `rgba(${rgb},0.32)`);
    grad.addColorStop(1, `rgba(${rgb},0)`);
    g.fillStyle = grad;
    g.beginPath();
    g.arc(16, 16, 16, 0, Math.PI * 2);
    g.fill();
    return c;
  }

  function getSprites(dark) {
    const key = dark ? "dark" : "light";
    if (!spriteCache[key]) {
      const p = PALETTES[key];
      spriteCache[key] = {
        cool: makeSprite(p.cool),
        violet: makeSprite(p.violet),
        warm: makeSprite(p.warm),
      };
    }
    return spriteCache[key];
  }

  function render() {
    if (!width || !height) return;
    const dark = root.dataset.theme === "dark";
    const palette = dark ? PALETTES.dark : PALETTES.light;
    const sprites = getSprites(dark);
    const cw = Math.round(width * OVERSCAN);
    const ch = Math.round(height * OVERSCAN);
    const scale = Math.min(window.devicePixelRatio || 1, 1.75);
    const canvas = document.createElement("canvas");
    canvas.className = "aurora-particle-layer layer-a";
    canvas.dataset.theme = dark ? "dark" : "light";
    canvas.width = Math.max(1, Math.round(cw * scale));
    canvas.height = Math.max(1, Math.round(ch * scale));
    const g = canvas.getContext("2d");
    if (!g) return;
    g.setTransform(scale, 0, 0, scale, 0, 0);

    const pitch = Math.max(BASE_PITCH, Math.sqrt((cw * ch) / MAX_DOTS));
    const cols = Math.ceil(cw / pitch) + 2;
    const rows = Math.ceil(ch / pitch) + 2;
    const padX = (cw - width) / 2;
    const padY = (ch - height) / 2;
    let dots = 0;

    for (let j = -1; j < rows; j++) {
      for (let i = -1; i < cols; i++) {
        const gx = i * pitch;
        const gy = j * pitch;
        // Gentle low-frequency warp so the single grid undulates like curved dot rows.
        const x = gx + Math.sin(gy * 0.013 + 0.5) * 3.0 + Math.sin((gx + gy) * 0.006) * 1.4;
        const y = gy + Math.cos(gx * 0.012 - 0.3) * 2.6;

        const nx = (x - padX) / width; // 0..1 inside the visible viewport
        const ny = (y - padY) / height;
        const dist = Math.hypot(nx - 0.5, ny - 0.54) / 0.707;
        const edge = Math.min(1, Math.max(0, (dist - 0.08) / 0.78));
        const bottom = Math.min(1, Math.max(0, (ny - 0.2) / 0.8));

        // Single-sheet halftone: radius/brightness follow smooth interference bands.
        const w1 = Math.sin(x * 0.016 + y * 0.010 + 0.4);
        const w2 = Math.sin(x * 0.0062 - y * 0.019 + 1.7);
        const w3 = Math.sin((x + y) * 0.024 + 0.9);
        let wave = w1 * 0.5 + w2 * 0.44 + w3 * 0.2;
        wave = wave * 0.5 + 0.5;
        const band = Math.pow(wave, 1.55);
        const weight = (0.42 + 0.58 * edge) * (0.66 + 0.5 * bottom);
        const v = band * weight;
        if (v < 0.03) continue;
        const vv = v > 1 ? 1 : v;
        const radius = 0.38 + 2.35 * Math.pow(vv, 1.05);
        const alpha = (0.14 + 0.78 * vv) * palette.maxAlpha;

        let sprite = sprites.cool;
        if (bottom > 0.56 && nx > 0.06) sprite = sprites.warm;
        else if (ny < 0.48 && nx > 0.52) sprite = sprites.violet;

        g.globalAlpha = alpha;
        g.drawImage(sprite, x - radius, y - radius, radius * 2, radius * 2);
        dots += 1;
      }
    }
    g.globalAlpha = 1;
    container.replaceChildren(canvas);
    lastRender = { layers: 1, dots, pitch, width, height, theme: dark ? "dark" : "light" };
  }

  function measure() {
    width = Math.max(1, window.innerWidth || root.clientWidth || 1040);
    height = Math.max(1, window.innerHeight || root.clientHeight || 640);
  }

  function scheduleRender(delay) {
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      measure();
      render();
    }, delay);
  }

  if (typeof MutationObserver === "function") {
    new MutationObserver(() => {
      clearTimeout(themeTimer);
      themeTimer = setTimeout(() => {
        const dark = root.dataset.theme === "dark";
        if (lastRender.theme !== (dark ? "dark" : "light")) render();
      }, 60);
    }).observe(root, { attributes: true, attributeFilter: ["data-theme"] });
  }
  window.addEventListener("resize", () => scheduleRender(180));
  window.addEventListener("orientationchange", () => scheduleRender(180));

  measure();
  render();

  window.__AURORA_PARTICLES__ = {
    get state() {
      return {
        mode: "prerendered",
        layers: lastRender.layers,
        dots: lastRender.dots,
        pitch: lastRender.pitch,
        width: lastRender.width,
        height: lastRender.height,
        theme: lastRender.theme,
      };
    },
    redraw: () => {
      measure();
      render();
    },
    staticRotation: STATIC_ROTATION,
  };
})();
