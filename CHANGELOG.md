# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Planning documentation set (Milestone 0):
  - `README.md` - project overview, requirements, setup, and documentation index
  - `REQUIREMENTS.md` - functional and non-functional requirements
  - `BUSINESS_RULES.md` - canonical definitions and financial rules
  - `ARCHITECTURE.md` - stack, process model, IPC, and decisions D1-D15
  - `DATABASE_SCHEMA.md` - tables, constraints, indexes, triggers, and invariants
  - `DATABASE_MIGRATIONS.md` - migration and compatibility policy
  - `FINANCIAL_LOGIC.md` - formulas, allocation, adjustments, reversals, and receipts
  - `SECURITY.md` - authentication, encryption, audit, and IPC hardening
  - `BACKUP_AND_RESTORE.md` - backup format, verification, and restore policy
  - `TESTING.md` - test layers, commands, mandatory scenarios, and manual checklist
  - `IMPLEMENTATION_PLAN.md` - milestones 1-11, exit criteria, and risks
  - `CHANGELOG.md` - this changelog
- Foundation application shell and tooling (Milestone 1):
  - Tauri v2, React 19, TypeScript, Vite, Tailwind CSS v4, ESLint, and Prettier scaffold
  - Rust foundation with structured logging, typed IPC error model, and app info command
  - Offline React shell with routing, providers, and error boundary
- Database layer (Milestone 2):
  - Complete SQLite schema with 15 STRICT tables, 26 indexes, and 21 triggers enforcing append-only history, payment immutability, balance consistency, and deletion guards
  - Invariant-enforcing transactional `write_session` with immediate write locking, rollback on error, and balance/status verification before commit
  - Eight integration tests covering schema invariants, transaction rollback, concurrent write serialization, and financial history guards
- Authentication (Milestone 3):
  - First-run administrator setup with Argon2id hashing, a single credential row, and a 10-character minimum password
  - DPAPI-protected 256-bit master key and AES-256-GCM encrypted application settings
  - Unlock, manual lock, 15-minute inactivity lock enforced in Rust, and exponential rate limiting after five failed attempts (1 s doubling to a 30 s cap)
  - Single-use 128-bit Crockford Base32 recovery codes, normalized input, and automatic replacement code issuance after a reset
  - Administrator display-name changes and audit entries for setup, unlock, lock, failed attempts, rate limiting, password changes, display-name changes, and recovery use
  - Typed IPC error layer, authentication gate, setup/login/recovery screens, administrator settings page, and sidebar lock control
  - Nine authentication integration tests plus rate-limit unit tests and fourteen frontend tests
- Customers and guarantors (Milestone 4):
  - Customer and guarantor CRUD with trimmed contact validation and optional digits-only phone normalization; names are not unique and phone numbers are never identity
  - Case-insensitive name/phone search plus active, archived, and all status filters
  - Duplicate-name warnings that require explicit confirmation and never merge or block distinct customers
  - Archive guards: customers only at zero outstanding balance, guarantors at any time; restore keeps all history and no hard deletes are exposed
  - Customer balance summaries computed only in Rust/SQL from debts and valid payment allocations, with active, paid, and overdue counts
  - Guarantor profiles with read-only linked debts and distinct customers through `debt_guarantors`, presented without any guarantor liability total
  - Entity-scoped audit entries for customer and guarantor create, update, archive, and restore operations
  - Customer and guarantor list, create/edit, and profile screens backed by typed Tauri commands
  - Eight customer and four guarantor integration tests plus eleven frontend tests (25 frontend tests total)

Milestone 1 (Foundation) is complete: the application shell, Rust backend foundation, and verification tooling are in place.

Milestone 2 (Database) is complete: schema, transactions, and tests are passing.

Milestone 3 (Authentication) is complete: setup, lock/unlock, rate limiting, inactivity expiry, recovery rotation, DPAPI round-trip, encrypted settings, and the authentication UI are all covered by passing tests.

Milestone 4 (Customers and guarantors) is complete: validated CRUD, duplicate-name warnings, search and status filters, archive guards, backend balance summaries, and read-only guarantor links are covered by 36 Rust tests and 25 frontend tests.

## [0.1.0] - TBD

First planned release after Milestones 1-11 are complete.
