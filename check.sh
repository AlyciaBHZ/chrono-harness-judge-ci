#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
if [[ $# -eq 0 ]]; then
  /bin/sh .chrono-harness/ci/install.sh
  export PATH="$PWD/.chrono-harness/bin:$PATH"
  export CHRONO_CHECK_SOURCE=${CHRONO_CHECK_SOURCE:-local}
  exec .chrono-harness/bin/chrono-harness check
fi
if [[ $# -ne 1 || $1 != --native ]]; then
  echo 'usage: ./check.sh [--native]' >&2
  exit 2
fi
scratch_root=$(pwd -P)/.chrono-harness/state/native-check
mkdir -p "$scratch_root"
scratch=$(mktemp -d "$scratch_root/check.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
export TMPDIR="$scratch"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$scratch/cargo}"
cargo fmt --check --manifest-path crates/judge-ci/Cargo.toml
product=crates/judge-ci/Cargo.toml
if [ "$(uname -s)" = Linux ]; then
  cat > "$scratch/trace-cc" <<'LINKER'
#!/bin/sh
trace=$(mktemp "$TMPDIR/link-trace.XXXXXXXX")
printf '%s\n' "$@" > "$trace.argv"
/usr/bin/cc -Wl,--trace "$@" > "$trace"
status=$?
cat "$trace"
exit "$status"
LINKER
  chmod 700 "$scratch/trace-cc"
  export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C linker=$scratch/trace-cc"
fi
export RUSTC_LOG=rustc_codegen_ssa::back::link=info
cargo build --locked --message-format=json-render-diagnostics --manifest-path "$product" > "$scratch/build.jsonl" 2>"$scratch/product-link.log"
cargo fmt --check --manifest-path crates/judge-ci-tests/Cargo.toml
cargo test --locked --manifest-path crates/judge-ci-tests/Cargo.toml 2>"$scratch/tests-link.log"
python3 - "$scratch/product-link.log" "$scratch/tests-link.log" <<'OBSERVE'
import hashlib
import json
from pathlib import Path
import os
import re
import shlex
import shutil
import subprocess
import sys

def command(*args):
    return subprocess.check_output(args, text=True).strip()

def observe(path):
    path = Path(path).absolute()
    if not path.is_file():
        print(json.dumps({"missing": str(path)}))
        return
    links = []
    resolved = Path(path.anchor)
    for part in path.parts[1:]:
        resolved = resolved / part
        while resolved.is_symlink():
            target = os.readlink(resolved)
            links.append([str(resolved), target])
            resolved = Path(os.path.normpath(resolved.parent / target))
    with path.open("rb") as f:
        digest = hashlib.sha256()
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    print(json.dumps({"path": str(path), "resolved": str(resolved),
                      "links": links, "length": path.stat().st_size, "sha256": digest.hexdigest()}))

paths = set()
sysroot = Path(command("rustc", "--print", "sysroot"))
sdk = Path(command("xcrun", "--show-sdk-path")) if sys.platform == "darwin" else None
system_libraries = set()
link_commands = 0
for log in sys.argv[1:]:
    for line in Path(log).read_text().splitlines():
        if "rustc_codegen_ssa::back::link " not in line or "-o" not in line:
            continue
        argv = shlex.split(line)
        link_commands += 1
        for index, arg in enumerate(argv):
            if arg.startswith(str(sysroot) + "/") and Path(arg).is_file():
                paths.add(arg)
            if arg.startswith("-l") and len(arg) > 2:
                system_libraries.add(arg[2:])
            if arg == "-isysroot":
                sdk = Path(argv[index + 1])
print(json.dumps({"link_commands": link_commands, "sysroot": str(sysroot),
                  "sdk": str(sdk), "libraries": sorted(system_libraries)}))
if sdk:
    for tool in ("cc", "clang", "ld", "ar"):
        paths.add(command("xcrun", "--find", tool))
else:
    trace_dir = Path(sys.argv[1]).parent
    traces = list(trace_dir.glob("link-trace.*"))
    print(json.dumps({"actual_link_driver_calls": sum(p.suffix == ".argv" for p in traces)}))
    for trace in traces:
        for line in trace.read_text().splitlines():
            path = Path(line.strip().split("(", 1)[0])
            if path.is_absolute() and path.is_file() and not str(path).startswith(str(Path(sys.argv[1]).parent) + "/"):
                paths.add(os.path.normpath(path))
    for name in ("cc", "ld", "as", "ar"):
        path = shutil.which(name)
        if path:
            paths.add(path)
    paths.add(command("/usr/bin/cc", "-print-prog-name=collect2"))
for tool in ("cargo", "rustc", "rustfmt"):
    paths.add(command("rustup", "which", tool))
for tool in ("git", "bash", "rustup", "cargo", "rustc", "mise", "cc", "ar", "verus", "chrono-host-bootstrap"):
    tool_path = shutil.which(tool)
    if tool_path:
        paths.add(tool_path)
paths.update(("/bin/bash", "/usr/bin/git"))
# The same absolute Git program identifies both macOS host policies.
if sdk:
    selected = Path(command("xcrun", "--sdk", "macosx", "--show-sdk-path"))
    print(json.dumps({"selected_sdk": str(selected), "selected_sdk_target": os.readlink(selected) if selected.is_symlink() else None}))
for program in ("cargo", "rustc", "rustfmt", "rustup", "/bin/bash"):
    print(json.dumps({"version_program": program, "version_stdout": command(program, "--version")}))
print(json.dumps({"system_git_version": command("/usr/bin/git", "--version")}))
for name in sorted(system_libraries) if sdk else []:
    path = sdk / "usr/lib" / ("lib" + name + ".tbd")
    paths.add(str(path))
    if path.is_file():
        for install_name in re.findall(r"/usr/lib/system/lib[A-Za-z0-9_+.\-]+[.]dylib", path.read_text()):
            member = sdk / (install_name[1:-len(".dylib")] + ".tbd")
            paths.add(str(member))
for path in sorted(paths):
    observe(path)
OBSERVE

coverage_failure() {
  echo "E_VERUS_COVERAGE: $*" >&2
  exit 1
}

# Read the exact library selected by Cargo in the build of the tested executable.
stem=$(chrono-host-bootstrap select-native-cargo-library "$(pwd -P)/$product" "$scratch/build.jsonl") ||
  coverage_failure "native library was not identified"
chrono-host-bootstrap check-compiler-sources native "$stem" src/verified_text.rs src/verified_collection.rs src/result_types.rs src/route_wire.rs src/project_execution.rs src/source_binding.rs src/files.rs src/collect.rs src/units.rs src/originals.rs src/verified_consumption.rs \
  src/consumption.rs src/lib.rs src/requirements.rs src/observed.rs src/impact_query.rs src/project_pairs.rs src/full_registration.rs src/route_query.rs src/codec.rs src/diagnostic_session.rs src/scheduling_git.rs src/runtime_session/originals.rs src/runtime_session.rs src/storage.rs src/wire.rs src/trace_source.rs src/source_observations.rs ||
  coverage_failure "native library differs from required sources"

src=crates/judge-ci/src
tests=crates/judge-ci-tests/tests
include=$tests/../../judge-ci/src
collection_operation=verify.ci-collection
collection_tests_operation=verify.ci-collection-tests
preparation_operation=verify.ci-preparation
preparation_tests_operation=verify.ci-preparation-tests

chrono-host-bootstrap check-compiler-sources proof ".chrono-harness/state/admission-proofs/$collection_operation.rlib" "$src/verified_collection.rs" \
  "$src/verified_text.rs" "$src/main.rs" "$src/result_types.rs" "$src/project_execution.rs" "$src/files.rs" "$src/source_binding.rs" "$src/route_wire.rs" "$src/collect.rs" "$src/units.rs" "$src/observed.rs" "$src/impact_query.rs" "$src/project_pairs.rs" "$src/originals.rs" "$src/requirements.rs" "$src/full_registration.rs" "$src/route_query.rs" "$src/codec.rs" "$src/diagnostic_session.rs" "$src/scheduling_git.rs" "$src/runtime_session/originals.rs" "$src/runtime_session.rs" "$src/storage.rs" "$src/lib.rs" "$src/wire.rs" "$src/source_observations.rs" "$src/trace_source.rs"
chrono-host-bootstrap check-compiler-sources proof ".chrono-harness/state/admission-proofs/$collection_tests_operation.rlib" "$tests/verified_collection.rs" \
  "$include/verified_collection.rs" "$include/verified_text.rs" "$include/main.rs" "$include/result_types.rs" "$include/project_execution.rs" "$include/files.rs" "$include/source_binding.rs" "$include/route_wire.rs" "$include/collect.rs" "$include/units.rs" "$include/observed.rs" "$include/impact_query.rs" "$include/project_pairs.rs" "$include/originals.rs" "$include/requirements.rs" "$include/full_registration.rs" "$include/route_query.rs" "$include/codec.rs" "$include/diagnostic_session.rs" "$include/scheduling_git.rs" "$include/runtime_session/originals.rs" "$include/runtime_session.rs" "$include/storage.rs" "$include/lib.rs" "$include/wire.rs" "$include/source_observations.rs" "$include/trace_source.rs" "$tests/support/expect.rs" "$tests/requirements.rs"
chrono-host-bootstrap check-compiler-sources proof ".chrono-harness/state/admission-proofs/$preparation_operation.rlib" "$src/verified_consumption.rs" "$src/consumption.rs" "$src/verified_text.rs"
chrono-host-bootstrap check-compiler-sources proof ".chrono-harness/state/admission-proofs/$preparation_tests_operation.rlib" "$tests/verified_consumption.rs" \
  "$include/verified_consumption.rs" "$include/consumption.rs" "$include/verified_text.rs" "$tests/consumption.rs"
