# ResilMesh · 应急兜底自组网平台（参考实现）

[![License: CC BY-NC 4.0 + No Claude](https://img.shields.io/badge/License-CC%20BY--NC%204.0%20%2B%20No%20Claude-orange.svg)](LICENSE)
[![Android](https://img.shields.io/badge/Android-v0.4.1-34C759.svg)](android/README.md)
[![Android CI](https://github.com/DRS6767/ResilMesh/actions/workflows/android.yml/badge.svg)](https://github.com/DRS6767/ResilMesh/actions/workflows/android.yml)
[![Rust CI](https://github.com/DRS6767/ResilMesh/actions/workflows/rust.yml/badge.svg)](https://github.com/DRS6767/ResilMesh/actions/workflows/rust.yml)

> 断网、断电、主控掉线，聊天照常，AI 降级但不缺席。
> 本仓库是《应急兜底自组网平台（ResilMesh）完整项目方案》v1.0 的工程实现：一个无外网依赖的 Rust workspace（协议帧、密码学原语、五级 QoS、G-Set + HLC 聊天、Pipeline 分片规划、OpenAI 兼容网关、AI 态势分析、可交互仿真控制台），外加一套**可直接安装的安卓端主控 / 分机 APK**（局域网自组网、强制世界频道、附近小群强制编组、多跳中继、长按 SOS）。

- 版本：Rust 参考实现 `v0.1.0` · 安卓端 `v0.4.1`
- License：**CC BY-NC 4.0 + NO CLAUDE**（source-available，非 OSI 认证；完整条款见 [`LICENSE`](LICENSE)）
- 语言：Rust 2021（10,584 行）+ 单文件 HTML 控制台 + Android（Java WebView 壳 + 单文件 HTML/JS 双端页面）
- Rust 测试：**125 项单元测试全部通过，0 失败，0 编译告警**（`cargo test --workspace`）
- 安卓测试：**E2E 122 项全部通过**（Windows 笔记本与 Linux 云主机各跑一遍，jsdom 双端联调），Chromium 多视口 / 对比度 / 深色模式审计 0 问题；APK 已在笔记本本地用 JDK 17 + Android SDK build-tools 36 重新构建并通过 v1+v2+v3 签名、zipalign 与内容一致性校验
- 发布产物：静态二进制 `resilmesh`（release 约 1.7 MB）+ 主控 / 分机两个签名 APK（各约 54 KB）

> ⚠️ **定位声明**：本仓库是**工程参考实现与确定性仿真**，不是可直接投入实战的应急系统。所有 AI 输出带「AI 辅助参考 · 需人工复核」标识；疑似不实信息只提示、不判真假；设备离线不代表人员遇险；系统不做生死 / 伤情 / 诊断判断，不自动派单。安全原语为协议与流程的参考实现，未经过第三方密码学审计。

---

## 安卓端 · v0.4.1（主控包 + 分机包，可直接安装）

一套面向**断网 / 无基站 / 弱网**场景的局域网应急聊天与编组工具。两台手机连上同一个 Wi-Fi 热点（或其中一台开热点）即可自动发现并组网，不依赖任何公网服务器；直连不到主控的远端分机可经附近已接入分机多跳中继（最多 4 跳）接入主控。

| 包 | 下载 | 包名 | 版本 | 大小 | SHA-256 |
| --- | --- | --- | --- | ---: | --- |
| 主控端 | [`ResilMesh-Master-v0.4.1.apk`](android/dist/ResilMesh-Master-v0.4.1.apk) | `com.resilmesh.master` | 0.4.1（401） | 53,955 | `2b10204d704382ba2c5d555b4fc48388397be767528d2b89f97ebffd7c063b0b` |
| 分机端 | [`ResilMesh-Member-v0.4.1.apk`](android/dist/ResilMesh-Member-v0.4.1.apk) | `com.resilmesh.member` | 0.4.1（401） | 53,955 | `78cd52d61139492e3c3f175cd74df360cb35401379fc64e649c455dd52fa413b` |

**核心能力**

- **强制世界频道**：打开分机即自动加入，免审批、不可退出；附近多少人都进同一个世界频道；直连不到主控时经附近分机多跳中继（最多 4 跳）接入，由主控汇总并广播消息。
- **附近小群强制编组**：世界频道里的分机按每 6 人一组自动编成小群（按发现顺序），组内消息只在组内可见；组内消息同样带序号与去重。
- **局域网自动发现 + 直连优先**：UDP 47820 发现 / 房间协议 + UDP 47900 世界与中继端口；经中继期间仍定期探测主控，能直连会自动切回直连（直连优先窗口 1500 ms）。
- **主控审批入群、官方通知、禁言仍可 SOS**：长按 1.2 秒触发 SOS（提前松手取消，冷却 10 秒防误触）；事件聚类、人工复核（确认 / 否决 / 修改 / 标重复）、Markdown 简报导出。
- **Apple HIG 风格界面**：分组圆角卡片、系统语义色、44px 触控目标、自动跟随系统浅 / 深色（同步状态栏与导航栏）、纯色表面，无持续动画与模糊特效。
- **性能与省电优先**：页面不可见时暂停轮询，退到后台时原生 `WebView.pauseTimers()`；数据未变化不重建 DOM 并保留滚动位置；原生仅保留一个轻量 UDP 线程。

**v0.4.1 更新**

1. 原生 `MainActivity` 在 `onPause` 暂停 WebView 计时器、`onResume` 恢复，退后台不再空转耗电；UDP 原生线程继续收包排队。
2. `android/build.py` 改为跨平台自动探测 JDK 17+、Android SDK、最新 build-tools 与 android-34+ 平台（兼容 Windows / macOS / Linux，不再硬编码路径）；新增 `android/build.bat` Windows 双击入口。
3. E2E 测试依赖可在 `tests/` 下 `npm install` 后直接 `npm test`，并补充 `android/tests/package.json`。
4. 版本号 0.4.1 / versionCode 401；存储键保持 `rm_master_v040` / `rm_member_v040`，覆盖安装不丢数据；签名证书不变。
5. 仓库许可证统一为与 `campus-run-match` 相同的 **CC BY-NC 4.0 + NO CLAUDE**；清理历史 APK 与构建缓存。

<p>
<img src="android/screenshots/master_home.png" width="270" alt="主控 · 首页">
<img src="android/screenshots/member_world.png" width="270" alt="分机 · 世界频道">
<img src="android/screenshots/member_squad.png" width="270" alt="分机 · 附近小群">
</p>

安装：`adb install -r android/dist/ResilMesh-Master-v0.4.1.apk`（主控机）与 `adb install -r android/dist/ResilMesh-Member-v0.4.1.apk`（分机）。完整安装说明、6 种联调方式、协议速查、20 张界面截图与验证记录见 **[`android/README.md`](android/README.md)**。

> 说明：APK 使用仓库内自签名测试密钥（`android/keystore/resilmesh-release.jks`，口令公开），仅用于演练与内测，不可用于正式发布；局域网协议为明文 JSON，不含真实身份认证与端到端加密。

---

## 1. 一眼看懂：夜间施工做了什么

| 模块 | crate | 测试 | 关键产物 |
| --- | --- | ---: | --- |
| 核心类型与权限 | `resilmesh-core` | 18 | 错误码 / HLC / G-Set / 权限位 / 离线网关 |
| 线协议 | `resilmesh-proto` | 17 | 24 字节帧头 + CRC16/CRC32C + Protobuf 风格消息编解码 |
| 密码学原语 | `resilmesh-crypto` | 33 | Ed25519 证书 + CRL、X25519 房间密钥封装、XChaCha20-Poly1305 密封、SCKE 短码、Shamir 3-of-5、API Key |
| 五级 QoS | `resilmesh-qos` | 11 | WSP-RM 加权调度 + 令牌桶借用 + RPC 闸门 + 低带宽严格模式 |
| 弹性聊天 | `resilmesh-chat` | 12 | G-Set + HLC、反熵同步、分区愈合、主控离线续聊、防伪造官方通知、禁言仍可 SOS |
| 推理分片 | `resilmesh-planner` | 13 | 硬门槛筛选、子集 DP 分片、掉线重规划、降级链 L0–L4、慢节点检测、量化建议 |
| 兼容网关 | `resilmesh-gateway` | 8 | `/healthz`、`/v1/models`、`/v1/chat/completions`（非流式 + SSE）、`/v1/embeddings` 501、审计、配额 |
| AI 态势分析 | `resilmesh-situation` | 13 | 清洗去重、规则分类、事件归并、区域风险、疑似不实提示、注入隔离、结构化简报 |
| 命令行 | `apps/resilmesh-cli` | — | `demo` / `sim` / `brief` / `keygen` / `serve` / `version` |
| 仿真控制台 | `web/index.html` | — | 7 个视图的单文件暗色液态玻璃控制台（数据内联、离线可用） |

合计 **125 项测试**：`core 18 + proto 17 + crypto 33 + qos 11 + chat 12 + planner 13 + gateway 8 + situation 13`，CLI 与集成仿真由 `resilmesh demo` 覆盖。

---

## 2. 快速开始

环境要求：Rust 1.75+（stable 即可），无系统级依赖；Python 3 仅用于重新构建控制台（可选）。

```bash
cd resilmesh
cargo test --workspace                 # 125 项单元测试
cargo build --release                  # 生成 target/release/resilmesh

# 一键跑完 6 组仿真并写出 demo-output/*
./target/release/resilmesh demo --out demo-output

# 生成可交互控制台（把 dashboard-data.json 内联进单文件 HTML）
python3 scripts/build_dashboard.py     # -> web/index.html

# 可选：本地以 OpenAI 兼容方式体验模拟网关
./target/release/resilmesh keygen --label demo   # 生成 rm_live_… API Key（明文只显示一次）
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
resilmesh brief [--out <文件>]                    对内置样例运行 AI 态势分析（规则兜底）并输出 Markdown 简报
resilmesh keygen [--label <名称>]                 生成一枚 API Key（明文只显示一次）
resilmesh serve [--addr <地址>]                   启动 OpenAI 兼容模拟网关（默认 127.0.0.1:8443）
resilmesh version | --help
```

> `serve` 的推理后端是确定性模拟器（模型 ID `resilmesh-mock`），用于验证 API 契约、流式 SSE、鉴权、配额与审计，不加载真实 GGUF 权重。示例：`{"model":"resilmesh-mock","messages":[{"role":"user","content":"你好"}]}`。

---

## 3. 仓库结构

```text
resilmesh/
├── Cargo.toml / Cargo.lock            # workspace（8 个 crate + 1 个 CLI）
├── LICENSE                            # CC BY-NC 4.0 + NO CLAUDE（source-available）
├── README.md                          # 本文件
├── crates/
│   ├── resilmesh-core/                # 错误码、常量、HLC、G-Set、权限位、离线网关
│   ├── resilmesh-proto/               # CRC16/CRC32C、24B 帧、wire 编解码、消息定义
│   ├── resilmesh-crypto/              # HKDF、AAD、证书/CRL、房间密钥、AEAD、SCKE、Shamir、API Key
│   ├── resilmesh-qos/                 # WSP-RM 调度器：5 令牌桶 + 暂停/恢复 + 严格模式
│   ├── resilmesh-chat/                # 房间、成员、权限、发件箱、反熵同步、SOS 防误触
│   ├── resilmesh-planner/             # 节点画像、硬门槛、子集 DP、估算器、降级链、慢节点
│   ├── resilmesh-gateway/             # 最小 HTTP/1.1 服务 + OpenAI 风格响应 + 审计 + 用量
│   └── resilmesh-situation/           # 清洗/去重/分类/归并/区域/谣言线索/注入隔离/简报/复核
├── apps/resilmesh-cli/                # 可执行程序 resilmesh（demo / sim / brief / keygen / serve）
├── proto/resilmesh/v1/*.proto         # 参考 schema（common/transport/inference/gateway）
├── web/
│   ├── dashboard.template.html        # 控制台模板（CSS/JS 内联，__RESILMESH_DATA__ 占位）
│   └── index.html                     # 构建后的单文件控制台（数据内联，离线可用）
├── scripts/build_dashboard.py         # 模板 + dashboard-data.json -> web/index.html
├── docs/
│   ├── 工程实现说明.md                 # 逐 crate 设计、算法、参数与代码路径
│   ├── 测试报告.md                     # 125 项测试清单、分组统计与仿真结果
│   └── 验收对照表.md                   # 设计文档要求 ↔ 实现 ↔ 证据（含未实现项）
├── android/                           # 安卓端主控 / 分机工程（v0.4.1，见 android/README.md）
│   ├── build.py / build.bat           # 跨平台一键构建链（aapt2→javac→d8→zipalign→apksigner）
│   ├── common/ master/ member/        # 原生 WebView 壳 + 双端单文件页面与资源
│   ├── tests/                         # jsdom E2E 协议测试（122 项）
│   ├── screenshots/                   # 界面预览 20 张
│   └── dist/                          # 最新主控 / 分机签名 APK
├── apple-showcase/                    # Apple HIG UI Showcase 演示页
└── demo-output/                       # resilmesh demo 的确定性产物
    ├── overview.json
    ├── sim-qos-1mbps.json
    ├── sim-qos-200kbps.json
    ├── sim-chat.json
    ├── sim-planner.json
    ├── gateway-demo.json
    ├── security-demo.json
    ├── situation-report.json
    ├── briefing.md
    └── dashboard-data.json            # 汇总数据源（控制台唯一输入，约 94 KB）
```

---

## 4. 系统分层

```text
┌──────────────────────────────────────────────────────────────────────┐
│                          表现层（Flutter 设计 / 本仓库以 HTML 控制台仿真）  │
├──────────────────────────────────────────────────────────────────────┤
│ resilmesh-gateway   OpenAI 兼容 HTTP/SSE · API Key · 限流 · 审计       │
│ resilmesh-situation 态势分析流水线（规则兜底 · 注入隔离 · 人工复核）        │
├──────────────────────────────────────────────────────────────────────┤
│ resilmesh-planner   Pipeline 分片 Planner · 估算器 · 降级链 L0–L4       │
│ resilmesh-chat      房间 / 成员 / 权限 / G-Set + HLC / 反熵同步 / 发件箱   │
│ resilmesh-qos       WSP-RM 五级调度 · 令牌桶 · 暂停闸门 · 严格退化模式      │
├──────────────────────────────────────────────────────────────────────┤
│ resilmesh-crypto    Ed25519 证书/CRL · X25519 房间密钥 · XChaCha20-Poly1305 │
│                     SCKE 短码 PAKE · Shamir 3-of-5 · API Key 哈希/掩码     │
│ resilmesh-proto     24B 帧头 + CRC16 + CRC32C · wire 编解码 · 消息常量      │
│ resilmesh-core      统一错误码 · HLC · G-Set · 权限位 · 离线网关           │
└──────────────────────────────────────────────────────────────────────┘
       设计中的 iroh 1.x QUIC/TLS1.3 传输与 llama.cpp RPC 运行时不在本仓库内，
       本仓库以内存参考实现 + 确定性仿真验证协议、算法与边界条件。
```

设计文档中锁定的参数在代码中保持一致：五级 QoS 份额（P1 15% / P2 live 12% + sync 3%（滑窗 12 内 sync ≤ 3）/ P3 10% / P4 70%）、低带宽严格阈值 `< 256 kbps`、chunk = `clamp(0.02·C/8, 4 KiB, 128 KiB)`、P4 TTL 5 s、暂停恢复需 ≥ 3 s、Planner 权重 `0.30c + 0.20l + 0.15a + 0.15s + 0.10e + 0.10idle`、硬门槛（电池 ≤ 20% 未充电 / 移动端 45°C、桌面 85°C / 热 Serious / 无 opt-in / RTT > 100 ms）、DP 最多 4 个远端 stage、API Key 格式 `rm_live_<8 位 key_id><32 位 secret>`。

---

## 5. 夜间施工仿真结果（`resilmesh demo` 确定性输出）

所有时间戳固定在 `2026-12-22 03:40:12 +08:00`（`NOW_MS = 1_797_882_012_000`），同样输入永远得到同样输出。

### 5.1 WSP-RM 五级 QoS（30 s 仿真）

| 场景 | P0 首包 | P0/P1/P2 送达 | P3 发送 | P4 发送 | 其他 |
| --- | ---: | --- | ---: | ---: | --- |
| 1 Mbps 弱网（非严格） | 0 ms | 15/15、30/30、180/180 | 48/70（结束时排队 22） | 12/20，8 个因 TTL 5 s 丢弃 | `rpc_allowed=true`，闸门事件 0 |
| 200 kbps 窄带（< 256 kbps 严格模式） | 0 ms | 15/15、30/30、180/180 | 0/70（队列剩余 70） | 0/20（丢弃 20） | `strict_priority=true`，`rpc_allowed=false`，`pause_reason=low_bandwidth` |

不变量检查全部为 `true`：P0 全部送达、P0 首包最先、RPC 暂停期间零发送、严格模式 P4 零发送。

### 5.2 弹性聊天（G-Set + HLC）

- 分区愈合：四端（master / phone-a / phone-b / tablet-c）各 5 条，`converged=true`，一轮反熵完成。
- 主控离线：成员继续聊到 7 条，主控停在 5 条（落后 2）；主控回归后一轮同步追平 7/7/7/7。
- 幂等：重复投递返回 `changed=false`；HLC 在时钟回拨与巨大偏移下仍保持确定性排序。
- 伪造官方通知：普通成员发送被拒 `0x2005 forged_official_notice`。
- 禁言：普通消息被拒 `0x2003 permission_denied`，但 **SOS 仍可发送**（安全兜底不因禁言失效）。
- 踢人轮换：踢出 `tablet-c` 后房间 epoch 1 → 2，旧密钥无法解密新消息。
- 发件箱：`pending(attempts=0)` → `pending(attempts=1, 3 端待 ACK)` → `acked`。
- SOS 防误触：0.5 s 内确认被拒 `TooEarly{wait_ms:1000}`；2 s 确认成功；冷却期内再次确认被拒 `Cooldown{remaining_ms:9500}`。

### 5.3 Pipeline 分片 Planner

| 项 | 基准 7 节点 | `lib-pc` 掉线后重规划 |
| --- | --- | --- |
| 方案 | 2 stage：master 2 层 + 李老师的笔记本 34 层 | master + phone-a（李老师笔记本掉线，剩余符合门槛 worker 2 个） |
| 预估吞吐 | **10.37 tok/s**（单 token 96.4 ms） | **6.46 tok/s** |
| 主控单机 | 5.22 tok/s | — |
| 加速 | **1.99×** | — |
| 瓶颈 | 李老师的笔记本 lib-pc（62.2 ms，64%） | — |
| 降级 | — | **L1 重规划**（≤ 10 s，在 token 边界恢复会话） |

硬门槛排除：`tablet-c`（电量 ≤ 20% 未充电）、`phone-d`（47°C，热 Serious）、`phone-e`（未开启算力贡献）；`phone-a`、`phone-b` 未入选 DP 最优方案。估算器风险 `green`（主控完整模型需 3780 MB，可用 6000 MB，余量 58.7%，集群层容量 224/36；4K 上下文 KV 缓存 576 MB）。慢节点检测：`phone-a` 在第 14 个连续慢 token 被标记；降级链 L0–L4 全表可查。

### 5.4 OpenAI 兼容网关契约（真实本地回环 HTTP）

| 请求 | 结果 |
| --- | --- |
| `GET /healthz` | 200 `{"status":"ok",...}` |
| `POST /v1/chat/completions`（无 Key） | 401 `api_unauthorized`，错误体 `resilmesh_code=0x5001`，并写入审计（`request_id=auth-failed`） |
| `POST /v1/chat/completions`（非流式） | 200 `chat.completion`，`chatcmpl-rm-000001`，usage `22 + 100 = 122` |
| `POST /v1/chat/completions`（`stream=true`） | 200 `text/event-stream`，71 个 `data:` 事件（`chat.completion.chunk`）+ `data: [DONE]`，中文按 2 字符切片安全 |
| `GET /v1/models` | 200，三个模型：`resilmesh-qwen3-4b-q4km`、`resilmesh-qwen2.5-1.5b-q4km`、`resilmesh-mock` |
| `POST /v1/embeddings`（预留） | 501 `not_implemented` |

审计 3 条（1×401 + 2×200）；用量：本分钟窗口 2 次请求，累计 2 次 / 197 tokens；结束后 `in_flight=0`。

### 5.5 安全原语自检（`resilmesh sim security`）

- 设备证书：CRK 签发 `serial=1`，吊销前校验通过；CRL 签名校验通过；吊销后返回 `0x1009 cert_revoked`；篡改权限位 / node_id / CRL 均被拒。
- 房间密钥：X25519 封装（绑定 `room_id + epoch` 的 AAD）解封成功；错误 epoch 解封被拒；epoch 密钥彼此不同且确定性。
- 聊天密封：XChaCha20-Poly1305 + Ed25519 往返成功（示例密文 52 B）；篡改密文被拒；AAD 中 epoch 不匹配被拒；把 priority 从聊天改成 SOS 会导致解密失败。
- Shamir：GF(256) 3-of-5，任取 3 片恢复 CRK seed，带校验前缀识别不足份额 / 损坏份额。
- API Key：`rm_live_…` 生成 / 解析 / 加盐哈希校验；错误 secret、错误 key_id、已吊销 Key 均被拒；掩码仅保留前 4 位。

### 5.6 AI 态势分析（内置样例，规则兜底）

- 18 条消息 → 去重后 17 条（重复 1 条：同房间 10 分钟内相同规范化文本）。
- 9 起事件：
  - `critical`：建筑受损（位置待核实）、受伤（位置待核实，大出血）——无位置信息如实保留“待核实”，不编造。
  - `high`：被困（D 栋 2 单元）、寻人（位置待核实）、道路损毁（建设路）、受伤（B 栋 5 单元）、被困（A 栋 3 单元 2 人，2 条消息合并）、缺水缺药（C 栋）。
  - `medium`：缺水缺药（E 栋）。
- 紧急告警 3 条（`msg-0005` 大出血、`msg-0008` 墙体裂缝+屋顶漏水、`msg-0012` SOS），全部 `rule_generated=true`、待人工确认。
- 疑似不实线索 2 条（`msg-0010`、`msg-0011`，置信 0.92，4 个信号：转述无来源 / 绝对化 / 与官方通知 `notice-0001`「供水尚未恢复」矛盾 / 10 分钟内跨 2 个房间复制），状态 `pending_review`，措辞为“疑似不实，请人工核验：…”，不出现“谣言”。
- 提示注入：`msg-0013` 命中注入特征被隔离（不送入模型批次），规则分类为 `not_request`。
- 区域：15 台设备、10 台在线；A 区 6 台仅 2 台在线（离线率 67%，15 分钟内掉线 3 台）→ `high`；其余片区正常。注记“设备失联，不代表人员遇险”。
- 设备与算力建议 8 条：`stop_compute`（小周手机 18%、李医生平板 14%）、`throttle`（4 台节点 ≥ 45°C 集群过热）、`reserve`（多台电量 ≤ 20%）、`compute_headroom_lt30`（算力余量 22% < 30%）。
- 简报：七节结构（总体概况 / 事件与求助 / 区域在线 / 物资·医疗·寻人线索 / 疑似不实 / 设备与算力建议 / 待办建议），`model="rule-fallback"`、`rule_generated=true`、`ai_generated=false`、`needs_human_review=true`，数字全部来自确定性统计，`numbers_checked=true`；生成耗时约 12 ms（页面显示“12 ms（规则计算）”）。

---

## 6. 设计取舍与边界（如实说明）

| 设计文档要求 | 本仓库状态 | 说明 |
| --- | --- | --- |
| Rust core + Flutter UI | ◐ 部分 | core 全部 Rust 实现；UI 以单文件 HTML 仿真控制台呈现（移动端 Flutter 壳与原生 Noise/组网绑定不在本仓库） |
| iroh 1.x QUIC / TLS 1.3 传输 | ○ 未包含 | 以 24 B 二进制帧 + 确定性内存网络（QoS 调度器 / 聊天同步）验证协议语义；不引入外网依赖 |
| llama.cpp RPC（PP-only）运行时 | ○ 未包含 | Planner、估算器、降级链、KV 缓存公式、慢节点检测完整实现；`serve` 的推理后端为确定性 mock |
| 聊天持久化 | ◐ 部分 | G-Set + HLC、反熵同步、发件箱、权限、SOS 防误触为完整内存参考实现；未接 SQLite / 文件 WAL |
| 安全原语 | ◐ 部分 | Ed25519 / X25519 / XChaCha20-Poly1305 / HKDF / Shamir / SCKE / API Key 基于 RustCrypto 等成熟库；属参考实现，**未审计**，不应用于真实生产密钥体系 |
| AI 态势分析加载真实小模型 | ○ 未包含 | 规则兜底路径为默认且完整可用；模型校验、白名单、禁词、输出校验、复核状态机已实现，未打包 GGUF 权重（体积与许可原因） |
| 测试基线（分类 ≥ 75%、高危召回 ≥ 90%） | ◐ 仿真样例 | 内置 18 条样例覆盖全部 8 类，规则路径可复现；尚未构建独立标注集做统计验收 |
| 网关 embeddings / rerank | ○ 预留 | 返回 501，符合设计文档 v1.1 预留的约定 |
| 手机端联动 / 实际组网 | ◐ 安卓演练包 v0.4.1 | `android/` 提供主控 / 分机两个可安装 APK（局域网 UDP 47820 房间 + UDP 47900 中继/世界端口，明文 JSON 协议、WebView UI），支持双机同 Wi-Fi / 手动 IP / 同机双开 127.0.0.1 / 分机单机演示；**强制世界频道（打开即入、免审批、不可退出）、附近小群强制编组（每 6 人一组、组内隔离）、多跳中继（最多 4 跳）**；v0.4.1 为 Apple HIG 界面 + 自动浅/深色 + 直连优先 + 后台暂停 WebView 计时器；122 项 jsdom 端到端测试通过，**尚未做真机安装与真实 Wi-Fi 收发验证**，详见 `android/README.md` |

---

## 7. 文档索引

- `docs/工程实现说明.md`：逐 crate 的结构、关键函数、算法与参数、数据流。
- `docs/测试报告.md`：125 项测试名称与断言要点、仿真结果明细。
- `docs/验收对照表.md`：设计文档章节 ↔ 代码 ↔ 测试/产物 的三方对照，含差距清单。
- `proto/resilmesh/v1/*.proto`：与 Rust 线编码一一对应的参考 schema。
- `web/dashboard.template.html` + `scripts/build_dashboard.py`：控制台源码与构建方式。
- `android/README.md` + `android/dist/*.apk`：**安卓端主控包 / 分机包 v0.4.1**（同一 Wi-Fi 自动发现、审批入群、聊天 / 官方通知、长按 SOS 与确认、事件复核 / 简报、算力门槛、强制世界频道、附近小群强制编组、多跳中继、Apple HIG 界面与省电优化；含安装、六种联调方式、构建方法、122 项测试与协议速查）。
- 上一级目录《夜间施工总报告.md》：夜间施工全过程、产出清单、复现方式与后续路线。
- 上一级目录《应急兜底自组网平台（ResilMesh）完整项目方案.md》：立项级设计文档 v1.0。

---

## 8. 免责声明

本项目用于技术预研、教学演示与工程评审。任何真实应急场景中的求救、医疗、救援调度与信息发布，必须以现场专业人员与主管部门的判断为准。系统不替代人工决策，不对因使用本参考实现产生的任何后果承担责任。

---

## 9. 许可证

本项目采用 **[CC BY-NC 4.0 + NO CLAUDE License](LICENSE)**（SPDX：`LicenseRef-CC-BY-NC-4.0-NoClaude`）：

- 允许个人学习、研究、教学与非商业性使用、修改与分享，须保留署名并注明是否修改，不得用于商业目的；
- 附加条款（ADDENDUM -- NO CLAUDE EXCLUSION）：禁止将本项目或其衍生作品用于训练、微调、蒸馏任何由 Anthropic 公司提供或主导的 AI 模型（包括但不限于 Claude 系列），亦不得将其作为此类模型的提示、检索或评测素材；
- 本许可证属于 **source-available**，不是 OSI 认可的开源许可证；
- Copyright (c) 2026 DRS6767。完整法律文本以根目录 [`LICENSE`](LICENSE) 为准（与 [`DRS6767/campus-run-match`](https://github.com/DRS6767/campus-run-match) 使用同一许可证）。
