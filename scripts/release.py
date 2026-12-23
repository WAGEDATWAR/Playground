#!/usr/bin/env python3
"""Release packages and release notes (docs/BUILDING.md, "Releases"; Blueprint section 24).

    release.py package --version m2.8 --out dist     zip the release build of this machine's platform
    release.py verify dist/playground-m2.8-linux-x86_64.zip
                                                     unpack it somewhere else and run the game's smoke test
    release.py notes --version m2.8 --dist dist      write dist/RELEASE_NOTES.md and dist/SHA256SUMS.txt

`package` expects `cargo build --release --locked -p pg-app -p pg-cli` to have been run. `notes` reads every
`bench-<platform>.json` (made by `pg bench`) and package in the folder. .github/workflows/release.yml runs all of
them; nothing here publishes anything. Standard library only.
"""
import argparse
import hashlib
import json
import pathlib
import platform
import re
import subprocess
import sys
import tempfile
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
PLATFORMS = {
    "windows-x86_64": ("Windows 10 / 11 (x86-64)", "x86_64-pc-windows-msvc"),
    "linux-x86_64": ("Linux (x86-64)", "x86_64-unknown-linux-gnu"),
    "macos-arm64": ("macOS (Apple silicon)", "aarch64-apple-darwin"),
}
LICENCE_FILE = re.compile(
    r"^((licen[cs]e|copying|notice|copyright|unlicense|ofl|ufl)([-_.].*)?|.*[-_.]licen[cs]e(\.(txt|md))?)$", re.I
)
CODE = {".rs", ".py", ".toml", ".json", ".c", ".h", ".cpp", ".sh", ".js", ".html"}
REPO = "https://github.com/WAGEDATWAR/Playground"


def fail(message):
    sys.exit(f"release.py: {message}")


def check_version(version):
    """A tag name goes into file names and links, so only plain characters are allowed."""
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", version):
        fail(f"'{version}' cannot be used as a release name")
    return version


def this_platform():
    system = {"Windows": "windows", "Linux": "linux", "Darwin": "macos"}.get(platform.system())
    arch = {"amd64": "x86_64", "x86_64": "x86_64", "arm64": "arm64", "aarch64": "arm64"}.get(platform.machine().lower())
    name = f"{system}-{arch}"
    if name not in PLATFORMS:
        fail(f"no release package is defined for {name}")
    return name


def output(*command):
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE).stdout.decode("utf-8")


# --- package -------------------------------------------------------------------------------------------------


def shipped_crates(metadata):
    """The third-party packages linked into pg-app: its normal dependencies, followed all the way down."""
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    todo = [i for i, p in packages.items() if p["name"] == "pg-app"]
    seen = set(todo)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            # Build dependencies count too: mlua-sys compiles Luau out of one (luau0-src) into the game.
            if any(k["kind"] != "dev" for k in dep["dep_kinds"]) and dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    found = (packages[i] for i in seen)
    return sorted((p for p in found if p["source"]), key=lambda p: (p["name"], p["version"]))


def licence_texts(folder):
    for path in sorted(folder.rglob("*")):
        if path.is_file() and LICENCE_FILE.match(path.name) and path.suffix.lower() not in CODE:
            yield path.read_text(encoding="utf-8", errors="replace").strip()


def third_party_notices(metadata):
    crates = shipped_crates(metadata)
    texts = {}
    lines = ["Third-party software in this package", "=" * 36, ""]
    for p in crates:
        name = f"{p['name']} {p['version']}"
        lines.append(f"{name}  ({p.get('license') or 'see its licence text'})  {p.get('repository') or ''}".rstrip())
        for text in licence_texts(pathlib.Path(p["manifest_path"]).parent):
            texts.setdefault(text, []).append(name)
    for text, names in texts.items():
        lines += ["", "-" * 100, "Used by: " + ", ".join(dict.fromkeys(names)), "", text]
    return "\n".join(lines) + "\n"


