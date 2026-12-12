import { invoke } from "@tauri-apps/api/core";

export type AppErrorCode =
  | "validation"
  | "unauthorized"
  | "forbidden"
  | "not_found"
  | "conflict"
  | "rate_limited"
  | "internal";

export interface CommandErrorShape {
  code?: unknown;
  message?: unknown;
  details?: unknown;
}

export class IpcError extends Error {
  readonly code: AppErrorCode;
  readonly details?: Record<string, unknown>;

  constructor(code: AppErrorCode, message: string, details?: Record<string, unknown>) {
    super(message);
    this.name = "IpcError";
    this.code = code;
    this.details = details;
  }
}

const errorCodes: AppErrorCode[] = [
  "validation",
  "unauthorized",
  "forbidden",
  "not_found",
  "conflict",
  "rate_limited",
  "internal",
];

function isErrorCode(value: unknown): value is AppErrorCode {
  return typeof value === "string" && errorCodes.includes(value as AppErrorCode);
}

function normalizeError(error: unknown): IpcError {
  if (error instanceof IpcError) {
    return error;
  }

  if (typeof error === "object" && error !== null) {
    const shape = error as CommandErrorShape;
    const code = isErrorCode(shape.code) ? shape.code : "internal";
    const message =
      typeof shape.message === "string" && shape.message.trim().length > 0
        ? shape.message
        : "Something went wrong. Please try again.";
    const details =
      typeof shape.details === "object" && shape.details !== null
        ? (shape.details as Record<string, unknown>)
        : undefined;
    return new IpcError(code, message, details);
  }

  if (typeof error === "string" && error.trim().length > 0) {
    return new IpcError("internal", error);
  }

  return new IpcError("internal", "Something went wrong. Please try again.");
}

export async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw normalizeError(error);
  }
}
