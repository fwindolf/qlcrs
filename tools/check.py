#!/usr/bin/env python3
"""Runs what CI runs, as far as this computer can. tools/push.sh and the hook before a push run it, too.

It leaves out what a change cannot break. The tests of a crate depend on the files of the crate and of the crates
that it uses. If these are the same as on main, or as in a run that passed here, the result is known. After a rebase,
that leaves the crates that both sides changed.
"""

import atexit
import collections
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LINUX = sys.platform == "linux"
WINDOWS_TARGET = "x86_64-pc-windows-msvc"
MACOS_TARGET = "aarch64-apple-darwin"
# The window needs Apple's shader compiler.
NOT_FOR_MACOS = {"qlcrs-ui", "qlcrs-stories"}
# These count only for the crates whose code names them, such as "../../design/tokens.json". All else outside of
# `crates/` counts for every crate.
NAMED = ("design/", "resources/", "stories/", "tools/", ".claude/", ".github/", "CLAUDE.md", "README.md", "LICENSE")
# Their tests can run in several processes at once. Others may share a port.
SPLIT = {"qlcrs-engine"}
KEEP = 1000
# In a group of its own, so that what a process starts ends with it. In a session of its own, Linux may give it more
# of the processor than `nice` says.
GROUP = {"process_group": 0} if sys.version_info >= (3, 11) else {"start_new_session": True}

# Root may open what is locked or forbidden, and the user that runs the tests in CI may not.
NOT_AS_ROOT = ["setpriv", "--bounding-set=-all", "--inh-caps=-all"] if LINUX and os.geteuid() == 0 else []

if os.name == "nt":
    sys.exit("The check needs Linux or macOS. On Windows, run it and tools/push.sh in WSL.")

os.chdir(ROOT)
# A hook gets these from git, and they would lead other git commands astray.
for variable in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
    os.environ.pop(variable, None)
if LINUX:
    # Checking for the others needs no compiled C, and Linux has no compiler for it.
    os.environ |= {"SDKROOT": "/", "CC_aarch64_apple_darwin": "true", "AR_aarch64_apple_darwin": "true"}
    os.environ["CC_x86_64_pc_windows_msvc"] = "true"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", "target")).absolute()
LOGS = TARGET / "check"
LOGS.mkdir(parents=True, exist_ok=True)
if LINUX:
    # For Windows, the library has to be there afterwards.
    archiver = LOGS / "archiver"
    archiver.write_text('#!/bin/sh\nfor it; do case $it in -out:*) : > "${it#-out:}";; esac; done\n')
    archiver.chmod(0o755)
    os.environ["AR_x86_64_pc_windows_msvc"] = str(archiver)
running = set()


def end(process):
    """Also ends what the process left behind."""
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError):
        pass


def end_all():
    for process in list(running):
        end(process)


def start(command, **options):
    process = subprocess.Popen(command, stdin=subprocess.DEVNULL, **GROUP, **options)
    running.add(process)
    return process


def finish(command, timeout=None, **options):
    """Runs a command to its end and returns its exit code."""
    process = start(command, **options)
    try:
        return process.wait(timeout)
    finally:
        running.discard(process)
        end(process)
        process.wait()


def git(*arguments, **options):
    return subprocess.run(
        ["git", *arguments], check=True, capture_output=True, text=True, **options
    ).stdout.strip()


def current_tree():
    """The files as they are now, committed or not."""
    with tempfile.TemporaryDirectory() as folder:
        index = Path(folder) / "index"
        shutil.copy(git("rev-parse", "--git-path", "index"), index)
        environment = {**os.environ, "GIT_INDEX_FILE": str(index)}
        git("add", "--all", env=environment)
        return git("write-tree", env=environment)