def player_readme(version, commit, plat):
    steps = {
        "windows": "Unzip the whole folder, open it and run Playground.exe.\n"
        "The game is not code-signed yet, so Windows may show \"Windows protected your PC\":\n"
        "choose More info, then Run anyway.",
        "linux": "Unzip the whole folder, open a terminal in it and run ./Playground\n"
        f"It needs a Vulkan driver and glibc {platform.libc_ver()[1] or '(see release notes)'} or newer.",
        "macos": "Unzip the whole folder, open a terminal in it and run:\n"
        "    xattr -dr com.apple.quarantine .\n"
        "    ./Playground\n"
        "The first command is needed because the game is not signed or notarized yet.",
    }[plat.split("-")[0]]
    return f"""Playground {version} for {PLATFORMS[plat][0]}
Built from commit {commit}
{REPO}/releases/tag/{version}

This is a pre-alpha build: saves and scripts may stop working in a later version.

{steps}

Keep the program next to its data folder; it does not start without it.
Saves and settings are kept in your user folder, not here, so you can delete this folder at any time.

data/base            the base game's content
packs/cookbook       sample content packs (install one from the Mods screen)
api                  the script API reference and editor definitions for pack authors
"""


def package(args):
    version, plat = check_version(args.version), this_platform()
    exe = ".exe" if plat.startswith("windows") else ""
    release = ROOT / "target" / "release"
    game, tool = release / f"pg-app{exe}", release / f"pg{exe}"
    for f in (game, tool):
        if not f.is_file():
            fail(f"{f} is missing; run: cargo build --release --locked -p pg-app -p pg-cli")
    metadata = json.loads(
        output("cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", PLATFORMS[plat][1])
    )
    texts = {
        "README.txt": player_readme(version, output("git", "rev-parse", "HEAD").strip(), plat),
        "LICENSE.txt": (ROOT / "LICENSE").read_text(encoding="utf-8"),
        "THIRD-PARTY-NOTICES.txt": third_party_notices(metadata),
        "api/API.md": output(str(tool), "api", "docs"),
        "api/pg.d.luau": output(str(tool), "api", "docs", "--luau"),
    }
    # Only tracked files ship, so nothing left lying in the work folder can slip in.
    tracked = output("git", "ls-files", "-z", "data/base", "packs/cookbook").split("\0")
    files = {name: (ROOT / name).read_bytes() for name in tracked if name}
    files.update({name: text.replace("\r\n", "\n").encode("utf-8") for name, text in texts.items()})
    files[f"Playground{exe}"] = game.read_bytes()

    folder = f"playground-{version}-{plat}"
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    target = out / f"{folder}.zip"
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name in sorted(files):
            info = zipfile.ZipInfo(f"{folder}/{name}")
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3  # Unix, so the permission bits below are kept
            info.external_attr = (0o100755 if name.startswith("Playground") else 0o100644) << 16
            z.writestr(info, files[name])
    print(f"{target}  ({target.stat().st_size / 1e6:.1f} MB, {len(files)} files)")


# --- verify --------------------------------------------------------------------------------------------------


def verify(args):
    """Runs the packaged game from a folder outside the repository, so a missing file cannot go unnoticed."""
    archive = pathlib.Path(args.package).resolve()
    with tempfile.TemporaryDirectory() as tmp:
        with zipfile.ZipFile(archive) as z:
            for info in z.infolist():
                path = pathlib.Path(z.extract(info, tmp))
                path.chmod(info.external_attr >> 16 & 0o777)
        folder = pathlib.Path(tmp) / archive.stem
        game = next(folder.glob("Playground*"), None)
        if game is None:
            fail("the package has no game in it")
        subprocess.run([str(game), "--smoke"], cwd=tmp, check=True, stdout=subprocess.DEVNULL, timeout=300)
        # And with a sample pack, as the README offers them.
        pack = folder / "packs" / "cookbook" / "caffeine"
        subprocess.run(
            [str(game), "--smoke", "--pack", str(pack)], cwd=tmp, check=True, stdout=subprocess.DEVNULL, timeout=300
        )
    print(f"{archive.name}: unpacked and ran the smoke test")


# --- notes ---------------------------------------------------------------------------------------------------


def milliseconds(value):
    return f"{value:,.0f}" if value >= 100 else f"{value:,.1f}"


def label(target):
    """What a benchmark does, without the suggestion number some of them carry."""
    return re.sub(r" \(S-\d+\)$", "", target["what"])


def bench_cell(row):
    if row is None:
        return "-"
    if not row["ran"]:
        return "failed to run"
    cell = milliseconds(row["median_ms"])
    if not row["ok"]:
        cell += " (over budget)"
    if row.get("baseline_median_ms"):
        cell += f" ({(row['median_ms'] / row['baseline_median_ms'] - 1) * 100:+.0f}%)"
    return cell


