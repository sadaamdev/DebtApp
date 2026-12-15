import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";
import type {
  ImportBatchDetail,
  ImportBatchSummary,
  ImportInspection,
  ImportPreview,
  ImportSummary,
  PreviewRecord,
} from "./api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

const invokeMock = vi.mocked(invoke);
const openMock = vi.mocked(open);
const saveMock = vi.mocked(save);

const unlockedStatus: AuthStatus = {
  setupRequired: false,
  unlocked: true,
  locked: false,
  lockedUntil: null,
  displayName: "Owner",
  inactiveLockMinutes: 15,
};

function summary(overrides: Partial<ImportSummary> = {}): ImportSummary {
  return {
    method: "opening_balance",
    rows: 3,
    customersCreated: 3,
    customersLinked: 0,
    guarantorsCreated: 0,
    guarantorsLinked: 0,
    debtsCreated: 3,
    paymentsCreated: 0,
    originalCents: 422700,
    paymentCents: 0,
    outstandingCents: 422700,
    acknowledgedWarnings: [],
    ...overrides,
  };
}

function batch(overrides: Partial<ImportBatchSummary> = {}): ImportBatchSummary {
  return {
    id: "batch-1",
    fileName: "ledger.csv",
    fileSha256: "58f0a3f2f0f46a6d1e56d4f76a0f6f33f0f6c3a0f8a8d8a1b0c9d8e7f6a5b4c3",
    fileSizeBytes: 2048,
    method: "opening_balance",
    status: "completed",
    rowsTotal: 3,
    rowsImported: 3,
    rowsFailed: 0,
    importDate: "2026-02-01",
    createdAt: "2026-02-01T09:00:00Z",
    summary: summary(),
    ...overrides,
  };
}

function inspection(overrides: Partial<ImportInspection> = {}): ImportInspection {
  return {
    file: {
      name: "ledger.csv",
      sha256: "58f0a3f2f0f46a6d1e56d4f76a0f6f33f0f6c3a0f8a8d8a1b0c9d8e7f6a5b4c3",
      sizeBytes: 2048,
      format: "csv",
      sheet: null,
    },
    sheets: [],
    sheet: null,
    headers: ["Customer", "Amount"],
    sampleRows: [["Test A", "752"]],
    rowCount: 1,
    fileAlreadyImported: null,
    ...overrides,
  };
}

function record(overrides: Partial<PreviewRecord> = {}): PreviewRecord {
  return {
    rowNumber: 2,
    rowNumbers: [2],
    name: "Test Customer A",
    phone: null,
    guarantor: null,
    description: null,
    notes: null,
    originalAmountCents: 75200,
    debtDate: "2020-01-01",
    outstandingCents: 75200,
    payments: [],
    customerMatch: { suggestedCustomerId: null, candidates: [], ambiguous: false },
    warningKeys: [],
    ...overrides,
  };
}

function preview(overrides: Partial<ImportPreview> = {}): ImportPreview {
  return {
    file: inspection().file,
    method: "opening_balance",
    headers: ["Customer", "Amount"],
    records: [
      record({ rowNumber: 2, name: "Test Customer A", originalAmountCents: 75200 }),
      record({
        rowNumber: 3,
        name: "Test Customer B",
        originalAmountCents: 149300,
        guarantor: "Test Guarantor",
      }),
      record({ rowNumber: 4, name: "Test Customer B", originalAmountCents: 198200 }),
    ],
    errors: [],
    warnings: [],
    totals: { originalCents: 422700, paymentCents: 0, outstandingCents: 422700 },
    counts: {
      records: 3,
      debts: 3,
      payments: 0,
      newCustomers: 3,
      suggestedCustomers: 0,
    },
    fileAlreadyImported: null,
    canCommit: true,
    previewFingerprint: "f".repeat(64),
    ...overrides,
  };
}

function batchDetail(overrides: Partial<ImportBatchDetail> = {}): ImportBatchDetail {
  return {
    batch: batch(),
    rows: [
      {
        rowNumber: 2,
        customerId: "cust-a",
        customerName: "Test Customer A",
        debtId: "debt-1",
        paymentId: null,
        rowHash: "a".repeat(64),
        createdAt: "2026-02-01T09:00:00Z",
      },
      {
        rowNumber: 3,
        customerId: "cust-b",
        customerName: "Test Customer B",
        debtId: "debt-2",
        paymentId: null,
        rowHash: "b".repeat(64),
        createdAt: "2026-02-01T09:00:00Z",
      },
      {
        rowNumber: 4,
        customerId: "cust-c",
        customerName: "Test Customer B",
        debtId: "debt-3",
        paymentId: null,
        rowHash: "c".repeat(64),
        createdAt: "2026-02-01T09:00:00Z",
      },
    ],
    ...overrides,
  };
}

type Handler = (args: unknown) => unknown;

