# Release compatibility

A release requires five successful builds and a passing [compatibility workflow](../.github/workflows/compat.yml). Verify the tools before tagging. The same checks run every Monday and on demand.

## Prepare a release

1. Run **Release compatibility** on the candidate branch in GitHub Actions. Use a branch with the previous stable tag in its history.
2. Review the changes in the three `compatibility-<lane>` artifacts. Each includes a proposed `snapshot.json`. Linux also includes `npm-tools.lock` and `pypi-wheels.lock` (stored under non-manifest names so GitHub's Dependency Graph does not treat compatibility test tools as SHK dependencies). Compare the versions, checksums, test inputs, exit codes, normalized token counts and output digests with the last release. Investigate changed results with the [scenario definitions](../tests/compat/release_cases.json) and a local reproduction before accepting them.
3. Commit the reviewed files under `tests/compat/baselines/linux/`, `tests/compat/baselines/macos/` and `tests/compat/baselines/windows/`. Each release tag preserves that release's baselines. Preparation never edits these directories. Update [Supported tools and verified versions](SUPPORTED_TOOLS.md) from these reviewed snapshots, including the SHK version, tested platforms and command limitations.
4. Tag the reviewed commit. The release workflow checks all upstream versions again. If a release appeared since preparation, repeat the review. An absent baseline, missing binary, unexpected exit, failed assertion, changed output, token drift or checksum mismatch blocks publication.

The first release after v0.1.3 needs all three snapshots. v0.1.3 predates the lock format, so its binary runs against the new tools only. Later releases require the previous tag's locks too.

## What runs

The [tool registry](../tests/compat/release_tools.json) defines the stable source, distribution and version command for each dependency. The gate checks coverage against [SHK's tool registry](../integrations/tools.json). A new command also needs a fixture that exercises its success and failure behavior.

| Lane | Provisioning and checks |
|---|---|
| Linux | Released Rust components, Cargo plugins, Git, Go, CMake and CTest, Temurin 21, Maven, Gradle, Node, npm CLI and packages, Python packages, GitHub CLI, Docker CLI and plugins, Terraform, OpenTofu and kubectl. Docker uses the runner's daemon. |
| macOS | Use the `xcode-27` runner. Match Apple's latest stable Xcode build and the Swift release feed against installed licensed toolchains. Select Xcode only for child processes. If the required build is absent, use a runner with that build installed. No login or system-wide toolchain switch occurs. |
| Windows | Download the Windows Go archive and run the test, compiler and standard library cases. |

Each lane resolves stable versions once per preparation. The npm outdated fixture queries a loopback registry with fixed package versions. npm installs from a complete lock with lifecycle scripts disabled. Python installs hashed wheels. Archive downloads use published digests when available and record SHA-256 at preparation for comparison on subsequent runs. Rust uses the versioned distribution manifest and component hashes. The runner checks installed versions before invoking fixtures.

| SHK | Previous locked tools | Latest locked tools |
|---|---|---|
| Previous tag | Reproduce the reviewed results | Identify upstream changes and newly supported commands |
| Candidate | Check backward compatibility | Require all contracts and the approved snapshot |

The previous binary's behavior on new tools is diagnostic. The candidate must pass both tool generations. The [hook matrix](../tests/compat/invocations.json) also checks runner prefixes, explicit output options and passthroughs.

## Reproduce a snapshot

Run on the matching OS using the workflow's Python and uv versions. Build the candidate with `cargo build --locked --release`. For example, on a fresh Linux runner with the reviewed files available, run

```bash
uv run --python 3.13.11 --locked --script tests/compat/release_gate.py replay \
  --lane linux --shk target/release/shk
```

Replay downloads the locked inputs without looking up newer versions. To prepare locally, replace `replay` with `prepare` and supply `--previous` pointing to the previous release binary and `--previous-baselines` pointing to that tag's baseline directory. Only the v0.1.3 transition uses `--bootstrap`. Use `verify` to repeat the tag gate. Run the offline regression suite with

```bash
uv run --python 3.13.11 --locked --script tests/compat/release_gate.py test
```

## Evidence and privacy

Native and wrapped commands receive separate copies of the same inputs. Git dates, locale, time zone and compiler inputs are fixed. The Go standard library comes from the locked Go archive. GitHub and Kubernetes use the real clients against loopback fixtures. Terraform and OpenTofu use local built-in resources. The Apple tests use a dependency-free package with signing and package updates disabled.

The private evidence in ignored `target/release-checks/` includes the source responses, tool output, commands, streams, exit codes and exact `o200k_base` counts. CI discards these files with the runner. Only the allowlisted review files leave the runner. The public snapshot stores fixture and tool identifiers, portable conditions, hashes, exit codes and normalized token counts. It excludes raw command output, hostnames, user names, environment dumps and local paths.

The gate canonicalizes JSON, normalizes durations, scratch paths, loopback ports and generated infrastructure IDs, and hashes the result for comparison. Raw measurements retain the original output. GitHub Releases receives only the platform archives and their checksum file.
