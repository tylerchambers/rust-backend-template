"""Exercise a static release and rollback from the reference operator's filesystem."""

import hashlib
import subprocess
import sys
import tarfile
from pathlib import Path
from urllib.request import urlopen


def assert_served(path: str, expected: bytes, cache_policy: str) -> None:
    url = f"http://edge:8080{path}"
    with urlopen(url, timeout=5) as response:
        assert response.status == 200 and response.url == url, path
        assert response.read() == expected, path
        assert cache_policy in response.headers.get("Cache-Control", ""), path


def main() -> None:
    root = Path("/srv/frontend")
    original = root / "releases/frontend-v0.0.1"
    original_html = (original / "index.html").read_bytes()
    assets = {
        "/" + file.relative_to(original).as_posix(): file.read_bytes()
        for file in (original / "assets").iterdir() if file.is_file()
    }
    css = b":root { color: #204080; }\n"
    filename = f"replacement-{hashlib.sha256(css).hexdigest()[:8]}.css"
    asset_path = f"/assets/{filename}"
    assert assets and asset_path not in assets
    assets[asset_path] = css
    new_html = f'<!doctype html><link rel="stylesheet" href="{asset_path}"><title>Replacement release</title>\n'.encode()
    assert original_html != new_html

    # Fixture release has a disjoint asset set, so either direction of a switch
    # would expose replacing (rather than accumulating) the shared assets.
    bundle = Path("bundle")
    (bundle / "assets").mkdir(parents=True)
    (bundle / "assets" / filename).write_bytes(css)
    (bundle / "index.html").write_bytes(new_html)
    archive = bundle / "frontend.tar.gz"
    with tarfile.open(archive, "w:gz") as tar:
        tar.add(bundle / "index.html", arcname="index.html")
        tar.add(bundle / "assets", arcname="assets")
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    (bundle / "frontend.tar.gz.sha256").write_text(f"{digest}  frontend.tar.gz\n")

    for args, html in [
        (["frontend-v0.0.2", "--bundle-dir", bundle], new_html),
        (["frontend-v0.0.1"], original_html),
    ]:
        subprocess.run([sys.executable, "scripts/activate-frontend.py", root, *args], check=True)
        for entry in ["/", "/sign-in", "/accept-invitation"]:
            assert_served(entry, html, "no-cache")
        for path, data in assets.items():
            assert_served(path, data, "immutable")
    print("Frontend switched and rolled back; both releases' assets stayed available.")


if __name__ == "__main__":
    main()
