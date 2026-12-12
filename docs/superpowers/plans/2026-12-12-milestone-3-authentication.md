# Milestone 3 — Authentication Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Complete the authentication milestone: first-run setup, unlock/lock, inactivity lock, rate limiting, recovery-code reset, DPAPI-protected master key, encrypted settings, administrator display name, and the authentication UI, all covered by tests.

**Architecture:** Rust services own credentials, hashing, session state, rate limiting, recovery, and audit. Tauri commands are thin wrappers. React renders the setup/login/recovery flows and asks the Rust backend for every session decision. The master key is generated once, protected with Windows DPAPI, and used to encrypt sensitive settings.

**Tech Stack:** Rust, SQLx/SQLite, Argon2id, AES-256-GCM, Windows DPAPI, Tauri v2, React 19, TanStack Query, Vitest + React Testing Library.

**Spec:** `README.md`, `SECURITY.md`, `ARCHITECTURE.md`, `TESTING.md`, `IMPLEMENTATION_PLAN.md` (Milestone 3), `Debt.md` §9 and §12.

## Global Constraints

- Money is integer cents; not relevant to this milestone beyond never adding a second source of truth.
- The Rust backend is the only authority for authentication and session state.
- No plaintext password, recovery code, passphrase, or master key is stored or logged.
- Password minimum is 10 characters, no forced character classes.
- Failed attempts: after 5 failures, 1 second delay doubling to a 30 second cap.
- Inactivity lock defaults to 15 minutes and is enforced in Rust.
- Recovery code is 128-bit Crockford Base32, shown once, single use, replaced after reset.
- Audit writes for security events are part of the same transaction as the state change.
- All work must keep `npm run build`, `npm test`, `cargo check`, `cargo test`, lint, and format passing.

---

### Task 1: Finish the Rust authentication service

**Files:**
- Modify: `src-tauri/src/services/auth.rs`
- Modify: `src-tauri/src/lib.rs`
- Test: `src-tauri/tests/auth.rs` (create)

**Interfaces:**
- Consumes: `Database::write_session`, `audit::insert`, `settings_store`, `crypto`.
- Produces:
  - `pub async fn lock(db: &Database, state: &SecurityState) -> AppResult<AuthStatus>`
  - `pub async fn change_display_name(db: &Database, state: &SecurityState, display_name: String) -> AppResult<AuthStatus>`
  - Existing `setup`, `unlock`, `status`, `activity`, `change_password`, `reset_with_recovery` become testable through `pub mod services`.

- [x] **Step 1: Write failing integration tests** covering setup validation and one-row credential, unlock success/failure and audit, lock, rate-limit schedule and lockout, inactivity expiry, recovery single use and new code, display-name change, encrypted settings, and (Windows) DPAPI round-trip.
- [x] **Step 2: Run `cargo test` and confirm the new tests fail to compile or fail assertions.**
- [x] **Step 3: Implement `lock`, `change_display_name`, atomic unlock/reset audit, and preserve password whitespace in validation.**
- [x] **Step 4: Expose `services` from `lib.rs` for integration tests.**
- [x] **Step 5: Run `cargo test` and confirm all tests pass.**

### Task 2: Wire authentication into Tauri

**Files:**
- Create: `src-tauri/src/commands/auth.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces commands: `auth_status`, `auth_activity`, `auth_setup`, `auth_unlock`, `auth_lock`, `auth_change_password`, `auth_reset_with_recovery`, `auth_change_display_name`.

- [x] **Step 1: Create thin command handlers over the auth service.**
- [x] **Step 2: Initialize the DPAPI-protected master key and `SecurityState` during app setup, and register the commands.**
- [x] **Step 3: Run `cargo check` and `cargo test`.**

### Task 3: Authentication frontend

**Files:**
- Create: `src/lib/ipc.ts`
- Create: `src/features/auth/api.ts`
- Create: `src/features/auth/hooks.ts`
- Create: `src/features/auth/AuthGate.tsx`
- Create: `src/features/auth/AuthLayout.tsx`
- Create: `src/features/auth/PasswordInput.tsx`
- Create: `src/features/auth/RecoveryCodePanel.tsx`
- Create: `src/features/auth/SetupPage.tsx`
- Create: `src/features/auth/LoginPage.tsx`
- Create: `src/features/auth/RecoveryPage.tsx`
- Modify: `src/app/router.tsx`
- Modify: `src/components/layout/AppLayout.tsx`

**Interfaces:**
- `AuthStatus` = `{ setupRequired, unlocked, locked, lockedUntil, displayName, inactiveLockMinutes }`.
- `RecoveryIssued` = `{ status: AuthStatus, recoveryCode: string }`.
- `invokeCommand<T>(command: string, args?: Record<string, unknown>): Promise<T>`.

- [x] **Step 1: Implement the typed IPC wrapper and auth API.**
- [x] **Step 2: Implement the auth gate and polling/activity tracking.**
- [x] **Step 3: Implement setup, login, and recovery screens with password visibility toggles, validation, rate-limit messages, and one-time recovery-code display.**
- [x] **Step 4: Add display name and lock controls to the app shell.**
- [x] **Step 5: Run `npm run build` and fix TypeScript errors.**

### Task 4: Administrator settings page

**Files:**
- Create: `src/features/settings/SettingsPage.tsx`
- Modify: `src/app/router.tsx`

- [x] **Step 1: Add display-name change and password-change forms that call the backend.**
- [x] **Step 2: Show recovery guidance and the current inactivity policy.**
- [x] **Step 3: Run `npm run build`.**

### Task 5: Frontend tests

**Files:**
- Modify: `src/app/router.test.tsx`
- Create: `src/features/auth/auth.test.tsx`
- Create: `src/features/settings/settings.test.tsx`

- [x] **Step 1: Mock the Tauri IPC boundary and test the auth gate redirects.**
- [x] **Step 2: Test setup, login, recovery-code display, and lock behavior.**
- [x] **Step 3: Test display-name and password validation paths.**
- [x] **Step 4: Run `npm test` and fix failures.**

### Task 6: Verification and documentation

**Files:**
- Modify: `README.md`
- Modify: `CHANGELOG.md`
- Modify: `IMPLEMENTATION_PLAN.md` only if a milestone-summary section is added.

- [x] **Step 1: Run `npm run lint`, `npm run format:check`, `npm run build`, `npm test`, `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo check`, and `cargo test`.**
- [x] **Step 2: Fix every failure.**
- [x] **Step 3: Update README status and CHANGELOG with the completed milestone.**
- [x] **Step 4: Record the milestone evidence and stop before Milestone 4.**

## Review Focus

- Password whitespace: a password with leading/trailing spaces must be accepted exactly as typed at setup and login, or rejected consistently. Test both setup and unlock.
- Session expiry: inactivity must lock server-side even if the UI never calls `auth_activity`. Test `status_at` with an advanced clock.
- Recovery single use: the old code must fail immediately after a reset and the new code must work once. Test the exact sequence.
- Locked-out unlock: repeated wrong passwords must not reveal whether a password is correct and must not reset the attempt counter.
- DPAPI failure: if the protected master key cannot be read, startup must fail closed instead of generating a new key.
