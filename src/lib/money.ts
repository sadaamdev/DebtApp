const currency = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});

/**
 * Formats integer cents for display only. Balances are always authoritative
 * in the Rust backend; this never performs ledger arithmetic.
 */
export function formatCents(cents: number): string {
  return currency.format(cents / 100);
}
