#!/usr/bin/env bash
#
# ci-local.sh — run the CI jobs a diff can plausibly break, and skip the rest.
#
# CI (.github/workflows/ci.yml) runs seven jobs in parallel on every push; that
# is the source of truth. This script's job is narrower: catch, fast, the
# failures that are *predictable from the diff*.
#
# One job is CI-only by default: `wasm-build` (`trunk build --release`, thin
# LTO at one codegen unit). CI runs it in parallel with everything else in ~2
# minutes; run here, it adds its full cost to a sequential plan and rarely fails
# in a way the diff didn't predict. Push to the draft PR to run it; `--all` runs
# it here. `wasm-test` runs locally like any other job: web's tests are one
# integration-test binary, so it is one wasm-bindgen run and one
# headless-Firefox session, ~15-35s here.
#
# The script builds into its own target directory (target/ci-local). Its
# RUSTFLAGS differ from the dev loop's (`cargo test`, `trunk serve`), and cargo
# rebuilds the whole dependency tree when RUSTFLAGS change — sharing `target/`
# would make each side invalidate the other's cache on every switch.
#
# Each job below is invoked exactly as the workflow invokes it, with the same
# strict flags, so a job that runs here means what it means there. Three
# caveats, reported at the end of a run rather than left implicit:
#
#   * `trunk` and `wasm-pack` are pinned in CI (trunk@0.21.14, wasm-pack@0.15.0)
#     but taken from $PATH here, so a local `wasm-test` pass (and, under
#     --all, a `wasm-build` pass) is only as good as your installed versions.
#   * A job that cannot run the way CI runs it is marked degraded: a missing
#     `trunk` drops `wasm-build` to a debug cargo build, a missing `wasm-pack`
#     or `firefox` skips `wasm-test` without running anything, and a
#     geckodriver that fails to start leaves `wasm-test`'s tests compiled but
#     not run.
#   * `pipeline` is not a CI job. It is the card-data-pipeline crate's share of
#     `test`, offered on its own for changes to the snapshot or to the generated
#     files alone.
#
# The scoping rule is written against the reverse-dependency closure, not the
# touched paths. `web` sits downstream of `protocol` and every engine crate:
#
#     card-dsl -> { game-core, cards, card-data-pipeline }
#                 game-core -> { cards, protocol }
#                              cards -> scenarios
#        web <- game-core, protocol, cards, scenarios
#     server <- game-core, protocol, cards, scenarios
#
# so a `game-core` change can redden a wasm job even though it touched no file
# under `crates/web/`. Gating the wasm jobs on "did the diff touch crates/web?"
# would skip them on exactly the changes most likely to break them. So a diff
# to `web`, `protocol`, or an engine crate selects all three wasm jobs;
# `wasm-test` and `wasm-clippy` run, `wasm-build` is set aside for CI, and the
# plan names it so the skip is visible.
#
# Scoping is at job granularity only. Narrowing `cargo test --all` to
# `-p <crate>` is deliberately not done: a `game-core` change breaking `cards`'
# tests is the single most likely cross-crate breakage here, and per-crate
# tests are what would miss it.
#
# Usage:
#   scripts/ci-local.sh              # run the jobs this diff implicates
#   scripts/ci-local.sh --list       # print the plan, run nothing
#   scripts/ci-local.sh --all        # full seven-job gauntlet, CI-only jobs included
#   scripts/ci-local.sh --base <ref> # diff against <ref> instead of origin/main
#   scripts/ci-local.sh --only doc,test  # run exactly these jobs, ignoring the diff
#   scripts/ci-local.sh --fail-fast  # stop at the first failing job
#   scripts/ci-local.sh --wait       # wait for this checkout's latest run
#
# Only one run does its jobs at a time, across all worktrees. A second run
# prints `waiting for another ci-local.sh run to finish` and blocks until the
# first exits, and that wait counts against any timeout its caller set.
#
# Each job's full output goes to target/ci-local/logs/<job>.log. On a terminal
# it is streamed as well; when stdout is not a terminal (piped, or run by an
# agent) only the `==> job` / `ok` / `FAILED` lines are printed, followed for a
# failing job by its errors excerpted from the log. Either way the last line is
# the verdict (`passed. ...` or `failed: ...`), so a run never needs repeating
# just to read how it ended.
#
# `--wait` is for a caller whose run was moved to the background: Claude Code
# does that to a subagent's command after 180 s. It starts nothing. It blocks
# until this checkout's latest run ends, then prints that run's output and exits
# with its status. It gives up after 170 s, so that it isn't moved itself, and
# exits 75: the run is still going, so call `--wait` again.
#
set -uo pipefail

