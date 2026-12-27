"""Create local host notices from checked Cargo archives. Run with python3 -B."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT.parent / "tools/licenses"))
import generate as licenses


def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, text=True)


def build(label, selected, dest, packages, checksums, target):
    texts = licenses.Texts()
    lines = [
        "RONIN | THIRD-PARTY NOTICES | " + label,
        "Local candidate for " + target,
        "Normal Cargo dependencies excluding procedural macros.",
        "Square brackets refer to the appendix. Alternative texts are retained.",
        "Review attribution and redistribution rights before any public release.",
        "",
    ]
    missing = []
    supplemental = []
    upstream = ROOT / "notices/upstream"
    source = json.loads((upstream / "index.json").read_text())
    docs = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip()) / "share/doc/rust/licenses"
    for key in sorted(selected):
        p = packages[key]
        name, version = key
        refs = licenses.read_crate(p, checksums[key], texts)
        lines += ["", f"{name} {version} | {p['license'] or 'see license file'}",
                  f"https://crates.io/crates/{name}/{version}", "SHA-256 " + checksums[key]]
        local = Path(p["manifest_path"]).parent
        if p["license_file"]:
            file = (local / p["license_file"]).resolve()
            if file.is_file() and file.is_relative_to(local):
                refs[str(file.relative_to(local))] = texts.add(file.read_text())
        title = f"{name} {version}"
        if title in source:
            info = source[title]
            ref = info["sha256"]
            data = (upstream / (ref + ".txt")).read_bytes()
            assert hashlib.sha256(data).hexdigest() == ref
            vcs = json.loads((local / ".cargo_vcs_info.json").read_text())
            assert "/" + vcs["git"]["sha1"] + "/" in info["url"]
            refs["LICENSE (upstream " + info["url"] + ")"] = texts.add(data.decode())
        if name in ("gilrs", "gilrs-core", "epaint_default_fonts", "rquickjs-sys"):
            for pattern in ["fonts/*.txt", "quickjs/LICENSE", "SDL_GameControllerDB/LICENSE"]:
                for nested in local.glob(pattern):
                    refs[str(nested.relative_to(local))] = texts.add(nested.read_text())
        if name in ("gilrs", "gilrs-core"):
            refs["LICENSE (Apache 2.0 standard text, rust-docs)"] = texts.add((docs / "Apache-2.0.txt").read_text())
            lines.append("  " + (local.parent / "gilrs-0.11.2/src/lib.rs").read_text().splitlines()[0].lstrip("/ "))
            supplemental.append(title)
        if name.startswith("objc2") or name in ("dispatch", "dispatch2", "block2"):
            if title not in source:
                # These releases give an SPDX expression but do not include
                # the MIT text. List credits and include the project notice
                # from the last archived revision that contained the text.
                old = source["objc2 0.5.3"]
                data = (upstream / (old["sha256"] + ".txt")).read_text()
                refs["LICENSE (MIT, Steven Sheldon, " + old["url"] + ")"] = texts.add(data)
                supplemental.append(title)
        if title in supplemental:
            lines.append("  Cargo authors: " + ", ".join(a.split("<")[0].strip() for a in p["authors"]))
            lines.append("  Supplemental text. Confirm attribution before public distribution.")
        if not any(n.lower().startswith(("licen", "copying", "unlicense")) for n in refs):
            lines += ["  No root license text in this archive. Check the upstream distribution."]
            missing.append(f"{name} {version}")
        lines += ["  " + file + " " + refs[file] for file in sorted(refs)]
    lines += ["", licenses.rust_notices(texts), "", "LICENSE TEXTS AND ATTRIBUTIONS", "", texts.render()]
    (dest / (label + ".txt")).write_text("\n".join(lines) + "\n")
    return {"count": len(selected), "missing_text": missing, "supplemental_review": supplemental}


def main():
    dest = Path(sys.argv[1])
    dest.mkdir(parents=True, exist_ok=True)
    target = subprocess.check_output(["rustc", "-vV"], text=True).split("host: ")[1].splitlines()[0]
    meta = json.loads(cargo("metadata", "--format-version=1", "--locked", "--offline", "--filter-platform", target))
    checksums = licenses.locked(ROOT / "Cargo.lock")
    packages = {(p["name"], p["version"]): p for p in meta["packages"] if p["source"]}
    groups = {}
    for name in ["ronin-player", "ronin-cli"]:
        extra = ["--no-default-features", "--features", "desktop,script"] if name == "ronin-player" else []
        tree = cargo("tree", "-p", name, "--offline", "--locked", "--target", target,
                     "--prefix", "none", "-e", "normal,no-proc-macro", *extra)
        found = set(re.findall(r"^([\w-]+) v(\S+)", tree, re.M))
        assert any(k == name for k, _ in found)
        assert not any(k for k in found - packages.keys() if not k[0].startswith("ronin-"))
        groups[name] = found & packages.keys()
    runtime = groups["ronin-player"]
    sdk = runtime | groups["ronin-cli"]
    print(json.dumps({k: build(k, v, dest, packages, checksums, target)
                      for k, v in [("player", runtime), ("sdk", sdk)]}))


if __name__ == "__main__":
    main()