def performance_section(reports, previous):
    """`reports` maps a platform to its `pg bench` report."""
    names = [p for p in PLATFORMS if p in reports]
    rows = {p: {t["id"]: t for t in reports[p]["targets"]} for p in names}
    targets = list({t["id"]: t for p in names for t in reports[p]["targets"]}.values())
    lines = ["## Performance", "", "Median time in milliseconds; lower is better."]
    compared = any(t.get("baseline_median_ms") for r in rows.values() for t in r.values())
    if compared:
        lines[-1] += f" Percentages compare with {previous or 'the previous release'}."
    head = [PLATFORMS[p][0].split(" (")[0].replace(" 10 / 11", "") for p in names]
    lines += ["", "| Benchmark | " + " | ".join(head) + " | Budget |", "| --- |" + " ---: |" * (len(names) + 1)]
    for t in targets:
        cells = [bench_cell(rows[p].get(t["id"])) for p in names]
        budget = milliseconds(t["budget_ms"]) if t["budget_ms"] else "-"
        lines.append(f"| {label(t)} | {' | '.join(cells)} | {budget} |")
    ticking = [t for t in targets if any((rows[p].get(t["id"]) or {}).get("tick_ms") for p in names)]
    if ticking:
        lines += ["", "Cost of one simulation tick, in milliseconds (100 are available at normal speed):", ""]
        lines += ["| Benchmark | " + " | ".join(head) + " |", "| --- |" + " ---: |" * len(names)]
        for t in ticking:
            costs = [(rows[p].get(t["id"]) or {}).get("tick_ms") for p in names]
            lines.append(f"| {label(t)} | " + " | ".join("-" if c is None else f"{c:.3f}" for c in costs) + " |")
    lines += ["", "Measured on GitHub's shared build machines, so differences of 10 to 20% are noise:", ""]
    for p, name in zip(names, head):
        r = reports[p]
        lines.append(f"- {name}: {r['cpu']}, {r['threads']} threads, median of {r['targets'][0]['runs']} runs")
    lines += ["", "The full reports are attached as `bench-*.json`."]
    return "\n".join(lines)


def notes(args):
    version, dist = check_version(args.version), pathlib.Path(args.dist)
    packages = {p: dist / f"playground-{version}-{p}.zip" for p in PLATFORMS}
    reports = {p: dist / f"bench-{p}.json" for p in PLATFORMS}
    missing = [f.name for f in [*packages.values(), *reports.values()] if not f.is_file()]
    if missing:
        fail("not every platform is complete, missing: " + ", ".join(missing))
    reports = {p: json.loads(f.read_text(encoding="utf-8")) for p, f in reports.items()}
    broken = [f"{t['id']} on {p}" for p, r in reports.items() for t in r["targets"] if not t["ran"]]
    if broken:
        fail("benchmarks failed to run: " + ", ".join(broken))

    lines = ["Pre-alpha build of Playground. Saves and scripts may stop working in a later version.", ""]
    lines += ["## Downloads", "", "| System | Package | Size |", "| --- | --- | ---: |"]
    for p, f in packages.items():
        link = f"{REPO}/releases/download/{version}/{f.name}"
        lines.append(f"| {PLATFORMS[p][0]} | [{f.name}]({link}) | {f.stat().st_size / 1e6:.1f} MB |")
    lines += ["", "Unzip and run; `README.txt` inside has the steps for each system. The builds are not signed yet, so"]
    lines[-1] += " Windows and macOS ask before the first start. Checksums are in `SHA256SUMS.txt`."
    lines += ["", performance_section(reports, args.previous), ""]
    (dist / "RELEASE_NOTES.md").write_text("\n".join(lines), encoding="utf-8", newline="\n")
    sums = [f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in packages.values()]
    (dist / "SHA256SUMS.txt").write_text("".join(sums), encoding="utf-8", newline="\n")
    print(f"wrote {dist / 'RELEASE_NOTES.md'} and SHA256SUMS.txt")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)
    c = commands.add_parser("package")
    c.add_argument("--version", required=True)
    c.add_argument("--out", default="dist")
    c.set_defaults(run=package)
    c = commands.add_parser("verify")
    c.add_argument("package")
    c.set_defaults(run=verify)
    c = commands.add_parser("notes")
    c.add_argument("--version", required=True)
    c.add_argument("--dist", default="dist")
    c.add_argument("--previous", help="the release the benchmark percentages compare with")
    c.set_defaults(run=notes)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