# `cd "$(git rev-parse ...)"` is not a guard: outside a repo the substitution is
# empty and `cd ""` succeeds. Check the ref parse itself.
ROOT=$(git rev-parse --show-toplevel 2>/dev/null) || {
  echo "not inside a git repository" >&2
  exit 2
}
cd "$ROOT" || exit 2

# CI sets these workflow-wide, so every job below sees them — except colour,
# which changes nothing a job checks and only gets in the way off a terminal:
# escape codes in a piped log are what made `grep '^error'` miss real errors.
if [ -t 1 ]; then
  export CARGO_TERM_COLOR=always
  STREAM=1
else
  export CARGO_TERM_COLOR=never
  STREAM=0
fi
export RUSTFLAGS="-D warnings"
# Set in every CI job by actions-rust-lang/setup-rust-toolchain. The exported
# RUSTFLAGS above replaces .cargo/config.toml's wasm-only `-C debuginfo=0`, so
# this is what keeps the test wasm free of debug info here.
export CARGO_PROFILE_DEV_DEBUG=0
# Absolute, because wasm-build runs trunk from crates/web.
export CARGO_TARGET_DIR="$ROOT/target/ci-local"

# The seven CI jobs, in the order the workflow lists them. Single source of
# truth: the --all plan and the end-of-run "not run locally" summary both read
# this, so adding an eighth job means touching this list and `run_job` only
# (and CI_ONLY_JOBS, if it should not run by default).
ALL_JOBS=(fmt clippy test doc wasm-build wasm-test wasm-clippy)

# Run only under --all or --only; otherwise left to CI (see the header).
CI_ONLY_JOBS=(wasm-build)

BASE=""
LIST_ONLY=0
FORCE_ALL=0
FAIL_FAST=0
ONLY=""
WAIT=0

while [ $# -gt 0 ]; do
  case "$1" in
    --all)   FORCE_ALL=1; shift ;;
    --list)  LIST_ONLY=1; shift ;;
    --base)  BASE="${2:?--base needs a ref}"; shift 2 ;;
    --only)  ONLY="${2:?--only needs a comma-separated job list}"; shift 2 ;;
    --fail-fast) FAIL_FAST=1; shift ;;
    --wait)  WAIT=1; shift ;;
    -h|--help)
      sed -n '2,/^set -/p' "$0" | sed 's/^#\{0,1\} \{0,1\}//;$d'
      exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

if [ -n "$ONLY" ] && [ "$FORCE_ALL" -eq 1 ]; then
  echo "--only and --all are mutually exclusive" >&2
  exit 2
fi

# ------------------------------------------------------------------ run record

# What `--wait` reads about this checkout's latest run: `pid`; `status`, that pid
# and the exit status it reached; and `output`, everything it printed (kept only
# off a terminal).
RUN_DIR="$CARGO_TARGET_DIR/run"

# The exit status run $1 recorded, or nothing if it has recorded none.
recorded_status() { awk -v pid="$1" '$1 == pid { print $2 }' "$RUN_DIR/status" 2>/dev/null; }

