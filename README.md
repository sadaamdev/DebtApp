# HALAAL Debt Manager

Offline-first Windows desktop debt management application for HALAAL General Trading Company.

Status: Milestone 9 (Dashboard and reports) implemented — build, lint, format, and automated tests passing. Real-printer sign-off for A4 and 80mm is pending; Milestone 10 (Backup and restore) is next.

## Overview

- Single-administrator debt ledger for a paper-ledger trading company.
- Runs fully offline: login, debts, payments, reports and printing never require internet.
- Imports existing CSV and Excel ledgers with explicit column mapping, full-file validation, a downloadable error report, duplicate blocking, and a single-transaction commit.
- Local SQLite database; amounts stored as integer cents (USD).
- Tauri v2 shell, React 19 + TypeScript frontend, Rust backend, SQLx database access.
- Financial history is append-only: payments are reversed (never deleted), adjustments are recorded, every financial operation produces an audit entry.

## Requirements

- Windows 10/11 x64
- Node.js 24.x and npm 11.x
- Rust stable (1.98+ verified) with MSVC build tools
- WebView2 runtime (present on supported Windows 10/11)

## Getting started

```powershell
npm install
npm run tauri dev
```

Production build:

```powershell
npm run tauri build
```

## Tests

```powershell
npm run lint                                   # ESLint
npm run format                                 # Prettier (write)
npm run format:check                           # Prettier (check)
npm test                                       # Vitest + React Testing Library
cargo test --manifest-path src-tauri/Cargo.toml # Rust unit + database tests
```

End-to-end smoke tests use WebdriverIO with tauri-driver (see TESTING.md).

## Documentation

| Document | Purpose |
| --- | --- |
| [REQUIREMENTS.md](REQUIREMENTS.md) | Functional and non-functional requirements |
| [BUSINESS_RULES.md](BUSINESS_RULES.md) | Debt, payment, adjustment, reversal and import rules |
| [ARCHITECTURE.md](ARCHITECTURE.md) | Layers, IPC, modules, data flow and decisions |
| [DATABASE_SCHEMA.md](DATABASE_SCHEMA.md) | Tables, constraints, indexes and invariants |
| [DATABASE_MIGRATIONS.md](DATABASE_MIGRATIONS.md) | Migration rules and version plan |
| [FINANCIAL_LOGIC.md](FINANCIAL_LOGIC.md) | Money representation and balance algorithms |
| [SECURITY.md](SECURITY.md) | Authentication, encryption, audit and threat model |
| [BACKUP_AND_RESTORE.md](BACKUP_AND_RESTORE.md) | Backup format, creation, verification and restore |
| [TESTING.md](TESTING.md) | Test strategy and the 17 mandatory financial tests |
| [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md) | Milestones M1-M11 with exit criteria |
| [CHANGELOG.md](CHANGELOG.md) | Release history |

## Non-negotiable rules

- Money is integer cents. Floating point is never used for money.
- The frontend never runs SQL and never computes authoritative balances.
- Every financial write runs in one transaction with its audit entry.
- Allocations may never exceed a debt's outstanding balance.
- One payment produces at most one receipt.
- No real company data is entered until Milestone 11 is complete and a backup has been restored successfully.
