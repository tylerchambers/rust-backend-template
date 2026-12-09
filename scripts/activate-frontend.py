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

ASSET_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*\.[A-Za-z0-9]+")


def publish_assets(source_dir: Path, assets_dir: Path, parser: argparse.ArgumentParser) -> list[Path]:
    if not source_dir.is_dir():
        parser.exit(1, f"Missing assets directory: {source_dir}\n")
    sources = sorted(source_dir.iterdir())
    if not sources or any(
        p.is_symlink() or not p.is_file() or not ASSET_NAME.fullmatch(p.name)
        for p in sources
    ):
        parser.exit(1, f"Invalid assets in {source_dir}\n")
    for source in sources:
        dest = assets_dir / source.name
        if dest.exists() or dest.is_symlink():
            if dest.is_symlink() or not dest.is_file():
                parser.exit(1, f"Non-file at existing asset path: {dest}\n")
            if not filecmp.cmp(source, dest, shallow=False):
                parser.exit(1, f"Different bytes at existing asset path: {dest}\n")
    assets_dir.mkdir(exist_ok=True)
    created: list[Path] = []
    try:
        for source in sources:
            dest = assets_dir / source.name
            try:
                # A link publishes complete bytes without replacing an existing asset.
                os.link(source, dest)
                created.append(dest)
            except FileExistsError:
                if dest.is_symlink() or not dest.is_file() or not filecmp.cmp(source, dest, shallow=False):
                    parser.exit(1, f"Different bytes at existing asset path: {dest}\n")
    except BaseException:
        for path in created:
            path.unlink(missing_ok=True)
        raise
    return created


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="operator-owned frontend release root")
    parser.add_argument("tag", help="frontend-vX.Y.Z or admin-vX.Y.Z")
    parser.add_argument("--bundle-dir", type=Path, help="install archive and checksum from this directory")
    args = parser.parse_args()
    tag = re.fullmatch(r"(frontend|admin)-v[0-9]+\.[0-9]+\.[0-9]+", args.tag)
    if not tag:
        parser.error("expected frontend-vX.Y.Z or admin-vX.Y.Z")
    component = tag.group(1)
    archive_name = f"{component}.tar.gz"

    root = args.root.resolve(strict=True)
    if component == "admin":
        root = root / "admin"
        root.mkdir(exist_ok=True)
    release = root / "releases" / args.tag
    assets = root / "assets"
    with (root / ".activation.lock").open("a") as lock, TemporaryDirectory(dir=root) as scratch:
        fcntl.flock(lock, fcntl.LOCK_EX)
        stage = Path(scratch) / "release"
        if args.bundle_dir is not None:
            if release.exists():
                parser.exit(1, f"Release already installed: {release}\n")
            checksum = (args.bundle_dir / f"{archive_name}.sha256").read_text().strip()
            with (args.bundle_dir / archive_name).open("rb") as archive:
                digest = hashlib.file_digest(archive, "sha256").hexdigest()
                if not re.fullmatch(digest + r"\s+\*?" + re.escape(archive_name), checksum):
                    parser.exit(1, f"{archive_name} SHA-256 mismatch\n")
                archive.seek(0)
                seen: set[Path] = set()
                with tarfile.open(fileobj=archive, mode="r:gz") as tar:
                    for member in tar:
                        path = Path(member.name)
                        if path.is_absolute() or ".." in path.parts or not path.parts:
                            parser.exit(1, f"Invalid bundle path: {path}\n")
                        if member.isdir() and path == Path("assets"):
                            continue
                        is_asset = (
                            len(path.parts) == 2
                            and path.parts[0] == "assets"
                            and ASSET_NAME.fullmatch(path.parts[1]) is not None
                        )
                        if not member.isfile() or not (path == Path("index.html") or is_asset):
                            parser.exit(1, f"Unexpected bundle member: {path}\n")
                        if path in seen:
                            parser.exit(1, f"Duplicate bundle member: {path}\n")
                        seen.add(path)
                        tar.extract(member, stage, filter="data", set_attrs=False)
                        (stage / path).chmod(0o444)

            if not (stage / "index.html").is_file() or not (stage / "assets").is_dir():
                parser.exit(1, "Missing index.html or assets in bundle\n")
            created = publish_assets(stage / "assets", assets, parser)
            try:
                release.parent.mkdir(exist_ok=True)
                stage.rename(release)
            except BaseException:
                for path in created:
                    path.unlink(missing_ok=True)
                raise
        else:
            if not (release / "index.html").is_file():
                parser.exit(1, f"Release not installed: {release}\n")
            publish_assets(release / "assets", assets, parser)

        link = Path(scratch) / "current"
        link.symlink_to(release.relative_to(root))
        link.replace(root / "current")
        print(f"Activated {release.name}")


if __name__ == "__main__":
    os.umask(0o022)
    main()
