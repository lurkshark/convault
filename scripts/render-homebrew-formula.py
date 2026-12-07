import argparse
import hashlib
import json
import re
from pathlib import Path


def sha256(path):
    with path.open("rb") as contents:
        return hashlib.file_digest(contents, "sha256").hexdigest()


def render_bottles(version, base_url, archives, metadata_dir):
    stanzas = {}
    for path in sorted(metadata_dir.glob("*.bottle.json")):
        entry = json.loads(path.read_text())["lurkshark/tap/convault"]
        bottle = entry["bottle"]
        if entry["formula"]["pkg_version"] != version or bottle["rebuild"] != 0:
            raise ValueError(f"unexpected bottle version or rebuild in {path}")
        cellar = bottle["cellar"]
        cellar = f":{cellar}" if cellar in ("any", "any_skip_relocation") else json.dumps(cellar)
        for tag, metadata in bottle["tags"].items():
            filename = f"convault-{version}.{tag}.bottle.tar.gz"
            if tag in stanzas or metadata["filename"] != filename:
                raise ValueError(f"unexpected or duplicate bottle for {tag} in {path}")
            checksum = sha256(archives / filename)
            if checksum != metadata["sha256"]:
                raise ValueError(f"bottle checksum mismatch for {filename}")
            stanzas[tag] = f'    sha256 cellar: {cellar}, {tag}: "{checksum}"'
    if stanzas.keys() != {"arm64_sequoia", "arm64_tahoe", "arm64_linux"}:
        raise ValueError("expected bottles for macOS Sequoia, macOS Tahoe, and Linux arm64")
    return "\n".join([
        "  bottle do",
        f"    root_url {json.dumps(base_url)}",
        *stanzas.values(),
        "  end",
        "",
        "",
    ])


def main():
    parser = argparse.ArgumentParser(description="Render the Convault Homebrew formula.")
    parser.add_argument("version")
    parser.add_argument("archives", type=Path)
    parser.add_argument("--base-url", help="Download directory URL for published archives.")
    parser.add_argument("--bottles", type=Path, help="Directory of Homebrew bottle metadata.")
    args = parser.parse_args()
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", args.version):
        parser.error("version must be MAJOR.MINOR.PATCH")

    base_url = (args.base_url or args.archives.resolve().as_uri()).rstrip("/")
    bottles = render_bottles(args.version, base_url, args.archives, args.bottles) if args.bottles else ""
    platforms = []
    for os_name in ("macos", "linux"):
        archive = args.archives / f"convault-{os_name}-arm64.tar.gz"
        checksum = sha256(archive)
        url = json.dumps(f"{base_url}/{archive.name}")
        platforms.append(f'''  on_{os_name} do
    url {url}
    sha256 "{checksum}"
  end''')
    platform_stanzas = "\n\n".join(platforms)

    print(f'''class Convault < Formula
  desc "Local context vault for agent coordination"
  homepage "https://github.com/lurkshark/convault"
  version "{args.version}"
  license "MIT"

{bottles}{platform_stanzas}

  depends_on arch: :arm64
  depends_on macos: :sequoia if OS.mac?

  def install
    libexec.install "bin/cv", "bin/monty"
    bin.install_symlink libexec/"cv"
    pkgshare.install "bin/LICENSE-context-vault", "bin/LICENSE-monty"
  end

  test do
    ENV.delete("MONTY_BINARY")
    system bin/"cv", "doctor"
  end
end''')


if __name__ == "__main__":
    main()
