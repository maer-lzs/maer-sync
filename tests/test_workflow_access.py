# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""That no step runs code of the commit within reach of the runner's access.

The runner gives every step an access of its own that may write. The step that
fetches the commit needs it; the step that runs what was fetched must not have
it, neither in its environment nor in that of a process above it. The fence
reads every workflow, and the step of this repository is run as it stands.
"""
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

from tests import workflows, workflow_yaml

ROOT = pathlib.Path(__file__).resolve().parent.parent
DROP = "exec env -i " + " ".join(f'"{name}=${name}"' for name in workflows.KEPT)
FETCH = '- name: fetch the commit\n  env:\n    V: "token ${{ github.token }}"\n  run: |\n    git init -q .\n    git checkout -q x\n'
GATE = f"- name: gate\n  run: {DROP} bash werkzeug/ci.sh\n"


def workflow(steps, job="", top=""):
    body = "".join("      " + line + "\n" for line in steps.splitlines())
    return f"{top}jobs:\n  a:\n{job}    steps:\n{body}"


class TheFence(unittest.TestCase):
    def test_the_workflows_of_this_repository_keep_the_access_away(self):
        read_ones = workflows.workflows_under(ROOT)
        self.assertGreater(len(read_ones), 0, "no workflow was read")
        for path in read_ones:
            with self.subTest(workflow=path.name):
                self.assertEqual([], workflows.access_faults(path.read_text(encoding="utf-8")))

    def test_a_step_that_fetches_and_one_that_drops_the_access_pass(self):
        self.assertEqual([], workflows.access_faults(workflow(FETCH + GATE)))

    def test_the_names_that_stay_are_these_and_no_other(self):
        self.assertEqual({"PATH", "HOME", "CI_SHARED", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT"}, set(workflows.KEPT))

    def test_a_comment_in_a_step_and_a_step_without_a_command_change_nothing(self):
        commented = f"- name: gate\n  run: |\n    # the gate\n\n    {DROP} bash werkzeug/ci.sh\n"
        self.assertEqual([], workflows.access_faults(workflow(FETCH + commented)))
        self.assertEqual([], workflows.access_faults(workflow("- uses: a/b@v1\n")), "the other fence names it")

    def test_a_step_names_what_stays_and_nothing_else(self):
        # What goes is named by nobody: a list of it misses the next name.
        four = ("FORGEJO_TOKEN", "GITHUB_TOKEN", "ACTIONS_RUNTIME_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_TOKEN")
        drops = {"four names taken away": "exec env " + " ".join(f"-u {name}" for name in four),
                 "every name with an ending taken away": "exec env $(env | sed -n 's/^\\([^= ]*_TOKEN\\)=.*/-u \\1/p')",
                 "nothing taken away": DROP.replace("env -i ", "env "),
                 "a name more": DROP + ' "X_KEY=$X_KEY"',
                 "a name twice": DROP + ' "HOME=$HOME"',
                 "a name less": DROP.replace(' "HOME=$HOME"', ""),
                 "another value under a name": DROP.replace("=$HOME", "=$X_KEY"),
                 "a command as the value": DROP.replace("=$HOME", "=$(env)"),
                 "a value of the workflow": DROP.replace("=$HOME", "=${{ github.token }}"),
                 "without quotes": DROP.replace('"', "")}
        for what, drop in drops.items():
            with self.subTest(what=what):
                self.assertIn("gate: does not begin and end with exec env -i and the names that stay",
                              workflows.access_faults(workflow(FETCH + f"- name: gate\n  run: |\n    {drop} bash werkzeug/ci.sh\n")))

    def test_a_step_that_keeps_a_way_to_the_access_is_named(self):
        frame, handed = "does not begin and end with exec env -i and the names that stay", "an expression hands it an access"
        fetch = "more than fetching the commit and checking it out"
        steps = {"the gate without the drop": ("- name: gate\n  run: bash werkzeug/ci.sh\n", frame),
                 "something before the drop": (f"- name: gate\n  run: |\n    bash werkzeug/a.sh\n    {DROP} bash werkzeug/ci.sh\n", frame),
                 "something behind the drop": (f"- name: gate\n  run: |\n    {DROP} bash werkzeug/ci.sh\n    bash x.sh\n", frame),
                 "the drop in a subshell": (f"- name: gate\n  run: ({DROP} bash werkzeug/ci.sh)\n", frame),
                 "the drop in a pipe": (f"- name: gate\n  run: {DROP} bash werkzeug/ci.sh | cat\n", frame),
                 "the drop in the background": (f"- name: gate\n  run: {DROP} bash werkzeug/ci.sh &\n", frame),
                 "without exec": ("- name: gate\n  run: " + DROP.removeprefix("exec ") + " bash werkzeug/ci.sh\n", frame),
                 "handed in by the step": (GATE + "  env:\n    T: ${{ secrets.X }}\n", handed),
                 "handed in as a whole": (GATE + "  env:\n    T: ${{ toJSON(github) }}\n", handed),
                 "handed in inside a list": (GATE + "  with:\n    a: [x, '${{ secrets.X }}']\n", handed),
                 "a shell of its own": (GATE + "  shell: python\n", "a shell of its own"),
                 "a step without a name": ("- run: bash werkzeug/ci.sh\n", frame),
                 "a step that does nothing": ("- name: gate\n", "neither run nor uses"),
                 "code in the step that fetches": (FETCH.rstrip("\n") + "\n    werkzeug/ci.sh\n    git checkout -q x\n", fetch),
                 "no checkout at the end": (FETCH.rstrip("\n") + "\n    git init -q y\n", fetch),
                 "code before the checkout": (FETCH.replace("git init -q .", "bash x.sh"), fetch)}
        for what, (step, fault) in steps.items():
            with self.subTest(what=what):
                self.assertIn(fault, [f.partition(": ")[2] for f in workflows.access_faults(workflow(step))])

    def test_an_access_handed_in_above_the_step_is_named(self):
        value = "${{ github.token }}"
        for what, text in {"job": workflow(GATE, job=f"    env:\n      T: {value}\n"),
                           "workflow": workflow(GATE, top=f"env:\n  T: {value}\n"),
                           "shell for every step": workflow(GATE, top="defaults:\n  run:\n    shell: python\n")}.items():
            with self.subTest(what=what):
                self.assertNotEqual([], workflows.access_faults(text))

    def test_a_job_without_steps_and_a_file_nobody_can_read_are_named(self):
        self.assertEqual(["a: no steps to read"], workflows.access_faults("jobs:\n  a:\n    runs-on: x\n"))
        self.assertEqual(["1: tag"], workflows.access_faults("jobs: !x\n"))
        for steps in ("a", "[]", "[a]", "{a: b}"):
            with self.subTest(steps=steps):
                self.assertEqual(["a: no steps to read"], workflows.access_faults(f"jobs:\n  a:\n    steps: {steps}\n"))


class TheFoldersThatStay(unittest.TestCase):
    """HOME and CI_SHARED name folders, and a program takes an access from a
    file as well as from its environment."""

    FILES = (".netrc", ".git-credentials", ".config/git/credentials", ".docker/config.json", ".npmrc", ".cargo/credentials.toml",
             ".ssh/id_ed25519")

    def test_a_file_that_holds_an_access_is_named(self):
        with tempfile.TemporaryDirectory() as work:
            folder = pathlib.Path(work)
            for name in (".bashrc", ".config/git/ignore", ".docker/a", ".ssh/known_hosts", "lauf-1-1/x"):
                (folder / name).parent.mkdir(parents=True, exist_ok=True)
                (folder / name).write_text("x", encoding="utf-8")
            self.assertEqual([], workflows.accesses_in(folder))
            for name in self.FILES:
                with self.subTest(name=name):
                    (folder / name).parent.mkdir(parents=True, exist_ok=True)
                    (folder / name).write_text("x", encoding="utf-8")
                    self.assertEqual([name], workflows.accesses_in(folder))
                    (folder / name).unlink()

    def test_the_folders_of_a_run_hold_none(self):
        if not os.environ.get("GITHUB_RUN_ID"):
            self.skipTest("no run of the CI, and the folders of a desk are not its folders")
        for folder in (os.environ["HOME"], os.environ.get("CI_SHARED") or "/arbeit"):
            with self.subTest(folder=folder):
                self.assertTrue(os.path.isdir(folder), "nothing was read")
                self.assertEqual([], workflows.accesses_in(pathlib.Path(folder)))


class TheTrigger(unittest.TestCase):
    """The gate runs for every pull request, and a red step is a red run."""

    def test_the_gate_of_this_repository_runs_for_every_pull_request(self):
        self.assertEqual([], workflows.trigger_faults((ROOT / ".forgejo/workflows/ci.yml").read_text(encoding="utf-8")))

    def test_every_way_to_name_the_event_passes(self):
        for on in ("on: pull_request\n", "on: [push, pull_request]\n", "on:\n  - pull_request\n", "on:\n  push:\n    branches: [main]\n  pull_request:\n"):
            with self.subTest(on=on):
                self.assertEqual([], workflows.trigger_faults(workflow(FETCH + GATE, top=on)))

    def test_a_limit_of_the_event_is_named(self):
        for limit in ("branches: [main]", "branches-ignore: [docs]", "paths: ['src/**']", "paths-ignore: ['docs/**']", "types: [opened]", "tags: [v1]"):
            with self.subTest(limit=limit):
                found = workflows.trigger_faults(workflow(FETCH + GATE, top=f"on:\n  pull_request:\n    {limit}\n"))
                self.assertEqual([f"a pull request runs it only with {limit.partition(':')[0]}"], found)
        self.assertEqual(["a pull request runs it only with main"], workflows.trigger_faults(workflow(GATE, top="on:\n  pull_request: main\n")))

    def test_a_workflow_without_the_event_or_the_gate_is_named(self):
        for on in ("", "on: push\n", "on: [push]\n", "on:\n  push:\n", "on:\n  pull_request_target:\n"):
            with self.subTest(on=on):
                self.assertEqual(["no run for a pull request"], workflows.trigger_faults(workflow(GATE, top=on)))
        self.assertEqual(["no step runs werkzeug/ci.sh"], workflows.trigger_faults(workflow(FETCH, top="on: pull_request\n")))
        self.assertEqual(["no step runs werkzeug/ci.sh"], workflows.trigger_faults("on: pull_request\njobs:\n  a:\n    steps: [a]\n"))
        self.assertEqual(["no step runs werkzeug/ci.sh"], workflows.trigger_faults("on: pull_request\njobs:\n  a:\n    runs-on: b\n"))
        self.assertEqual(["1: tag"], workflows.trigger_faults("on: !x\n"))

    def test_a_condition_on_the_job_or_a_step_is_named(self):
        for key, value in (("if", "false"), ("continue-on-error", "true")):
            with self.subTest(key=key):
                self.assertEqual([f"a: {key}"], workflows.trigger_faults(workflow(FETCH + GATE, job=f"    {key}: {value}\n", top="on: pull_request\n")))
                self.assertEqual([f"a, gate: {key}"], workflows.trigger_faults(workflow(FETCH + GATE + f"  {key}: {value}\n", top="on: pull_request\n")))


class TheStepOfThisRepository(unittest.TestCase):
    """The step that runs the gate, as the workflow has it, against a gate that
    writes down what it can reach."""

    #: What a runner gives a step today, what it may give some day, and what is
    #: no name for a shell.
    GIVEN = ("FORGEJO_TOKEN", "GITHUB_TOKEN", "GITEA_TOKEN", "ACTIONS_RUNTIME_TOKEN", "ACTIONS_ID_TOKEN_REQUEST_TOKEN",
             "ACTIONS_CACHE_URL", "ACTIONS_RESULTS_URL", "ACTIONS_RUNTIME_URL", "ACTIONS_ID_TOKEN_REQUEST_URL",
             "A_NAME_TO_COME", "X_KEY", "X_SECRET", "_TOKEN", "small", "NO-NAME.FOR A SHELL")
    #: What bash sets by itself.
    OF_BASH = {"PWD", "OLDPWD", "SHLVL", "_"}
    GATE = ('#!/bin/bash\nenv -0 > "$SEEN"\np=$PPID\n'
            'while [ "$p" -gt 1 ] && [ "$p" != "$STOP" ]; do cat "/proc/$p/environ" >> "$SEEN"\n'
            'read -r _ _ _ p _ < "/proc/$p/stat"; done\n'
            'echo "the log" > "$1"; echo "the other log" > "$1.gate"; echo "$0"; exit "${RC:-0}"\n')

    def run_step(self, rc=0, **more):
        if not pathlib.Path("/proc/self/environ").exists():
            self.skipTest("no /proc here, so what a process reaches cannot be asked")
        jobs = workflow_yaml.read((ROOT / ".forgejo/workflows/ci.yml").read_text(encoding="utf-8"))["jobs"]
        step = next(s for s in jobs["tor"]["steps"] if s["name"] != workflows.FETCH_STEP)
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        tree, shared, seen = (pathlib.Path(work.name) / n for n in ("tree", "shared", "seen"))
        (tree / "werkzeug").mkdir(parents=True)
        (tree / ".git").mkdir()
        shared.mkdir()
        shutil.copy(ROOT / "werkzeug" / "ci.sh", tree / "werkzeug")
        # The gate of this witness is told by its text, for of the environment
        # only the names that stay arrive.
        told = f"SEEN='{seen}'\nSTOP={os.getpid()}\nRC={rc}\n"
        (tree / "werkzeug" / "tor.sh").write_text(self.GATE.replace("\n", "\n" + told, 1), encoding="utf-8")
        (tree / "werkzeug" / "tor.sh").chmod(0o755)
        script = pathlib.Path(work.name) / "1.sh"
        script.write_text(step["run"], encoding="utf-8")
        env = {**os.environ, "CI_SHARED": str(shared), "GITHUB_RUN_ID": "7", "GITHUB_RUN_ATTEMPT": "1", **more}
        env.update((name, "reach-" + name) for name in self.GIVEN)
        env["OF_TWO_LINES"] = "one\nX_KEY=reach-the second"
        done = subprocess.run(["bash", "-e", str(script)], cwd=tree, env=env, capture_output=True, text=True)
        return done, seen.read_text(encoding="utf-8", errors="replace") if seen.exists() else "", list(shared.iterdir())

    def test_the_gate_reaches_no_access_in_itself_or_above(self):
        done, seen, _ = self.run_step()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("GITHUB_RUN_ID=7\0", seen, "the gate wrote down nothing")
        names = {entry.partition("=")[0] for entry in seen.split("\0") if entry}
        self.assertEqual(set(workflows.KEPT), names - self.OF_BASH)
        # Without the text: what is wrong here would stand in the log.
        self.assertFalse("reach-" in seen, "an access arrived")

    def test_a_commit_that_cannot_be_copied_is_not_measured(self):
        done, seen, _ = self.run_step(CI_SHARED="/nowhere")
        self.assertEqual((done.returncode, seen), (2, ""), done.stderr)
        self.assertIn("cannot be copied", done.stderr)

    def test_the_run_starts_from_any_folder_and_not_without_its_number(self):
        with tempfile.TemporaryDirectory() as work:
            tree = pathlib.Path(work) / "tree"
            (tree / "werkzeug").mkdir(parents=True)
            (tree / ".git").mkdir()
            elsewhere = pathlib.Path(work) / "elsewhere"
            elsewhere.mkdir()
            shutil.copy(ROOT / "werkzeug" / "ci.sh", tree / "werkzeug")
            (tree / "werkzeug" / "tor.sh").write_text('#!/bin/bash\necho "in the copy" > "$1"; : > "$1.gate"\n', encoding="utf-8")
            (tree / "werkzeug" / "tor.sh").chmod(0o755)
            env = {k: v for k, v in os.environ.items() if k not in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT")}
            env.update(CI_SHARED=work, GITHUB_RUN_ATTEMPT="1")
            run = lambda **more: subprocess.run(["bash", str(tree / "werkzeug" / "ci.sh")], cwd=elsewhere, env={**env, **more},
                                                capture_output=True, text=True)
            self.assertIn("in the copy", run(GITHUB_RUN_ID="7").stdout)
            self.assertNotIn("in the copy", run().stdout)

    def test_no_folder_but_the_top_of_the_repository_is_ever_copied(self):
        # Also when the line that goes there is lost: the script then stands in
        # a folder of its caller, here an empty one with a single file.
        script = (ROOT / "werkzeug" / "ci.sh").read_text(encoding="utf-8")
        goes = [line for line in script.splitlines() if line.startswith("cd ")]
        self.assertEqual(len(goes), 1)
        for text, git, gate, says in ((script, True, True, 0), (script, False, True, 2), (script, True, False, 2),
                                      (script.replace(goes[0] + "\n", ""), True, True, 2)):
            with self.subTest(git=git, gate=gate, says=says), tempfile.TemporaryDirectory() as work:
                tree, elsewhere, shared = (pathlib.Path(work) / name for name in ("tree", "elsewhere", "shared"))
                for folder in (tree / "werkzeug", elsewhere, shared):
                    folder.mkdir(parents=True)
                (elsewhere / "a file of somebody else").write_text("x", encoding="utf-8")
                (tree / "werkzeug" / "ci.sh").write_text(text, encoding="utf-8")
                if git:
                    (tree / ".git").mkdir()
                if gate:
                    (tree / "werkzeug" / "tor.sh").write_text('#!/bin/bash\nls -A .. > "$SEEN"; : > "$1"; : > "$1.gate"\n', encoding="utf-8")
                    (tree / "werkzeug" / "tor.sh").chmod(0o755)
                # What the script copies is counted by a cp of its own.
                (tree / "cp").write_text('#!/bin/sh\npwd >> "$COPIED"\nexec /bin/cp "$@"\n', encoding="utf-8")
                (tree / "cp").chmod(0o755)
                copied = pathlib.Path(work) / "copied"
                env = {**os.environ, "CI_SHARED": str(shared), "GITHUB_RUN_ID": "7", "GITHUB_RUN_ATTEMPT": "1", "SEEN": work + "/seen",
                       "COPIED": str(copied), "PATH": f"{tree}:{os.environ['PATH']}"}
                done = subprocess.run(["bash", str(tree / "werkzeug" / "ci.sh")], cwd=elsewhere, env=env, capture_output=True, text=True)
                self.assertEqual(done.returncode, says, done.stderr)
                self.assertEqual(copied.exists(), says == 0, "what was copied: " + (copied.read_text() if copied.exists() else ""))
                self.assertEqual("is not the top of the repository" in done.stderr, says != 0)
                self.assertEqual(list(shared.iterdir()), [])

    def test_the_step_shows_both_logs_hands_on_the_result_and_cleans_up(self):
        for code in (0, 1):
            with self.subTest(code=code):
                done, _, left = self.run_step(rc=code)
                self.assertEqual(done.returncode, code)
                self.assertIn("the log\nthe other log\n", done.stdout)
                self.assertIn("shared/lauf-7-1", done.stdout, "the gate runs in the folder the build sees too")
                self.assertEqual(left, [])


if __name__ == "__main__":
    unittest.main()
