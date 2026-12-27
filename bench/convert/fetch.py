#!/usr/bin/env python3
"""Fetches the files `run.py` is run over, from the public projects they are
in, at the commits below, and lists them: `fetch.py FOLDER`, which gets
about 1.4 GB and FOLDER/list.json. The files are their authors' own, under
the licences named here: they are not in this repository."""
import json, os, random, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

# Project: its commit, its licence, and how many files of each kind.
PROJECTS = {
    "adafruit/Adafruit_CAD_Parts": ("0be074c1c4855bdb660f1d18809d5897756d6f3c", "MIT", {"f3d": 150, "f3z": 19}),
    "adafruit/Adafruit_Learning_System_Guides": ("918dbd766a3613a368e17561368c9a0390a4f087", "MIT", {"f3d": 33, "f3z": 4}),
    "VoronDesign/VoronUsers": ("8e5067f4f6457da8a552983dd210ec48c40be2ca", "GPL-3.0", {"f3d": 60, "f3z": 13, "sldprt": 21, "sldasm": 1, "x_t": 1}),
    "VoronDesign/Voron-Trident": ("7fcb3257a3063225934d9608f82037aa6587d844", "GPL-3.0", {"f3d": 20}),
    "foostan/crkbd": ("1747b2623b018a7b5acc6d1f7e316debad96a727", "MIT or CC-BY-4.0", {"f3d": 1, "f3z": 1}),
    "AlexanderKoch-Koch/low_cost_robot": ("0602b0c1e6a67d8f6ab96f81d1378639018d98af", "MIT", {"f3z": 2}),
    "BCN3D/BCN3D-Moveo": ("0866a92501277636f76000a195d8a16d44b5b476", "MIT", {"sldprt": 87, "sldasm": 23}),
    "SebastianEggert/OpenWorkstation_hardware": ("d0669b64a01a182b8d977d9daba7d86911306e9d", "CC-BY-SA-4.0", {"sldprt": 110, "sldasm": 20}),
    "machineagency/jubilee": ("c877bd2e889560c83da2a68479641a4f7f0d9b83", "CC-BY-4.0", {"sldprt": 110, "sldasm": 20}),
    "wilsonlab/CAD-Files": ("753a1c468308fd42b9316ac50fdf15caebcb9811", "MIT", {"sldprt": 41, "sldasm": 4}),
}
# cadmpeg's own test files: one trait each, mostly.
CONTROLS = ("cadmpeg/cadmpeg", "31ba949dd8a5b5a1de640d202f80e420a94c2fa0")
KINDS = ("f3d", "f3z", "sldprt", "prt")


def git(folder, *args, **more):
    env = {**os.environ, "GIT_LFS_SKIP_SMUDGE": "1", "GIT_TERMINAL_PROMPT": "0"}
    return subprocess.run(["git", "-C", folder, "-c", "gc.auto=0", *args], check=True, capture_output=True, text=True, env=env, **more).stdout


def files(root, project, commit, choose):
    """Checks out of `project` the files `choose` picks of all its names."""
    folder = os.path.join(root, project.replace("/", "__"))
    os.makedirs(folder, exist_ok=True)
    git(folder, "init", "-q")
    git(folder, "fetch", "-q", "--depth", "1", "--filter=blob:none", f"https://github.com/{project}", commit)
    # (What is left out is fetched as it is needed, from here.)
    git(folder, "config", "remote.origin.url", f"https://github.com/{project}")
    git(folder, "config", "remote.origin.promisor", "true")
    names = choose([n for n in git(folder, "ls-tree", "-r", "-z", "--name-only", commit).split("\0") if n])
    git(folder, "--literal-pathspecs", "checkout", commit, "--pathspec-from-file=-", "--pathspec-file-nul", input="\0".join(names))
    return [(n, os.path.join(folder, n)) for n in names]


def ending(name):
    return name.lower().rsplit(".", 1)[-1]


def real(root, project):
    commit, licence, want = PROJECTS[project]

    def choose(names):
        picked = []
        for kind, n in want.items():
            of = sorted(f for f in names if ending(f) == kind and not os.path.basename(f).startswith("~$"))
            random.Random(7).shuffle(of)
            picked += of[:n]
        return picked

    return [{"path": p, "set": "real", "project": project, "licence": licence} for _, p in files(root, project, commit, choose)]


def controls(root):
    got = files(root, *CONTROLS, lambda names: [n for n in names if n == "corpus/manifest.toml" or n.startswith(("corpus/f3d/", "corpus/sldprt/", "corpus/nist-pmi/"))])
    beside = {n.rsplit(".", 1)[0]: p for n, p in got if ending(n) == "step"}
    out = []
    for n, p in got:
        if ending(n) in KINDS:
            nist = "nist-pmi" in n
            of = {"path": p, "set": "nist" if nist else "controls", "project": CONTROLS[0], "licence": "public domain (NIST)" if nist else "CC0-1.0"}
            out.append(of | ({"step": beside[n.rsplit(".", 1)[0]]} if n.rsplit(".", 1)[0] in beside else {}))
    return out


def main():
    root = os.path.abspath(sys.argv[1])
    with ThreadPoolExecutor(4) as pool:
        jobs = [pool.submit(real, root, p) for p in PROJECTS] + [pool.submit(controls, root)]
        found = [f for j in jobs for f in j.result()]
    random.Random(1).shuffle(found)
    with open(os.path.join(root, "list.json"), "w") as out:
        json.dump(found, out, indent=1)
    print(len(found), "files")


if __name__ == "__main__":
    main()
