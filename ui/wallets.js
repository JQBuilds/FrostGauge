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

  window.formatWallets = (wallets) => (wallets || []).map(formatWallet).join(" · ");
})();
