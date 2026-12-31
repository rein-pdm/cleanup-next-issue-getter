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
- `1`: a target is bad, or `gh` failed. Nothing is printed to stdout.
- `2`: no target was given.

## Error codes

A failed run prints one stderr line that holds a stable code in parentheses.

| Code | Meaning |
| --- | --- |
| `E_BAD_TARGET` | A target is not an owner, `owner/repo` or GitHub URL. |
| `E_NO_HOME` | `HOME` is needed for the state folder, but is unset or empty. |
| `E_IO` | A file or folder could not be used. |
| `E_CLOCK` | The system clock is before 1970. |
| `E_STATE_NOT_OBJECT` | The state file is not one JSON object. |
| `E_GH` | `gh` could not start, or it failed. |
| `E_GH_PARSE` | The `gh` output is not valid JSON. |

## Requirements

- `gh` on `PATH`, authenticated.

## State

The state folder is `$REIN_PROJECT_CLEANUP_STATE`, or `~/.config/rein/project-cleanup` when that is unset.
The day is the one in the `run` file while the run is active, otherwise today (UTC).
The state file is `<day>.json`, a JSON object that maps each issue URL to its recorded outcome.

## Build and test

```sh
cargo build --release
cargo test
```

`tests/getter.rs` runs the binary with a stub `gh` in a temp folder.
