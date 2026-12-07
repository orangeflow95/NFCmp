#!/bin/sh
# Builds the firmware and sends it to the player over Wi-Fi (src/update.rs).
# Usage: ./update.sh [player address, default nfc-player.local]
set -e
cd "$(dirname "$0")"
PLAYER="${1:-nfc-player.local}"
export PATH=/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH
. ~/export-esp.sh
cargo build --release
IMAGE=target/xtensa-esp32s3-espidf/release/nfcmp.bin
espflash save-image --chip esp32s3 --flash-size 16mb --flash-mode dio --flash-freq 80mhz \
  target/xtensa-esp32s3-espidf/release/nfcmp "$IMAGE"
echo "Sending $(wc -c < "$IMAGE" | tr -d ' ') bytes to $PLAYER..."
curl --fail-with-body -sS --max-time 300 -H "Content-Type: application/octet-stream" \
  --data-binary @"$IMAGE" "http://$PLAYER/api/update"
echo
echo "The player restarts into the new firmware; it's back on the Wi-Fi in about 20 s."