function mockCommands(handlers: Record<string, Handler> = {}) {
  invokeMock.mockImplementation(async (command, args) => {
    if (command === "auth_status" || command === "auth_activity") {
      return unlockedStatus;
    }
    if (command === "import_list") {
      return handlers.import_list ? handlers.import_list(args) : [];
    }
    const handler = handlers[command];
    if (handler) {
      return handler(args);
    }
    throw new Error(`unexpected command: ${command}`);
  });
}

async function chooseFile() {
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Choose file" }));
  return user;
}

async function mapOpeningBalance(user: ReturnType<typeof userEvent.setup>) {
  await user.selectOptions(screen.getByLabelText("Customer name"), "0");
  await user.selectOptions(screen.getByLabelText("Opening amount"), "1");
}

describe("imports", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    openMock.mockReset();
    saveMock.mockReset();
    window.location.hash = "#/import";
  });

  it("chooses a csv file and shows its headers", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({ import_inspect: () => inspection() });

    render(<App />);
    await chooseFile();

    const headers = await screen.findByLabelText("Detected headers");
    expect(within(headers).getByText("Customer")).toBeInTheDocument();
    expect(within(headers).getByText("Amount")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("import_inspect", {
      path: "C:\\ledger.csv",
      sheet: null,
    });
  });

  it("switches an excel sheet and reinspects", async () => {
    const user = userEvent.setup();
    const debts = inspection({
      file: { ...inspection().file, name: "ledger.xlsx", format: "xlsx", sheet: "Debts" },
      sheets: [
        { name: "Debts", rowCount: 1 },
        { name: "Payments", rowCount: 2 },
      ],
      sheet: "Debts",
      headers: ["Customer", "Original"],
    });
    const payments = {
      ...debts,
      sheet: "Payments",
      headers: ["Customer", "Payment amount"],
    };
    openMock.mockResolvedValue("C:\\ledger.xlsx");
    mockCommands({
      import_inspect: (args) =>
        (args as { sheet?: string } | undefined)?.sheet === "Payments" ? payments : debts,
    });

    render(<App />);
    await chooseFile();
    await screen.findByLabelText("Detected headers");
    await user.selectOptions(screen.getByLabelText("Sheet"), "Payments");

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("import_inspect", {
        path: "C:\\ledger.xlsx",
        sheet: "Payments",
      });
    });
  });

  it("blocks a file that was already imported", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({
      import_inspect: () => inspection({ fileAlreadyImported: batch() }),
    });

    render(<App />);
    await chooseFile();

    expect(await screen.findByText(/already been imported/i)).toBeInTheDocument();
    expect(screen.queryByLabelText("Customer name")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Preview import" })).not.toBeInTheDocument();
  });

  it("requires name and amount mappings before preview", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({ import_inspect: () => inspection() });

    render(<App />);
    const user = await chooseFile();

    const previewButton = await screen.findByRole("button", { name: "Preview import" });
    expect(previewButton).toBeDisabled();
    await mapOpeningBalance(user);
    expect(previewButton).toBeEnabled();
  });

  it("sends the selected method and mapping to preview", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({
      import_inspect: () => inspection(),
      import_preview: () => preview(),
    });

    render(<App />);
    const user = await chooseFile();
    await mapOpeningBalance(user);
    await user.click(screen.getByRole("button", { name: "Preview import" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("import_preview", {
        request: {
          path: "C:\\ledger.csv",
          sheet: null,
          method: "opening_balance",
          mapping: expect.objectContaining({ name: 0, openingAmount: 1 }),
          dateFormat: "iso",
          openingBalanceDate: expect.any(String),
          defaultPaymentMethod: null,
        },
      });
    });
    expect(await screen.findByRole("heading", { name: "Preview" })).toBeInTheDocument();
  });

  it("shows row errors and disables commit", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({
      import_inspect: () => inspection(),
      import_preview: () =>
        preview({
          records: [record()],
          errors: [
            {
              rowNumber: 3,
              field: "openingAmount",
              code: "invalid_value",
              message: "Enter a valid amount.",
              rawRow: "Test B,abc",
            },
          ],
          canCommit: false,
          warnings: [],
        }),
    });

    render(<App />);
    const user = await chooseFile();
    await mapOpeningBalance(user);
    await user.click(screen.getByRole("button", { name: "Preview import" }));

    expect(await screen.findByText("Enter a valid amount.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Import 1 row" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Save error report" })).toBeInTheDocument();
  });

  it("saves an error report through the dialog", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    saveMock.mockResolvedValue("C:\\errors.csv");
    mockCommands({
      import_inspect: () => inspection(),
      import_preview: () =>
        preview({
          records: [record()],
          errors: [
            {
              rowNumber: 3,
              field: "openingAmount",
              code: "invalid_value",
              message: "Enter a valid amount.",
              rawRow: "Test B,abc",
            },
          ],
          canCommit: false,
        }),
      import_save_error_report: () => null,
    });

    render(<App />);
    const user = await chooseFile();
    await mapOpeningBalance(user);
    await user.click(screen.getByRole("button", { name: "Preview import" }));
    await user.click(await screen.findByRole("button", { name: "Save error report" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("import_save_error_report", {
        path: "C:\\errors.csv",
        request: expect.objectContaining({ path: "C:\\ledger.csv" }),
        previewFingerprint: "f".repeat(64),
      });
    });
  });

  it("requires acknowledgement of a same-name warning", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({
      import_inspect: () => inspection(),
      import_preview: () =>
        preview({
          warnings: [
            {
              key: "same-name:test customer b",
              kind: "same_name_in_file",
              message: "2 records share the name Test Customer B.",
              rowNumbers: [3, 4],
              customerIds: [],
            },
          ],
        }),
    });

    render(<App />);
    const user = await chooseFile();
    await mapOpeningBalance(user);
    await user.click(screen.getByRole("button", { name: "Preview import" }));

    const importButton = await screen.findByRole("button", { name: "Import 3 rows" });
    expect(importButton).toBeDisabled();
    await user.click(screen.getByRole("checkbox", { name: /2 records share the name/ }));
    expect(importButton).toBeEnabled();
  });

  it("commits with customer choices and renders the batch summary", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({
      import_inspect: () => inspection(),
      import_preview: () => preview(),
      import_commit: () => batchDetail(),
    });

    render(<App />);
    const user = await chooseFile();
    await mapOpeningBalance(user);
    await user.click(screen.getByRole("button", { name: "Preview import" }));
    await user.click(await screen.findByRole("button", { name: "Import 3 rows" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("import_commit", {
        request: expect.objectContaining({
          path: "C:\\ledger.csv",
          previewSha256: inspection().file.sha256,
          previewFingerprint: "f".repeat(64),
          customerChoices: [
            { rowNumber: 2, customerId: null, linkToRow: null },
            { rowNumber: 3, customerId: null, linkToRow: null },
            { rowNumber: 4, customerId: null, linkToRow: null },
          ],
          acknowledgedWarnings: [],
        }),
      });
    });
    expect(await screen.findByRole("heading", { name: "Import complete" })).toBeInTheDocument();
    expect(screen.getByText("3 rows imported")).toBeInTheDocument();
    expect(screen.getAllByText("$4,227.00").length).toBeGreaterThan(0);
  });

  it("requires a choice for an ambiguous customer match", async () => {
    openMock.mockResolvedValue("C:\\ledger.csv");
    mockCommands({
      import_inspect: () => inspection(),
      import_preview: () =>
        preview({
          records: [
            record({
              customerMatch: {
                suggestedCustomerId: null,
                ambiguous: true,
                candidates: [
                  {
                    id: "cust-a",
                    name: "Test Customer A",
                    phone: "610000001",
                    status: "active",
                    reasons: ["same_name"],
                  },
                  {
                    id: "cust-b",
                    name: "Test Customer A",
                    phone: "610000002",
                    status: "active",
                    reasons: ["same_name"],
                  },
                ],
              },
            }),
          ],
        }),
      import_commit: () => batchDetail(),
    });

    render(<App />);
    const user = await chooseFile();
    await mapOpeningBalance(user);
    await user.click(screen.getByRole("button", { name: "Preview import" }));

    const importButton = await screen.findByRole("button", { name: "Import 1 row" });
    expect(importButton).toBeDisabled();
    await user.selectOptions(screen.getByLabelText("Customer for row 2"), "customer:cust-b");
    expect(importButton).toBeEnabled();
  });

  it("lists import batches newest first", async () => {
    const newer = batch({ id: "batch-2", fileName: "newer.csv", importDate: "2026-02-02" });
    const older = batch({ id: "batch-1", fileName: "older.csv", importDate: "2026-02-01" });
    mockCommands({ import_list: () => [newer, older] });

    render(<App />);

    const table = await screen.findByRole("table", { name: "Import history" });
    const rows = within(table).getAllByRole("row");
    expect(within(rows[1]).getByText("newer.csv")).toBeInTheDocument();
    expect(within(rows[2]).getByText("older.csv")).toBeInTheDocument();
  });

  it("opens a batch and shows its imported rows", async () => {
    mockCommands({
      import_list: () => [batch()],
      import_get: () => batchDetail(),
    });

    render(<App />);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "View ledger.csv" }));

    const rows = await screen.findByRole("table", { name: "Imported rows" });
    expect(within(rows).getAllByText("Test Customer A").length).toBeGreaterThan(0);
    expect(within(rows).getAllByText("Test Customer B").length).toBeGreaterThan(0);
    expect(within(rows).getByText("2")).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("import_get", { batchId: "batch-1" });
  });

  it("shows an empty state before the first import", async () => {
    mockCommands({ import_list: () => [] });

    render(<App />);

    expect(await screen.findByText("No imports yet")).toBeInTheDocument();
  });
});
