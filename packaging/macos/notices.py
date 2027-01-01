"""Write the license notices for every crate in the locked macOS build."""
import json
import pathlib
import re
import subprocess
import sys

TARGET = "aarch64-apple-darwin"
NAME = re.compile(r"(licen[cs]es?|notices?|copying|copyright|unlicense|patents)([._ -]|$)", re.I)
CODE = {".rs", ".c", ".h", ".cpp", ".js", ".json", ".toml"}


def cargo(*args):
    return subprocess.run(["cargo", *args, "--locked"], check=True, capture_output=True, text=True).stdout


tree = cargo("tree", "--target", TARGET, "--edges", "normal", "--prefix", "none", "--format", "{p}")
wanted = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
packages = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))["packages"]
chosen = [p for p in packages if (p["name"], "v" + p["version"]) in wanted and p["source"]]
if not chosen or len(chosen) != len(wanted) - 1:
    sys.exit("Incomplete package metadata")
out = ["Silicon for macOS (Apple Silicon): third-party notices"]
missing = []
for package in sorted(chosen, key=lambda p: (p["name"], p["version"])):
    label = f"{package['name']} {package['version']}"
    root = pathlib.Path(package["manifest_path"]).parent
    declared = root / package["license_file"] if package["license_file"] else None
    out += ["", "=" * 72, label, package["license"] or "See package license file",
            f"https://crates.io/crates/{package['name']}/{package['version']}"]
    count = 0
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.is_symlink() or path.suffix in CODE:
            continue
        if path != declared and not NAME.match(path.name) and path.parent.name.lower() not in ("license", "licenses"):
            continue
        out += ["", f"--- {path.relative_to(root)} ---", path.read_text("utf-8", "replace").rstrip()]
        count += 1
    if not count:
        missing.append(label)
if missing:
    sys.exit("No license text found for " + ", ".join(missing))
pathlib.Path(sys.argv[1]).write_text("\n".join(out) + "\n", "utf-8")
print(f"Third-party notices written for {len(chosen)} crates")
