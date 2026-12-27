#!/usr/bin/env python3
"""Offline Ronin Forge notices. Python 3.11+, Cargo, Rust documentation and npm."""
import argparse
import hashlib
import html
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
TARGET = "aarch64-apple-darwin"
DYLIBS = {"/usr/lib/libSystem.B.dylib", "/usr/lib/libiconv.2.dylib"}
NOTICES = ROOT / "THIRD_PARTY_NOTICES.txt"
REPORT = ROOT / "docs/licenses.md"
HEAD = "<!-- BEGIN CARGO REPORT -->"
TAIL = "<!-- END CARGO REPORT -->"
FILE = re.compile(r"^(?:licen[sc]e|notices?|unlicense|copyright|copying|authors)(?:$|[-_.])", re.I)
GROUPS = ("CPU", "Build", "GPU", "Dev", "Other")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True, encoding="utf-8").strip()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def locked(path):
    packages = tomllib.loads((ROOT / path).read_text(encoding="utf-8"))["package"]
    result = {}
    for pkg in packages:
        if "source" not in pkg:
            continue
        key = pkg["name"], pkg["version"]
        require(key not in result and pkg["source"].startswith("registry+"), f"check source {key}")
        result[key] = pkg["checksum"]
    return result


def categories(ids):
    def tree(edges, *args):
        text = run("cargo", "tree", "--offline", "--locked", "--target", TARGET,
                   "--prefix", "none", "--edges", edges, *args)
        keys = set(re.findall(r"^([\w-]+) v(\S+)", text, re.M))
        require(any(name == "ronin-cli" for name, _ in keys), "missing CLI")
        return keys & ids

    cpu = tree("normal,no-proc-macro", "-p", "ronin-cli")
    build = tree("normal,build", "-p", "ronin-cli")
    gpu = tree("normal,build", "-p", "ronin-cli", "--features", "gpu")
    dev = tree("normal,build,dev", "--workspace", "--all-features")
    require(cpu and cpu <= build <= gpu <= dev, "inconsistent Cargo trees")
    parts = [cpu, build - cpu, gpu - build, dev - gpu, ids - dev]
    return {item: group for group, keys in zip(GROUPS, parts) for item in keys}


class Texts:
    """Keep every distinct attribution. Only whitespace and line endings are normalized."""

    def __init__(self):
        self.texts = {}

    def add(self, data):
        body = "\n".join(line.rstrip() for line in data.splitlines()).strip("\n")
        require(body and "\x00" not in body, "missing or invalid notice")
        key = digest(body.encode())[:20]
        require(self.texts.setdefault(key, body) == body, "text ID collision")
        return "[" + key + "]"

    def render(self):
        return "\n\n".join(f"[{key}]\n{self.texts[key]}" for key in sorted(self.texts))


def read_crate(pkg, checksum, texts):
    folder = Path(pkg["manifest_path"]).parent
    ident = f"{pkg['name']}-{pkg['version']}"
    archive = folder.parents[2] / "cache" / folder.parent.name / (ident + ".crate")
    require(digest(archive.read_bytes()) == checksum, f"crate checksum mismatch: {ident}")
    refs = {}
    with tarfile.open(archive, "r:gz") as tar:
        for f in tar:
            name = f.name.removeprefix(ident + "/")
            if not f.isfile() or "/" in name or not FILE.match(name):
                continue
            raw = tar.extractfile(f).read()
            require((folder / name).read_bytes() == raw, f"changed local notice {ident}/{name}")
            refs[name] = texts.add(raw.decode("utf-8-sig"))
    return refs


def rust_notices(texts):
    channel = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    require(run("rustc", "-V").split()[1] == channel, "unexpected Rust version")
    docs = Path(run("rustc", "--print", "sysroot")) / "share/doc/rust"
    source = (docs / "COPYRIGHT-library.html").read_text(encoding="utf-8")
    source = source.split("<body>", 1)[1].split("</body>", 1)[0]
    # The Rust release lists source exceptions and all targets' library
    # dependencies. Preserve their notices, factoring out repeated <pre> blocks.
    source = re.sub(r"<pre>(.*?)</pre>", lambda m: texts.add(html.unescape(m[1])),
                    source, flags=re.S)
    require("<pre" not in source and "Notices:" in source, "new rust-docs layout")
    lines = [f"Rust standard library {channel} | COPYRIGHT-library.html"]
    for name in ["MIT", "Apache-2.0", "BSD-2-Clause", "Unicode-3.0", "LLVM-exception"]:
        data = (docs / "licenses" / (name + ".txt")).read_text(encoding="utf-8")
        lines.append(name + " " + texts.add(data))
    for line in source.splitlines():
        value = html.unescape(re.sub("<[^>]*>", "", line)).strip()
        if value:
            lines.append(value)
    return "\n".join(lines)