if [ "$WAIT" -eq 1 ]; then
  deadline=$(( SECONDS + 170 ))
  while :; do
    # Read afresh each time: a newer run in this checkout takes the record over.
    pid=$(cat "$RUN_DIR/pid" 2>/dev/null) || {
      echo "no ci-local.sh run to wait for in $ROOT" >&2
      exit 2
    }
    alive=1
    kill -0 "$pid" 2>/dev/null || alive=0
    status=$(recorded_status "$pid")
    if [ -n "$status" ]; then
      cat "$RUN_DIR/output" 2>/dev/null
      exit "$status"
    fi
    if [ "$alive" -eq 0 ] && [ "$(cat "$RUN_DIR/pid")" = "$pid" ]; then
      cat "$RUN_DIR/output" 2>/dev/null
      echo "the run (pid $pid) ended without a verdict: it was killed. Run it again." >&2
      exit 2
    fi
    if [ "$SECONDS" -ge "$deadline" ]; then
      echo "still running: $(tail -n 1 "$RUN_DIR/output" 2>/dev/null)"
      echo "call scripts/ci-local.sh --wait again"
      exit 75
    fi
    sleep 1
  done
fi

# Every deliberate exit of a run goes through `finish`. A run that ends any other
# way was killed, and records no status: the EXIT trap's own `$?` would be that
# of the last command to complete, which can be 0.
VERDICT=""
finish() { VERDICT=$1; exit "$1"; }

record_status() {
  # Closing our end lets tee drain, so `output` is whole before `status` exists.
  if [ -n "$TEE_PID" ]; then
    exec >&- 2>&-
    wait "$TEE_PID"
  fi
  if [ -n "$VERDICT" ] && [ "$(cat "$RUN_DIR/pid")" = "$$" ]; then
    echo "$$ $VERDICT" >"$RUN_DIR/status"
  fi
}

if [ "$LIST_ONLY" -eq 0 ]; then
  mkdir -p "$RUN_DIR"
  rm -f "$RUN_DIR/output"
  echo $$ >"$RUN_DIR/pid.new" && mv "$RUN_DIR/pid.new" "$RUN_DIR/pid"
  TEE_PID=""
  if [ "$STREAM" -eq 0 ]; then
    exec > >(tee -p "$RUN_DIR/output") 2>&1
    TEE_PID=$!
  fi
  trap record_status EXIT
fi

# ---------------------------------------------------------------- changed files

# Prefer origin/main when it exists — a stale local main would under-report the
# diff, and under-reporting is the failure mode that lets a breakage through.
if [ -z "$BASE" ]; then
  if git rev-parse --verify --quiet origin/main >/dev/null; then
    BASE=origin/main
  else
    BASE=main
  fi
fi

MERGE_BASE=$(git merge-base "$BASE" HEAD 2>/dev/null) || {
  echo "cannot find a merge base with '$BASE'" >&2
  finish 2
}

# Committed-since-base, staged, unstaged, and untracked — everything that would
# land in the push but is not in $BASE.
CHANGED=$(
  {
    git diff --name-only "$MERGE_BASE"
    git ls-files --others --exclude-standard
  } | sort -u
)

if [ -z "$CHANGED" ] && [ "$FORCE_ALL" -eq 0 ] && [ -z "$ONLY" ]; then
  echo "no changes against $BASE ($MERGE_BASE) — nothing to check"
  finish 0
fi

diff_touches() { grep -qE "$1" <<<"$CHANGED"; }

# ----------------------------------------------------------------- job selection

declare -a PLAN=()
declare -a DEFERRED=()
declare -A WHY=()
select_job() { PLAN+=("$1"); WHY["$1"]="$2"; }
planned() { [[ " ${PLAN[*]} " == *" $1 "* ]]; }

