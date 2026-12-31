"""Puts together the folder testers get: the app, some samples, the guide, and the licenses of
every library inside it.

python tools/package.py <the app> <the program that makes the samples> <target> <folder>
"""

import json
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
# The other samples use somebody's own files.
SAMPLES = ["M1", "M2", "M5"]


def licenses(target):
    """The license of every library that ends up in the app, as one text."""

    def cargo(*args):
        return subprocess.run(["cargo", *args], cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout

    tree = cargo("tree", "-e", "normal", "--target", target, "-p", "live-animator", "--prefix", "none", "--format", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    packages = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", target))["packages"]
    texts, summary, without = {}, [], []
    for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
        if p["source"] is None or (p["name"], "v" + p["version"]) not in used:
            continue
        name = f"{p['name']} {p['version']}"
        summary.append(f"{name}: {p['license']}" + (f", {p['repository']}" if p["repository"] else ""))
        folder = pathlib.Path(p["manifest_path"]).parent
        # A library kept with others may leave its license at the top.
        for place in [folder, *list(folder.parents)[:3]]:
            files = [f for f in sorted(place.iterdir()) if f.is_file() and f.name.lower().startswith(("license", "licence", "copying", "copyright", "notice", "unlicense"))]
            if files or (place / ".git").exists() or place.parent.name == "src":
                break
        # Fonts have licenses of their own.
        files += [f for f in sorted(folder.rglob("*.txt")) if f.name.lower().startswith(("ofl", "ufl", "hack-", "emoji-"))]
        for f in files:
            texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append(name)
        if not files:
            without.append(name)
    if len(summary) < 100:
        sys.exit(f"Only {len(summary)} libraries were found, so something is wrong.")
    own = (ROOT / "THIRD_PARTY.md").read_text(encoding="utf-8")
    line = "\n\n" + "=" * 80 + "\n"
    out = "Live Animator is built with these libraries. Their license texts follow.\n\n" + "\n".join(summary)
    out += line + own
    for name, file in [("Inter, the app's font", "OFL-Inter.txt"), ("Phosphor, the app's icons", "MIT-Phosphor.txt")]:
        text = (ROOT / "crates/app/assets/fonts" / file).read_text(encoding="utf-8").strip()
        texts.setdefault(text, []).append(name)
    for text, names in sorted(texts.items(), key=lambda t: t[1][0]):
        out += line + ", ".join(names) + "\n\n" + text
    print(f"{len(summary)} libraries, {len(texts)} license texts")
    if without:
        # These all use licenses that others here do include.
        print(f"{len(without)} have no text of their own")
        out += line + "These name their license but don't include its text. It's the same as in the others here:\n\n" + ", ".join(without)
    return out + "\n"


def main(app, maker, target, to):
    to = pathlib.Path(to).resolve() / "Live Animator"
    # Never adds to what's already there.
    to.mkdir(parents=True)
    app = pathlib.Path(app).resolve()
    shutil.copy(app, to / ("Live Animator" + app.suffix))
    for f in (ROOT / "docs/testers").iterdir():
        shutil.copy(f, to)
    for name in SAMPLES:
        subprocess.run([pathlib.Path(maker).resolve(), "unused", to / "Samples", name], check=True)
    (to / "Licenses.txt").write_text(licenses(target), encoding="utf-8")
    for f in sorted(to.rglob("*")):
        if f.is_file():
            print(f"{f.stat().st_size / 1e6:8.2f} MB  {f.relative_to(to)}")


if __name__ == "__main__":
    main(*sys.argv[1:])
