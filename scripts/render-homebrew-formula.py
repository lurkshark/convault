import argparse
import hashlib
import json
import re
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description="Render the Convault Homebrew formula.")
    parser.add_argument("version")
    parser.add_argument("archives", type=Path)
    parser.add_argument("--base-url", help="Download directory URL for published archives.")
    args = parser.parse_args()
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", args.version):
        parser.error("version must be MAJOR.MINOR.PATCH")

    base_url = args.base_url or args.archives.resolve().as_uri()
    platforms = []
    for os_name in ("macos", "linux"):
        archive = args.archives / f"convault-{os_name}-arm64.tar.gz"
        with archive.open("rb") as contents:
            checksum = hashlib.file_digest(contents, "sha256").hexdigest()
        url = json.dumps(f"{base_url.rstrip('/')}/{archive.name}")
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

{platform_stanzas}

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
