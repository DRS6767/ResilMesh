#!/usr/bin/env bash
# 一键复现：测试 -> 构建 release -> 跑全部仿真 -> 重新构建单文件控制台
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

echo "[1/4] cargo test --workspace"
cargo test --workspace

echo "[2/4] cargo build --release"
cargo build --release

echo "[3/4] resilmesh demo --out demo-output"
./target/release/resilmesh demo --out demo-output

echo "[4/4] python3 scripts/build_dashboard.py"
python3 scripts/build_dashboard.py

echo "完成：demo-output/* 与 web/index.html 已更新。"
