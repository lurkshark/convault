#!/bin/sh
set -eu

if [ "$#" -lt 1 ] || [ "$#" -gt 2 ] || [ -z "$1" ]; then
    echo "Usage: sh packages/context-vault/src/internal/install.sh PREFIX [ABSOLUTE_MONTY_WORKER]" >&2
    exit 2
fi

case "$1" in
    /*) prefix=$1 ;;
    *) prefix=$PWD/$1 ;;
esac
source_root=$(CDPATH= cd -- "$(dirname -- "$0")/../../../.." && pwd -P)
worker=${2:-}
if [ -n "$worker" ]; then
    case "$worker" in
        /*) ;;
        *) echo 'An explicit worker path must be absolute.' >&2; exit 2 ;;
    esac
fi

mkdir -p "$prefix"
if [ -e "$prefix/bin" ] || [ -L "$prefix/bin" ]; then
    echo "Choose an installation prefix without a bin directory: $prefix" >&2
    exit 1
fi
stage=$(mktemp -d "$prefix/.cv-install.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' HUP INT TERM

cd "$source_root"
cargo install --locked --path packages/context-vault --bin cv --root "$stage/host"
mkdir "$stage/bin"
install -m 0755 "$stage/host/bin/cv" "$stage/bin/cv"
if [ -z "$worker" ]; then
    install_python=$(uv python find ">=3.11")
    uv pip install --python "$install_python" --target "$stage/worker" \
        --no-deps --only-binary :all: --link-mode copy 'pydantic-monty-runtime==1.7.0'
    worker="$stage/worker/bin/monty"
    install -m 0644 "$stage/worker/pydantic_monty_runtime-1.7.0.dist-info/licenses/LICENSE" \
        "$stage/bin/LICENSE-monty"
fi
install -m 0644 "$source_root/LICENSE" "$stage/bin/LICENSE-context-vault"
install -m 0755 "$worker" "$stage/bin/monty"
"$stage/bin/cv" doctor --worker "$stage/bin/monty" >/dev/null

# Install cv last so it is visible only once its worker is in place.
mkdir "$prefix/bin"
mv "$stage/bin/monty" "$prefix/bin/monty"
mv "$stage/bin"/LICENSE-* "$prefix/bin/"
mv "$stage/bin/cv" "$prefix/bin/cv"
"$prefix/bin/cv" doctor --worker "$prefix/bin/monty"
