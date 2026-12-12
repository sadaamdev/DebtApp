import { describe, expect, it } from "vitest";

import { formatCents } from "./money";

describe("formatCents", () => {
  it("formats integer cents as US dollars for display", () => {
    expect(formatCents(0)).toBe("$0.00");
    expect(formatCents(123456)).toBe("$1,234.56");
    expect(formatCents(-3050)).toBe("-$30.50");
  });
});