class Crates:
    def __init__(self):
        text = subprocess.run(
            ["cargo", "metadata", "--format-version=1", "--no-deps", "--locked"],
            check=True, stdout=subprocess.PIPE, text=True,
        ).stdout
        packages = json.loads(text)["packages"]
        self.names = {package["name"] for package in packages}
        self.folders = {
            Path(package["manifest_path"]).parent.relative_to(ROOT).as_posix() + "/": package["name"]
            for package in packages
        }
        self.uses = {
            package["name"]: {d["name"] for d in package["dependencies"]} & self.names
            for package in packages
        }
        # The stories build programs of other crates without using these crates.
        for package in packages:
            for target in package["targets"]:
                path = Path(target["src_path"]).relative_to(ROOT).as_posix()
                owners = {name for folder, name in self.folders.items() if path.startswith(folder)}
                self.uses[package["name"]] |= owners - {package["name"]}
        self.with_tests = {
            (package["name"], target["name"])
            for package in packages
            for target in package["targets"]
            if target["test"] and target["kind"] != ["custom-build"]
        }
        # They start programs, and so depend on real time.
        starts_programs = {"qlcrs-device", "qlcrs-script"}
        self.with_programs = {
            name for name in self.names if name in starts_programs or "qlcrs-device" in self.uses[name]
        } - NOT_FOR_MACOS

    def closure(self, name):
        # Their tests read the texts of the others.
        reads = {"qlcrs-language": self.names, "qlcrs-ui": ["qlcrs-web"]}
        found, todo = set(), [name, *reads.get(name, [])]
        while todo:
            name = todo.pop()
            if name not in found:
                found.add(name)
                todo.extend(self.uses[name])
        return found

    def named(self, tree):
        """Which crate names which path outside of `crates/`."""
        pattern = r"\.\./(%s)[A-Za-z0-9_./-]*" % "|".join(path.rstrip("/") for path in NAMED)
        # Whatever the settings of git are.
        options = ["--full-name", "--no-line-number", "--no-column", "--no-color"]
        found = subprocess.run(
            ["git", "grep", "-oE", *options, pattern, tree, "--", "crates"], capture_output=True, text=True
        )
        # 1 means that there is nothing.
        if found.returncode > 1:
            sys.exit(found.stderr)
        for line in found.stdout.splitlines():
            _, file, match = line.split(":", 2)
            for folder, crate in self.folders.items():
                if file.startswith(folder):
                    yield crate, match.removeprefix("../")

    def readers(self, path, named):
        for folder, name in self.folders.items():
            if path.startswith(folder):
                return {name}
        if path.startswith(NAMED) and path != "tools/check.py":
            return {crate for crate, start_of_path in named if path.startswith(start_of_path)}
        return self.names

    def keys(self, tree):
        """What has to pass for these files: the step, and a hash of all that it depends on."""
        files = {name: [] for name in self.names}
        named = list(self.named(tree))
        for line in git("ls-tree", "-r", "-z", tree).split("\0"):
            if line:
                for name in self.readers(line.split("\t", 1)[1], named):
                    files[name].append(line)

        def hash_of(names):
            lines = sorted({line for name in names for line in files[name]})
            return hashlib.sha256("\n".join(lines).encode()).hexdigest()[:20]

        keys = {step: f"{step} {hash_of(self.names)}" for step in ("format", "lint")}
        for name in self.names:
            keys[f"test {name}"] = f"test {name} {hash_of(self.closure(name))}"
        if LINUX:
            keys["lint-windows"] = f"lint-windows {hash_of(self.names)}"
            keys["lint-macos"] = f"lint-macos {hash_of(self.names - NOT_FOR_MACOS)}"
            for name in self.with_programs:
                keys[f"slow {name}"] = f"slow {name} {hash_of(self.closure(name))}"
        return keys


def change(tree):
    """The same before and after a rebase, unless the other side changed lines right beside it."""
    try:
        base = git("merge-base", "HEAD", "origin/main")
    except subprocess.CalledProcessError:
        return None
    difference = subprocess.run(
        ["git", "diff", "--full-index", "--binary", base, tree], check=True, capture_output=True
    ).stdout
    result = subprocess.run(["git", "patch-id", "--verbatim"], input=difference, capture_output=True)
    return f"change {result.stdout.split()[0].decode()}" if result.stdout else None


failed = threading.Event()
output = threading.Lock()


def run(name, command, log=None, **options):
    """Runs one step and shows its end. Returns whether it passed."""
    log = LOGS / f"{log or name.replace(' ', '-')}.log"
    began = time.monotonic()
    # What could not even start has failed as well.
    code = 1
    with open(log, "w") as file:
        try:
            options = {"stdout": file, "stderr": subprocess.STDOUT, **options}
            code = finish(command, timeout=900, **options)
        except (OSError, subprocess.SubprocessError) as error:
            file.write(f"\n{error}\n")
    with output:
        if code == 0:
            # There are many test programs.
            if not name.startswith(("test ", "slow ")):
                print(f"ok      {name} ({time.monotonic() - began:.0f} s)", flush=True)
            return True
        failed.set()
        dull = re.compile(
            r" *(Blocking|Compiling|Checking|Running|Downloaded|Doc-tests) |test .* ok$|running |$"
        )
        lines = [line for line in log.read_text(errors="replace").splitlines() if not dull.match(line)]
        print(f"FAILED  {name}, all of it in {log}:", *lines[-60:], sep="\n", flush=True)
        return False


