# Repository Agent Guidelines

* When you update the Turso SQL state directly (for example, deleting or
  editing rows), also refresh the local backup by running:

  ```bash
  just export-storage
  ```

  This writes the current Turso KV table to `storage.json` in the repo root
  (gitignored). Do not commit `storage.json`.