# A change to the CI definition, the cargo config, or the toolchain invalidates
# the mapping's assumptions wholesale — there is nothing to reason about, so
# run everything.
if [ "$FORCE_ALL" -eq 0 ] && [ -z "$ONLY" ] &&
   diff_touches '^\.github/workflows/|^\.cargo/|(^|/)rust-toolchain\.toml$'; then
  echo "CI config, cargo config, or toolchain changed — running the full gauntlet."
  FORCE_ALL=1
fi

if [ -n "$ONLY" ]; then
  # Re-running the one job that failed is the common case; the diff mapping is
  # bypassed entirely, CI-only jobs included when named.
  IFS=, read -ra ONLY_JOBS <<<"$ONLY"
  for j in "${ONLY_JOBS[@]}"; do
    if [[ " ${ALL_JOBS[*]} pipeline " != *" $j "* ]]; then
      echo "unknown job: $j (jobs: ${ALL_JOBS[*]} pipeline)" >&2
      finish 2
    fi
    select_job "$j" "--only"
  done
elif [ "$FORCE_ALL" -eq 1 ]; then
  for j in "${ALL_JOBS[@]}"; do select_job "$j" "--all"; done
else
  # fmt is ~1s. Gating it would cost more thought than running it.
  select_job fmt "always"

  if diff_touches '\.rs$|(^|/)Cargo\.(toml|lock)$'; then
    select_job clippy "rust sources or manifests changed"
    select_job test   "rust sources or manifests changed"
    # `doc` is deliberately NOT gated on "were doc comments added?". Intra-doc
    # links break most often when a public item is renamed, moved, or deleted —
    # the link dangles in a file the diff never touched, so there is no added
    # doc line anywhere to key off. A gate that cannot see its own failure class
    # is worse than no gate: it turns a caught break into a silent skip.
    select_job doc "rust sources or manifests changed"
  fi

  # web + protocol are what the wasm bundle is built from directly; the engine
  # crates are upstream of web, so they can break it just as well (a prompt's
  # shape changing what the board renders, say). Either way all three are
  # selected; only the plan's reason text differs.
  wasm_why=""
  if diff_touches '^crates/(web|protocol)/'; then
    wasm_why="crates/web or crates/protocol changed"
  elif diff_touches '^crates/(game-core|cards|card-dsl|scenarios)/'; then
    wasm_why="engine crates changed (upstream of web)"
  fi
  if [ -n "$wasm_why" ]; then
    select_job wasm-build  "$wasm_why"
    select_job wasm-test   "$wasm_why"
    select_job wasm-clippy "$wasm_why"
  fi

  # The pipeline crate's tests are what catch a mis-vendored snapshot bump, and a
  # bump whose corpus was not regenerated. They also catch a hand edit to a
  # generated file, and one to `ingestion-notes.txt` alone doesn't select `test`.
  # They already run under `test`; only add them when nothing else pulled it in.
  # The docs-and-markdown case is left out: a change under `docs/` cannot alter a
  # vendored pack file or a generated one, so there is nothing for them to catch
  # there.
  if ! planned test; then
    if diff_touches '^data/'; then
      select_job pipeline "data/ changed"
    elif diff_touches '^crates/cards/src/generated/'; then
      select_job pipeline "generated files changed"
    fi
  fi

  # Whatever the mapping implicated among CI_ONLY_JOBS is set aside for CI.
  declare -a KEPT=()
  for j in "${PLAN[@]}"; do
    if [[ " ${CI_ONLY_JOBS[*]} " == *" $j "* ]]; then
      DEFERRED+=("$j")
    else
      KEPT+=("$j")
    fi
  done
  PLAN=("${KEPT[@]}")
fi

echo "base:    $BASE ($(git rev-parse --short "$MERGE_BASE"))"
echo "changed: $(grep -c . <<<"$CHANGED") file(s)"
echo "plan:"
for j in "${PLAN[@]}"; do printf '  %-12s %s\n' "$j" "${WHY[$j]}"; done
for j in "${DEFERRED[@]}"; do
  printf '  %-12s %s\n' "$j" "CI only: ${WHY[$j]} (push to the PR, or pass --all)"