def lint(name, *options):
    command = ["cargo", "clippy", "--locked", "--all-targets", *options, "--", "-D", "warnings"]
    return run(name, command)


def build():
    """Returns the test programs as (crate, name, kind, path, folder)."""
    path = LOGS / "programs.json"
    command = ["cargo", "test", "--locked", "--no-run", "--message-format=json-render-diagnostics"]
    with open(path, "w") as file:
        with open(LOGS / "build-output.log", "w") as errors:
            code = finish(command, stdout=file, stderr=errors)
    if code != 0:
        # Once more for the report, without what belongs to programs.
        run("build", command[:-1])
        failed.set()
        return []
    # The last one that is built replaces the other, so its tests would start the wrong program.
    if "output filename collision" in (LOGS / "build-output.log").read_text(errors="replace"):
        sys.exit(f"FAILED  build, two programs have the same name, see {LOGS / 'build-output.log'}")
    programs = []
    for line in path.read_text().splitlines():
        message = json.loads(line)
        if message["reason"] == "compiler-artifact" and message.get("executable"):
            if message["profile"]["test"]:
                folder = Path(message["manifest_path"]).parent
                crate = next(
                    name for start_of_path, name in crates.folders.items()
                    if folder == ROOT / start_of_path
                )
                target = message["target"]
                programs.append((crate, target["name"], target["kind"][0], message["executable"], folder))
    missing = crates.with_tests - {(crate, name) for crate, name, *_ in programs}
    if missing:
        sys.exit(f"FAILED  build, these test programs are missing: {sorted(missing)}")
    return programs


