const currency = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});

const dollarInputPattern = /^(\d*)(?:\.(\d{0,2}))?$/;

/**
 * Formats integer cents for display only. Balances are always authoritative
 * in the Rust backend; this never performs ledger arithmetic.
 */
export function formatCents(cents: number): string {
  return currency.format(cents / 100);
}

/**
 * Parses a dollar amount typed by the user into integer cents. Accepts an
 * optional leading "$", comma group separators, and 0-2 decimal places.
 * Everything else (negatives, signs, letters, extra decimals, unsafe
 * magnitudes) is rejected. Parsing works on digit strings, never floats.
 */
export function parseDollarsToCents(value: string): number | null {
  let text = value.trim();
  if (text.startsWith("$")) {
    text = text.slice(1).trim();
  }
  if (text === "") {
    return null;
  }
  text = text.split(",").join("");

  const match = dollarInputPattern.exec(text);
  if (!match) {
    return null;
  }
  const whole = match[1] ?? "";
  const fraction = match[2] ?? "";
  if (whole === "" && fraction === "") {
    return null;
  }

  const cents = Number(whole === "" ? "0" : whole) * 100 + Number(fraction.padEnd(2, "0"));
  if (!Number.isSafeInteger(cents)) {
    return null;
  }
  return cents;
}

/**
 * Converts integer cents into plain dollar text for edit fields. This is a
 * display-only string transformation of the backend's authoritative value.
 */
export function centsToDollarInput(cents: number): string {
  const digits = Math.trunc(Math.abs(cents)).toString().padStart(3, "0");
  const whole = digits.slice(0, -2);
  const fraction = digits.slice(-2);
  return `${cents < 0 ? "-" : ""}${whole}.${fraction}`;
}
