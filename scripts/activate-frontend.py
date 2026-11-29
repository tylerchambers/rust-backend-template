"""Install a verified frontend release, or switch back to an installed tag."""

import argparse
import fcntl
import filecmp
import hashlib
import os
import re
import tarfile
from pathlib import Path
from tempfile import TemporaryDirectory


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="operator-owned frontend release root")
    parser.add_argument("tag", help="frontend-vX.Y.Z")
    parser.add_argument("--bundle-dir", type=Path, help="install archive and checksum from this directory")
    args = parser.parse_args()
    if not re.fullmatch(r"frontend-v[0-9]+\.[0-9]+\.[0-9]+", args.tag):
        parser.error("expected frontend-vX.Y.Z")

    root = args.root.resolve(strict=True)
    release = root / "releases" / args.tag
    assets = root / "assets"
    with (root / ".activation.lock").open("a") as lock, TemporaryDirectory(dir=root) as scratch:
        fcntl.flock(lock, fcntl.LOCK_EX)
        stage = Path(scratch) / "release"
        if args.bundle_dir is not None:
            if release.exists():
                parser.exit(1, f"Release already installed: {release}\n")
            checksum = (args.bundle_dir / "frontend.tar.gz.sha256").read_text().strip()
            with (args.bundle_dir / "frontend.tar.gz").open("rb") as archive:
                digest = hashlib.file_digest(archive, "sha256").hexdigest()
                if not re.fullmatch(digest + r"\s+\*?frontend\.tar\.gz", checksum):
                    parser.exit(1, "frontend.tar.gz SHA-256 mismatch\n")
                archive.seek(0)
                with tarfile.open(fileobj=archive, mode="r:gz") as tar:
                    for member in tar:
                        path = Path(member.name)
                        if path.is_absolute() or ".." in path.parts or not path.parts:
                            parser.exit(1, f"Invalid bundle path: {path}\n")
                        if member.isdir() and path.parts[0] == "assets":
                            continue
                        if not member.isfile() or not (path == Path("index.html") or path.parts[0] == "assets" and len(path.parts) > 1):
                            parser.exit(1, f"Unexpected bundle member: {path}\n")
                        tar.extract(member, stage, filter="data", set_attrs=False)
                        (stage / path).chmod(0o444)

            if not (stage / "index.html").is_file() or not (stage / "assets").is_dir():
                parser.exit(1, "Missing index.html or assets in bundle\n")
            for source in (stage / "assets").rglob("*"):
                if source.is_dir():
                    continue
                dest = assets / source.relative_to(stage / "assets")
                dest.parent.mkdir(parents=True, exist_ok=True)
                try:
                    # A link publishes complete bytes without replacing an existing asset.
                    os.link(source, dest)
                except FileExistsError:
                    if not filecmp.cmp(source, dest, shallow=False):
                        parser.exit(1, f"Different bytes at existing asset path: {dest}\n")
            release.parent.mkdir(exist_ok=True)
            stage.rename(release)

        if not (release / "index.html").is_file():
            parser.exit(1, f"Release not installed: {release}\n")
        link = Path(scratch) / "current"
        link.symlink_to(release.relative_to(root))
        link.replace(root / "current")
        print(f"Activated {release.name}")


if __name__ == "__main__":
    os.umask(0o022)
    main()