done
echo

if [ "$LIST_ONLY" -eq 1 ]; then
  finish 0
fi

# ------------------------------------------------------------------------- jobs

# Jobs that ran, but not the way CI runs them. Reported at the end so a
# degraded run is never mistaken for a clean one.
declare -a DEGRADED=()

run_job() {
  case "$1" in
    fmt)         cargo fmt --all -- --check ;;
    clippy)      cargo clippy --locked --all-targets --all-features -- -D warnings ;;
    test)        cargo test --locked --all --all-features ;;
    doc)         RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --all-features ;;
    pipeline)    cargo test --locked -p card-data-pipeline ;;
    wasm-clippy) cargo clippy --locked -p web --all-targets --target wasm32-unknown-unknown --all-features -- -D warnings ;;
    wasm-test)
      # A machine without the browser toolchain cannot run the tests at all.
      # That says nothing about the code either, so it is recorded as degraded,
      # like wasm-build without trunk, and never reported as a clean pass.
      local tool missing=""
      for tool in wasm-pack firefox; do
        command -v "$tool" >/dev/null || missing+="${missing:+, }$tool"
      done
      if [ -n "$missing" ]; then
        echo "!! $missing not installed — the browser tests were not run." >&2
        DEGRADED+=("wasm-test ($missing not installed: tests not run)")
        return 0
      fi
      # The snap geckodriver can fail to start ("driver failed to bind port
      # during startup"). wasm-pack has compiled every test by then, so that
      # says nothing about the code: it is recorded as degraded, compiled but
      # not run, rather than as a test failure.
      local output status
      output=$(mktemp)
      # The runner kills the browser when the whole suite outlasts its timeout,
      # 20 s by default, which the suite can take. ci.yml sets the same value.
      WASM_BINDGEN_TEST_TIMEOUT="${WASM_BINDGEN_TEST_TIMEOUT:-80}" \
        wasm-pack test --headless --firefox crates/web --locked 2>&1 | tee "$output"
      status=${PIPESTATUS[0]}
      if [ "$status" -ne 0 ] && grep -q 'driver failed to bind port during startup' "$output"; then
        echo "!! geckodriver failed to start — the tests compiled but did not run." >&2
        DEGRADED+=("wasm-test (geckodriver failed to start: tests compiled, not run)")
        status=0
      fi
      rm -f "$output"
      return "$status" ;;
    wasm-build)
      # CI runs `trunk build --release` — the release profile and the asset
      # pipeline both fail in ways a debug cargo build does not. The fallback
      # is a strictly weaker check, so it is recorded as degraded rather than
      # allowed to report a clean pass. CI's retry on a tool-download failure
      # is not reproduced: here a failed download is just rerun by hand.
      if command -v trunk >/dev/null; then
        (cd crates/web && trunk build --release --locked)
      else
        echo "!! trunk not installed — falling back to a debug cargo build." >&2
        echo "!! This is weaker than CI's \`trunk build --release\`." >&2
        DEGRADED+=("wasm-build (no trunk: debug cargo build, not trunk --release)")
        cargo build --locked -p web --target wasm32-unknown-unknown
      fi ;;
    *) echo "no such job: $1" >&2; return 2 ;;
  esac
}

# One run at a time per user, across every worktree. Concurrent runs stack
# their peaks (one rustc per core each, plus a wasm-bindgen test runner) on top
# of the editor's rust-analyzers, which is enough to exhaust RAM and swap. The
# lock is not per-checkout, since each worktree has its own target directory.
# `--list` above never takes it. Failing to take it costs the serialisation,
# not the run, so each failure is reported and the jobs go ahead.
LOCK="${XDG_RUNTIME_DIR:-/tmp}/eldritch-ci-local-$(id -u).lock"
if ! command -v flock >/dev/null; then
  echo "!! flock not installed — runs are not serialised across worktrees." >&2
