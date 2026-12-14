import { invoke } from "@tauri-apps/api/core";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import type { AuthStatus } from "@/features/auth/api";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const invokeMock = vi.mocked(invoke);

interface CompanySettingsFixture {
  name: string;
  address: string | null;
  phone: string | null;
  logoDataUrl: string | null;
}

function company(overrides: Partial<CompanySettingsFixture> = {}): CompanySettingsFixture {
  return {
    name: "Test Company",
    address: "1 Test Road",
    phone: "555-0100",
    logoDataUrl: null,
    ...overrides,
  };
}

const PNG_MAGIC = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00]);

function unlockedStatus(overrides: Partial<AuthStatus> = {}): AuthStatus {
  return {
    setupRequired: false,
    unlocked: true,
    locked: false,
    lockedUntil: null,
    displayName: "Owner",
    inactiveLockMinutes: 15,
    ...overrides,
  };
}

describe("administrator settings", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    window.location.hash = "#/settings";
  });

  it("changes the administrator display name", async () => {
    const user = userEvent.setup();
    let status = unlockedStatus();

    invokeMock.mockImplementation(async (command, args) => {
      const payload = (args ?? {}) as Record<string, unknown>;
      if (command === "auth_status" || command === "auth_activity") {
        return status;
      }
      if (command === "company_get") {
        return company();
      }
      if (command === "auth_change_display_name") {
        status = { ...status, displayName: String(payload.displayName ?? "") };
        return status;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    expect(await screen.findByRole("heading", { name: "Settings" })).toBeInTheDocument();
    const input = screen.getByLabelText("Display name");
    expect(input).toHaveValue("Owner");

    await user.clear(input);
    await user.type(input, "Boss");
    await user.click(screen.getByRole("button", { name: "Save display name" }));

    expect(await screen.findByRole("status")).toHaveTextContent("Display name updated.");
    expect(invokeMock).toHaveBeenCalledWith("auth_change_display_name", {
      displayName: "Boss",
    });
  });

  it("rejects a short new password before calling the backend", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      if (command === "company_get") {
        return company();
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Settings" });
    await user.type(screen.getByLabelText("Current password"), "old-password");
    await user.type(screen.getByLabelText("New password"), "short");
    await user.type(screen.getByLabelText("Confirm new password"), "short");
    await user.click(screen.getByRole("button", { name: "Change password" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The new password must be at least 10 characters.",
    );
    expect(invokeMock).not.toHaveBeenCalledWith("auth_change_password", expect.anything());
  });

  it("rejects mismatched new passwords", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      if (command === "company_get") {
        return company();
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Settings" });
    await user.type(screen.getByLabelText("Current password"), "old-password");
    await user.type(screen.getByLabelText("New password"), "new-password-1");
    await user.type(screen.getByLabelText("Confirm new password"), "new-password-2");
    await user.click(screen.getByRole("button", { name: "Change password" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("The passwords do not match.");
    expect(invokeMock).not.toHaveBeenCalledWith("auth_change_password", expect.anything());
  });

  it("changes the password with the exact current password", async () => {
    const user = userEvent.setup();
    const status = unlockedStatus();

    invokeMock.mockImplementation(async (command, args) => {
      if (command === "auth_status" || command === "auth_activity") {
        return status;
      }
      if (command === "company_get") {
        return company();
      }
      if (command === "auth_change_password") {
        const payload = (args ?? {}) as Record<string, unknown>;
        if (payload.currentPassword !== "old-password") {
          throw { code: "unauthorized", message: "The current password is incorrect." };
        }
        return status;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByRole("heading", { name: "Settings" });
    await user.type(screen.getByLabelText("Current password"), "old-password");
    await user.type(screen.getByLabelText("New password"), "new-password-1");
    await user.type(screen.getByLabelText("Confirm new password"), "new-password-1");
    await user.click(screen.getByRole("button", { name: "Change password" }));

    expect(await screen.findByRole("status")).toHaveTextContent("Password changed.");
    expect(invokeMock).toHaveBeenCalledWith("auth_change_password", {
      currentPassword: "old-password",
      newPassword: "new-password-1",
    });
  });

  it("loads and saves company details", async () => {
    const user = userEvent.setup();
    let current = company();

    invokeMock.mockImplementation(async (command, args) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      if (command === "company_get") {
        return current;
      }
      if (command === "company_update") {
        const payload = (args ?? {}) as Record<string, unknown>;
        current = {
          ...current,
          name: String(payload.name ?? ""),
          address: payload.address === null ? null : String(payload.address ?? ""),
          phone: payload.phone === null ? null : String(payload.phone ?? ""),
        };
        return current;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    const nameInput = await screen.findByLabelText("Company name");
    await waitFor(() => expect(nameInput).toHaveValue("Test Company"));
    expect(screen.getByLabelText("Company address")).toHaveValue("1 Test Road");
    expect(screen.getByLabelText("Company phone")).toHaveValue("555-0100");

    await user.clear(nameInput);
    await user.type(nameInput, "  Test Company  ");
    await user.clear(screen.getByLabelText("Company address"));
    await user.type(screen.getByLabelText("Company address"), " 1 Test Road ");
    await user.clear(screen.getByLabelText("Company phone"));
    await user.type(screen.getByLabelText("Company phone"), " 555-0100 ");
    await user.click(screen.getByRole("button", { name: "Save company" }));

    expect(await screen.findByRole("status")).toHaveTextContent("Company details saved.");
    expect(invokeMock).toHaveBeenCalledWith("company_update", {
      name: "Test Company",
      address: "1 Test Road",
      phone: "555-0100",
    });
  });

  it("rejects a blank company name before calling the backend", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      if (command === "company_get") {
        return company({ name: "" });
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    const nameInput = await screen.findByLabelText("Company name");
    await user.type(nameInput, "   ");
    await user.click(screen.getByRole("button", { name: "Save company" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Company name is required.");
    expect(invokeMock).not.toHaveBeenCalledWith("company_update", expect.anything());
  });

  it("uploads and removes a company logo", async () => {
    const user = userEvent.setup();
    let current = company();

    invokeMock.mockImplementation(async (command, args) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      if (command === "company_get") {
        return current;
      }
      if (command === "company_set_logo") {
        const payload = (args ?? {}) as Record<string, unknown>;
        expect(String(payload.dataBase64 ?? "").length).toBeGreaterThan(0);
        current = { ...current, logoDataUrl: "data:image/png;base64,AAAA" };
        return current;
      }
      if (command === "company_remove_logo") {
        current = { ...current, logoDataUrl: null };
        return current;
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByLabelText("Company name");
    const file = new File([PNG_MAGIC], "logo.png", { type: "image/png" });
    await user.upload(screen.getByLabelText("Company logo file"), file);

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("company_set_logo", {
        dataBase64: expect.any(String),
      });
    });
    expect(await screen.findByAltText("Company logo")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Remove logo" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("company_remove_logo", undefined);
    });
    await waitFor(() => {
      expect(screen.queryByAltText("Company logo")).not.toBeInTheDocument();
    });
  });

  it("rejects non-image and oversized logo files", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command) => {
      if (command === "auth_status" || command === "auth_activity") {
        return unlockedStatus();
      }
      if (command === "company_get") {
        return company();
      }
      throw new Error(`unexpected command: ${command}`);
    });

    render(<App />);

    await screen.findByLabelText("Company name");
    const logoInput = screen.getByLabelText("Company logo file");
    await user.upload(logoInput, new File(["hello"], "logo.png", { type: "text/plain" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The logo must be a PNG or JPEG image.",
    );

    const oversized = new File([new Uint8Array(2_097_153)], "large.png", { type: "image/png" });
    await user.upload(logoInput, oversized);

    await waitFor(() => {
      expect(screen.getByRole("alert")).toHaveTextContent("The logo must be 2 MiB or smaller.");
    });
    expect(invokeMock).not.toHaveBeenCalledWith("company_set_logo", expect.anything());
  });
});
