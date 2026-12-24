## CLI Token Hygiene

- **Never run unfiltered `ps`** (`ps aux`, `ps -ef`, `ps -axo ...`, `ps -Ao ...`): always filter at the source with `pgrep -fl <pattern>`, `ps -p <pid>`, or `ps ... | rg <pattern>` so macOS system daemons and long `rustc`/`ld` flag lines don't flood context.
- **Scope broad `rg` / `grep` searches first**: when searching logs, wide OR-regexes, or unknown repos, start with `rg -l` / `rg -c`, exclude lockfiles (`-g '!Cargo.lock'`), or pass `--max-columns 250 --max-columns-preview` on JSON/HTML/minified files so one search doesn't dump 50k–300k tokens.
- **Never raw-`tail` `.jsonl` or huge `.log` files**: a single JSONL/log line can be 30k+ chars; pipe `.jsonl` through `jq -c` to select only the keys you need (e.g. `tail -n 5 file.jsonl | jq -c '{type, status}'`), and prefer `shk` or targeted `rg` over polling raw build logs.
- **Prefer plain `ls` over `ls -la`**: only add `-la` when you actually need permissions, sizes, or timestamps — otherwise `-la` wastes tokens repeating owner/group/date columns on every file.
- **Always filter `gh api` with `--jq`**: GitHub REST responses carry dozens of `*_url` fields per object; select only the fields you need with `gh api ... --jq '...'`.
