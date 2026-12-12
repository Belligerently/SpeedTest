#!/bin/sh
# Builds build/SpeedTest.bin with its icons. Needs Rust with the
# armv5te-unknown-linux-gnueabi target, devkitARM on PATH, and an AuroraOS
# checkout: AURORA=path (../AuroraOS by default). aurora-rs's tools/aurora-rs.py
# is fetched with the crate; AURORA_RS=path uses another copy.
set -e
cd "$(dirname "$0")"
AURORA=${AURORA:-../AuroraOS}
if [ -z "$AURORA_RS" ]; then
  cargo fetch -q
  AURORA_RS=$(cargo metadata --format-version 1 | python3 -c 'import json,sys,os; m=json.load(sys.stdin); print(os.path.dirname(os.path.dirname([p for p in m["packages"] if p["name"]=="aurora"][0]["manifest_path"])))')
fi
mkdir -p build
python3 "$AURORA_RS/tools/aurora-rs.py" build . --aurora "$AURORA" --icon SpeedTest.icon -o build/SpeedTest.bin
python3 tools/mkicon.py embed build/SpeedTest.bin
