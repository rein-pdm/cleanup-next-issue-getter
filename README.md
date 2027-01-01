# cleanup-next-issue-getter

Print the next open GitHub issue for rein project cleanup.

It replaces `scripts/next-issue.sh` from `rein-project-cleanup`.

## Usage

```sh
cleanup-next-issue-getter <owner|owner/repo>...
```

Targets accept a GitHub URL too, such as `https://github.com/owner/repo`.

Output is one JSON object:

```json
{ "issue": "https://github.com/owner/repo/issues/12", "retry": false, "none": false }
```

When no issue is left, the output is `{ "issue": "-", "retry": false, "none": true }`.

## Rules

- An issue gets one pass per day. Any recorded outcome skips it.
- An issue whose state is `started` is a stuck pass. It is picked after the new issues, once, with `retry: true`.
- An issue whose state is any other outcome is never picked.
- An issue labelled `wip` or `design`, or whose body starts with `🚧 Work in progress`, is never picked.
- Pull requests are never picked.

## Exit codes

- `0`: the JSON output was printed.
- `1`: the run failed. Nothing is printed to stdout, except when a stdout write fails: stdout can then hold partial output.
- `2`: no target was given.

## Error codes

A failed run prints one stderr line per failure with a stable code, listed in [`src/error.rs`](src/error.rs).

## Requirements

- `gh` on `PATH`, authenticated.

## State

The state folder is `$REIN_PROJECT_CLEANUP_STATE`, or `~/.config/rein/project-cleanup` when that is unset.
The day is the one in the `run` file while the run is active, otherwise today (UTC).
A run is active when the `run` file was modified in the last 6 hours. A missing `run` file means no run.
Any other error reading the `run` file, such as a permission error, a symlink loop, a directory, a FIFO or a modification time in the future, exits 1. A directory or FIFO uses `E_NOT_FILE`, a modification time in the future uses `E_RUN_FILE_FUTURE`, and bytes that are not UTF-8 text use `E_NOT_TEXT`.
A run file whose text is not a YYYY-MM-DD day exits 1 with `E_RUN_FILE_DAY`.
The state file is `<day>.json`, a JSON object that maps each issue URL to its recorded outcome.

## Build and test

```sh
cargo build --release
cargo test
```

`tests/getter.rs` runs the binary with a stub `gh` in a temp folder.
