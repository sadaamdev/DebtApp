import { invokeCommand } from "@/lib/ipc";

export interface AuthStatus {
  setupRequired: boolean;
  unlocked: boolean;
  locked: boolean;
  lockedUntil: string | null;
  displayName: string | null;
  inactiveLockMinutes: number;
}

export interface RecoveryIssued {
  status: AuthStatus;
  recoveryCode: string;
}

export const authApi = {
  status: () => invokeCommand<AuthStatus>("auth_status"),
  activity: () => invokeCommand<AuthStatus>("auth_activity"),
  setup: (password: string, displayName: string) =>
    invokeCommand<RecoveryIssued>("auth_setup", {
      password,
      displayName: displayName.trim() === "" ? null : displayName,
    }),
  unlock: (password: string) => invokeCommand<AuthStatus>("auth_unlock", { password }),
  lock: () => invokeCommand<AuthStatus>("auth_lock"),
  changePassword: (currentPassword: string, newPassword: string) =>
    invokeCommand<AuthStatus>("auth_change_password", { currentPassword, newPassword }),
  resetWithRecovery: (recoveryCode: string, newPassword: string) =>
    invokeCommand<RecoveryIssued>("auth_reset_with_recovery", { recoveryCode, newPassword }),
  changeDisplayName: (displayName: string) =>
    invokeCommand<AuthStatus>("auth_change_display_name", { displayName }),
};
