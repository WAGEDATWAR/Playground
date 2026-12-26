#!/usr/bin/env python3
"""Enforce the workspace dependency rule (Architecture Blueprint v2.0 §1, §2, §23.15).

Fails if a workspace crate depends on a workspace crate outside its allowed set, if anything
depends on pg-app, if an Oberon crate (ob-*) depends on a Playground crate (pg-*), or if a forbidden
external crate appears in a crate that must not use it. Also checks that release builds keep integer
overflow checks on for every workspace crate (Blueprint §5.2, D-104).
Run from the repository root:  python scripts/check_deps.py
"""
import json
import subprocess
import sys
import tomllib

ALLOWED = {
    "ob-host": set(),
    "ob-host-os": {"ob-host"},
    "ob-canon": set(),
    "ob-kernel": {"ob-canon"},
    "ob-conformance": {"ob-kernel"},
    "ob-sample": {"ob-kernel", "ob-conformance"},   # the proof of the boundary: only ob-* crates, ever
    "ob-api": {"ob-kernel"},          # the hook point types a game declares its points with
    "ob-content": {"ob-canon", "ob-kernel", "ob-host", "ob-api"},
    "ob-script": {"ob-api", "ob-content", "ob-kernel", "ob-host", "ob-sample"},
    "pg-game": {"ob-canon", "ob-kernel", "ob-content", "ob-host", "pg-api",
                "ob-conformance"},
    "pg-api": {"ob-api"},
    "pg-script": {"pg-game", "pg-api", "ob-api", "ob-content", "ob-script"},
    "ob-persist": {"ob-content", "ob-kernel", "ob-host", "ob-sample"},
    "pg-persist": {"pg-game", "ob-content", "ob-host", "ob-persist"},
    "ob-runtime": {"ob-content", "ob-host", "ob-kernel", "ob-persist", "ob-script", "ob-sample"},
    "ob-ai": {"ob-canon", "ob-kernel", "ob-content", "ob-host"},
    "ob-ui-model": {"ob-host"},
    "ob-cli": {"ob-ai", "ob-api", "ob-content", "ob-host", "ob-host-os", "ob-kernel", "ob-persist",
               "ob-sample"},      # `ob` itself is the tool of the sample game
    "pg-ui-model": {"pg-game", "ob-host", "ob-ui-model"},
    "pg-runtime": {"pg-game", "ob-content", "pg-script", "pg-persist", "ob-ai",
                   "pg-ui-model", "ob-host", "ob-runtime"},
    "pg-render": {"pg-ui-model"},
    "pg-app": {"pg-runtime", "pg-render", "ob-host-os", "pg-ui-model", "ob-host", "pg-game",
              "ob-content", "ob-ai"},
    "pg-cli": {"ob-cli", "pg-runtime", "ob-host-os", "pg-game", "ob-content", "pg-persist", "ob-host",
               "ob-ai", "pg-script", "pg-api"},
}

# No Oberon crate may depend on a Playground crate (ED-016). The split emptied this list (Oberon X8) and it stays
# empty: an entry here means the engine no longer builds alone.
KNOWN_VIOLATIONS = set()

# External crates that only specific workspace crates may use.
RESTRICTED = {
    "mlua": {"ob-script"},          # all Luau access goes through ScriptVm in ob-script
    "wgpu": {"pg-render", "pg-app"},
    "winit": {"pg-render", "pg-app"},
    "egui": {"pg-app"},
    "rfd": {"ob-host-os"},          # native file dialogs live behind the Dialogs trait
    "rand": {"pg-cli"},             # never in the deterministic core or runtime logic
}


def overflow_check_errors(manifest: dict, names: set) -> list:
    """Release builds must stop on an integer overflow in our own crates, not wrap (Blueprint §5.2)."""
    release = manifest.get("profile", {}).get("release", {})
    errors = []
    if release.get("overflow-checks") is not True:
        errors.append("Cargo.toml: [profile.release] must set overflow-checks = true")
    for name, override in release.get("package", {}).items():
        if name.split("@")[0] in names and override.get("overflow-checks") is False:
            errors.append(f"Cargo.toml: overflow-checks must stay on in release builds for {name}")
    return errors


def main() -> int:
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"], text=True))
    names = {p["name"] for p in meta["packages"]}
    errors = []
    violations = set()

    for pkg in meta["packages"]:
        name = pkg["name"]
        if name not in ALLOWED:
            errors.append(f"{name}: not listed in scripts/check_deps.py ALLOWED (add it deliberately)")
            continue
        for dep in pkg["dependencies"]:
            dname = dep["name"]
            if dname in names:
                if name.startswith("ob-") and dname.startswith("pg-"):
                    violations.add((name, dname))
                if dname == "pg-app":
                    errors.append(f"{name}: nothing may depend on pg-app")
                elif dname not in ALLOWED[name]:
                    errors.append(f"{name}: forbidden workspace dependency on {dname}")
            elif dname in RESTRICTED and name not in RESTRICTED[dname]:
                errors.append(f"{name}: external crate '{dname}' is restricted to {sorted(RESTRICTED[dname])}")

    for name, dname in sorted(violations - KNOWN_VIOLATIONS):
        errors.append(f"{name}: an Oberon crate may not depend on a Playground crate ({dname})")
    for name, dname in sorted(KNOWN_VIOLATIONS - violations):
        errors.append(f"{name} no longer depends on {dname}: remove it from KNOWN_VIOLATIONS")

    for name in ALLOWED:
        if name not in names:
            errors.append(f"{name}: listed in ALLOWED but missing from the workspace")

    with open("Cargo.toml", "rb") as f:
        errors += overflow_check_errors(tomllib.load(f), names)

    # The Luau binding must be built without native code generation or other numeric-risk features
    # (Blueprint §23.4; spike question 2).
    try:
        tree = subprocess.check_output(
            ["cargo", "tree", "-p", "ob-script", "-e", "features", "-i", "mlua"], text=True)
        for bad in ("luau-jit", "luau-vector4"):
            if f'mlua feature "{bad}"' in tree:
                errors.append(f"mlua feature '{bad}' must not be enabled (determinism)")
    except subprocess.CalledProcessError as e:
        errors.append(f"cargo tree failed while checking mlua features: {e}")

    if errors:
        print("Dependency rule violations:")
        for e in errors:
            print("  - " + e)
        return 1
    print(f"dependency rule OK ({len(names)} crates, {len(violations)} Oberon exception(s) left)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
