# Development

Install pinned tools with `mise install` (Rust 1.100.1 and the tool
pins in `mise.toml`), then install the repository hooks with
`mise exec -- hk install --mise`. Run both commands from the workspace
root. The `pre-commit` and `pre-push` hooks run `velnor-gen check`, which fails
when the generated CI (`.github/workflows/ci.yml`,
`.velnor/rust-metadata.json`) is stale; fix it with
`mise exec -- velnor-gen generate` (see [CI](ci.md)). If `mbx` asks for a
one-time setup, run `mise exec -- mbx setup --yes`.

Run the Cargo commands below with `mise exec --` from the workspace root.
This activates the project Cargo wrapper, which routes Cargo through `mbx`.

## Commands

| Task | Command |
| --- | --- |
| Run an app | `mise exec -- cargo run --bin showcase` (also `tablepro`, `holla`) |
| Run the jackin preview | `mise exec -- cargo run --bin jackin-preview --features demo` |
| Demo and PTY tests | `mise exec -- cargo nextest run --locked --workspace --all-features --profile functional --no-tests fail` |
| Product-shape tests | `mise exec -- cargo nextest run --locked -p jackin-console --no-default-features --features product --profile ci --no-tests fail` |
| Lint | `mise exec -- cargo clippy --locked --all-targets --all-features -- -D warnings` |
| Lint, product shape | `mise exec -- cargo clippy --locked -p jackin-console --all-targets --no-default-features --features product -- -D warnings` |
| Format check | `mise exec -- cargo fmt --all --check` |

The workspace is virtual: the root `Cargo.toml` holds no package. The default
members are the `termrock-*` library crates, `termrock`,
the four app packages (`apps/holla`, `apps/jackin`, `apps/showcase`,
`apps/tablepro`), `termrock-functional` and `functional-cross`, so these commands
cover all of them. The `functional` profile selects the `functional` target of
`termrock-functional`, `jackin-console` and `functional-cross`. To run the
journeys against freshly built candidates,
use `mise exec -- python3 scripts/run_functional.py` (see
[functional testing](functional-testing.md)).

The independent consumer fixtures under `crates/termrock/tests/consumers/` are separate
workspaces, so no workspace command covers them. Run
`mise exec -- bash scripts/check-consumers.sh` to build and run all four. The
script uses a separate Cargo invocation and target directory for each fixture.

`jackin-console` has the feature `demo`, off by default. Without it the
`fixtures` and `sim` modules, the `jackin-preview` binary and the
`functional` target of the crate are not built, so a command that does
not pass `--all-features` skips the demo tests without a failure. CI
runs the default features in `rust-test-default-root` and
`rust-test-functional-root`, and every feature in the all-features lane of
`rust-test-root` (see [CI](ci.md#the-all-features-lane)). Check that a change
did not drop a test with
`mise exec -- cargo nextest list --locked --workspace --all-features`.

Use `cargo nextest`, never `cargo test`. The commands above run through
`mise exec --`, so the project Cargo wrapper stays active. Run the functional
suite, clippy and fmt before reporting work as done; see
[functional testing](functional-testing.md) for the test system and
[CI](ci.md) for how the gates run remotely.

## Conventions

- Keep Rust comments to safety invariants, legally required notices,
  or non-obvious behaviour constraints; contracts and rationale live
  in these docs.
- Any `unsafe` operation must have its invariant understandable at
  the operation and its callers; do not claim a safety concern is
  resolved without a specific review and evidence.
- `CLAUDE.md` is a symlink to `AGENTS.md`; edit `AGENTS.md` only.
