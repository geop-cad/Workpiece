"""Builds the wheel: the Python package plus the two programs, built with cargo.

The wheel is platform specific but not Python specific (`py3-none-<platform>`): the programs are
plain executables in `workpiece/bin/`. Where they come from:

- `WORKPIECE_PREBUILT=<dir>`: copy `workpiece` and `workpiece-app` from there (CI builds them
  first, for the target it wants, and for macOS joins two architectures into one).
- otherwise `cargo build --release -p workpiece-cli -p workpiece-app` in the workspace: the
  repository's root when this folder is `hosts/python/` of a checkout, or `rust/` of an sdist.

`WORKPIECE_WHEEL_PLAT` sets the platform tag (`manylinux_2_28_x86_64`, `macosx_11_0_arm64`,
`macosx_10_13_universal2`, `win_amd64`); without it the building machine's own is used.
The version is the workspace's `version` in Cargo.toml, read here and nowhere else.
"""

import os
import re
import shutil
import subprocess
import sys

from setuptools import setup
from setuptools.command.build_py import build_py
from setuptools.command.sdist import sdist

try:
    from setuptools.command.bdist_wheel import bdist_wheel
except ImportError:  # setuptools older than 70.1
    from wheel.bdist_wheel import bdist_wheel

HERE = os.path.dirname(os.path.abspath(__file__))
EXE = ".exe" if sys.platform == "win32" else ""
PROGRAMS = ["workpiece", "workpiece-app"]
# What an sdist carries of the repository so that cargo can build it there.
# (Of the hosts only the programs: the Python layer is this folder, and the
# site is no part of the build.)
WORKSPACE = ["Cargo.toml", "Cargo.lock", "LICENSE-MIT", "LICENSE-APACHE", "README.md",
             "core", "lib", "ops", "cad", "hosts/app", "hosts/cli", "bench"]


def workspace() -> str:
    for path in (os.path.join(HERE, "..", ".."), os.path.join(HERE, "rust")):
        if os.path.isfile(os.path.join(path, "Cargo.toml")) and os.path.isdir(os.path.join(path, "hosts")):
            return os.path.normpath(path)
    raise SystemExit("the Rust workspace was not found above hosts/python/ or in rust/")


def version() -> str:
    with open(os.path.join(workspace(), "Cargo.toml")) as f:
        m = re.search(r'\[workspace\.package\][^\[]*?\nversion\s*=\s*"([^"]+)"', f.read())
    if not m:
        raise SystemExit("no [workspace.package] version in Cargo.toml")
    return m[1]


# What the wheel carries of each example: the scripts that build it and what they read or say,
# not what they build (the part files, sheets, pictures and films).
EXAMPLE_FILES = (".py", ".md", ".json", ".csv", ".txt")


def examples() -> str:
    """The examples' folder: the repository's of a checkout, this folder's own in an sdist."""
    for path in (os.path.join(HERE, "..", "..", "examples"), os.path.join(HERE, "examples")):
        if os.path.isfile(os.path.join(path, "index.json")):
            return os.path.normpath(path)
    raise SystemExit("the examples were not found above hosts/python/ or beside setup.py")


def copy_examples(dest: str) -> None:
    """The examples' scripts and notes into `dest`, a folder each, with the index that says what
    each is."""
    src = examples()
    os.makedirs(dest, exist_ok=True)
    shutil.copy(os.path.join(src, "index.json"), dest)
    for name in sorted(os.listdir(src)):
        folder = os.path.join(src, name)
        if not os.path.isdir(folder) or name.startswith(("_", ".")):
            continue
        for file in sorted(os.listdir(folder)):
            path = os.path.join(folder, file)
            if file.endswith(EXAMPLE_FILES) and os.path.isfile(path) and os.path.getsize(path) < 400_000:
                os.makedirs(os.path.join(dest, name), exist_ok=True)
                shutil.copy(path, os.path.join(dest, name, file))


def readme() -> str:
    path = os.path.join(HERE, "agent", "README.md")
    if os.path.isfile(path):
        return path
    raise SystemExit("agent/README.md was not found beside setup.py")


class BuildPy(build_py):
    def run(self):
        super().run()
        bin_dir = os.path.join(self.build_lib, "workpiece", "bin")
        os.makedirs(bin_dir, exist_ok=True)
        shutil.copy(readme(), os.path.join(self.build_lib, "workpiece", "README.md"))
        copy_examples(os.path.join(self.build_lib, "workpiece", "examples"))
        prebuilt = os.environ.get("WORKPIECE_PREBUILT")
        if prebuilt is None:
            root = workspace()
            print("building the programs with cargo (release)", flush=True)
            try:
                subprocess.check_call(
                    ["cargo", "build", "--release", "-p", "workpiece-cli", "-p", "workpiece-app"], cwd=root)
            except FileNotFoundError:
                raise SystemExit("cargo was not found: install Rust from https://rustup.rs to build from source")
            prebuilt = os.environ.get("CARGO_TARGET_DIR", os.path.join(root, "target")) + os.sep + "release"
        for name in PROGRAMS:
            shutil.copy(os.path.join(prebuilt, name + EXE), os.path.join(bin_dir, name + EXE))


class Wheel(bdist_wheel):
    def finalize_options(self):
        super().finalize_options()
        self.root_is_pure = False

    def get_tag(self):
        _, _, plat = super().get_tag()
        return "py3", "none", os.environ.get("WORKPIECE_WHEEL_PLAT", plat)


class Sdist(sdist):
    def make_release_tree(self, base_dir, files):
        super().make_release_tree(base_dir, files)
        root, dest = workspace(), os.path.join(base_dir, "rust")
        os.makedirs(dest, exist_ok=True)
        skip = shutil.ignore_patterns("target", ".git", "__pycache__", "*.wpc", "*.parts")
        for name in WORKSPACE:
            src = os.path.join(root, name)
            if os.path.isdir(src):
                shutil.copytree(src, os.path.join(dest, name), ignore=skip)
            else:
                shutil.copy(src, dest)
        # What the application carries of this layer: it includes these files by their path in
        # the repository (hosts/app/src/agent.rs), so they are at that path in rust/ too.
        layer = os.path.join(dest, "hosts", "python")
        os.makedirs(os.path.join(layer, "workpiece"), exist_ok=True)
        os.makedirs(os.path.join(layer, "agent"), exist_ok=True)
        for name in sorted(os.listdir(os.path.join(HERE, "workpiece"))):
            if name.endswith(".py"):
                shutil.copy(os.path.join(HERE, "workpiece", name), os.path.join(layer, "workpiece"))
        shutil.copy(readme(), os.path.join(layer, "agent", "README.md"))
        os.makedirs(os.path.join(base_dir, "agent"), exist_ok=True)
        shutil.copy(readme(), os.path.join(base_dir, "agent", "README.md"))
        copy_examples(os.path.join(base_dir, "examples"))


setup(version=version(), cmdclass={"build_py": BuildPy, "bdist_wheel": Wheel, "sdist": Sdist})
