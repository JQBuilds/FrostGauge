// Match Harness's decimal display, including values just below a cent or yuan.
// Keep the significand as text so a binary float cannot round up the balance.
(() => {
  function formatWallet({ currency, balance }) {
    const match = /^(-?)(\d*)(?:\.(\d*))?(?:e([+-]?\d+))?$/i.exec(balance);
    if (!match) return "—";
    const [, sign, whole, fraction = "", exponent = "0"] = match;
    const symbol = currency === "CNY" ? "¥" : "$";
    const digits = whole + fraction;
    const first = digits.search(/[1-9]/);
    if (first < 0) return symbol + "0.00";
    const cut = whole.length + Number(exponent) + 2;
    if (cut <= first) return (sign || "<") + symbol + "0.01";
    if (cut > 400) return "—";
    // Positive amounts truncate. Debts round half up, with a one-cent minimum.
    let cents = BigInt(digits.slice(0, cut).padEnd(cut, "0"));
    if (sign && digits[cut] >= "5") cents += 1n;
    const value = cents.toString().padStart(3, "0");
    return sign + symbol + BigInt(value.slice(0, -2)).toLocaleString() + "." + value.slice(-2);
  }

  function parseExactDecimal(raw) {
    if (typeof raw !== "string") return null;
    const s = raw.trim();
    if (!s || s.length > 80) return null;
    const match = /^([+-]?)(\d*)(?:\.(\d*))?(?:e([+-]?\d+))?$/i.exec(s);
    if (!match) return null;
    const [, signStr, whole, fraction = "", expStr = "0"] = match;
    if (!whole && !fraction) return null;
    const expNum = Number(expStr);
    if (!Number.isFinite(expNum) || Math.abs(expNum) > 400) return null;
    const digits = (whole + fraction).replace(/^0+/, "");
    if (!digits) return { coeff: 0n, exp: 0 };
    const neg = signStr === "-";
    const coeff = (neg ? -1n : 1n) * BigInt(digits);
    return { coeff, exp: expNum - fraction.length };
  }

  function addExact(a, b) {
    if (!a || a.coeff === 0n) return b;
    if (!b || b.coeff === 0n) return a;
    if (a.exp === b.exp) return { coeff: a.coeff + b.coeff, exp: a.exp };
    const minExp = Math.min(a.exp, b.exp);
    const ac = a.coeff * (10n ** BigInt(a.exp - minExp));
    const bc = b.coeff * (10n ** BigInt(b.exp - minExp));
    return { coeff: ac + bc, exp: minExp };
  }

  function formatExactCurrency(currency, dec) {
    const symbol = currency === "CNY" ? "¥" : "$";
    if (!dec || dec.coeff === 0n) return symbol + "0.00";
    const neg = dec.coeff < 0n;
    const absStr = (neg ? -dec.coeff : dec.coeff).toString();
    const topCentPos = dec.exp + 2 + absStr.length;
    if (topCentPos <= 0) return (neg ? "-" : "<") + symbol + "0.01";
    if (topCentPos > 400) return "—";
    let cents = BigInt(absStr.slice(0, topCentPos).padEnd(topCentPos, "0"));
    if (neg && absStr[topCentPos] >= "5") cents += 1n;
    const value = cents.toString().padStart(3, "0");
    return (neg ? "-" : "") + symbol + BigInt(value.slice(0, -2)).toLocaleString() + "." + value.slice(-2);
  }

  // Sum recharge + bonus separately per currency (CNY, then USD) for menu bar parity
  // with `tray_render.rs::format_balance_total_for_tray`. Returns null when empty/invalid.
  window.formatWalletTotal = (balanceObj) => {
    if (!balanceObj) return null;
    const totals = new Map();
    const all = [
      ...(Array.isArray(balanceObj.recharge) ? balanceObj.recharge : []),
      ...(Array.isArray(balanceObj.bonus) ? balanceObj.bonus : []),
    ];
    for (const w of all) {
      if (!w || (w.currency !== "CNY" && w.currency !== "USD")) continue;
      const parsed = parseExactDecimal(w.balance);
      if (!parsed) continue;
      totals.set(w.currency, addExact(totals.get(w.currency), parsed));
    }
    if (totals.size === 0) return null;
    const parts = [];
    for (const cur of ["CNY", "USD"]) {
      if (totals.has(cur)) parts.push(formatExactCurrency(cur, totals.get(cur)));
    }
    return parts.length ? parts.join(" · ") : null;
  };

  window.formatWallets = (wallets) => (wallets || []).map(formatWallet).join(" · ");
})();
