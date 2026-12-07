#!/bin/sh
# Builds the firmware and flashes it over USB-C: bootloader, partition table and app.
# Usage: ./flash.sh [serial port]   (without one, espflash lists the ports to pick from)
# Settings already on the board are kept. After this, ./update.sh updates over Wi-Fi.
set -e
cd "$(dirname "$0")"
export PATH=/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH
. ~/export-esp.sh
cargo build --release
BOOTLOADER=$(ls target/xtensa-esp32s3-espidf/release/build/esp-idf-sys-*/out/build/bootloader/bootloader.bin | head -1)
# --flash-freq 80mhz matches the app's own setting: espflash's default 40 MHz header makes some builds crash at boot.
# --erase-parts otadata makes the board start the app just flashed, not an older update.
espflash flash ${1:+--port "$1"} --chip esp32s3 --bootloader "$BOOTLOADER" --partition-table partitions.csv \
  --erase-parts otadata --flash-size 16mb --flash-mode dio --flash-freq 80mhz \
  target/xtensa-esp32s3-espidf/release/nfcmp
echo "Flashed. On a new board, join the 'NFC Movie Player' Wi-Fi from the NFCMP app's Set up a new player."
