# NewsPenguin RSS Bot

A WASI-based bot that monitors the NewsPenguin RSS feed and posts new articles to a Mastodon instance.

## Features

- **WASI 0.3 Component**: Built as a WebAssembly component for Rust's native `wasm32-wasip3` target, using component-model async HTTP.
- **RSS Monitoring**: Fetches and parses RSS feeds (defaulting to NewsPenguin).
- **Persistence**: Tracks the last processed article date and posted links in a centralized KV store: either Turso/libSQL (when `TURSO_DATABASE_URL` is set) or the La Chuoi runtime KV store. Each posted article is claimed under its own `link:<URL>` key (atomically on Turso) before posting, so overlapping or interrupted runs do not post duplicates, and records older than 7 days are pruned automatically to prevent re-posting recent articles without growing storage unbounded. There is no local-file fallback.
- **Mastodon Integration**: Automatically posts new articles to a configured Mastodon account with public visibility.

## Prerequisites

- [Rust](https://www.rust-lang.org/tools/install) 1.100 or newer, with the `wasm32-wasip3` target (`rustup target add wasm32-wasip3`)
- [wasmtime](https://wasmtime.dev/) with WASI 0.3.2 support (verified with 52.0.1) to run the component
- [just](https://github.com/casey/just) (optional, for running tasks)

## Configuration

The bot is configured via environment variables. Ensure these are set in your host environment before running.

| Variable | Description | Default / Example |
|----------|-------------|-------------------|
| `APP_ID` | Unique numeric ID of the task | **Required** (provided by Runtime) |
| `LACHUOI_TOKEN` | Auth token for system RPC calls | **Required** (provided by Runtime) |
| `RPC_ENDPOINT` | HTTP URI of the JSON-RPC service | **Required** (provided by Runtime) |
| `NEWSPENGUIN_MSTD_ACCESS_TOKEN` | Mastodon API access token | **Required** |
| `NEWSPENGUIN_MSTD_API_URI` | Mastodon instance URL | `https://mstd.seungjin.net` |
| `NEWSPENGUIN_RSS_URI` | RSS feed URL | `https://www.newspenguin.com/rss/allArticle.xml` |
| `NEWSPENGUIN_USER_AGENT` | Custom User-Agent header | (Optional) |
| `TURSO_DATABASE_URL` | Turso/libSQL URL; when set, overrides La Chuoi KV | `libsql://your-db.turso.io` |
| `TURSO_AUTH_TOKEN` | Turso/libSQL auth token | **Required with Turso** |
| `TURSO_KV_TABLE` | Table name for KV storage | `newspenguin_rss_bot_storage` |

## Usage

### Building

To build the WebAssembly component:

```bash
just build
```

Or using Cargo directly:

```bash
cargo build --target wasm32-wasip3
```

### Releasing

To tag and publish a release to GitHub Releases:

```bash
just release 0.0.1
```

This creates and pushes an annotated `v0.0.1` tag. The GitHub Actions
release workflow then builds `dist/newspenguin-rss-bot.wasm` (release
`wasm32-wasip3` component), precompiles it to
`dist/newspenguin-rss-bot.cwasm`, generates `checksums-v0.0.1.txt`, and
uploads all three to the release.

To stage the release artifact locally without publishing:

```bash
just package
```

To also precompile it into a Wasmtime `.cwasm` artifact locally:

```bash
just cwasm
```

The `.cwasm` file is not portable: Wasmtime precompiled artifacts are tied to
the exact Wasmtime version and host architecture/CPU features used to build
them. Regenerate it on the deployment machine after upgrading Wasmtime;
running a mismatched `.cwasm` fails with an incompatible-artifact error.
Release `.cwasm` assets are precompiled on x86_64 Linux with Wasmtime
`52.0.1`; run them with that exact Wasmtime version, or rebuild locally with
`just cwasm`.

### Running

To run the bot locally using `wasmtime` (ensure environment variables are exported):

```bash
just run
# or
just run-release
```

This command enables the necessary WASI 0.3 features (component-model async, HTTP, network, environment inheritance).

To run the precompiled release component (must match the local Wasmtime
version):

```bash
just run-cwasm
```

### Local Backup

To export the current KV table to `storage.json` (a gitignored local backup) using the WASM component:

```bash
just export-storage
```

This builds and runs the component with `--export-storage` and a preopened working directory.

### Environment Behavior

- **Production**: Default behavior. Posts to Mastodon and persists state in the configured KV store (Turso if `TURSO_DATABASE_URL` is set, otherwise La Chuoi KV). The run aborts if the KV store is not reachable, rather than posting without recording.
- **Development**: If `ENVIRONMENT=development` is set, the bot will log messages to the console but **will not** post to Mastodon.

Use `--dryrun` for local testing without a La Chuoi runtime; it skips Mastodon posting and never writes or prunes KV entries.

### Deployment

The project includes a `Containerfile` to build the `.wasm` component in a containerized environment.

## Links

- [NewsPenguin RSS Index](https://www.newspenguin.com/rssIndex.html)
- [Bot Account on Mastodon](https://mstd.seungjin.net/@newspenguin)
- [Github Mirror](https://github.com/lachuoi/newspenguin-rss-bot)

## License

This project is dual-licensed under the MIT License and the Apache License (Version 2.0).

- See [LICENSE-MIT](LICENSE-MIT) for details.
- See [LICENSE-APACHE](LICENSE-APACHE) for details.
