# Security

Security model for an offline-first, single-administrator Windows desktop application. Core features never require the internet. Requirements trace to `Debt.md` §§3, 10, 15-18 and FR-1 to FR-3 in `REQUIREMENTS.md`.

## Scope and Goals

- Protect financial records, credentials, recovery material, and backups at rest.
- Keep authentication, session locking, recovery, and audit enforcement inside the Rust backend.
- Fail closed on invalid input, failed writes, and failed verification.
- Avoid collecting telemetry or requiring network access.

## Authentication

### First Run

- The administrator sets a password (minimum 10 characters; no forced character classes).
- The password is hashed with Argon2id using per-credential random salt and recorded parameters (algorithm, salt, m/t/p costs).
- A one-time recovery code (128-bit random, Crockford Base32, displayed grouped) is generated and shown exactly once. Only its Argon2id hash is stored.
- The dashboard is not reachable until setup completes.

### Login and Lockout

- Passwords are verified in Rust with Argon2id. The stored parameters are honored, so costs can be raised later without breaking existing credentials.
- Failed attempts are rate-limited with increasing delay (for example after 5 failures, 1 second doubling to a 30 second cap) and recorded in the audit log without logging the attempted password.
- Successful login creates an authenticated session; the session locks after 15 minutes of inactivity (default; configurable later) and requires the password to unlock.
- Logout and lock are explicit user actions; closing the app ends the session.

### Password Change

- Requires the current password.
- Rehashes with the current Argon2id profile and updates the credential row in one transaction.
- Does not invalidate the recovery code.

### Recovery (D15)

- The recovery code is single-use.
- Successful recovery requires the code, then sets a new password and issues a new recovery code (shown once). The old code is invalidated.
- Recovery and failed recovery attempts are audited.

## Credential Storage

- `admin_credentials` holds exactly one row (`id = 1`) with the password hash, recovery code hash, KDF parameters, failed-attempt state, and timestamps.
- No plaintext password, recovery code, passphrase, or master key is stored in the database, logs, receipts, or exports.

## Local Data Protection

- The SQLite database lives in the per-user application data directory, protected by Windows user-account ACLs.
- The backup master key (256-bit random, generated at first run) is stored DPAPI-wrapped for the current Windows user.
- The app does not implement its own disk encryption for the live database; it relies on OS account separation and encrypted backups for portability.

## Backups

- `.hdbbackup` files are encrypted with AES-256-GCM using the app master key and a fresh random nonce per backup.
- The master key is wrapped for portability with a recovery passphrase (minimum 12 characters) through Argon2id with per-backup salt and recorded parameters.
- A same-machine DPAPI-wrapped copy may avoid re-entering the passphrase, but the passphrase remains the portable recovery path.
- Backups are verified after writing (digest, decrypt, `PRAGMA integrity_check` on the decrypted copy).
- Details and flows: `BACKUP_AND_RESTORE.md`.

## Audit Trail

- Every login success/failure, lock/unlock, password change, recovery, backup creation, restore, import, debt, payment, adjustment, reversal, cancellation, and settings change writes an `activity_logs` row.
- A financial mutation and its audit entry commit in the same transaction; if the audit write fails, the whole operation rolls back (test 8).
- Audit rows are append-only; no update or delete triggers are configured.

## Logging Hygiene

- Logs record operation, entity identifiers, outcome, and error codes.
- Never log passwords, recovery codes, passphrases, master keys, full financial payload dumps, or full file contents.
- User-facing errors are generic where sensitive; detailed causes go to the local log without secrets.

## IPC and Command Boundary

- The frontend cannot execute SQL and has no direct database access.
- All IPC commands are typed, validated in Rust, and return the `AppResult<T>` envelope with stable error codes (`validation`, `unauthorized`, `forbidden`, `not_found`, `conflict`, `rate_limited`, `internal`).
- Tauri capabilities are minimal; plugins that expose filesystem, shell, or HTTP are not granted unless a feature explicitly requires them.
- Production builds use a strict content security policy; remote content is not loaded.
- Idempotency keys (`request_id`) prevent duplicate financial effects from retried commands.

## Dependency and Build Hygiene

- Dependencies are pinned in `package-lock.json` and `Cargo.lock`; the lockfiles are committed.
- Security-relevant crates (`argon2`, `aes-gcm`, `rand`, `sqlx`, `windows`/DPAPI bindings) are reviewed at upgrade time.
- Release builds are produced locally from a clean checkout; no unsigned remote update mechanism is introduced in scope.

## Threat Model

| Threat | Mitigation |
|---|---|
| Stolen laptop with logged-in Windows account | App session lock, password unlock, OS account protection, audit trail |
| Stolen backup file | AES-256-GCM encryption; passphrase-derived key wrap; no plaintext keys in the file |
| Forgotten password and recovery code | Recovery passphrase for backups; otherwise data is unrecoverable (documented) |
| Malicious local process | Same-user processes can access app data by OS design; out of scope beyond OS protections |
| Accidental or malicious deletion | Append-only financial tables, no delete UI, encrypted backups, restore verification |
| Corrupt or forged backup | Header digest, decrypt verification, integrity check, schema version checks, safety backup before restore |
| Credential stuffing or guessing | Argon2id, minimum length, rate limiting, audit |
| Duplicate financial submissions | Backend idempotency keys and unique request IDs |

## Explicit Non-Goals

- Multi-user accounts, roles, or permissions.
- Remote access, cloud sync, or network authentication.
- Disk encryption management or OS hardening beyond normal application practice.
- Telemetry, analytics, crash upload, or any background network call.
- Google Drive backup (future optional feature; out of current scope).

## Security Review Checklist

- [ ] No secrets in repository, logs, receipts, or exports.
- [ ] Password and recovery hashing parameters stored per credential.
- [ ] Session lock enforced server-side.
- [ ] Backups verified before being considered valid.
- [ ] Restore rejects invalid, corrupt, or newer-schema backups.
- [ ] Every financial mutation writes its audit entry in the same transaction.
- [ ] Tauri capabilities and CSP reviewed for release.
