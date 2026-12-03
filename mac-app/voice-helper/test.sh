#!/usr/bin/env bash
# Builds and runs the voice-helper unit tests (pure code only, no Bluetooth needed).
set -euo pipefail
cd "$(dirname "$0")"
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
swiftc -O -o "$OUT/voice-helper-tests" Sources/HelperProtocol.swift Tests/main.swift
"$OUT/voice-helper-tests"
