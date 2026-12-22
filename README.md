# ResilMesh · 应急兜底自组网平台

[![License: CC BY-NC 4.0 + No Claude](https://img.shields.io/badge/License-CC%20BY--NC%204.0%20%2B%20No%20Claude-orange.svg)](LICENSE)
[![Android](https://img.shields.io/badge/Android-v0.4.2-34C759.svg)](android/README.md)
[![Android E2E](https://img.shields.io/badge/E2E-149%20passed-34C759.svg)](android/tests/e2e_protocol.cjs)
[![Android CI](https://github.com/DRS6767/ResilMesh/actions/workflows/android.yml/badge.svg)](https://github.com/DRS6767/ResilMesh/actions/workflows/android.yml)
[![Rust CI](https://github.com/DRS6767/ResilMesh/actions/workflows/rust.yml/badge.svg)](https://github.com/DRS6767/ResilMesh/actions/workflows/rust.yml)

**无外网依赖的应急通信与自组网参考实现**：一套 Rust workspace（协议帧、密码学原语、五级 QoS、G-Set + HLC 弹性聊天、分片规划、OpenAI 兼容网关、AI 态势分析、可交互仿真控制台），以及可直接安装的 Android 主控 / 分机 APK（局域网自组网、强制世界频道、附近小群、多跳中继、长按 SOS、默认深色与多档省电）。

> 断网、断电、主控掉线，聊天照常，AI 降级但不缺席。

## 项目状态

| 维度 | 当前状态 |
| --- | --- |
| Rust 参考实现 | `v0.1.0` · 8 个 crate + 1 个 CLI · **125 项单元测试**全部通过 |
| Android 客户端 | `v0.4.2`（versionCode `402`）· 主控 / 分机双包 · **149 项 E2E 测试**全部通过 |
| 真实浏览器验收 | Chromium 390×844 @2x：双端全部页面 × 浅/深色 + 320px 窄屏审计 **0 问题**（对比度 / 触控目标 / 溢出 / 字号） |
| 安装包 | 主控 `ResilMesh-Master-v0.4.2.apk`、分机 `ResilMesh-Member-v0.4.2.apk`，各 58,051 B，v1+v2+v3 签名完整，zipalign 与内容一致性校验通过 |
| 许可证 | `CC BY-NC 4.0 + NO CLAUDE`（source-available，非 OSI 认证，与 `campus-run-match` 一致） |

> ⚠️ **定位声明**：本仓库是工程参考实现与确定性仿真，不是可直接投入实战的应急系统。所有 AI 输出均标注「AI 辅助参考 · 需人工复核」；设备离线不代表人员遇险；系统不做生死 / 伤情判断，不自动派单。安全原语为参考实现，未经过第三方密码学审计。

---

## Android 端 · v0.4.2（默认深色 + 多档省电）

面向断网、无基站、弱网场景的局域网演练工具：主控手机开热点或与分机连接同一 Wi-Fi 即可自动发现并组网，不依赖任何公网服务器；直连不到主控的远端设备可经附近已接入分机多跳中继（最多 4 跳）接入。

| 客户端 | 下载 | 包名 | 版本 | 大小 | SHA-256 |
| --- | --- | --- | --- | ---: | --- |
| 主控端 | [`ResilMesh-Master-v0.4.2.apk`](android/dist/ResilMesh-Master-v0.4.2.apk) | `com.resilmesh.master` | 0.4.2（402） | 58,051 B | `9e7d9f95d60eca563620781a7fe0f785cef0cffaabaafaac65e9837b09ff121d` |
| 分机端 | [`ResilMesh-Member-v0.4.2.apk`](android/dist/ResilMesh-Member-v0.4.2.apk) | `com.resilmesh.member` | 0.4.2（402） | 58,051 B | `00539a4be5f11a5fdba10c80f9015088d9ccd9ec24396c21cd9ab9cc018744d9` |

安装（Android 8.0+，minSdk 26 / targetSdk 34）：

```bash
adb install -r android/dist/ResilMesh-Master-v0.4.2.apk   # 主控机
adb install -r android/dist/ResilMesh-Member-v0.4.2.apk   # 分机
```

> 包内使用自签名测试证书（`android/keystore/resilmesh-release.jks`，口令公开），仅供演练与内测；局域网协议为明文 JSON，不含真实身份认证与端到端加密。两个包共用同一证书，证书 SHA-256 指纹 `89526f4cf3c035865749878aec182db7f55d803beb08cef7aaca12ac637ae795`，覆盖安装保持数据（本地存储键 `rm_master_v040` / `rm_member_v040`）。

### v0.4.2 更新要点

1. **默认深色，OLED 纯黑**：首次启动即深色主题 + `#000000` 纯黑底色（OLED 像素近乎不发光）；同步原生启动窗口、WebView 背景、状态栏 / 导航栏图标；仍可在「设置 → 外观与省电」切换深色 / 浅色 / 跟随系统。
2. **三档省电模式**：默认「智能省电」，可选「深度省电」或「均衡」，统一调节轮询、心跳、UI 刷新、动画与原生 Wi‑Fi 锁，SOS 与世界频道的可靠性不受影响。

| 模式 | 收包轮询 | 调度 / 心跳 | 原生 Wi‑Fi 锁 | 适用场景 |
| --- | ---: | ---: | --- | --- |
| 智能省电（默认） | 0.24 s | 0.40 s / 2.5 s | 标准 `WIFI_MODE_FULL` | 日常演练，续航与响应平衡 |
| 深度省电 | 0.60 s | 1.00 s / 4.5 s | 标准 `WIFI_MODE_FULL` | 长时间待机、静默普通振动与动画 |
| 均衡 | 0.16 s | 0.30 s / 2.0 s | 高性能 `FULL_HIGH_PERF` | 需要最快响应（耗电最高） |

3. **自动深度省电**：电量 ≤ 20%（未充电）或温度 ≥ 45°C 自动切到深度省电；充电或降温到 80% 以下自动恢复原模式，并在省电卡片显示触发原因。
4. **更多省电开关**：可独立关闭动画过渡、关闭 OLED 纯黑（退化为 `#111113`）；后台 / 息屏时原生 `WebView.pauseTimers()` 暂停页面计时，仅保留轻量 UDP 收包线程，回前台立即恢复并刷新。
5. **原生 Wi‑Fi 锁修正**：新增 `setPowerMode` JS 桥按档位重新获取 Wi‑Fi 锁；补齐 `WAKE_LOCK` 权限（`WifiLock` 文档要求），权限保持 6 项且不申请位置、相机、麦克风、短信、通讯录、存储。
6. **版本与兼容**：`0.4.2 / versionCode 402`；包名、签名、本地存储键不变；E2E 扩充到 **149 项**（新增默认深色、主题持久化、三档省电、OLED 开关、低电量自动触发与恢复等 26 项断言）。

### 核心能力

- **强制世界频道**：分机打开即自动加入，无需审批、不可退出；附近所有设备进入同一个世界频道；直连不到主控时可经附近分机多跳中继（最多 4 跳）。
- **附近小群强制编组**：主控按接入顺序每 6 人自动编为一个附近小群，不可退出 / 不可自选；小群消息只转发给本组成员，世界频道保持全员互通。
- **多跳中继 & 直连优先**：UDP 47900 中继发现 / 上下行信封转发；同网段能直连就直连，经中继期间仍定期探测主控并自动切回直连。
- **演练房间**：主控审批入群、官方通知、禁言（SOS 仍放行）、移出并轮换 epoch、事件复核与 Markdown 简报。
- **SOS 防误触**：长按 1.2 秒触发，提前松手取消，10 秒冷却；主控人工确认并回传官方通知。
- **Apple HIG 界面**：纯色分组卡片、系统语义色、44 px 触控目标、无障碍语义、无模糊 / 无持续动画；仅用功能性轻量过渡。

<p>
<img src="android/screenshots/master_home.png" width="270" alt="主控 · 总览（默认深色）">
<img src="android/screenshots/member_world.png" width="270" alt="分机 · 强制世界频道（默认深色）">
<img src="android/screenshots/master_power_panel.png" width="270" alt="主控 · 外观与省电">
</p>

更多界面（浅色 / 省电低电量态 / 320px 窄屏）与联调步骤见 **[`android/README.md`](android/README.md)**。

---

## 快速开始（Rust 参考实现）

环境要求：Rust 1.75+（stable），无系统级依赖；Python 3 仅用于重新构建单文件控制台（可选）。

```bash
cargo test --workspace                    # 125 项单元测试
cargo build --release                     # target/release/resilmesh

# 运行 6 组确定性仿真并写出 demo-output/*
./target/release/resilmesh demo --out demo-output

# 重新生成离线可用的单文件控制台
python3 scripts/build_dashboard.py        # -> web/index.html

# 本地体验 OpenAI 兼容模拟网关
./target/release/resilmesh keygen --label demo
./target/release/resilmesh serve --addr 127.0.0.1:8443
```

### CLI 子命令

```text
resilmesh demo [--out <目录>]                     运行全部夜间施工仿真场景并写出产物（默认 demo-output/）
resilmesh sim qos [--link <bps>] [--out <文件>]   仅运行 WSP-RM 五级 QoS 仿真（默认 1 Mbps）
resilmesh sim chat [--out <文件>]                 聊天分区愈合 / 主控离线 / 防伪造 场景
resilmesh sim planner [--out <文件>]              推理分片 Planner / 掉线重规划 / 降级链 场景
resilmesh sim gateway [--out <文件>]              OpenAI 兼容网关契约演示（本地回环）
resilmesh sim security [--out <文件>]             证书 / 房间密钥 / 密封 / Shamir / API Key 演示
resilmesh brief [--out <文件>]                    内置样例的 AI 态势分析（规则兜底）与 Markdown 简报
resilmesh keygen [--label <名称>]                 生成 API Key（明文只显示一次）
resilmesh serve [--addr <地址>]                   启动 OpenAI 兼容模拟网关（默认 127.0.0.1:8443）
resilmesh version | --help
```

> `serve` 的推理后端是确定性模拟器（模型 ID `resilmesh-mock`），用于验证 OpenAI API 契约、SSE、鉴权、配额与审计，不加载真实 GGUF 权重。

---

## 系统架构

### Rust workspace

| 模块 | crate | 测试 | 关键能力 |
| --- | --- | ---: | --- |
| 核心类型与权限 | `resilmesh-core` | 18 | 错误码、HLC、G-Set、权限位、离线网关 |
| 线协议 | `resilmesh-proto` | 17 | 24 B 帧头、CRC16/CRC32C、Protobuf 风格消息编解码 |
| 密码学原语 | `resilmesh-crypto` | 33 | Ed25519 证书 + CRL、X25519 房间密钥、XChaCha20-Poly1305、SCKE 短码、Shamir 3-of-5、API Key |
| 五级 QoS | `resilmesh-qos` | 11 | WSP-RM 加权调度、令牌桶借用、RPC 闸门、低带宽严格模式 |
| 弹性聊天 | `resilmesh-chat` | 12 | G-Set + HLC、反熵同步、分区愈合、离线续聊、防伪造官方通知、禁言仍可 SOS |
| 推理分片 | `resilmesh-planner` | 13 | 硬门槛筛选、子集 DP 分片、掉线重规划、L0–L4 降级链、慢节点检测 |
| 兼容网关 | `resilmesh-gateway` | 8 | `/healthz`、`/v1/models`、`/v1/chat/completions`（SSE）、`/v1/embeddings` 501、审计、配额 |
| AI 态势分析 | `resilmesh-situation` | 13 | 清洗去重、规则分类、事件归并、区域风险、疑似不实提示、注入隔离、结构化简报 |
| 命令行 | `apps/resilmesh-cli` | — | `demo` / `sim` / `brief` / `keygen` / `serve` / `version` |
| 仿真控制台 | `web/index.html` | — | 7 个视图的单文件离线控制台（数据内联） |

```text
┌──────────────────────────────────────────────────────────────────────┐
│ 表现层：单文件 HTML 仿真控制台 / Android WebView 主控与分机              │
├──────────────────────────────────────────────────────────────────────┤
│ resilmesh-gateway   OpenAI 兼容 HTTP/SSE · API Key · 限流 · 审计       │
│ resilmesh-situation 态势分析流水线（规则兜底 · 注入隔离 · 人工复核）       │
├──────────────────────────────────────────────────────────────────────┤
│ resilmesh-planner   Pipeline 分片 Planner · 估算器 · 降级链 L0–L4       │
│ resilmesh-chat      房间 / 成员 / 权限 / G-Set + HLC / 反熵同步 / 发件箱   │
│ resilmesh-qos       WSP-RM 五级调度 · 令牌桶 · 暂停闸门 · 严格退化模式      │
├──────────────────────────────────────────────────────────────────────┤
│ resilmesh-crypto    Ed25519 · X25519 · XChaCha20-Poly1305 · SCKE · Shamir │
│ resilmesh-proto     24 B 帧头 + CRC16 + CRC32C · wire 编解码 · 消息常量   │
│ resilmesh-core      统一错误码 · HLC · G-Set · 权限位 · 离线网关          │
└──────────────────────────────────────────────────────────────────────┘
```

设计参数在代码中保持一致：五级 QoS 份额（P1 15% / P2 live 12% + sync 3% / P3 10% / P4 70%）、低带宽严格阈值 `< 256 kbps`、chunk `clamp(0.02·C/8, 4 KiB, 128 KiB)`、P4 TTL 5 s、暂停恢复需 ≥ 3 s、Planner 权重 `0.30c + 0.20l + 0.15a + 0.15s + 0.10e + 0.10idle`、API Key 格式 `rm_live_<8 位 key_id><32 位 secret>`。

### Android 局域网双包

- **传输**：UDP 明文 JSON，仅限可信局域网演练；房间端口 `47820`，中继 / 世界广播端口 `47900`。
- **协议**：房间发现 / 审批 / 心跳 / 聊天 / SOS；世界频道 `world_join` / `world_chat` / `world_state`；小群 `squad_chat` / `squad_msg`；中继 `r_disc` / `r_offer` / `r_attach` / `r_attached` 与 `r_up` / `r_down` 信封。完整字段表见 [`android/README.md`](android/README.md)。
- **构建**：`cd android && python build.py`（自动探测 JDK 17+ / Android SDK / build-tools，Windows / macOS / Linux 通用；无需 Gradle 与联网）。

---

## 验证与仿真摘要

- **确定性仿真**（`resilmesh demo`，时间固定为 `2026-12-22 03:40:12 +08:00`）：
  - 1 Mbps 弱网：P0 首包 0 ms，P0 / P1 / P2 全部送达（15/15、30/30、180/180）；200 kbps 严格模式下 P3 / P4 零发送。
  - 弹性聊天：四端分区愈合收敛；主控离线续聊后一轮反熵追平；禁言下 SOS 仍放行；踢人后 epoch 轮换。
  - Planner：7 节点基准 **10.37 tok/s**（主控单机 5.22，加速 1.99×）；`lib-pc` 掉线后 L1 重规划降至 6.46 tok/s。
  - 网关：401 也写审计；非流式 + 71 个 SSE `data:` 事件；3 条审计 / 197 tokens。
  - 态势分析：18 条消息 → 9 起事件，3 条紧急告警，2 条疑似不实提示（全部需人工复核），提示注入样本被隔离。
- **Android 自动化**：`cd android/tests && npm install && npm test` → 当前 **149 / 149 通过**，覆盖双端协议全流程、强制世界频道、小群编组、2 跳 / 3 跳链式中继、仅经中继开关、默认深色、三档省电、低电量自动深度省电与恢复等。
- **APK 校验**：`apksigner verify --min-sdk-version 21` 确认 v1 + v2 + v3 签名全部通过（按清单 minSdk 26 校验时 v2 + v3 通过）；`zipalign -c 4` 通过；APK 内 `assets/www/index.html` 与源码逐字节一致；包内版本 `0.4.2 / 402`；证书指纹不变。
- **浏览器验收**：Chromium 390×844 @2x 下主控 6 Tab + 分机 5 Tab × 浅/深色 + 320px 设置页共 25 个组合，对比度 / 触控目标 / 横向溢出 / 过小字号均为 0 问题；外部请求 0、控制台错误 0。

> 尚未在真机上做 Wi-Fi 收发与厂商 ROM 省电策略验证；真机测试建议见 [`android/README.md`](android/README.md) 的联调方式与排障表。

---

## 仓库结构

```text
ResilMesh/
├── Cargo.toml / Cargo.lock            # workspace：8 个 crate + 1 个 CLI
├── LICENSE                            # CC BY-NC 4.0 + NO CLAUDE（source-available）
├── crates/
│   ├── resilmesh-core/                # 错误码、HLC、G-Set、权限位、离线网关
│   ├── resilmesh-proto/               # 24 B 帧头、CRC、wire 编解码
│   ├── resilmesh-crypto/              # 证书 / CRL、房间密钥、AEAD、SCKE、Shamir、API Key
│   ├── resilmesh-qos/                 # WSP-RM 五级调度器
│   ├── resilmesh-chat/                # 房间、成员、反熵同步、SOS 防误触
│   ├── resilmesh-planner/             # Planner、估算器、降级链、慢节点检测
│   ├── resilmesh-gateway/             # OpenAI 兼容 HTTP/SSE、审计、配额
│   └── resilmesh-situation/           # 态势分析、注入隔离、简报、人工复核
├── apps/resilmesh-cli/                # 可执行程序 resilmesh
├── proto/resilmesh/v1/                # 参考 protobuf schema
├── web/                               # 单文件离线仿真控制台（模板 + 构建产物）
├── scripts/build_dashboard.py         # 控制台构建脚本
├── docs/                              # 工程实现说明 / 测试报告 / 验收对照表
├── android/
│   ├── build.py / build.bat           # 无 Gradle 一键构建链
│   ├── common/ master/ member/        # 原生 WebView 壳 + 双端单文件页面与资源
│   ├── tests/                         # jsdom E2E 协议测试（149 项）
│   ├── screenshots/                   # 21 张界面预览（390×844 @2x，默认深色为主）
│   └── dist/                          # v0.4.2 主控 / 分机签名 APK
├── apple-showcase/                    # Apple HIG UI Showcase 演示页
└── demo-output/                       # resilmesh demo 的确定性产物
```

---

## 工程边界（如实说明）

| 设计目标 | 当前实现 | 说明 |
| --- | --- | --- |
| Rust core + Flutter UI | ◐ 部分 | core 全部 Rust；UI 为单文件 HTML 仿真控制台与 Android WebView 壳，移动端 Flutter 壳不在本仓库 |
| iroh 1.x QUIC / TLS 1.3 | ○ 未包含 | 以 24 B 二进制帧 + 确定性内存网络验证协议语义，不引入外网依赖 |
| llama.cpp RPC 运行时 | ○ 未包含 | Planner / 估算器 / 降级链完整实现；`serve` 后端为确定性模拟器 |
| 聊天持久化 | ◐ 部分 | G-Set + HLC + 反熵完整；未接 SQLite / WAL |
| 密码学原语 | ◐ 部分 | 基于 RustCrypto 等成熟库，属参考实现，未经过第三方审计 |
| 真实小模型态势分析 | ○ 未包含 | 规则兜底路径默认完整可用；未打包 GGUF 权重 |
| 手机端真实组网验证 | ◐ 演练包 v0.4.2 | 已完成构建、签名、E2E 与浏览器验收；**尚未做真机安装与真实 Wi-Fi 收发验证** |

---

## 文档索引

- [`android/README.md`](android/README.md)：安卓端安装、6 种联调方式、33 项测试清单、界面截图、协议速查、v0.4.2 变更与验证记录。
- [`docs/工程实现说明.md`](docs/工程实现说明.md)：逐 crate 设计、算法、参数与代码路径。
- [`docs/测试报告.md`](docs/测试报告.md)：125 项 Rust 测试清单与仿真结果。
- [`docs/验收对照表.md`](docs/验收对照表.md)：设计文档要求 ↔ 实现 ↔ 证据（含差距清单）。
- [`proto/resilmesh/v1/`](proto/resilmesh/v1/)：线协议参考 schema。
- [`LICENSE`](LICENSE)：完整许可证文本。

## 免责声明

本项目用于技术预研、教学演示与工程评审，不构成任何医疗、救援或安全承诺。任何真实应急场景中的求救、医疗、救援调度与信息发布，必须以现场专业人员与主管部门的判断为准；真实紧急情况请拨打当地急救电话。因使用本参考实现产生的任何直接或间接后果，由使用者自行承担。

## 许可证

本项目采用 **[CC BY-NC 4.0 + NO CLAUDE License](LICENSE)**（SPDX：`LicenseRef-CC-BY-NC-4.0-NoClaude`），与 [`DRS6767/campus-run-match`](https://github.com/DRS6767/campus-run-match) 使用同一许可证：

- 允许个人学习、研究、教学与非商业性使用、修改与分享，须保留署名并注明是否修改，不得用于商业目的；
- 附加条款：禁止将本项目或其衍生作品用于训练、微调、蒸馏任何由 Anthropic 公司提供或主导的 AI 模型，亦不得作为此类模型的提示、检索或评测素材；
- 本许可证属于 **source-available**，不是 OSI 认可的开源许可证；
- Copyright (c) 2026 DRS6767。完整法律文本以 [`LICENSE`](LICENSE) 为准。