elif ! exec 9>"$LOCK"; then
  echo "!! cannot open $LOCK — runs are not serialised across worktrees." >&2
elif ! flock -n 9; then
  echo "waiting for another ci-local.sh run to finish (lock: $LOCK)..."
  queued=$(date +%s)
  if flock 9; then
    echo "lock acquired after $(( $(date +%s) - queued ))s."
  else
    echo "!! flock on $LOCK failed — runs are not serialised across worktrees." >&2
  fi
fi

LOG_DIR="$CARGO_TARGET_DIR/logs"
mkdir -p "$LOG_DIR"

# The parts of a failing job's log worth reading: compiler and lint
# diagnostics, test failure sections, panics with their messages, and rustfmt
# diffs. Falls back to the log's tail when none of those patterns match. A browser
# test's panic carries a stack of wasm and JS frames, each naming the test
# server's address; they are dropped, since they bury the message. A blank line
# ends a block, and in a browser test's log it may be indented; in a rustfmt diff
# a line of one space is blank context, so there only an empty line ends it.
excerpt() {
  local out
  out=$(awk '
    /^(error|warning)(\[|:)/                 { blk = 1 }
    /^---- .* stdout ----$/ || /^failures:$/ { blk = 1 }
    /^Diff in /                              { blk = 2 }
    /panicked at/                            { blk = 1 }
    blk                                      { print }
    blk == 1 && /^[[:space:]]*$/             { blk = 0 }
    blk == 2 && /^$/                         { blk = 0 }
  ' "$1" | grep -v '@http://127\.0\.0\.1:' | head -n 150)
  # rustfmt colours its diff regardless of CARGO_TERM_COLOR; strip the escapes.
  out=$(sed 's/\x1b\[[0-9;]*m//g; s/\x1b(B//g' <<<"$out")
  if [ -n "$out" ]; then printf '%s\n' "$out"; else tail -n 40 "$1"; fi
}

declare -a FAILED=()
for j in "${PLAN[@]}"; do
  echo "==> $j"
  log="$LOG_DIR/$j.log"
  start=$(date +%s)
  # run_job stays in this shell (no pipe) so wasm-build and wasm-test can
  # record DEGRADED. `9>&-` keeps the lock's descriptor out of the jobs' child
  # processes, so a straggler such as geckodriver can't hold it past our exit.
  if [ "$STREAM" -eq 1 ]; then
    run_job "$j" 9>&- > >(tee "$log") 2>&1
    status=$?
    wait $!
  else
    run_job "$j" 9>&- >"$log" 2>&1
    status=$?
  fi
  if [ "$status" -eq 0 ]; then
    echo "    ok ($(( $(date +%s) - start ))s)"
  else
    echo "    FAILED ($(( $(date +%s) - start ))s) — full log: $log"
    [ "$STREAM" -eq 0 ] && excerpt "$log" | sed 's/^/    | /'
    FAILED+=("$j")
    [ "$FAIL_FAST" -eq 1 ] && break
  fi
done

echo
if [ ${#FAILED[@]} -gt 0 ]; then
  echo "failed: ${FAILED[*]} (rerun just these: scripts/ci-local.sh --only $(IFS=,; echo "${FAILED[*]}"))"
  finish 1
fi

SKIPPED=""
for j in "${ALL_JOBS[@]}"; do
  planned "$j" || SKIPPED+=" $j"
done

if [ ${#DEGRADED[@]} -gt 0 ]; then
  printf 'ran degraded: %s\n' "${DEGRADED[@]}"
fi
if [ -n "$ONLY" ]; then
  echo "passed: ${PLAN[*]}"
elif [ -n "$SKIPPED" ]; then
  echo "passed. not run locally (CI will):${SKIPPED}"
else
  echo "passed. full gauntlet."
fi
finish 0
