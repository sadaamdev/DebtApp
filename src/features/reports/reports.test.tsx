import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type { Customer } from "@/features/customers/api";
import type { ReportCell, ReportData, ReportRequest } from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ save: vi.fn(), open: vi.fn() }));

const invokeMock = vi.mocked(invoke);
const saveMock = vi.mocked(save);

const unlockedStatus: AuthStatus = {
  setupRequired: false,
  unlocked: true,
  locked: false,
  lockedUntil: null,
  displayName: "Owner",
  inactiveLockMinutes: 15,
};

const customer: Customer = {
  id: "cust-b",
  name: "Test B",
  phone: null,
  address: null,
  notes: null,
  status: "active",
  archivedAt: null,
  createdAt: "2026-01-01T00:00:00Z",
  updatedAt: "2026-01-01T00:00:00Z",
  outstandingCents: 80000,
  activeDebtCount: 1,
  overdueDebtCount: 0,
};

function cell(text: string, href: string | null = null): ReportCell {
  return { text, moneyCents: null, href };
}

function money(cents: number): ReportCell {
  return { text: "", moneyCents: cents, href: null };
}

function outstandingReport(): ReportData {
  return {
    kind: "outstanding",
    title: "Outstanding balances",
    columns: [
      { key: "customer", label: "Customer", money: false },
      { key: "debt_date", label: "Debt date", money: false },
      { key: "charged", label: "Charged", money: true },
      { key: "paid", label: "Paid", money: true },
      { key: "outstanding", label: "Outstanding", money: true },
    ],
    rows: [
      [
        cell("Test A", "#/customers/cust-a"),
        cell("2026-12-13"),
        money(50000),
        money(0),
        money(50000),
      ],
      [
        cell("Test C", "#/customers/cust-c"),
        cell("2026-12-13"),
        money(30000),
        money(30000),
        money(0),
      ],
    ],
    totals: [null, null, 80000, 30000, 50000],
    filters: { from: "2026-12-13", to: "2026-12-13", customerId: null },
    statement: null,
  };
}

function collectionsReport(): ReportData {
  return {
    kind: "collections",
    title: "Collections",
    columns: [
      { key: "payment_date", label: "Date", money: false },
      { key: "customer", label: "Customer", money: false },
      { key: "reference", label: "Reference", money: false },
      { key: "amount", label: "Amount", money: true },
    ],
    rows: [[cell("2026-12-15"), cell("Test B"), cell(""), money(20000)]],
    totals: [null, null, null, 20000],
    filters: { from: null, to: null, customerId: null },
    statement: null,
  };
}

function importBatchesReport(): ReportData {
  return {
    kind: "import_batches",
    title: "Import batches (imported records)",
    columns: [
      { key: "import_date", label: "Import date", money: false },
      { key: "file", label: "File", money: false },
      { key: "rows", label: "Rows", money: false },
      { key: "original", label: "Original", money: true },
    ],
    rows: [[cell("2026-12-10"), cell("ledger.csv"), cell("3"), money(422700)]],
    totals: [null, null, 3, 422700],
    filters: { from: null, to: null, customerId: null },
    statement: null,
  };
}

function statementReport(): ReportData {
  return {
    kind: "statement",
    title: "Customer statement",
    columns: [
      { key: "date", label: "Date", money: false },
      { key: "event", label: "Event", money: false },
      { key: "debt", label: "Debt", money: false },
      { key: "effect", label: "Effect", money: true },
      { key: "balance", label: "Balance", money: true },
    ],
    rows: [
      [cell("2026-12-15"), cell("Debt recorded"), cell("Tuition"), money(100000), money(100000)],
      [cell("2026-12-15"), cell("Payment received"), cell("Tuition"), money(-20000), money(80000)],
    ],
    totals: [null, null, null, 80000, 80000],
    filters: { from: null, to: null, customerId: "cust-b" },
    statement: {
      customerName: "Test B",
      openingCents: 0,
      closingCents: 80000,
    },
  };
}

type Handler = (args: unknown) => unknown;

function mockCommands(handlers: Record<string, Handler> = {}) {
  invokeMock.mockImplementation(async (command, args) => {
    if (command === "auth_status" || command === "auth_activity") {
      return unlockedStatus;
    }
    if (command === "customers_list") {
      return [customer];
    }
    if (command === "report_get") {
      if (handlers.report_get) {
        return handlers.report_get(args);
      }
      return outstandingReport();
    }
    const handler = handlers[command];
    if (handler) {
      return handler(args);
    }
    throw new Error(`unexpected command: ${command}`);
  });
}

function requestFor(
  kind: string,
  from: string | null,
  to: string | null,
  customerId: string | null,
) {
  return { request: { kind, from, to, customerId } };
}

