(() => {
  let pref = "system";
  try {
    const raw = window.localStorage && window.localStorage.getItem("frostgauge.appTheme");
    if (raw === "system" || raw === "light" || raw === "dark") {
      pref = raw;
    }
  } catch (_) {}

  const resolved =
    pref === "light" || pref === "dark"
      ? pref
      : window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
        ? "dark"
        : "light";

  let frosted = true;
  try {
    const rawFrost = window.localStorage && window.localStorage.getItem("frostgauge.frostedGlass");
    if (rawFrost === "off" || rawFrost === "false") {
      frosted = false;
    } else if (rawFrost === "on" || rawFrost === "true") {
      frosted = true;
    } else {
      frosted = /mac/i.test(navigator.platform || navigator.userAgent || "");
    }
  } catch (_) {}

  const reducedTransparency = Boolean(
    window.matchMedia && window.matchMedia("(prefers-reduced-transparency: reduce)").matches,
  );

  document.documentElement.dataset.theme = resolved;
  document.documentElement.dataset.themePref = pref;
  document.documentElement.dataset.frosted = frosted && !reducedTransparency ? "on" : "off";
  document.documentElement.dataset.reduceTransparency = reducedTransparency ? "true" : "false";

  // Aurora Flow (main window only; hover/toast/tray-panel windows never load aurora.css).
  const isAuxWindow = /(?:hover|toast|tray-panel)\.html/i.test(window.location.pathname || "");
  if (!isAuxWindow) {
    let aurora = true;
    try {
      const rawAurora = window.localStorage && window.localStorage.getItem("frostgauge.aurora");
      if (rawAurora === "off") aurora = false;
    } catch (_) {}
    document.documentElement.dataset.aurora = aurora ? "on" : "off";
    document.documentElement.dataset.windowInactive = "false";
  }
})();
