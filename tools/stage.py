"""Stage only Civility's browser runtime for the CommonApi package, outside the application."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ("classifier.mjs", "classifier-worker.mjs", "engine.mjs", "lexical.mjs")
HELPERS = ("civility.js", "civility.css")


def copy_verified(src, dest, asset):
    if src.stat().st_size != asset["size"]:
        raise ValueError("Incorrect size for " + src.name)
    digest = hashlib.sha256()
    with src.open("rb") as source, dest.open("xb") as target:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            target.write(block)
            digest.update(block)
    if digest.hexdigest() != asset["sha256"]:
        raise ValueError("Incorrect SHA-256 for " + src.name)


def stage(common, models, lexical):
    if common.is_relative_to(ROOT):
        raise ValueError("Choose a staging directory outside the application")
    if any((common / n).exists() for n in (*HELPERS, "civility")):
        raise FileExistsError("Use a fresh destination without Civility files")
    inputs = json.loads((ROOT / "tools/models/assets.json").read_text())
    common.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=common.parent) as tmp:
        base = Path(tmp)
        target = base / "civility/models"
        target.mkdir(parents=True)
        for asset in inputs:
            if asset["group"] not in ("wasm", "tokenizer"):
                continue
            name = asset["path"]
            if Path(name).name != name:
                raise ValueError("Unexpected runtime filename")
            copy_verified(models / name, target / name, asset)
        for name in SOURCES:
            shutil.copyfile(ROOT / "models" / name, target / name)
        for name in HELPERS:
            shutil.copyfile(ROOT / "common" / name, base / name)
        if lexical.read_bytes()[:8] != b"\0asm\x01\0\0\0":
            raise ValueError("Expected the compiled lexical WebAssembly module")
        shutil.copyfile(lexical, target / "lexical.wasm")
        common.mkdir(exist_ok=True)
        for name in ("civility", *HELPERS):
            (base / name).rename(common / name)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("common", type=Path)
    parser.add_argument("--models", type=Path, required=True)
    parser.add_argument("--lexical", type=Path, required=True)
    args = parser.parse_args()
    stage(args.common.resolve(), args.models, args.lexical)

