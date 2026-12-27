# Mär — an audio player for self-hosted open ecosystems
# Copyright (C) 2026 Laurenz Schröder
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms apply — see LICENSE-ADDITIONAL-TERMS

"""What the workflows of this repository may do, read from their structure.

`foreign` names every building block that comes from somewhere else, an action
or an image, and has no entry in ALLOWED. `access_faults` names every step
that runs code of the fetched commit while the access of the runner is still
within its reach. What the reader refuses, both refuse.
"""
import re
import subprocess

from tests import gitquery, workflow_yaml

#: The folders Forgejo and the public mirror read, at any depth.
WORKFLOW_DIRS = (".forgejo/workflows", ".gitea/workflows", ".github/workflows")

#: Allowed building blocks, each with its reason, held to a commit or a
#: digest. Empty on purpose: the run fetches its commit with git itself.
ALLOWED = {}
PINNED = re.compile(r".+@([0-9a-f]{40}|sha256:[0-9a-f]{64})")

#: The names a step that runs code of the commit keeps, and the only ones. None
#: of them holds an access.
KEPT = ("PATH", "HOME", "CI_SHARED", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT")

#: The files a program takes an access from without being told to.
ACCESS_FILES = (".netrc", ".git-credentials", ".config/git/credentials", ".docker/config.json", ".npmrc",
                ".cargo/credentials", ".cargo/credentials.toml")

#: The files under .ssh that hold no key. Every other one is taken for a key.
SSH_PLAIN = re.compile(r"known_hosts|known_hosts\.old|config|authorized_keys|.+\.pub")

#: Where git reads settings: the two files of the person, and those of the copy
#: a run works in.
GIT_SETTINGS = (".gitconfig", ".config/git/config", "lauf-*/.git/config", "lauf-*/.git/config.worktree")

#: The settings that hold no access: what git writes for a new repository, and
#: what a person says about themselves. Every other one is taken for an access.
GIT_PLAIN = re.compile(r"core\.(repositoryformatversion|filemode|bare|logallrefupdates|ignorecase|precomposeunicode)|user\.(name|email)|safe\.directory|remote\..+\.fetch")

#: A remote is plain as long as its address holds no access: no name in front
#: of the host but the one ssh signs in with, and nothing behind the path.
GIT_REMOTE = re.compile(r"remote\..+\.url")
PLAIN_ADDRESS = re.compile(r"[^@?#]+|(ssh://)?[A-Za-z0-9._-]+@[^@?#]+")

#: The one step that needs the access: it fetches the commit and runs nothing
#: of it. Its commands are git and the shell's own, and the checkout is last.
FETCH_STEP = "fetch the commit"


def workflows_under(root):
    return sorted(p for d in WORKFLOW_DIRS for p in (root / d).rglob("*") if p.suffix in (".yml", ".yaml"))


def _read(text):
    """(document, faults): the document when it has the shape of a workflow."""
    try:
        found = workflow_yaml.read(text)
    except workflow_yaml.Unreadable as error:
        return None, [str(error)]
    jobs = found.get("jobs") if isinstance(found, dict) else None
    if not isinstance(jobs, dict) or not jobs or not all(isinstance(job, dict) for job in jobs.values()):
        return None, ["1: no jobs"]
    return found, []


def _named(node, key):
    """Every value under this key, at any depth."""
    if isinstance(node, list):
        return [value for item in node for value in _named(item, key)]
    if not isinstance(node, dict):
        return []
    return ([node[key]] if key in node else []) + [v for value in node.values() for v in _named(value, key)]


def _images(job):
    container = job.get("container", "")
    images = [container.get("image", "") if isinstance(container, dict) else container] if container else []
    services = job.get("services") or {}
    if not isinstance(services, dict):
        return images + [services]
    return images + [s.get("image", "") if isinstance(s, dict) else s for s in services.values()]


def foreign(text, allowed=None):
    """What this workflow takes from elsewhere without an entry in allowed."""
    allowed = ALLOWED if allowed is None else allowed
    document, faults = _read(text)
    if faults:
        return faults
    blocks = _named(document, "uses") + [i for job in document["jobs"].values() for i in _images(job)]
    names = [block.strip() if isinstance(block, str) else repr(block) for block in blocks]
    return [name for name in names if name not in allowed or not PINNED.fullmatch(name)]


KEEP = re.compile(re.escape("exec env -i " + " ".join(f'"{name}=${name}"' for name in KEPT)) + r"(?: [A-Za-z0-9_./=-]+)+")
FETCH_COMMAND = re.compile(r"git |\[ |\|\| |[{}] ?|echo |exit ")


def _reaches(node):
    """Whether an expression in this node opens an access of the runner."""
    if isinstance(node, dict):
        return any(_reaches(value) for value in node.values())
    if isinstance(node, list):
        return any(_reaches(value) for value in node)
    return any(re.search(r"token|secrets|toJSON", e, re.I) for e in re.findall(r"\$\{\{(.*?)\}\}", node, re.S))


def _step_faults(step, carried):
    name = step.get("name", "a step without a name")
    run = step.get("run", "")
    commands = [line.strip() for line in run.split("\n") if line.strip() and not line.strip().startswith("#")]
    if not commands:
        return [] if "uses" in step else [f"{name}: neither run nor uses"]
    if name == FETCH_STEP:
        if not all(FETCH_COMMAND.match(line) for line in commands) or not commands[-1].startswith("git checkout "):
            return [f"{name}: more than fetching the commit and checking it out"]
        return []
    found = []
    if not KEEP.fullmatch(commands[0]) or len(commands) != 1:
        found.append(f"{name}: does not begin and end with exec env -i and the names that stay")
    if carried or _reaches(step):
        found.append(f"{name}: an expression hands it an access")
    if "shell" in step:
        found.append(f"{name}: a shell of its own")
    return found


def _plain_settings(path):
    """Whether git can read this file and every setting in it is a plain one."""
    done = gitquery.in_tree(path.parent, "config", "--file", str(path), "--no-includes", "--null", "--list",
                            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=60)
    if done.returncode:
        return False
    for entry in done.stdout.decode("utf-8", "replace").split("\0")[:-1]:
        name, _, value = entry.partition("\n")
        if not (GIT_PLAIN.fullmatch(name) or GIT_REMOTE.fullmatch(name) and PLAIN_ADDRESS.fullmatch(value)):
            return False
    return True


def accesses_in(folder):
    """The files in this folder a program could take an access from, by path
    alone: what they hold is never part of the answer."""
    ssh = folder / ".ssh"
    # A link is named whatever it is called: its name says nothing about where it points.
    keys = [ssh] if ssh.is_symlink() else [
        p for p in ssh.rglob("*") if p.is_symlink() or not p.is_dir() and not (p.parent.name == ".ssh" and SSH_PLAIN.fullmatch(p.name))]
    settings = [p for pattern in GIT_SETTINGS for p in folder.glob(pattern) if not _plain_settings(p)]
    return [name for name in ACCESS_FILES if (folder / name).exists()] + sorted(str(p.relative_to(folder)) for p in keys + settings)


#: What lets a run count without a step, or leaves one out.
SKIPS = ("if", "continue-on-error")


def trigger_faults(text):
    """Why this workflow would not run the gate, whole, for every pull request."""
    document, faults = _read(text)
    if faults:
        return faults
    on = document.get("on")
    events = on if isinstance(on, dict) else dict.fromkeys(on if isinstance(on, list) else [on], "")
    if "pull_request" not in events:
        return ["no run for a pull request"]
    limits = events["pull_request"]
    found = [f"a pull request runs it only with {', '.join(limits) if isinstance(limits, dict) else limits}"] if limits else []
    gates = 0
    for name, job in document["jobs"].items():
        steps = [step for step in job.get("steps") or [] if isinstance(step, dict)]
        found += [f"{name}: {key}" for key in SKIPS if key in job]
        found += [f"{name}, {step.get('name', 'a step without a name')}: {key}" for step in steps for key in SKIPS if key in step]
        gates += sum(str(step.get("run", "")).endswith("bash werkzeug/ci.sh") for step in steps)
    return found + ([] if gates else ["no step runs werkzeug/ci.sh"])


def access_faults(text):
    """The steps that run code of the commit within reach of the access."""
    document, faults = _read(text)
    if faults:
        return faults
    found = ["a shell for every step"] if _named(document, "defaults") else []
    top = _reaches(document.get("env", {}))
    for name, job in document["jobs"].items():
        steps = job.get("steps")
        if not isinstance(steps, list) or not steps or not all(isinstance(step, dict) for step in steps):
            found.append(f"{name}: no steps to read")
            continue
        carried = top or any(_reaches(value) for key, value in job.items() if key != "steps")
        for step in steps:
            found += _step_faults(step, carried)
    return found
