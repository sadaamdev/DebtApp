import { describe, expect, it } from "vitest";

import { centsToDollarInput, formatCents, parseDollarsToCents } from "./money";

describe("formatCents", () => {
  it("formats integer cents as US dollars for display", () => {
    expect(formatCents(0)).toBe("$0.00");
    expect(formatCents(123456)).toBe("$1,234.56");
    expect(formatCents(-3050)).toBe("-$30.50");
  });
});

describe("parseDollarsToCents", () => {
  it("parses dollar input into integer cents", () => {
    expect(parseDollarsToCents("1,234.56")).toBe(123456);
    expect(parseDollarsToCents("1.2")).toBe(120);
    expect(parseDollarsToCents("$50")).toBe(5000);
    expect(parseDollarsToCents("40")).toBe(4000);
  });

  it("rejects input that is not a valid dollar amount", () => {
    expect(parseDollarsToCents("1.234")).toBeNull();
    expect(parseDollarsToCents("-1")).toBeNull();
    expect(parseDollarsToCents("abc")).toBeNull();
    expect(parseDollarsToCents("")).toBeNull();
  });
});

describe("centsToDollarInput", () => {
  it("converts integer cents to editable dollar text", () => {
    expect(centsToDollarInput(123456)).toBe("1234.56");
    expect(centsToDollarInput(0)).toBe("0.00");
    expect(centsToDollarInput(5)).toBe("0.05");
  });
});
