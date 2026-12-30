"""Publish verified flat IFC archives, or verify against independent loose IFCs."""

import argparse
import hashlib
import json
import re
import stat
import zlib
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZIP_STORED, BadZipFile, LargeZipFile, ZipFile, ZipInfo

from eval_ifc import evaluate

CHUNK = 1024 * 1024


def _check_names(names):
    if not names:
        raise ValueError("Empty submission")
    seen = set()
    for name in names:
        if not isinstance(name, str) or not re.fullmatch(
            r"[a-zA-Z0-9][a-zA-Z0-9_-]{0,250}\.ifc", name
        ):
            raise ValueError(f"Unsafe IFC filename: {name!r}")
        key = name.lower()
        if key in seen or re.fullmatch(
            r"(con|prn|aux|nul|com[1-9]|lpt[1-9])\.ifc", key
        ):
            raise ValueError(f"Duplicate or reserved IFC filename: {name!r}")
        seen.add(key)


def _copy(source, target):
    digest = hashlib.sha256()
    while block := source.read(CHUNK):
        digest.update(block)
        target.write(block)
    return digest.hexdigest()


def verify(archive: Path, pins: dict[str, str]) -> dict:
    """Never trust names, hashes or prior validation stored in the submission."""
    _check_names(pins)
    if any(
        not isinstance(v, str) or not re.fullmatch("[0-9a-fA-F]{64}", v)
        for v in pins.values()
    ):
        raise ValueError("Invalid SHA-256 pins")
    files = {}
    try:
        with archive.open("rb") as stream:
            with ZipFile(stream) as bundle, TemporaryDirectory() as temp:
                entries = bundle.infolist()
                names = [item.orig_filename for item in entries]
                _check_names(names)
                if set(names) != set(pins):
                    raise ValueError("Archive entries differ from expected IFC files")
                for item in entries:
                    name = item.orig_filename
                    if (
                        item.flag_bits & 1
                        or item.compress_type not in (ZIP_STORED, ZIP_DEFLATED)
                        or stat.S_IFMT(item.external_attr >> 16)
                        not in (0, stat.S_IFREG)
                        or item.external_attr & 0x10
                    ):
                        raise ValueError(f"Not a plain IFC entry: {name}")
                    # A fixed scratch path prevents entry names becoming filesystem paths.
                    sample = Path(temp) / "model.ifc"
                    with bundle.open(item) as data, sample.open("wb") as out:
                        files[name] = _copy(data, out)
                    if (
                        sample.stat().st_size != item.file_size
                        or files[name] != pins[name].lower()
                    ):
                        raise ValueError(f"Content mismatch: {name}")
                    report = evaluate(sample)
                    if report["status"] != "valid":
                        issues = [i["code"] for i in report["candidate_issues"]]
                        raise ValueError(f"IFC validation failed for {name}: {issues}")
            stream.seek(0)
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
            return {
                "sha256": digest,
                "bytes": stream.seek(0, 2),
                "count": len(files),
                "files": files,
            }
    except (
        OSError,
        BadZipFile,
        LargeZipFile,
        NotImplementedError,
        zlib.error,
        EOFError,
    ) as exc:
        raise ValueError(f"Unreadable submission: {exc}") from exc


def package(destination: Path, files: dict[str, Path]) -> dict:
    """Verify a same-volume temporary ZIP before replacing any existing result."""
    _check_names(files)
    if destination.suffix.lower() != ".zip":
        raise ValueError("Destination must be a ZIP file")
    pins = {}
    try:
        destination.parent.mkdir(parents=True, exist_ok=True)
        with TemporaryDirectory(dir=destination.parent) as scratch:
            draft = Path(scratch) / "draft.zip"
            with ZipFile(draft, "x") as bundle:
                for name, path in sorted(files.items()):
                    if (
                        not path.is_file()
                        or path.is_symlink()
                        or path.resolve() == destination.resolve()
                    ):
                        raise ValueError(f"Expected a regular input file: {name}")
                    entry = ZipInfo(name, (2000, 1, 1, 0, 0, 0))
                    entry.create_system = 3
                    entry.external_attr = (stat.S_IFREG | 0o644) << 16
                    entry.compress_type = ZIP_DEFLATED
                    entry.file_size = path.stat().st_size
                    with path.open("rb") as source, bundle.open(entry, "w") as out:
                        pins[name] = _copy(source, out)
            result = verify(draft, pins)
            draft.replace(destination)
            return result
    except (OSError, BadZipFile, LargeZipFile, zlib.error) as exc:
        raise ValueError(f"Cannot publish submission: {exc}") from exc


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--cases-dir",
        required=True,
        type=Path,
        help="Expected loose IFC files at this directory's root",
    )
    parser.add_argument("--archive", required=True, type=Path)
    parser.add_argument("--out-dir", required=True, type=Path)
    args = parser.parse_args(argv)
    try:
        pins = {}
        for path in args.cases_dir.iterdir():
            if path.suffix.lower() == ".ifc" and path.is_file():
                if path.is_symlink():
                    raise ValueError("Symlink in expected files")
                with path.open("rb") as source:
                    pins[path.name] = hashlib.file_digest(source, "sha256").hexdigest()
        result = {"ok": True, **verify(args.archive, pins)}
    except (OSError, ValueError) as exc:
        result = {"ok": False, "error": str(exc)}
    args.out_dir.mkdir(parents=True, exist_ok=True)
    report = args.out_dir / "verification.json"
    if report.resolve() == args.archive.resolve():
        parser.error("Archive and report must differ")
    with TemporaryDirectory(dir=args.out_dir) as scratch:
        draft = Path(scratch) / "report.json"
        draft.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
        draft.replace(report)
    print(report)
    return int(not result["ok"])


if __name__ == "__main__":
    raise SystemExit(main())
