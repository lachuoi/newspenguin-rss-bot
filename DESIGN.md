# Design Document: NewsPenguin RSS Bot

This document outlines the architecture, data flow, and persistence strategy of the NewsPenguin RSS Bot.

## Overview

The NewsPenguin RSS Bot is a lightweight WebAssembly (WASI) component designed to monitor the NewsPenguin RSS feed and post new articles to Mastodon. It is optimized for the La Chuoi distributed runtime.

## Architecture

### WASI Component Model
The bot is built as a **WASI Preview 2** component. This ensures:
- **Portability**: Runs on any WASI-compliant runtime (Wasmtime, La Chuoi).
- **Security**: Strict capability-based security (network and environment access must be explicitly granted).
- **Efficiency**: Low cold-start latency and minimal resource footprint.

### Core Modules
- `main.rs`: Orchestrates the RSS fetching, parsing, and posting logic.
- `db.rs`: Handles persistence via La Chuoi JSON-RPC or local fallback.
- `wasi_http.rs`: Provides a low-level wrapper around WASI 0.2 HTTP types.

## Persistence Model

### La Chuoi KV Store
The bot uses a persistent Key-Value store provided by the La Chuoi runtime for state management.

#### Storage Schema
The bot stores a flat key/value mapping in the La Chuoi KV store, scoped per
task (`task_id`). Each posted article gets its own unique key, so no reliance
on duplicate-key semantics is required.

#### 1. Last Processed Timestamp
- **Key**: `newspenguin-rss.last_build_date`
- **Value**: The UTC timestamp of the last successful run.
- **Purpose**: To filter out articles that are older than the last execution.

#### 2. Duplicate Detection (Per-Link Keys)
The bot tracks post history using one key per posted link.
- **Key**: `link:<URL>` (e.g., `link:https://...`)
- **Value**: The UTC timestamp (RFC 3339) at which the link was posted.
- **Logic**: When an article is processed, the bot looks up `link:<URL>`. If a
  record exists, the article is skipped as a duplicate. Otherwise it is posted
  and `link:<URL>` is written with the current timestamp.

#### 3. Duplicate Record Retention
Posted links are retained for **7 days**. After every successful (non-dry-run)
execution, the bot scans the KV store and deletes any `link:` entry whose
stored timestamp is older than `now - 7 days`. This bounds storage growth;
once a record is pruned, that URL is no longer treated as a duplicate.

Note that cleanup runs only at the end of a successful run, so a record's
effective lifetime is "7 days plus however long until the next successful
run." In dry-run mode, no post records are written and no cleanup occurs.

### Local Fallback
When running outside of a La Chuoi environment (e.g., local development), the bot falls back to `storage.json`: a flat JSON object mapping each key to a single string value, using the same `link:<URL>` keys described above.

## Data Flow

1.  **Fetch**: Fetch the RSS feed using `wasi-http`.
2.  **Filter**:
    -   Discard articles older than 24 hours.
    -   Discard articles older than the `last_build_date`.
3.  **Check Duplicates**: Look up `link:<URL>` in the KV store for the article link.
4.  **Post**: If new, post the article to Mastodon using its REST API.
5.  **Persist**: 
    -   Write `link:<URL>` with the current UTC timestamp.
    -   Update `last_build_date` to the current time.
    -   Prune `link:` records older than 7 days.

## Configuration

Configuration is managed via environment variables provided by the host environment or a `.env` file:
- `RPC_ENDPOINT`: Gateway to the La Chuoi control plane.
- `NEWSPENGUIN_MSTD_ACCESS_TOKEN`: Mastodon API authentication.
- `ENVIRONMENT`: Controls behavior (e.g., `development` disables actual posting).

## Security Considerations

- **Secrets**: Mastodon tokens and La Chuoi tokens are never logged.
- **Isolation**: The WASM sandbox prevents the bot from accessing the host's filesystem or internal network beyond what is explicitly allowed.
