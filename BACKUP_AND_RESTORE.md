# Backup and Restore

Design for encrypted backups and safe restore. Traces to `Debt.md` §§10, 15, 18 and decisions D2, D3, D4 in `ARCHITECTURE.md`.

## Goals

- Recover the database on the same or a second computer.
- Never overwrite valid data with an invalid or unverified backup.
- Never copy a live SQLite database file directly (WAL safety).
- Keep recovery usable without the internet.

## File Format

Extension: `.hdbbackup`.

Container: a length-prefixed JSON header followed by AES-256-GCM ciphertext. The header is authenticated as additional authenticated data.

Header fields:

```json
{
  "format": "hdbbackup",
  "format_version": 1,
  "app_version": "0.1.0",
  "schema_version": 1,
  "created_at": "2026-12-08T10:00:00Z",
  "key_wrap": {
    "kdf": "argon2id",
    "m_cost_kib": 65536,
    "t_cost": 3,
    "p_cost": 1,
    "salt": "base64",
    "wrapped_key": "base64"
  },
  "cipher": {
    "alg": "AES-256-GCM",
    "nonce": "base64",
    "plaintext_sha256": "hex",
    "ciphertext_sha256": "hex"
  }
}
```

- The app master key is 256 bits, generated at first run, and stored DPAPI-wrapped for the current Windows user.
- Each backup uses the master key with a fresh random 96-bit GCM nonce.
- The header wraps the master key with a key derived from the recovery passphrase via Argon2id (per-backup salt, parameters recorded for future compatibility).
- The recovery passphrase is never stored. It is required to create portable backups and to restore on another computer.

## Creating a Backup

1. Acquire the app write lock so no financial transaction is in flight.
2. Run `VACUUM INTO` a temporary snapshot path. Never copy the live database or WAL files.
3. Open the snapshot and run `PRAGMA integrity_check`; reject the backup if it does not return `ok`.
4. Serialize the header, encrypt the snapshot with AES-256-GCM, and write to a temporary file.
5. Flush and atomically rename to the final `.hdbbackup` path.
6. Read the file back: verify header digest, decrypt, and confirm the plaintext digest and `integrity_check`.
7. Record the backup result (timestamp, path, size, schema version, success/failure) and audit entry.
8. On any failure, delete the temporary file, leave existing backups untouched, and report the failure.

The user enters the recovery passphrase (minimum 12 characters) when creating a portable backup. On the original machine the DPAPI-wrapped key may be used for automatic backups.

## Automatic Backups (D3)

- On first unlock each day, if the newest verified backup is older than 24 hours, create an automatic backup before the user starts entering data.
- Keep the 30 newest verified automatic backups.
- Manual backups are never deleted automatically.
- The newest verified backup is never deleted by rotation.
- Failures are surfaced to the user, logged, and audited; the app does not silently continue pretending a backup exists.

## Restore Flow

1. Select a `.hdbbackup` file.
2. Validate the header: format, format version, SHA-256 digests, schema version, KDF parameters.
3. Decrypt with the recovery passphrase (or the DPAPI-wrapped key when available on the same machine).
4. Verify the plaintext digest and run `PRAGMA integrity_check` on the decrypted copy.
5. Schema compatibility:
   - Newer schema than the app supports: reject, change nothing.
   - Older schema: after the steps below, run forward migrations on the restored copy.
6. Create a safety backup of the current database and verify it. If the safety backup fails, abort the restore.
7. Show a confirmation dialog stating: restore replaces all current records, newer records are lost, the password and recovery code revert to those stored in the backup, and old backups stay tied to their own passphrase.
8. Close database connections and replace the database atomically.
9. Reopen, run migrations when needed, verify integrity and the balance/status invariants, and report success with record counts.
10. Offer to set a new password and issue a new recovery code after restore (D2). If accepted, the restored credentials are replaced immediately and the change is audited.

If any validation fails, the current database remains untouched.

## Restore Warnings (D2)

- Restoring an older backup can revert the administrator password and recovery code.
- Records created after the backup are not recovered.
- Changing the recovery passphrase does not re-encrypt existing backups; older backups still require their original passphrase.
- The administrator is advised to keep the latest verified backup before restore.

## Key Management

- Master key: 256-bit, generated once, DPAPI-wrapped locally.
- Passphrase: minimum 12 characters, chosen by the administrator, never stored.
- Losing the password, recovery code, and passphrase makes restore impossible; the UI must warn about this during setup and backup creation.
- Changing the passphrase affects only new backups; existing backups keep their original wrapping.
- The master key is not rotated in scope; if it is ever compromised, all backups must be recreated.

## Failure Handling

| Failure | Behavior |
|---|---|
| Snapshot or integrity check fails | No backup file produced; error reported and audited |
| Encryption or write fails | Temporary file removed; existing backups untouched |
| Backup verification fails after rename | File marked failed; user prompted to retry; never counted as verified |
| Wrong passphrase | Clear error; current database untouched; attempt audited |
| Corrupt or truncated backup | Rejected before any restore action |
| Newer schema version | Rejected with upgrade guidance |
| Restore replacement fails | Safety backup retained; current database restored; error reported |
| Power loss during restore | Safety backup and atomic rename ensure either old or new database remains readable |

## Verification

- Test 17: create customers, debts, payments, adjustments, and a reversal; create a backup; restore on the same machine and on a second computer using only the recovery passphrase; every balance, status, receipt, and audit count matches.
- Additional checks: reject wrong passphrase, reject a truncated file, reject a file with a modified byte, reject a backup from a newer schema.
- A restore is not considered successful until integrity and invariant checks pass and the summary is shown.

## Operational Guidance

- Store backups on an external drive and at least one separate location.
- Create a manual backup before imports, restores, and version upgrades.
- Google Drive backup is a future optional feature and is not implemented in this scope.
- Real company data is not entered until Milestone 11 completes and a backup has been restored successfully on a second computer.