def run_all(jobs, slow):
    """Runs (step, group, name, command, folder) on all cores, and never two of a group. Returns the steps
    of which all passed."""
    cores = sorted(os.sched_getaffinity(0)) if LINUX else range(os.cpu_count() or 1)
    waiting, busy, changed = list(jobs), set(), threading.Condition()
    # How many of each have not passed yet.
    left = collections.Counter(step for step, *_ in jobs)

    def work(core):
        while True:
            with changed:
                while True:
                    job = next((job for job in waiting if job[1] not in busy), None)
                    if job or not waiting:
                        break
                    changed.wait()
                if not job:
                    return
                waiting.remove(job)
                step, group, name, command, folder = job
                if group:
                    busy.add(group)
            command = [*NOT_AS_ROOT, *command]
            if slow:
                # A tenth of the core, about as slow as the macOS machines of CI on a bad day. Tests that are
                # impatient fail here first.
                command = ["taskset", "-c", str(core), "nice", "-n", "5", *command]
            # Several programs run at once, so each gets fewer threads than there are cores.
            threads = str(max(2, len(cores) // 2))
            environment = {**os.environ, "CARGO_MANIFEST_DIR": str(folder), "RUST_TEST_THREADS": threads}
            okay = False
            try:
                okay = run(name, command, cwd=folder, env=environment)
            finally:
                with changed:
                    if okay:
                        left[step] -= 1
                    else:
                        failed.set()
                    busy.discard(group)
                    changed.notify_all()

    if slow:
        spin = 'while kill -0 "$1" 2>/dev/null; do :; done'
        spinners = [
            start(["taskset", "-c", str(core), "bash", "-c", spin, "_", str(os.getpid())])
            for core in cores
            for _ in range(3)
        ]
    start_of_all = time.monotonic()
    workers = [threading.Thread(target=work, args=(core,), daemon=True) for core in cores]
    for worker in workers:
        worker.start()
    for worker in workers:
        worker.join()
    if slow:
        for spinner in spinners:
            end(spinner)
            spinner.wait()
            running.discard(spinner)
    if jobs and not sum(left.values()):
        name = "tests on a slow computer" if slow else "tests"
        print(f"ok      {name} ({time.monotonic() - start_of_all:.0f} s)", flush=True)
    return {step for step, count in left.items() if count == 0}


def slow_jobs(programs):
    for crate, name, kind, path, folder in programs:
        if kind != "test" or f"slow {crate}" not in todo:
            continue
        label = f"slow {crate.removeprefix('qlcrs-')} {name}"
        if crate not in SPLIT:
            yield f"slow {crate}", crate, label, [path], folder
            continue
        listed = subprocess.run([path, "--list", "--format=terse"], capture_output=True, text=True, check=True)
        tests = [line.removesuffix(": test") for line in listed.stdout.splitlines() if line.endswith(": test")]
        size = 5
        for at in range(0, len(tests), size):
            part = f"{label} {at // size + 1}"
            yield f"slow {crate}", None, part, [path, "--exact", *tests[at : at + size]], folder


atexit.register(end_all)
for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
    signal.signal(number, lambda *_: (end_all(), os._exit(130)))

began = time.monotonic()
crates = Crates()
tree = current_tree()
# No other step reads the documents.
conflicts = subprocess.run(
    ["git", "grep", "-nE", "^(<<<<<<<|>>>>>>>) ", tree], capture_output=True, text=True
).stdout
if conflicts:
    sys.exit(f"A merge is not finished:\n{conflicts}")
keys = crates.keys(tree)
memory = LOGS / "passed"
known = memory.read_text().splitlines() if memory.exists() else []
try:
    # Whatever is on main went through this before.
    on_main = set(crates.keys(git("rev-parse", "origin/main^{tree}")).values())
except (subprocess.CalledProcessError, KeyError):
    on_main = set()
todo = {step for step, key in keys.items() if key not in on_main and key not in known}
this_change = change(tree)
if this_change in known:
    # Both sides passed these alone. What can go wrong together is nearly always seen by the others.
    todo = {step for step in todo if not step.startswith(("slow", "lint-"))}
if not todo:
    print("Nothing to check: all of this passed before.")
    sys.exit()
tested = sorted(step.removeprefix("test qlcrs-") for step in todo if step.startswith("test "))
print(f"Checking what CI checks. Crates to test: {', '.join(tested) or 'none'}.", flush=True)

passed = set()
if "format" in todo and run("format", ["cargo", "fmt", "--check"]):
    passed.add("format")
if todo & {"lint-windows", "lint-macos"}:
    # Alone, because rustup breaks a toolchain that two of it install at once.
    run("toolchain", ["rustup", "target", "add", WINDOWS_TARGET, MACOS_TARGET])


def lint_elsewhere(step, *options):
    okay = step not in todo
    try:
        if step in todo and lint(step, *options):
            passed.add(step)
            okay = True
    finally:
        if not okay:
            failed.set()


# They find what only breaks on other systems, without having one.
left_out = [option for name in sorted(NOT_FOR_MACOS) for option in ("--exclude", name)]
elsewhere = [
    threading.Thread(target=lint_elsewhere, args=arguments, daemon=True)
    for arguments in (
        ("lint-windows", "--target", WINDOWS_TARGET),
        ("lint-macos", "--target", MACOS_TARGET, "--workspace", *left_out),
    )
]
for thread in elsewhere:
    thread.start()
lint_elsewhere("lint")
programs = build() if any(step.startswith(("test", "slow")) for step in todo) and not failed.is_set() else []
for thread in elsewhere:
    thread.join()

if not failed.is_set():
    jobs = [
        (f"test {crate}", crate, f"test {crate.removeprefix('qlcrs-')} {name}", [path], folder)
        for crate, name, _, path, folder in programs
        if f"test {crate}" in todo
    ]
    # The names and steps are the same in both looks of the window, but not the places. Never both at once,
    # because they use the same ports.
    jobs += [
        (step, group, f"{name} in the modern look", ["env", "QLCRS_LOOK=modern", *command], folder)
        for step, group, name, command, folder in jobs
        if group == "qlcrs-stories" and name.endswith(" stories")
    ]
    # The stories take longest.
    jobs.sort(key=lambda job: "stories" not in job[0])
    passed |= run_all(jobs, slow=False)
    if tested:
        # CI runs them, too.
        documented = subprocess.run(["git", "grep", "-qE", r"^\s*//[/!]\s*```", "--", "crates"]).returncode == 0
        if documented and not run("examples", ["cargo", "test", "--locked", "--doc"]):
            passed = {step for step in passed if not step.startswith("test ")}
    # Crates without tests.
    passed |= {step for step in todo if step.startswith("test ")} - {job[0] for job in jobs}
if not failed.is_set():
    jobs = list(slow_jobs(programs))
    # Only Linux can slow them down, and elsewhere there are none.
    if jobs:
        passed |= run_all(jobs, slow=True)
    passed |= {step for step in todo if step.startswith("slow ")} - {job[0] for job in jobs}

if current_tree() != tree:
    print("Files changed during the check, so its result does not count.")
    sys.exit(1)
new = [keys[step] for step in sorted(passed)]
if not failed.is_set() and this_change:
    new.append(this_change)
memory.write_text("\n".join([key for key in known if key not in new][-KEEP:] + new) + "\n")
print(f"{'FAILED' if failed.is_set() else 'Passed'} after {time.monotonic() - began:.0f} s")
sys.exit(failed.is_set())
