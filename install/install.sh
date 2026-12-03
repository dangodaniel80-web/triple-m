#!/bin/sh
# Installs triple-m for your user only (no admin, no sudo). Run it from the folder you unpacked.
# It copies the program to ~/.local/bin and tells you if that folder is not on your PATH yet.
# Read it first: it is short and only copies one file.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
dest="${TRIPLE_M_INSTALL_DIR:-$HOME/.local/bin}"

if [ ! -f "$here/triple-m" ]; then
  echo "triple-m was not found next to this script ($here). Unpack the whole download first." >&2
  exit 1
fi

mkdir -p "$dest"
cp "$here/triple-m" "$dest/triple-m"
chmod +x "$dest/triple-m"
# A program downloaded in a browser on a Mac is marked as quarantined; this clears the mark
# for this one file, which you chose to install.
if command -v xattr >/dev/null 2>&1; then
  xattr -d com.apple.quarantine "$dest/triple-m" 2>/dev/null || true
fi

echo "Installed: $dest/triple-m"
case ":$PATH:" in
  *":$dest:"*) ;;
  *)
    echo
    echo "$dest is not on your PATH yet. Add this line to your shell profile (for example ~/.profile), then open a new terminal:"
    echo "  export PATH=\"$dest:\$PATH\""
    ;;
esac
echo
echo "Next: run   triple-m setup   (asks for your free Groq key once)"
echo "Then:       triple-m doctor  (checks everything)"
