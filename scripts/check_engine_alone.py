"""Builds and tests Oberon in a copy of the tree without Playground (the gate of Oberon X8).

Copies only `oberon/` and the workspace files to a temporary folder, takes `playground/*` off the list of members, runs the engine's tests there and then its
tool. Whatever the engine still took from the game would be missing. The copy uses the same Cargo.lock.
Run from the repository root:  python scripts/check_engine_alone.py
"""
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
FILES = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml"]
MEMBER = ', "playground/*"'


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="oberon-alone-") as tmp:
        copy = pathlib.Path(tmp)
        shutil.copytree(ROOT / "oberon", copy / "oberon")
        (copy / ".cargo").mkdir()
        for name in FILES:
            shutil.copy(ROOT / name, copy / name)
        manifest = (copy / "Cargo.toml").read_text(encoding="utf-8")
        if manifest.count(MEMBER) != 1:
            print(f"Cargo.toml no longer lists {MEMBER!r}; update this script")
            return 1
        (copy / "Cargo.toml").write_text(manifest.replace(MEMBER, ""), encoding="utf-8")
        # The build products go to the normal target folder, so a second run is quick.
        env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target" / "engine-alone"))
        for args in (["test", "--workspace"], ["run", "-q", "-p", "ob-cli", "--", "grow", "--days", "30"]):
            print("cargo", *args, flush=True)
            if subprocess.run(["cargo", *args], cwd=copy, env=env).returncode != 0:
                print("Oberon does NOT build and run without Playground")
                return 1
    print("OK: Oberon builds, passes its tests and runs its tool without Playground")
    return 0


if __name__ == "__main__":
    sys.exit(main())
