#!/bin/sh
set -eu

if [ "$#" -ne 1 ] || [ -z "$1" ]; then
    echo 'Usage: sh packages/app/src/internal/operations/install.sh PREFIX' >&2
    exit 2
fi

case "$1" in
    /*) prefix=$1 ;;
    *) prefix=$PWD/$1 ;;
esac
source=$(CDPATH= cd -- "$(dirname -- "$0")/../../../../.." && pwd -P)
mkdir -p "$prefix"
stage=$(mktemp -d "$prefix/.context-vault-install.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
trap 'exit 1' HUP INT TERM

cd "$source"
cargo +1.98.0 install --locked --path packages/app --bin context-vault --root "$stage/host"
uv pip install --python "$(command -v python3)" --target "$stage/worker" \
    --no-deps --only-binary :all: --link-mode copy 'pydantic-monty-runtime==1.7.0'

worker=$stage/worker/bin/monty
if [ "$("$worker" --version)" != 'monty-runtime 1.7.0' ]; then
    echo 'Expected the native monty-runtime 1.7.0 executable' >&2
    exit 1
fi

mkdir -p "$prefix/bin"
for executable in context-vault monty; do
    if [ -d "$prefix/bin/$executable" ]; then
        echo "Installation destination is a directory: $prefix/bin/$executable" >&2
        exit 1
    fi
done
mv -f "$worker" "$prefix/bin/monty"
mv -f "$stage/host/bin/context-vault" "$prefix/bin/context-vault"
