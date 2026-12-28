# Design Document: NewsPenguin RSS Bot

This document outlines the architecture, data flow, and persistence strategy of the NewsPenguin RSS Bot.

## Overview

The NewsPenguin RSS Bot is a lightweight WebAssembly (WASI 0.3) component designed to monitor the NewsPenguin RSS feed and post new articles to Mastodon. It is optimized for the La Chuoi distributed runtime.

## Architecture

### WASI Component Model
The bot is built as a **WASI 0.3 (Preview 3)** component targeting `wasm32-wasip3`. This ensures:
- **Portability**: Runs on any WASI 0.3-compliant runtime (Wasmtime, La Chuoi).
- **Security**: Strict capability-based security (network and environment access must be explicitly granted).
- **Efficiency**: Low cold-start latency, minimal resource footprint, and native component-model async HTTP.

### Core Modules
- `main.rs`: Orchestrates the RSS fetching, parsing, and posting logic.
- `db.rs`: Handles persistence via Turso/libSQL HTTP pipeline or La Chuoi JSON-RPC.
- `wasi_http.rs`: Provides an async wrapper around WASI 0.3 HTTP types.

## Persistence Model

### Backends
During normal runs the bot does not read or write local files. It uses one of
two centralized Key-Value backends, selected at runtime:

- **Turso/libSQL** (preferred when `TURSO_DATABASE_URL` is set): the bot calls
  the Turso HTTP pipeline endpoint (`/v2/pipeline`) directly. This works from
  any machine with network access, inside or outside of La Chuoi.
- **La Chuoi KV Store** (default when `TURSO_DATABASE_URL` is unset): provided
  by the La Chuoi runtime through its JSON-RPC endpoint.

Both backends expose the same flat key/value schema described below.

#### Storage Schema
The bot stores a flat key/value mapping. In the La Chuoi backend entries are
scoped per task (`task_id`); in the Turso backend they live in the table named
by `TURSO_KV_TABLE`. Each posted article gets its own unique key, so no
reliance on duplicate-key semantics is required.

#### 1. Last Processed Timestamp
- **Key**: `newspenguin-rss.last_build_date`
- **Value**: The UTC timestamp of the last successful run.
- **Purpose**: To filter out articles that are older than the last execution.

#### 2. Duplicate Detection (Per-Link Keys)
The bot tracks post history using one key per posted link.
- **Key**: `link:<URL>` (e.g., `link:https://...`)
- **Value**: The UTC timestamp (RFC 3339) at which the link was claimed.
- **Logic**: Each link is claimed *before* posting. On Turso the claim is a
  single `INSERT ... ON CONFLICT(key) DO NOTHING`; if the statement writes no
  row, the link was already claimed or posted and the article is skipped, so
  overlapping runs cannot both post the same article. (The La Chuoi KV store
  has no compare-and-set, so it falls back to check-then-set.) If the post
  call fails, the claim is released so the next run can retry; if the process
  crashes between claim and post, the article is skipped rather than
  duplicated.

#### 3. Duplicate Record Retention
Posted links are retained for **7 days**. After every successful (non-dry-run)
execution, the bot scans the KV store and deletes any `link:` entry whose
stored timestamp is older than `now - 7 days`. This bounds storage growth;
once a record is pruned, that URL is no longer treated as a duplicate.

Note that cleanup runs only at the end of a successful run, so a record's
effective lifetime is "7 days plus however long until the next successful
run." In dry-run mode, no post records are written and no cleanup occurs.
Because an item may only be posted within 24 hours of its publish time, 7
days is comfortably longer than the window in which a repost is possible.

#### Local Backup Export
`just export-storage` runs the WASM component with `--export-storage` (and a
preopened working directory via `wasmtime --dir=.`) to dump the current KV
table as a sorted JSON object to `storage.json` in the repository root. This
file is a gitignored local backup only; the bot never reads it as state.

## Data Flow

1.  **Fetch**: Fetch the RSS feed using `wasi-http`.
2.  **Filter**:
    -   Discard articles older than 24 hours.
    -   Discard articles with a future-dated publish time (beyond a 1-hour
        clock-skew allowance), so an anomalous date cannot bypass the 24-hour
        window and cause periodic reposts.
    -   Discard articles older than the `last_build_date`.
3.  **Claim**: Atomically claim `link:<URL>` in the KV store for the article
    link; skip the article if the claim is refused.
4.  **Post**: Post the article to Mastodon using its REST API. If this fails,
    release the claim so the next run can retry.
5.  **Persist**:
    -   `link:<URL>` was written with the claim timestamp before posting.
    -   Update `last_build_date` to the current time.
    -   Prune `link:` records older than 7 days.

## Configuration

Configuration is managed via environment variables provided by the host environment or a `.env` file:
- `APP_ID`: Task ID, supplied by the La Chuoi runtime (required).
- `LACHUOI_TOKEN`: Ephemeral task token from the runtime (required).
- `RPC_ENDPOINT`: Gateway to the La Chuoi control plane (required).
- `TURSO_DATABASE_URL`: Turso/libSQL database URL (optional; selects Turso backend).
- `TURSO_AUTH_TOKEN`: Turso/libSQL auth token (required when using Turso).
- `TURSO_KV_TABLE`: Table name for Turso KV storage (default `newspenguin_rss_bot_storage`).
- `NEWSPENGUIN_MSTD_ACCESS_TOKEN`: Mastodon API authentication.
- `ENVIRONMENT`: Controls behavior (e.g., `development` disables actual posting).

## Security Considerations

- **Secrets**: Mastodon tokens and La Chuoi tokens are never logged.
- **Isolation**: Normal runs use no filesystem access; state goes through the authenticated KV. The explicit `--export-storage` backup mode writes only to the preopened directory.