describe("reports", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    saveMock.mockReset();
    window.location.hash = "#/reports";
  });

  it("renders the outstanding report with totals", async () => {
    mockCommands();

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Reports" })).toBeInTheDocument();
    expect(await screen.findByText("Outstanding balances")).toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: "Outstanding" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Test A" })).toHaveAttribute(
      "href",
      "#/customers/cust-a",
    );
    const totalsRow = screen.getByText("Totals").closest("tr") as HTMLElement;
    expect(within(totalsRow).getByText("$800.00")).toBeInTheDocument();
    expect(within(totalsRow).getByText("$300.00")).toBeInTheDocument();
    expect(within(totalsRow).getByText("$500.00")).toBeInTheDocument();
  });

  it("switching kind changes columns and hides the date filter for import batches", async () => {
    const user = userEvent.setup();
    mockCommands({
      report_get: (args) => {
        const request = (args as { request: ReportRequest }).request;
        if (request.kind === "collections") {
          return collectionsReport();
        }
        if (request.kind === "import_batches") {
          return importBatchesReport();
        }
        return outstandingReport();
      },
    });

    render(<App />);

    expect(await screen.findByRole("columnheader", { name: "Outstanding" })).toBeInTheDocument();
    expect(screen.getByLabelText("From")).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText("Report"), "collections");
    expect(await screen.findByRole("columnheader", { name: "Reference" })).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText("Report"), "import_batches");
    expect(await screen.findByRole("columnheader", { name: "File" })).toBeInTheDocument();
    expect(screen.queryByLabelText("From")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("To")).not.toBeInTheDocument();
  });

  it("statement renders opening and closing balances", async () => {
    const user = userEvent.setup();
    mockCommands({
      report_get: (args) => {
        const request = (args as { request: ReportRequest }).request;
        return request.kind === "statement" ? statementReport() : outstandingReport();
      },
    });

    render(<App />);

    await screen.findByRole("columnheader", { name: "Outstanding" });
    await user.selectOptions(screen.getByLabelText("Report"), "statement");
    await user.selectOptions(await screen.findByLabelText("Customer"), "cust-b");

    expect(await screen.findByRole("heading", { name: "Customer statement" })).toBeInTheDocument();
    const balances = screen.getByText("Opening").closest("dl") as HTMLElement;
    expect(within(balances).getByText("$0.00")).toBeInTheDocument();
    expect(within(balances).getByText("$800.00")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith(
      "report_get",
      requestFor("statement", null, null, "cust-b"),
    );
  });

  it("export csv and excel pass the current filters to the backend", async () => {
    const user = userEvent.setup();
    mockCommands({
      report_export_csv: () => 2,
      report_export_excel: () => 2,
      report_get: (args) => {
        const request = (args as { request: ReportRequest }).request;
        return { ...outstandingReport(), filters: request };
      },
    });
    saveMock
      .mockResolvedValueOnce("C:\\outstanding.csv")
      .mockResolvedValueOnce("C:\\outstanding.xlsx");

    render(<App />);

    await screen.findByRole("columnheader", { name: "Outstanding" });
    fireEvent.change(screen.getByLabelText("From"), { target: { value: "2026-12-01" } });
    fireEvent.change(screen.getByLabelText("To"), { target: { value: "2026-12-15" } });

    const csvButton = screen.getByRole("button", { name: "Export CSV" });
    await waitFor(() => expect(csvButton).toBeEnabled());
    await user.click(csvButton);

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("report_export_csv", {
        ...requestFor("outstanding", "2026-12-01", "2026-12-15", null),
        path: "C:\\outstanding.csv",
      }),
    );

    const excelButton = screen.getByRole("button", { name: "Export Excel" });
    await waitFor(() => expect(excelButton).toBeEnabled());
    await user.click(excelButton);

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("report_export_excel", {
        ...requestFor("outstanding", "2026-12-01", "2026-12-15", null),
        path: "C:\\outstanding.xlsx",
      }),
    );
  });

  it("export pdf saves a document to the chosen path", async () => {
    const user = userEvent.setup();
    mockCommands({
      report_save_pdf: (args) => (args as { path: string }).path,
    });
    saveMock.mockResolvedValue("C:\\report.pdf");

    render(<App />);

    await screen.findByRole("columnheader", { name: "Outstanding" });
    const pdfButton = await screen.findByRole("button", { name: "Export PDF" });
    await waitFor(() => expect(pdfButton).toBeEnabled());
    await user.click(pdfButton);

    await waitFor(() => {
      const call = invokeMock.mock.calls.find(([command]) => command === "report_save_pdf");
      expect(call).toBeTruthy();
      const args = call?.[1] as { path: string; pdfBase64: string };
      expect(args.path).toBe("C:\\report.pdf");
      expect(args.pdfBase64.startsWith("JVBERi")).toBe(true);
    });
  });
});