def validator_notices(texts):
    folder = ROOT / "tools/validator"
    entry = json.loads((folder / "package-lock.json").read_text())["packages"]["node_modules/gltf-validator"]
    # npm verifies the integrity in the checked-in lockfile. Never execute
    # dependency scripts or modify the developer's installed node_modules.
    with tempfile.TemporaryDirectory() as temp:
        for file in ["package.json", "package-lock.json"]:
            shutil.copyfile(folder / file, Path(temp) / file)
        subprocess.run(["npm", "ci", "--offline", "--ignore-scripts", "--no-audit", "--no-fund"],
                       cwd=Path(temp).resolve(), check=True, stdout=subprocess.DEVNULL)
        source = Path(temp) / "node_modules/gltf-validator"
        require(json.loads((source / "package.json").read_text())["version"] == entry["version"],
                "validator version mismatch")
        lines = [f"gltf-validator {entry['version']} | {entry['license']} | build validation only",
                 entry["resolved"], entry["integrity"]]
        for name in ["LICENSE", "NOTICES"]:
            lines.append("  " + name + " " + texts.add((source / name).read_text(encoding="utf-8")))
    return "\n".join(lines)


def render():
    checksums = locked("Cargo.lock")
    consumer = locked("integrations/consumer-rust/Cargo.lock")
    require(consumer.items() <= checksums.items(), "review additional consumer dependencies")
    meta = json.loads(run("cargo", "metadata", "--locked", "--offline", "--all-features",
                          "--format-version", "1"))
    packages = {(p["name"], p["version"]): p for p in meta["packages"] if p["source"]}
    require(packages.keys() == checksums.keys(), "lockfile outside metadata resolution")
    groups = categories(packages.keys())
    texts = Texts()
    lines = [
        "RONIN FORGE | THIRD-PARTY NOTICES",
        "Local CPU distribution, macOS arm64 (aarch64-apple-darwin).",
        "Generated by tools/licenses/generate.py from pinned upstream archives.",
        "This inventory grants no license to the Ronin source code or examples.",
        "",
        "CPU = normal CLI dependencies excluding procedural macros.",
        "Build = additional default-build packages, including procedural macros.",
        "GPU = additional packages for the optional graphics feature.",
        "Dev = remaining packages for development and tests on this target.",
        "Other = remaining lockfile entries for other targets or configurations.",
        "The CPU package excludes the GPU, Dev and Other sets.",
        "The Rust standard library notice covers the full upstream library distribution.",
        "The validator is a separate tool. Its notices follow the Cargo inventory.",
        "",
        "Square brackets refer to the complete text in the appendix.",
        "Upstream alternative license texts are retained together, without changing",
        "the declared license expression. See docs/licenses.md for coverage details.",
    ]
    missing = []
    rows = []
    for key in sorted(packages):
        p = packages[key]
        name, version = key
        category = groups[key]
        expression = p["license"]
        require(expression, f"missing license expression {key}")
        refs = read_crate(p, checksums[key], texts)
        covered = any(n.lower().startswith(("licen", "copying", "unlicense")) for n in refs)
        if not covered:
            require(category not in ("CPU", "Build"), f"no upstream license file {key}")
            missing.append(name)
        lines.extend(["", f"{name} {version} | {category} | {expression}",
                      f"https://crates.io/crates/{name}/{version}", "SHA-256 " + checksums[key]])
        if not covered:
            lines.append("  License file absent from this optional archive. Review before shipping.")
        lines.extend("  " + file + " " + refs[file] for file in sorted(refs))
        rows.append(f"| {name} | {version} | {category} | {expression} | {'sim' if covered else 'pendente'} |")
    lines.extend(["", validator_notices(texts), "", rust_notices(texts), "",
                  "LICENSE TEXTS AND ATTRIBUTIONS", "", texts.render()])
    require("LICENSE-UNICODE" in "\n".join(lines), "review Unicode attribution")
    counts = [f"| {group} | {list(groups.values()).count(group)} |" for group in GROUPS]
    overview = [
        f"O lockfile do Forge contém {len(packages)} pacotes externos distintos por nome e versão.",
        f"Os {len(consumer)} pacotes externos do consumidor Rust coincidem em versão e checksum com este conjunto.",
        "", "| Grupo | Pacotes |", "|---|---:|", *counts, "",
        "Os arquivos publicados dos pacotes a seguir não incluem um texto de licença próprio na raiz.",
        "A conferência dessas opções continua pendente para uma distribuição que as use.",
        "", ", ".join(f"`{n}`" for n in missing) + ".", "",
        "| Pacote | Versão | Grupo | Declaração Cargo | Texto |", "|---|---|---|---|---|", *rows,
    ]
    before, rest = REPORT.read_text(encoding="utf-8").split(HEAD)
    _, after = rest.split(TAIL)
    return {
        NOTICES: "\n".join(lines) + "\n",
        REPORT: before + HEAD + "\n\n" + "\n".join(overview) + "\n\n" + TAIL + after,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--write", action="store_true")
    parser.add_argument("--binary", type=Path, help="verify the local macOS arm64 CPU executable")
    args = parser.parse_args()
    if args.binary:
        path = args.binary.resolve(strict=True)
        require("Mach-O 64-bit executable arm64" in run("file", str(path)), "unexpected target")
        libs = {line.split()[0] for line in run("otool", "-L", str(path)).splitlines()[1:]}
        require(libs == DYLIBS, f"review native libraries {sorted(libs)}")
    files = render()
    for path, text in files.items():
        raw = text.encode("utf-8")
        if args.write:
            path.write_bytes(raw)
        else:
            require(path.read_bytes() == raw, f"out of date: {path.name}")
        print(f"{path.name}  sha256 {digest(raw)}")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, subprocess.CalledProcessError) as err:
        sys.exit(f"license check failed: {err}")
