# ResilMesh 安卓端 · 主控包 & 分机包（v0.4.2）

> 应急演练用的局域网自组网 App：**不依赖外网、不依赖服务器**。主控手机开热点或与分机连同一个 Wi-Fi，即可完成「发现 → 审批入群 → 群聊 / 官方通知 → SOS 求救与确认 → 事件复核 / 灾情简报 → 设备算力门槛」。
>
> **v0.4.2 新增：默认深色 + 多档省电**。首次启动即深色主题与 `#000000` OLED 纯黑底色，并同步原生启动窗口、WebView 背景与系统栏图标；「设置 → 外观与省电」提供深色 / 浅色 / 跟随系统与三档省电（智能省电默认 / 深度省电 / 均衡），支持低电量（≤ 20% 未充电）或高温（≥ 45°C）自动切深度省电、恢复后自动退出，可独立关闭动画与 OLED 纯黑；原生 `UdpBridge` 默认改用标准 Wi‑Fi 锁，新增 `setPowerMode` 按档位重取 Wi‑Fi 锁，并补齐 `WifiLock` 所需的 `WAKE_LOCK` 权限；版本号 0.4.2（versionCode 402），E2E 测试扩充到 149 项。
>
> **v0.3.0 新增：强制世界频道（打开即入、免审批、不可退出）+ 附近小群强制编组（每 6 人一组、组内隔离、不可退出）+ 多跳中继（直连不到主控的远端分机，经附近已接入分机中继接入，最多 4 跳）**。世界频道负责把附近所有人拉进同一个大聊天室，附近小群负责把大家强制拆成 6 人小组私聊，多跳中继负责把「相邻但较远」的设备串起来。
>
> **v0.4.1：后台省电 + 跨平台一键构建**。原生 `MainActivity` 在 `onPause` 暂停 WebView 计时器（`pauseTimers()`）、`onResume` 恢复，退到后台后网页层不再空转 JS 定时器与动画，原生 UDP 线程仍继续收包排队；`build.py` 自动探测 JDK 17+ / Android SDK / 最新 build-tools，Windows / macOS / Linux 通用，新增 Windows `build.bat`。
>
> **v0.4.0：Apple HIG 风格重构 + 性能优化**。双端页面按 Apple Human Interface Guidelines 重做（分组圆角卡片、系统语义色、清晰字体层级、44px 触控目标、纯色表面，去掉背景模糊 / 霓虹渐变 / 发光阴影与持续动画）；周期轮询在页面不可见时暂停，数据未变化时不重建 DOM 并保留滚动位置；世界频道 / 附近小群 / 多跳中继能力全部保留，并加强「直连优先」。

| 包 | 文件 | 包名 | 版本 | 大小 | SHA-256 |
| --- | --- | --- | --- | ---: | --- |
| 主控端 | `dist/ResilMesh-Master-v0.4.2.apk` | `com.resilmesh.master` | 0.4.2（versionCode 402） | 58,051 B | `9e7d9f95d60eca563620781a7fe0f785cef0cffaabaafaac65e9837b09ff121d` |
| 分机端 | `dist/ResilMesh-Member-v0.4.2.apk` | `com.resilmesh.member` | 0.4.2（versionCode 402） | 58,051 B | `00539a4be5f11a5fdba10c80f9015088d9ccd9ec24396c21cd9ab9cc018744d9` |

- 系统要求：Android 8.0 及以上（minSdk 26，targetSdk 34），需要系统 WebView（Android 8+ 默认自带）。
- 权限共 6 项：`INTERNET`、`ACCESS_NETWORK_STATE`、`ACCESS_WIFI_STATE`、`WAKE_LOCK`（`WifiLock` 必需，普通权限无弹窗）、`CHANGE_WIFI_MULTICAST_STATE`、`VIBRATE`。**不申请**位置、相机、麦克风、短信、通讯录、存储。
- 签名：测试自签证书（RSA 2048，完整写入 v1 + v2 + v3 签名；以 `--min-sdk-version 21` 执行 `apksigner verify` 三项均为 true，以清单 minSdk 26 校验时 v2 + v3 为 true），证书 DN `CN=ResilMesh Test, OU=Emergency Mesh, O=ResilMesh Project, L=Guangzhou, ST=Guangdong, C=CN`，SHA-256 指纹 `89526f4cf3c035865749878aec182db7f55d803beb08cef7aaca12ac637ae795`。两个包共用同一证书，**仅供自测，不是应用商店/生产发布签名**。
- 从 v0.4.0 / v0.4.1 升级：包名、签名证书、本地存储键（`rm_master_v040` / `rm_member_v040`）全部不变，可直接覆盖安装并保留数据；新增外观 / 省电偏好单独存于 `rm_theme_v1` / `rm_power_v1`（首次启动使用默认深色 + 智能省电）。
- 从 v0.3.0 及更早升级：包名相同可直接覆盖，但 v0.4.x 使用新的本地存储键 `rm_master_v040` / `rm_member_v040`，不会带入 v0.3.0 的旧状态（覆盖安装后以全新状态启动）。

---

## 1. 安装

把两个 APK 传到手机，点开安装（首次需允许「安装未知来源应用」）；或电脑用 adb：

```bash
adb install -r dist/ResilMesh-Master-v0.4.2.apk
adb install -r dist/ResilMesh-Member-v0.4.2.apk
# 卸载
adb uninstall com.resilmesh.master
adb uninstall com.resilmesh.member
```

> 两个包包名不同、图标/名称不同（「ResilMesh 主控」「ResilMesh 分机」），可同时装在同一台手机。
> 旧版本（v0.2.0 或更早）包名相同可直接覆盖安装；若签名不一致，先卸载旧包。

---

## 2. 联调方式（任选）

### 方式 A：两台手机 · 同一 Wi-Fi 自动发现（推荐）

1. 两台手机连**同一个 Wi-Fi / 同一个手机热点**（主控开热点、分机连热点也可）。
2. 先打开 **ResilMesh 主控**，保持前台；「分机」页顶部可看到本机 IP 与 `UDP :47820` / `UDP :47900` 状态。
3. 打开 **ResilMesh 分机**，默认直接落在「世界」Tab：顶部横幅先 `搜索主控中…`，发现主控后横幅变「等待主控审批」，**同时世界频道已自动加入**（无需等待审批，可立刻在世界频道发言）。
4. 主控「总览」页出现 **待审批卡片**，点 **批准入群**；分机横幅变绿「已加入 · 房间 hq-001 · epoch 1」。
5. 切到主控底部的「世界」Tab：可看到在线世界成员、附近小群（1组 / 2组…），并能以主控身份向世界频道或某个小群发言。

### 方式 B：发现不了 · 分机手动填主控 IP

部分路由器/校园网开启 **AP 隔离** 或过滤广播/组播时自动发现会失败：

1. 主控「分机」页抄下 **本机 IP**（如 `192.168.43.1`）。
2. 分机「设置」→「手动指定主控 IP」填入该 IP → 保存 → 分机立刻向该 IP 单播 `discover`。
3. 其余同方式 A（世界频道/小群同样自动生效）。

### 方式 C：一台手机双开（分屏 / 快速切换）

1. 先打开 **主控**，再打开 **分机**（可同屏分屏，或放后台别被系统清理）。
2. 分机「设置」→ 点 **填入 127.0.0.1（同机双开）** → 保存。
3. 分机发现 127.0.0.1 的主控 → 切回主控点「批准入群」即可。
4. 说明：主控在后台时原生 UDP 线程仍会收包排队（队列 400 条）；建议两台 App 都设为「允许后台运行 / 关闭电池优化」。
5. **注意**：同机双开的两个 App 都会尝试绑定中继/世界广播端口 `UDP 47900`（`SO_REUSEADDR`），Android 可能只把广播/单播投给其中一个 socket，所以**世界频道在线汇总、小群编组、中继链路建议用 2～3 台真机测试**；同机双开仍可测基础发现、审批、聊天与 SOS。

### 方式 D：只有一台手机 · 分机「单机演示」

分机「设置」→ 打开 **单机演示模式**：不经过网络，本地模拟世界频道消息与附近用户回复、演练主控的官方通知、聊天自动回复、SOS 1.9 秒后收到带 `ref_msg_id` 的官方确认。关闭开关后回到真实发现流程。

### 方式 E：真机测「强制世界频道 + 强制附近小群」

1. **2 台手机**（主控 + 1 台分机）：分机打开即自动进「世界」，不需批准就能发消息；主控「世界」页只看到 1 人在线、1组（1/6）。
2. **7 台分机 + 1 台主控**：每台分机打开后都会**自动强制编组**，接入顺序第 1～6 台进「1组」，第 7 台自动开「2组」；分机「世界」页可切「👥 我的附近小群 · 1组（强制）」，只能看到本组消息；世界频道里 1组 / 2组仍然互通。
3. 世界频道与小群都**没有退出/退群入口**，主控也不能把分机踢出世界频道或小群（主控的移出/拒绝只作用于演练房间）。
4. 分机在「设置」里可以关闭「作为中继」帮助别人，但**不能**关闭自己接入世界频道/小群；「仅经中继接入（测试用）」只影响链路选择。

### 方式 F：3 台手机 · 真机测 2 跳中继（「相邻远的设备通过其他设备连在一起」）

同网段里大家都能直连主控，所以 **默认直连优先**（重新搜索前 1.5 s 只走直连，避免明明能直连却先挂到邻居中继；已挂中继时仍每 2.5 s 绕过中继探测主控，能直连会自动切回直连）。要在这张网里真机体验中继，用分机设置里的测试开关强制走中继：

1. 手机 M 打开主控；手机 B 打开分机，正常发现主控 → 主控批准入群（B 自动作为中继节点待命，UDP 47900）。
2. 手机 C 打开分机；等它连上主控后，进入 C 的「设置」→ 打开 **「仅经中继接入（测试用）」**。C 会立刻忽略直连主控应答并重新搜索，约 1～2 秒后挂到附近已接入的分机（B）上。
3. 看 C 顶部横幅：`已发现主控（经中继 分机-xxxx · 2 跳）`；C「设备」页：`主控 → 经中继「分机-B」· 2 跳（中继地址 …）`；C「世界」页成员条：`我：经中继 分机-B · 2 跳`。
4. 看 B「设备」页：`作为中继 → 已开启 · 正在帮助 1 台设备接入`。
5. 看主控「世界」页成员条：C 显示 `中继 2 跳`；C 发的世界频道消息带「经中继 2 跳」标记。
6. 主控照常在「总览」批准 C：批准/聊天/官方通知/SOS 确认都经 B 转发（`r_up` / `r_down` 信封），对上层功能透明。
7. 关闭 C 的「仅经中继接入」开关：C 自动回退直连主控（约 1～2 秒），B 的「正在帮助」回到 0 台，B 在线名单同步清理。
8. **3 跳及以上**（S → R → B → 主控）需要真实隔离的拓扑（例如分段网络 / 访问控制只允许相邻设备互通，或 E2E 内存总线里的拓扑隔离测试），同一 Wi-Fi 下手机默认会优先挂到 1 跳中继，不会主动绕远。

---

## 3. 建议测试清单（对照勾选）

| 编号 | 操作 | 预期 |
| --- | --- | --- |
| T01 | 主控启动，看「分机」页 | 显示本机 IP、`UDP :47820` 与 `UDP :47900` 就绪；总览 4 个 KPI、9 起种子事件、仿真基线 4 项 |
| T02 | 分机启动（同 Wi-Fi） | 1–3 秒内横幅变「等待主控审批」；**同时世界频道已自动加入**；主控「总览」出现待审批卡片 |
| T03 | 主控点「批准入群」 | 分机变绿「已加入 hq-001 · epoch 1」；分机聊天页同步房间历史与官方通知「演练开始…」 |
| T04 | 主控点「拒绝」另一台分机 | 该分机横幅变红显示被拒原因与「重新搜索」按钮；**但它仍留在世界频道，仍可世界频道发言** |
| T05 | 分机聊天页发文字 | 主控聊天页收到，分机气泡从「发送中」变已送达；主控发消息，全部分机收到 |
| T06 | 主控切到「官方通知」再发一条 | 分机气泡为蓝色「官方通知」样式并带标识；分机发出的消息不能被伪造为官方 |
| T07 | 分机 SOS 页：轻触一下大圆按钮就松手 | 进度环未满，取消并提示，不发送 |
| T08 | 分机 SOS 页：按住大圆按钮 ≥ 1.2 秒 | 进度环走满触发；可先选位置 chip 并填备注；进入 10 秒冷却 |
| T09 | 看主控「事件」/「总览」 | 顶部/告警区出现红色 SOS 弹窗（含位置、备注、分机名）；「确认并归档」或「忽略」 |
| T10 | 主控确认 SOS 后看分机 | 分机 SOS 历史变「主控已确认」，并收到带 `ref_msg_id` 的官方通知 + 振动 |
| T11 | 主控把分机「禁言」 | 分机设备页显示禁言；房间聊天被拒（`0x2003`），但 **SOS 仍可发出**；**世界频道发言也不受房间禁言影响** |
| T12 | 主控「解除禁言」 | 分机恢复房间聊天 |
| T13 | 主控把分机「移出」 | 分机弹出被移出提示；主控 epoch 1 → 2；原分机可点「重新提交入群申请」→ 再批准后恢复聊天（epoch 2）；**被移出期间仍留在世界频道** |
| T14 | 分机 B 在被审批前先按 SOS（长按 1.2 秒） | SOS 进发件箱显示「待补发」；主控批准后自动补发并被主控弹窗确认 |
| T15 | 分机断网/退出 8 秒以上再回来 | 横幅回「搜索主控中」，历史消息标失败可点重发；回到同一主控后免审批自动重连（已批准成员），世界频道自动重连 |
| T16 | 主控「事件」页筛选 + 复核 | 筛选生效；确认/否决写入复核记录；红色紧急事件排前 |
| T17 | 主控「事件」页点「生成灾情简报」 | 弹出七节/五小节 Markdown 简报（含规则标识与 AI 辅助参考声明），可一键复制 |
| T18 | 分机「设备」页 | 电量大数字、电池条、温度、RTT、上行链路（直连 / 经中继 N 跳）、作为中继台数、世界频道与小群状态；算力门槛（≤20% 未充电→停算、≥45°C→降级）生效 |
| T19 | 分机改节点名 / 手动主控 IP | 改名后主控成员列表与世界频道成员同步；手动 IP 保存后立即按该地址重新发现 |
| T20 | 主控「设置」→「重置全部演示数据」 | 成员、消息、告警、事件复核、世界成员、小群、世界消息清空并恢复种子数据；分机侧需重新申请入群 |
| **T21** | 分机一打开（不审批）看底部 Tab | 默认停在「世界」Tab；世界页显示「强制加入 · 无需审批 · 不可退出」；输入框可用，发消息后其他分机与主控「世界」页都能收到 |
| **T22** | 主控拒绝/移出某分机后再看其世界页 | 房间状态变「申请被拒 / 已移出」，但 `已接入` 世界频道仍在，仍能收发世界频道消息 |
| **T23** | 主控「世界」Tab 发一条广播 | 在线分机即使仍在「等待审批」也能收到；主控世界消息以主控身份显示 |
| **T24** | 7 台分机依次打开 | 主控「世界」页显示 2 个附近小群：1组满 6 人（6/6），第 7 台自动进 2组；分机世界页可在「世界频道」与「我的附近小群 · N组（强制）」之间切换，显示「强制」字样 |
| **T25** | 1组发小群消息 / 2组发小群消息 | 同组在线成员都收到并回显；另一组成员收不到、世界频道里也看不到；切到世界频道后两组又能互通 |
| **T26** | 3 台手机：主控 + 分机 B（直连）+ 分机 C 打开「仅经中继接入（测试用）」 | C 忽略直连，自动挂到 B（或另一台在线分机），横幅显示「经中继 … · 2 跳」；C 世界频道发言带「经中继 2 跳」标记；主控批准后 C 房间聊天、官方通知、SOS 确认均经 B 转发正常 |
| **T27** | 看 B 的「设备」页与主控「世界」页 | B 显示「作为中继 · 正在帮助 1 台设备接入」；主控成员条 C 显示「中继 2 跳」 |
| **T28** | 关闭 C 的「仅经中继接入」开关 | C 1–2 秒内自动回退直连主控（主控地址变回真实主控 IP，横幅中继字样消失）；B 的「正在帮助」回到 0 台 |
| **T29** | 世界频道历史超过 50 条 / 长消息 | 新分机自动入频道时按 ≤5.2 KB 分片拉取最近 50 条世界消息与本组小群历史，不因 UDP 超长丢历史 |
| **T30** | 双端首次安装启动（清除应用数据） | 默认深色主题 + `#000000` 纯黑底色；设置页「外观与省电」默认选中「深色 / 智能省电」，三个省电开关全部开启；状态栏 / 导航栏为深色图标方案 |
| **T31** | 设置页切换「浅色 → 深色 → 跟随系统」 | 页面背景、卡片、状态栏 / 导航栏立即切换并持久化；杀进程重开保持上次选择；跟随系统时随系统深浅色变化 |
| **T32** | 设置页切换「深度省电 / 均衡 / 智能省电」 | 卡片摘要、生效标签、Wi‑Fi 锁标签与轮询 / 心跳参数同步变化；主控 / 分机均无卡死或断连；重开后保持所选档位 |
| **T33** | 电量降到 ≤ 20%（未充电）或温度 ≥ 45°C，再充电至 80% | 自动切到深度省电并显示「低电量 N% / 高温 N°C → 自动深度省电」；恢复后自动回到原档位；关闭「低电量自动深度省电」后不再自动切换；关闭 OLED 纯黑后深色底色变为 `#111113` |

---

## 4. 界面预览

截图取自与 APK 内完全相同的 `assets/www/index.html`（v0.4.2，默认深色主题 + 智能省电），在 Chromium 移动视口（390×844 @2x）下注入模拟 NativeBridge 渲染，用于预览界面；**不是真机截屏**。v0.4.2 默认深色 / OLED 纯黑，另附省电面板、低电量自动降档与浅色主题补充图。

**主控端（6 个底部 Tab：总览 / 世界 / 事件 / 聊天 / 分机 / 设置，默认深色）**

| 总览 | 世界（强制频道 + 小群） | 事件 |
| --- | --- | --- |
| ![主控-总览](screenshots/master_home.png) | ![主控-世界](screenshots/master_world.png) | ![主控-事件](screenshots/master_events.png) |

| 聊天 | 分机（成员管理） | 设置 |
| --- | --- | --- |
| ![主控-聊天](screenshots/master_chat.png) | ![主控-分机](screenshots/master_network.png) | ![主控-设置](screenshots/master_settings.png) |

**分机端（5 个底部 Tab：世界 / 聊天 / 求救 / 设备 / 设置，默认深色 + 单机演示）**

| 世界频道（强制加入） | 我的附近小群（强制编组） | 聊天 |
| --- | --- | --- |
| ![分机-世界](screenshots/member_world.png) | ![分机-小群](screenshots/member_squad.png) | ![分机-聊天](screenshots/member_chat.png) |

| 求救（长按 SOS） | 设备（中继链路） | 设置 |
| --- | --- | --- |
| ![分机-求救](screenshots/member_sos.png) | ![分机-设备](screenshots/member_device.png) | ![分机-设置](screenshots/member_settings.png) |

**v0.4.2 省电 / 浅色补充（另 9 张，共 21 张）**

| 主控-省电面板 | 主控-深度省电 | 主控-低电量自动降档 | 分机-省电面板 |
| --- | --- | --- | --- |
| ![主控-省电面板](screenshots/master_power_panel.png) | ![主控-深度省电](screenshots/master_power_ultra.png) | ![主控-低电量](screenshots/master_power_lowbattery.png) | ![分机-省电面板](screenshots/member_power_panel.png) |

| 分机-低电量自动降档 | 主控-浅色总览 | 主控-浅色设置 | 分机-浅色世界 | 分机-浅色设置 |
| --- | --- | --- | --- | --- |
| ![分机-低电量](screenshots/member_power_lowbattery.png) | ![主控-浅色总览](screenshots/master_home_light.png) | ![主控-浅色设置](screenshots/master_settings_light.png) | ![分机-浅色世界](screenshots/member_world_light.png) | ![分机-浅色设置](screenshots/member_settings_light.png) |

---

## 5. 功能清单

### 5.1 主控端（`ResilMesh 主控`）

- **总览**：房间卡、4 KPI、待审批卡片（批准/拒绝）、待确认 SOS 卡片、在线分机列表、仿真基线 4 项。
- **世界（v0.3.0 新增）**：世界频道 + 附近小群切换条；在线/总人数、强制加入说明；在线成员条（直连 / 中继 N 跳）；消息流（世界频道 / 各小群筛选）；主控可在世界频道或某个小群发言；成员列表与在线人数每 2 s 巡检并广播 `world_state`。
- **事件**：实时 SOS 告警区；9 起种子事件簇（2 critical / 5 high / 2 medium）；筛选、复核、一键生成七节/五小节灾情简报并可复制。
- **聊天**：房间消息流、`普通消息 | 官方通知` 切换、`msg_id` 去重。
- **分机**：本机 IP、`UDP 47820`（房间）/ `UDP 47900`（中继/世界广播）状态、成员管理（电量/温度/算力/禁言/移出并轮换 epoch；经中继成员带虚拟地址与跳数标记）。
- **设置**：主控名称、**外观与省电**（主题深色 / 浅色 / 跟随系统；省电智能 / 深度 / 均衡；低电量自动深度省电、关闭动画与过渡、OLED 纯黑背景三个开关；当前生效标签与 Wi‑Fi 锁状态）、联调步骤（含世界频道/小群/中继说明）、本机设备信息（含外观 / 省电摘要）、重置全部演示数据、交互规则（7 条）。
- **协议行为**：保留 v0.2.0 全部房间协议；新增世界频道与小群协议（见第 6 节）；远端中继成员在主控内部用虚拟地址 `r:<relayId>:<nodeId>` 标识，发送时自动封装 `r_down` 交给中继节点，因此审批/聊天/禁言/官方通知/SOS 确认都无需区分直连还是中继。

### 5.2 分机端（`ResilMesh 分机`）

- **节点身份**：`phone-` + 4 位随机 hex，保存于 `rm_member_v040`，重开应用不变。
- **世界频道（强制加入）**：打开即尝试接入，发现主控后自动发 `world_join`；不需要主控审批，被拒绝/被移出/未审批/禁言都不影响世界频道；无退出入口；消息本地待发队列在未接入时排队、接入后自动发送；带发送中/排队/失败重发状态；支持历史分片同步；世界页成员条显示直连/经中继 N 跳。
- **附近小群（强制编组）**：由主控按接入顺序**强制自动编组**，每 6 人一组（1组、2组…），不可自选、不可退出；分机「世界」页第二个 chip 切到「我的附近小群 · N组（强制）」；小群消息只转发给本组成员并单独保存/历史同步，不混入世界频道；首次编组/换组时有 Toast 提示。
- **多跳中继**：默认作为中继帮助别人（可在设置关闭「作为中继」）；直连优先（重新搜索前 1.5 s 不收中继 Offer，收到真实主控直连应答优先回直连；已挂中继时每 2.5 s 绕过中继直连探测主控，能直连就自动切回并通知下游刷新跳数）；直连一直失败才挂附近中继（1～4 跳）；中继节点用 UDP 47900 广播 `r_disc` / 回应 `r_offer`，下游 `r_attach` → `r_attached` 后所有发往主控的报文自动包成 `r_up` 经中继上送，主控下行包 `r_down` 由中继逐级/按下游表投递，支持链式多跳；6 s 中继超时重搜、12 s 下游失联清理、切换直连时发 `r_detach` 让中继立刻清理；设置里有「仅经中继接入（测试用）」开关便于同网段真机验证 2 跳。
- **聊天 / SOS / 设备 / 设置 / 返回键**：保留 v0.2.0 全部能力；设备页新增「上行链路（直连 / 经中继 N 跳）」「作为中继：正在帮助 N 台设备接入」「世界频道」「我的附近小群」「中继/世界端口 UDP 47900」；设置页新增「外观与省电」「作为中继」「仅经中继接入（测试用）」卡片；非聊天页返回先回聊天页，聊天页再按返回交还系统退出（世界页按返回也先回聊天页）。

### 5.3 世界频道 / 小群 / 中继规则要点

1. **两个聊天面互相独立**：演练房间仍需主控逐台批准；世界频道强制、免审批、全员可见；附近小群是「世界模式内的 6 人强制小组」，不是可加入/退出的群。
2. **编组规则**：主控维护 `worldMembers`（按首次 `world_join`/`world_hb` 顺序），每满 6 人自动建下一个 `sq-N`；成员掉线不释放组位（保持分组稳定）；在线判定为 8 s 内有世界心跳/报文；世界成员最多保留 200 条消息，每组小群最多 100 条，分片同步最近 50 条世界消息 / 最近 30 条本组小群消息。
3. **消息走向**：`world_chat` → 主控校验/去重 → 存世界消息 → 广播 `world_msg` 给在线世界成员（含待审批/被拒/被移出者，不含被主控重启清空后的离线成员）；`squad_chat` → 校验发送者所属组 → 存该组 → 只广播 `squad_msg` 给该组在线成员；组外成员（包括主控其它组成员）收不到。
4. **中继数据面**：分机到主控的包统一进 `r_up` 信封（`from`, `relay_id`, `rid`, `hop`, `ttl`, `payload`）；主控回复用 `r_down`（`to`, `rid`, `ttl`, `payload`）发回 `relay_id` 对应的中继，再沿下游表或链式转发到达目标；`rid` 去重 8 s；`hop` 上限 6 / 协议上限 `RELAY_MAX_HOPS=4`；中继节点本身仍可直接使用所有功能。
5. **直连优先**：同网段能直连就不绕中继；中继应答只在重新搜索 1.5 s 无直连结果后才接受；经中继时每 2.5 s 绕过中继直连探测主控，若收到真实主控直连应答（且未开「仅经中继」）自动 `r_detach` 旧中继、清空旧锚点并按真实主控重新入群/入世界，同时通知下游刷新跳数。打开「仅经中继接入（测试用）」时不探测、不自动切回。

### 5.4 v0.4.0 Apple HIG 与性能优化

- **视觉系统**：v0.4.2 起默认深色 + OLED 纯黑，可手动切换深色 / 浅色 / 跟随系统；`values/` 与 `values-night/` 两套原生主题同步启动背景与强调色；纯色分组卡片（圆角 16/22/28px）、iOS 风格语义色（系统蓝 `#007aff`、绿、红、橙、紫、青）、统一字体层级与间距；主控/分机分别使用蓝色/绿色品牌图标块，主要操作统一系统蓝；行内危险操作改为红 tint + 红字，避免大块红色按钮的压迫感。
- **原生联动**：`MainActivity` 新增 `NativeUi.setSystemBars('light'|'dark')` JS 桥，页面主题变化与分屏/系统切换外观时同步状态栏、导航栏背景色与图标深浅（`WindowInsetsController`，兼容 API 26 旧版 `SYSTEM_UI_FLAG_LIGHT_*` 回退）。
- **无障碍与 HIG**：交互控件最小 44px 触控高度、正文 15–16px、最小字号 12px；底部 Tab 加 `aria-current`，算力开关为真实 `role="switch"` + `aria-checked`；输入框全部有 `aria-label`/`placeholder`，Toast 用 `role="status" aria-live="polite"`；键盘 `:focus-visible` 2px 系统焦点环；移除弹层顶部无功能拖拽条；`prefers-reduced-motion` 时关闭过渡。
- **性能与省电**：
  - 页面所有周期任务接入 `onVisibleInterval`，`document.hidden` 时直接跳过；`visibilitychange` 回到前台立即刷新/补轮询，不靠高频定时器空转。
  - 主控周期刷新 180→240ms、状态巡检 1200→1500ms；引入状态签名 `liveSig()`，数据未变化不重建 DOM，同 Tab 刷新保留滚动位置。
  - 分机周期刷新 180→240ms、信息刷新 1500→1800ms、聊天 chrome 1000→1500ms；设备页引入 `deviceSig()`，500ms 界面 tick 不再导致数据未变时反复重绘，同 Tab 刷新保留滚动位置。
  - WebView：`setDatabaseEnabled(false)`、`setMediaPlaybackRequiresUserGesture(true)`、移除强制 `setTextZoom(100)`（跟随系统字体缩放）、缓存策略由 `LOAD_NO_CACHE` 改为 `LOAD_DEFAULT`、仅 debuggable 构建开启 `WebContentsDebuggingEnabled`。
  - 视觉零额外耗电：页面无 `backdrop-filter`、无 `@keyframes`、无持续动画、无外部字体/图片/脚本请求；仅保留按钮按压/状态切换的 0.15–0.18s 轻量过渡与 SOS 按住进度环（功能性反馈）。
- **直连优先加固**：重新搜索直连保护窗口 900→1500ms（真机慢响应下避免误挂邻居中继）；修复「经中继时收到直连应答但旧锚点未清空导致切不回直连」的问题；经中继期间每 2.5s 直连探测主控并支持下游跳数原地刷新。
- **布局细节**：世界频道/小群筛选条改为可换行，390px 一屏可完整展示两个入口、320px 自动换为两行不截断；成员条仍横向滚动；消息列表少量消息贴底显示；键值详情左对齐，避免长中文参差。

### 5.5 v0.4.1 变更

- **后台暂停 WebView 计时器**：`MainActivity.onPause()` 在 `webView.onPause()` 之后调用 `webView.pauseTimers()`，`onResume()` 先 `resumeTimers()` 再 `onResume()`；退后台后页面 JS 定时器、CSS 过渡与动画全部挂起，不再周期性唤醒 CPU；原生 `UdpBridge` 线程不受影响，继续收包入队，回前台集中处理，`visibilitychange` 会立刻补一次刷新。与 v0.4.0 的 `document.hidden` 守卫叠加，前台切页/分屏也不空转。
- **跨平台构建脚本**：`build.py` 不再硬编码 Linux 路径，按以下顺序自动探测：
  - JDK：`JAVA_HOME` → PATH 中 `javac` → Windows 常见目录（`D:\KazumiDev\jdk`、`D:\android-tools`、Android Studio `jbr`、`Program Files\Java` 等）/ Linux `/usr/lib/jvm`、`/home/user/android-tools`；
  - Android SDK：`ANDROID_SDK` / `ANDROID_HOME` / `ANDROID_SDK_ROOT` → PATH 中 `aapt2` 反推 → `D:\android-sdk`、`%LOCALAPPDATA%\Android\Sdk`、`/home/user/android-sdk` 等；
  - build-tools 选已安装的最高版本（要求含 `aapt2/d8/zipalign/apksigner`，兼容 34.x 与 36.0.0 等新版本；Windows 自动处理 `.exe` / `.bat`）；platform 优先 `android-34`，没有则用已安装的最高版本（≥34），`minSdk 26 / targetSdk 34` 保持不变。
  - Windows 可直接双击 `build.bat`（优先 `py -3`，其次 `python`）。
- **测试工程化**：`tests/package.json` 声明 `jsdom` 开发依赖；`tests/e2e_protocol.cjs` 按 `JSDOM_PATH` → 本地 `node_modules` → `/tmp/rmtest/node_modules` 顺序解析，`cd tests && npm install && npm test` 即可。
- **仓库清理与许可证**：根 `LICENSE` 统一为 CC BY-NC 4.0 + NO CLAUDE；`dist/` 只保留最新两个 APK；忽略 `android/build/`、`node_modules/`、`.agents/`、旧版 APK。

### 5.6 v0.4.2 变更

- **默认深色 + OLED 纯黑**：`<html data-theme="dark">` 为默认，页面 `:root` 直接定义深色语义变量，`html[data-theme="light"]` 覆盖浅色；`meta color-scheme="dark light"`、`theme-color=#000000`；`MainActivity` 启动即以深色参数绘制系统栏（`applySystemBars(true)`）、WebView 背景 `#000000`，`values/colors.xml` 与 `values/styles.xml` 同步改为深色启动主题。深色底色在开启「OLED 纯黑背景」（默认开）时为 `#000000`，关闭后为 `#111113`。
- **主题偏好**：新增 `rm_theme_v1`（`dark` / `light` / `system`）与 `rm_power_v1` 本地存储；「设置 → 外观与省电」提供三段控件与三个 `role="switch"` 开关；主题切换立即调用 `NativeUi.setSystemBars` 同步系统栏，跟随系统时监听 `prefers-color-scheme` 变化；`MainActivity.onConfigurationChanged` 交由页面 `__syncSystemBars()` 重新解析主题（避免原生与页面状态不一致）。
- **三档省电 `POWER_PROFILES`**：

| 模式 | poll | sched | uiTick | info | chat | world | discover | hb | ping | linkTimeout | Wi‑Fi 锁 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 均衡 `balanced` | 160 | 300 | 360 | 1000 | 900 | 1500 | 1200 | 2000 | 2000 | 8000 | `WIFI_MODE_FULL_HIGH_PERF` |
| 智能省电 `smart`（默认） | 240 | 400 | 500 | 1600 | 1500 | 2000 | 1600 | 2500 | 3000 | 8000 | `WIFI_MODE_FULL` |
| 深度省电 `ultra` | 600 | 1000 | 1100 | 2200 | 3000 | 4000 | 3000 | 4500 | 7000 | 12000 | `WIFI_MODE_FULL` |

- **自动深度省电**：`autoLowBattery` 开启时，若 `batteryPct ≤ 20 && !charging` 或 `tempC ≥ 45`，自动切到 `ultra`（不改写用户保存的 `POWER.mode`）；恢复充电或电量 > 20% 且温度 < 45°C 后自动回退原档位；设置卡片以 amber chip 显示触发原因（如「低电量 15% → 自动深度省电」）。
- **动效 / 振动 / UI 刷新**：`data-motion="off"` 时禁用过渡与开关动画；`ultra` 下静默 `< 60 ms` 普通振动（SOS 长振动与冷却等关键反馈保留）；分机 `scheduler()` 与 `uiTick` 改读 `powerProfile()`，`uiTick` 仅在 SOS 页更新进度环；`deviceSig` 纳入省电状态避免无谓重绘；省电档位变化时重建周期任务。
- **原生 Wi‑Fi 锁与生命周期**：`UdpBridge` 默认获取标准锁 `WIFI_MODE_FULL`（旧版默认 `WIFI_MODE_FULL_HIGH_PERF`，射频更耗电）；新增 `setPowerMode` 命令，仅 `balanced` 时切到 `WIFI_MODE_FULL_HIGH_PERF`，`smart` / `ultra` 保持标准锁，切换时释放旧锁并重新创建；`info()` 增加系统省电模式布尔值 `systemSaver`；清单补齐 `android.permission.WAKE_LOCK`（`WifiLock` 文档要求），权限从 5 项变为 6 项；`MainActivity.onResume` 调 `window.__onAppResume()`，回前台立即补一次信息刷新、省电评估与轮询。
- **版本与测试**：双端 `VERSION = '0.4.2'`、Manifest `versionCode 402 / versionName 0.4.2`；`e2e_protocol.cjs` 新增第 18 节 26 项（默认深色、主题切换 / 持久化、OLED 纯黑开关、动画开关、分机省电面板、原生 `setPowerMode` 三档、低电量 15% 自动深度省电与恢复 80% 自动退出），并把 3 跳回显断言改为异步 `until` 等待；测试总数 **149 项**。

---

## 6. 协议速查（v0.4.2 演练版）

传输：UDP，明文 JSON（UTF-8，无加密、无鉴权，仅限可信局域网演练）。

- **房间通道**：主控固定监听 `UDP 47820`；分机使用系统分配的临时端口（`room_port`）。
- **中继/世界广播通道**：所有设备都监听固定 `UDP 47900`（`SO_REUSEADDR` + 广播）；用于中继发现/Offer/Attach、`r_up`/`r_down` 中继信封，以及跨设备的世界广播（主控世界回包仍走房间通道）。
- 单包安全上限 8000 字节（原生桥 `UdpBridge` 拒绝超长并返回 `err:payload_too_large`）；世界/小群历史按 ~5.2 KB 分片发送。

### 6.1 原有房间协议（与 v0.2.0 相同）

| 方向 | `t` | 关键字段 | 说明 |
| --- | --- | --- | --- |
| 分机 → 主控 | `discover` / `probe` | `node_id`, `name` | 发现主控 |
| 主控 → 分机 | `master_here` | `master_id`, `master_name`, `room_id`, `room_name`, `epoch`, `require_approval`, `online`, `ts` | 主控应答发现 |
| 分机 → 主控 | `join` | `node_id`, `name`, `device` | 申请入群（已批准者免审批直接回 `join_ack approved`） |
| 主控 → 分机 | `join_ack` | `status`, `epoch`, `muted`, `room_id`, `room_name`, `members[]`, `peer_count`, `reason` | 审批结果（精简，不再携带大历史） |
| 主控 → 分机 | `msgs` | `msgs[]` | 分片补发最近 50 条房间历史（单片 ≤ 约 5.2 KB） |
| 分机 ↔ 主控 | `hb` / `hb_ack` | `node_id`, `device` | 心跳 + 设备快照 |
| 分机 ↔ 主控 | `ping` / `pong` | `ts` | RTT 测量与探活 |
| 分机 → 主控 | `chat` | `msg_id`, `text`, `ts` | 房间普通文本 |
| 分机 → 主控 | `sos` | `msg_id`, `text`, `loc`, `ts` | 求救；禁言仍放行 |
| 主控 → 分机 | `msg` | `msg` | 消息回显 / 广播 / 官方通知（`kind=official`） |
| 主控 → 分机 | `reject` | `ref_msg_id`, `code`, `reason` | `0x2002 not_a_member` / `0x2003 permission_denied` |
| 主控 → 分机 | `state` / `kicked` | `status`, `epoch`, `muted`, `peer_count`, `reason` | 状态同步 / 被移出 |

### 6.2 世界频道与附近小群（v0.3.0 新增）

| 方向 | `t` | 关键字段 | 说明 |
| --- | --- | --- | --- |
| 分机 → 主控 | `world_join` / `world_hb` | `node_id`, `name`, `model`, `battery`, `charging`, `temp_c`, `opt_in` | 自动加入世界频道 / 世界心跳（默认智能省电 2.5 s；深度省电 4.5 s，均衡 2.0 s；所有非搜索状态都发，包括待审批/被拒/被移出） |
| 主控 → 分机 | `world_ack` | `world_id`, `world_name`, `online`, `total`, `members[]`(≤40), `squad:{id,name,cap,online,members[]}`, `ts` | 世界频道接入确认 + 自己的附近小群信息（首次/心跳回包） |
| 主控 → 分机 | `world_msgs` / `squad_msgs` | `msgs[]`（`squad_msgs` 另带 `squad_id`） | 入频道/心跳时分片补发最近 50 条世界消息 / 最近 30 条本组小群消息 |
| 主控 → 分机 | `world_state` | `online`, `total`, `members[]`, `ts` | 世界成员/在线变化广播（每 2 s 巡检 + 新成员加入时） |
| 分机 → 主控 | `world_chat` | `msg_id`, `text`, `ts` | 发世界频道消息（不受房间审批/禁言影响） |
| 分机 → 主控 | `squad_chat` | `msg_id`, `squad_id`, `text`, `ts` | 发到自己的附近小群（主控校验 `squad_id` 必须是自己所在组） |
| 主控 → 分机 | `world_msg` | `msg:{id,world_id:'world',kind,sender_id,sender_name,text,ts,hops,relay}` | 广播世界频道消息（`hops`/`relay` 标记是否经中继及跳数） |
| 主控 → 分机 | `squad_msg` | `msg:{id,squad_id,kind,sender_id,sender_name,text,ts}` | 广播小群消息，仅发给该组在线成员 |
| 主控 → 分机 | `world_reject` | `msg_id`, `reason` | 世界/小群消息被拒（空消息、非本组成员、世界频道满等） |

### 6.3 多跳中继（v0.3.0 新增，UDP 47900）

| 方向 | `t` | 关键字段 | 说明 |
| --- | --- | --- | --- |
| 任意分机 → 局域网广播/定向 | `r_disc` | `node_id`, `name`, `ts` | 正在搜索且直连无果约 1.5 s 后，经 UDP 47900 广播寻找附近中继 |
| 中继 → 搜索者（单播 47900） | `r_offer` | `node_id`, `name`, `hops`, `master_name`, `ts` | 已接入世界频道/已入群的分机应答，`hops` 为自己到主控的跳数 |
| 搜索者 → 中继（单播 47900） | `r_attach` | `node_id`, `name`, `relay_id`, `room_port` | 申请挂到该中继，并告知自己的房间 UDP 端口 |
| 中继 → 下游（单播 47900） | `r_attached` | `relay_id`, `relay_name`, `hops`, `master_name`, `ts` | 接受接入；下游随即经该中继发 `discover` 拿 `master_here`；上级中继升级为直连后也会重发新 `hops`，下游原地刷新跳数 |
| 下游 → 中继（单播 47900） | `r_detach` | `node_id`, `ts` | 下游改直连/关闭仅中继/重新搜索时通知中继立刻清理下游表 |
| 下游/中继 → 上级中继或主控房间端口 | `r_up` | `from`, `relay_id`, `rid`, `hop`, `ttl`, `payload` | 上行信封：把原本发往主控的包封进去；中继转发时 `hop+1`、`ttl-1`，`relay_id` 更新为自己的 `node_id`；主控收到后记录最近一次中继房间端点并还原 `payload` 处理，来源地址写成虚拟地址 `r:<relayId>:<from>` |
| 主控 → 中继 → 下游 | `r_down` | `to`, `rid`, `ttl`, `payload` | 下行信封：主控发给虚拟地址 `r:<relayId>:<nodeId>` 的包封装成 `r_down` 发给该中继；中继若 `to` 是自己则解包给上层，若下游表有目标则投递到其房间端口，否则向所有下游以 47900 逐级转发（`ttl-1`）；`rid` 去重 8 s，`ttl≤0` 丢弃 |

关键常量：`SQUAD_SIZE = 6`、`WORLD_MAX = 200`、`RELAY_MAX_HOPS = 4`（信封 `ttl` 初始 6）、世界在线阈值 8 s、中继等待 `master_here` 超时 8 s（深度省电 12 s）、下游表失联清理 12 s、直连优先窗口 1500 ms。周期定时按省电档位取值（默认智能省电）：世界心跳 2.5 s、中继发现 ~1.6 s、中继期间直连探测 2.5 s、中继挂载重发 1.5 s；深度省电分别为 4.5 s / 3.0 s / 4.5 s / 2.0 s，均衡分别为 2.0 s / 1.2 s / 2.0 s / 1.2 s。

---

## 7. 工程结构

```text
android/
├── build.py / build.bat        # 无 Gradle 一键构建（自动探测 JDK/SDK，Windows/Linux/macOS 通用）
├── common/java/com/resilmesh/app/
│   ├── MainActivity.java       # WebView 容器、默认深色启动与系统栏同步、前后台 pauseTimers/resumeTimers、NativeBridge/NativeUi 注入、返回键钩子
│   └── UdpBridge.java          # JS↔原生桥：info()/cmd(json)/poll()；两个 DatagramSocket（房间临时端口 + 47900 中继/世界广播口），队列 400、标准/高性能 WifiLock、MulticastLock、setPowerMode、振动/toast/常亮
├── master/
│   ├── AndroidManifest.xml     # com.resilmesh.master（versionName 0.4.2 / versionCode 402）
│   ├── res/                    # 字符串、默认深色主题（values 深色 + values-night）、自适应矢量图标
│   └── assets/www/index.html   # 主控单页：Apple HIG UI + 默认深色/三档省电 + 房间/世界/小群/虚拟中继地址转发协议
├── member/
│   ├── AndroidManifest.xml     # com.resilmesh.member（versionName 0.4.2 / versionCode 402）
│   ├── res/                    # 默认深色主题（values + values-night）、自适应矢量图标
│   └── assets/www/index.html   # 分机单页：Apple HIG UI + 默认深色/三档省电 + 房间/世界/小群/中继上下行与仅中继测试开关
├── keystore/resilmesh-release.jks   # 测试签名（alias: resilmesh；store/key 口令: resilmesh2026）
├── tests/                      # package.json + e2e_protocol.cjs（jsdom 端到端测试，149 项断言）
├── screenshots/                # 界面预览截图 21 张（390×844 @2x，v0.4.2 默认深色 + 省电/浅色补充）
└── dist/                       # 最新签名 APK（v0.4.2 主控 + 分机）
```

### 构建

环境：Python 3.8+、JDK 17+、Android SDK（`platforms/android-34` 或更高 + 任意 `build-tools` 34 以上版本，含 `aapt2/d8/zipalign/apksigner`）。无需 Gradle，无需联网，构建时会清掉 `HTTP(S)_PROXY` 环境变量。

```bash
cd android
python build.py            # 同时构建主控 + 分机
python build.py master     # 只构建主控
python build.py member     # 只构建分机
```

Windows（PowerShell / CMD）可直接 `build.bat`（或 `py -3 build.py`）；脚本会自动找到本机 JDK（如 `D:\KazumiDev\jdk\jdk-17*`）与 Android SDK（如 `D:\android-sdk`）。也可显式指定：

```powershell
$env:JAVA_HOME = 'D:\KazumiDev\jdk\jdk-17.0.20.1+1'
$env:ANDROID_SDK = 'D:\android-sdk'
python build.py
```

> 如果系统没有把 `python` 加入 PATH，请使用完整路径（如 `py -3` 或 Anaconda/官方安装目录）。

`build.py` 会：编译资源与清单 → `javac -source 8 -target 8` → `d8` 生成 `classes.dex` → 组装 APK → `zipalign -p 4` → `apksigner sign`（v1 + v2 + v3）→ `apksigner verify` 与 `aapt2 dump badging` 自检。当前 keystore 仅用于测试。

### 自动化测试

```bash
cd tests && npm install && npm test     # 推荐：本地安装 jsdom 后直接跑
# 或者指定已有 jsdom：
JSDOM_PATH=/path/to/node_modules/jsdom node tests/e2e_protocol.cjs
```

测试用 jsdom 同时加载主控页与最多 8 个分机页（A/B/D/E/P/Q/R/S），注入假 NativeBridge（含 `meshReady` / `meshPort:47900`），通过内存 UDP 总线按「主控 47820 房间口、分机临时房间口、所有设备 47900 中继口、255.255.255.255 广播 / 127.0.0.1 回环 / 定向单播」路由，并可用 `bus.allow` 做拓扑隔离，真实 DOM 点击驱动：

1. 启动与身份生成；2. 局域网发现 → pending → 主控 UI 批准 → 入群同步历史；3. 双向聊天与主控官方通知；4. SOS：提前松手取消、长按 1.2 s 触发、主控弹窗确认、`ref_msg_id` 官方确认、10 s 冷却；5. 禁言 UI 与 `0x2003`、禁言下 SOS 放行、解除；6. 移出 → `epoch 1→2` → 重新申请 → 再批准 → epoch 2 恢复聊天；7. 离线 SOS 发件箱 → 入群自动补发 → 主控确认；8. 同 `msg_id` 的 SOS / chat 去重；9. 非成员 `0x2002`；10. 成员伪造 `kind=official` 失效；11. 8 秒断线检测 → 自动重连（epoch 保持）；12. 事件复核与简报、成员改名；13. 算力门槛；14. 单机演示聊天自动回复与 SOS 自动确认、退出演示后改名 + 手动 IP 发现 → 审批 → 加入；15. 大历史分片同步（50 条约 1.5 KB 中文大消息，主控→分机单包最大 4890 字节 ≤ 8000）；16. **强制世界频道**：5/6 个 Tab、默认世界页、无需审批自动入频道、待审批/被拒仍能发言、世界消息不进房间流、主控世界广播到达待审批分机；17. **附近小群强制编组**：每 6 人自动分组（7/8/9 号成员溢出到 2组）、同组互通、跨组隔离、小群消息不混入世界频道、世界频道跨组互通、主控小群切换条；18. **多跳中继**：拓扑隔离下远端 R 自动经 B 接入（2 跳：世界频道、房间待审批、主控世界消息回显、房间聊天、主控回复、SOS 与确认、B 设备页 1 台、主控「中继 2 跳」标记）；3 跳链式 S→R→B→主控（世界消息 3 跳标记、R 下游表、B 只直连 1 台）；19. **仅经中继测试开关**：Q 开启后跳过直连自动挂中继（2 跳）→ 关闭后 1–2 秒恢复直连；中继下线清理 `r_detach`；20. 返回键钩子；21. 8 个窗口 0 脚本错误；22. **默认深色与多档省电（v0.4.2，26 项断言）**：主控 / 分机默认 `data-theme=dark`、`data-power=smart`、`theme-color=#000000`、无本地存储覆盖；主题切换与持久化；OLED 纯黑开关、动画开关；分机设置面板与三段控件；三档省电切换时原生桥收到 `setPowerMode smart/ultra/balanced`；分机 `powerProfile()` 生效；低电量 15%（未充电）自动深度省电并显示低电量原因，充电到 80% 自动恢复；温度 ≥ 45°C 自动深度省电；关闭自动深度省电后不再触发。

**v0.4.2 验证记录（2026-12-23，Windows 笔记本本地构建）**

- 构建：`python build.py` 自动探测 JDK 17.0.20.1+1（`D:\KazumiDev\jdk`）+ Android SDK（`C:\Users\DRS\AppData\Local\Android\Sdk`，`build-tools/36.0.0` + `platforms/android-34`），零参数构建主控 + 分机两个 APK，用时约 40 s；`apksigner verify` 以清单 minSdk 26 校验 v2 + v3 通过，追加 `--min-sdk-version 21` 校验 v1 + v2 + v3 全部 true；`zipalign -c 4` 通过，证书指纹不变（`89526f4c…ae795`）。
- 内容校验：主控 APK **58,051 B**（`assets/www/index.html` 116,952 B，`classes.dex` 20,204 B），SHA-256 `9e7d9f95d60eca563620781a7fe0f785cef0cffaabaafaac65e9837b09ff121d`；分机 APK **58,051 B**（`assets/www/index.html` 133,884 B，`classes.dex` 20,204 B），SHA-256 `00539a4be5f11a5fdba10c80f9015088d9ccd9ec24396c21cd9ab9cc018744d9`；包内 HTML 与源码逐字节一致，包含 `VERSION = '0.4.2'`、`rm_theme_v1` / `rm_power_v1`、`POWER_PROFILES`、`setPowerMode`；清单 `versionCode=402 / versionName=0.4.2`，权限 6 项（新增 `WAKE_LOCK`，用于 `WifiLock`）。
- 端到端协议测试：`node e2e_protocol.cjs` → **通过 149 项，失败 0 项**（新增第 18 节 26 项深色 / 省电断言全部通过）。
- 真实浏览器（Chromium 390×844 @2x，注入 NativeBridge / NativeUi 桩）：主控 6 Tab + 分机 5 Tab（含分机小群视图）× 浅/深色 + 320px 窄屏设置页共 **25 个页面 / 主题组合**全量审计，`对比度失败 0 / 触控目标失败 0 / 横向溢出 0 / 过小字号 0 / 问题页面 0`；外部请求 0、控制台错误 0；交互验证：默认深色 + `#000000`、主题切换调用 `setSystemBars dark/light`、三档省电调用 `setPowerMode smart/ultra/balanced`、低电量 15%（主控）/ 18%（分机）自动切 `ultra` 并显示原因、恢复 80% 自动回 `smart`、关闭 OLED 纯黑后 `theme-color=#111113`。
- 界面：重新生成 **21 张** 截图（390×844 @2x，默认深色主图 12 张 + 省电 / 浅色补充 9 张）到 `screenshots/`，全部来自 v0.4.2 页面。
- 说明：因构建工具版本不同（34.0.0 vs 36.0.0），APK 字节哈希以本记录（Windows 笔记本构建）为准。

**v0.4.1 验证记录（2026-12-22，Windows 笔记本本地构建）**

- 迁移与构建：工程从云主机迁移到笔记本 `D:\repos\ResilMesh`（D 盘，避免占用 C 盘）；`python build.py` 在 **Windows + JDK 17.0.20.1+1（`D:\KazumiDev\jdk`）+ Android SDK（`build-tools/36.0.0` + `platforms/android-34`）** 下零参数成功构建主控 + 分机两个 APK（未手工设置 `JAVA_HOME` / `ANDROID_SDK`，由脚本自动探测）。同一脚本在 Linux 云主机（build-tools 34.0.0）同样构建成功，验证跨平台可用。
- 签名与对齐：`apksigner verify` v1 + v2 + v3 全部通过；`zipalign -c 4` 通过；证书指纹不变（`89526f4c…ae795`）。
- 内容校验：主控 APK 53,955 B（`assets/www/index.html` 103,590 B，`classes.dex` 19,728 B，SHA-256 `2b10204d704382ba2c5d555b4fc48388397be767528d2b89f97ebffd7c063b0b`）；分机 APK 53,955 B（`assets/www/index.html` 120,476 B，`classes.dex` 19,728 B，SHA-256 `78cd52d61139492e3c3f175cd74df360cb35401379fc64e649c455dd52fa413b`）；包内 HTML 与源码逐字节一致，包含 `VERSION = '0.4.1'` 与存储键 `rm_master_v040` / `rm_member_v040`；`dexdump` 确认 `MainActivity` 内存在 `WebView.pauseTimers()` 与 `WebView.resumeTimers()` 调用（以及 `setSystemBars` / `applySystemBars`）；权限仍为 5 项。
- 端到端协议测试：笔记本 `android/tests` 下 `npm install`（63 个包）后 `node e2e_protocol.cjs` **122 / 122 通过，失败 0**；Linux 云主机同样 122 / 122 通过。
- 说明：因构建工具版本不同（34.0.0 vs 36.0.0），APK 字节哈希以本表（Windows 笔记本构建）为准；两次构建功能与体积一致。

**v0.4.0 验证记录（2026-12-22）**

- 端到端协议测试：**122 / 122 通过，失败 0**，连续 3 次运行全部通过（`通过 122 项，失败 0 项 / 全部通过 ✅`）；覆盖房间审批/聊天/禁言/移出/epoch、SOS 长按与冷却、世界频道、附近小群、2 跳与 3 跳链式中继、仅经中继开关、返回键与 8 个窗口零脚本错误。
- 真实浏览器（Chromium，390×844 @2x，移动视口，注入 NativeBridge/NativeUi 桩）：主控 6 Tab + 分机 5 Tab × 浅/深色 = **22 个页面/主题组合**全量审计，`对比度失败 0 / 触控目标失败 0 / 横向溢出 0 / 过小字号 0 / 问题页面 0`；外部请求 0、控制台错误 0、`backdrop-filter` 0、Web Animations 0、无无限动画；浅/深色下 `NativeUi.setSystemBars` 分别收到 `light` / `dark`。
- 浏览器交互冒烟 **17 / 17 通过**：主控周期刷新无变化时不重建 DOM 且保留滚动位置、状态栏桥、重置弹层无假拖拽条且按钮 44px、事件筛选、世界频道发送、分机冷启动入世界、算力开关 `role="switch"`/`aria-checked`、设备页不重绘保滚动、重置弹层、真实指针长按 1.2s 触发 SOS、320px 主控/分机无横向溢出与过小触控目标。
- 构建：`python3 build.py` 成功；清单 `versionCode=400 / versionName=0.4.0`；`apksigner verify` v2 + v3 通过、v1 false；`zipalign -c 4` 通过；证书指纹不变（`89526f4c…ae795`）。
- 内容校验：主控 APK 53,955 B（`assets/www/index.html` 103,590 B，`classes.dex` 19,640 B）；分机 APK 53,955 B（`assets/www/index.html` 120,476 B，`classes.dex` 19,640 B）；包内 HTML 与源码逐字节一致，包含 `VERSION = '0.4.0'`、`rm_master_v040` / `rm_member_v040`、`NativeUi`、`sendDirectDiscover`；`dexdump` 确认 `MainActivity$UiBridge.setSystemBars`、`applySystemBars`、`isNightMode` 在包内；`aapt2 dump resources` 确认 `style/AppTheme` 同时包含默认（浅色）与 `night` 两套配置；权限仍为 5 项。
- 界面：主控 6 页 + 分机 6 个画面（世界 / 小群 / 聊天 / 求救 / 设备 / 设置）及深色、重置弹层、SOS 冷却态、320px 窄屏共 20 张截图已更新到 `screenshots/`（390×844 @2x）。
- 本轮关键修复与改进：
  1. 双端页面整体迁移到 Apple HIG 视觉系统，浅/深色自动切换，原生状态栏/导航栏同步，移除全部高耗电视觉效果，补齐无障碍语义与 44px 触控目标。
  2. 周期任务全部接入可见性守卫；轮询降到 240ms、主控巡检 1500ms、分机信息刷新 1800ms；引入 `liveSig()` / `deviceSig()` 避免数据未变化时重建 DOM，并保留滚动位置；WebView 关闭数据库、限制媒体自动播放、默认缓存策略、仅 debug 开启远程调试。
  3. 直连优先加固：保护窗口 900→1500ms；修复经中继收到直连应答时旧 `masterIp` 未清空导致无法真正切回直连的问题；经中继期间每 2.5s 绕过中继直连探测主控；上级中继升为直连后通知下游刷新跳数。
  4. 世界频道筛选条改为可换行布局，主控把「每 6 人强制编成附近小群」说明前置到副标题并去掉重复信息 chip，分机小群入口文案精简，390px 一行完整展示、320px 两行显示，不再出现被裁切的半截胶囊。

---

## 8. 已知限制与排障

- **未做真机 / 模拟器运行验证**：本次验证环境为无 Android 设备的笔记本（Windows）与云主机（Linux），只完成了本机工具链构建、签名/对齐/清单/dex 静态校验、jsdom 端到端协议测试（149 项）与 Chromium 视口渲染检查。APK 可安装性与真实 Wi-Fi 下的收发依赖用户真机首测；若遇问题请反馈现象（横幅状态、IP、同网段与否）。`WAKE_LOCK` 权限已补齐，真机首次启动可确认系统未提示额外授权。
- **同机双开与 47900 端口**：两个 App 都绑定 UDP 47900（`SO_REUSEADDR`），Android 对同端口多 socket 的广播/单播投递可能只命中一个，导致同机双开的「世界频道人数/小群编组/中继」不稳定；请优先用 2～3 台真机测试世界频道与小群，同机双开仍可测 47820 房间流程。
- **同网段中继不会自动绕远**：默认直连优先；在同一 Wi-Fi 下所有手机都能直接发现主控，因此不会自动挂中继。真机体验 2 跳请用分机设置「仅经中继接入（测试用）」；3 跳以上需要真实隔离拓扑（或 E2E 拓扑隔离用例）。同一局域网内中继仅提高覆盖/演练多跳机制，不代表绕路更快。
- **中继是应用层转发**：一个分机同时只挂一个上级中继；同一时刻只保留最近一次 `r_up` 的中继端点作为下行出口；主控不参与中继选举、不做路径优化；中继节点离线后下游 6 s 超时重新搜索，可能回退直连或换一个中继；`r_down` 在链式多跳中对所有下游逐个泛洪（依赖 `ttl` 与 `rid` 去重），规模大时流量会放大。
- **明文 UDP，无加密无鉴权**：任何人可伪造源 IP 或嗅探，世界频道/小群消息都是明文广播；只用于可信局域网内的教学/演练，**不要传输真实伤情、姓名、电话等敏感信息**。
- 不接入任何真实急救 / 应急指挥系统，不拨打 120/110，不替代人工决策；真实紧急情况请直接拨打当地急救电话。
- 局域网发现依赖广播/组播；路由器/校园网开启 AP 隔离或客户端隔离会失败，请用方式 B 手动填主控 IP，或主控开热点。
- Android 厂商省电策略可能冻结后台 App：分机放后台可能停止发心跳（8 s 后判掉线，重新回前台会自动重连）；主控放后台时 JS 暂停（原生线程仍收包排队，回前台集中处理）。建议双机/多机测试保持前台或分屏并关闭电池优化。
- 单包 > 8000 字节会被原生桥拒绝；世界频道消息文本上限 500 字、本地保留 200 条（同步最近 50 条）；每组小群本地保留 100 条（同步最近 30 条）；房间历史同步最近 50 条、本地 200 条；SOS 冷却 10 秒；小群成员固定不释放（掉线仍占组位）；世界成员不主动清理（按 200 条消息窗口滚动）；无云端持久化，清数据或卸载即丢失。
- 图标为矢量自适应图标，部分老系统启动器可能只显示简化图标；应用默认深色（OLED 纯黑），可在设置中切换深色 / 浅色 / 跟随系统，并可选择智能 / 深度 / 均衡三档省电；仅简体中文。厂商 ROM 的「超级省电 / 冻结后台」可能覆盖应用内设置，需将应用加入电池优化白名单。

**排障**

| 现象 | 处理 |
| --- | --- |
| 分机一直「搜索主控中」 | 确认同一 Wi-Fi 网段；主控先开且在前台；关掉路由器 AP 隔离；用方式 B 手动填主控 IP；检查主控「设置/分机」页的 IP 与 `UDP 47820 / 47900` 状态 |
| 分机一直「等待主控审批」但世界频道能聊天 | 正常：世界频道强制加入免审批；要让房间聊天/SOS 也通，主控「总览」点「批准入群」 |
| 分机世界页显示「等待发现」/ 发消息一直排队 | 确认分机与主控在同一 Wi-Fi 或主控已开热点；看横幅是否需要手动 IP；同机双开时 47900 可能被另一个 App 占用，改用真机 |
| 主控「世界」页没有某台分机 / 人数少 1 | 等 2 s 巡检或让分机世界页下拉/切页触发心跳；检查该分机是否被系统冻结后台；同机双开见上条 |
| 附近小群只有「1组」或人数不涨 | 小群只在接入新成员时按 6 人一组新建；同一时刻在线/离线成员都占组位；确认主控「世界」页能看到该成员；世界页切到「我的附近小群」查看 |
| 分机打开「仅经中继接入」后一直搜索 | 必须至少有一台**已接入世界频道或已入群**的其它分机在线并开启「作为中继」；确认都在同一 Wi-Fi/热点且路由器未开客户端隔离（UDP 47900 需能互通）；关闭开关可回退直连 |
| 分机显示「经中继 N 跳」但房间一直待审批 | 中继只转发流量，不绕过房间审批；主控「总览」批准即可，批准/通知/SOS 都会经中继送达 |
| 聊天发送后一直「发送中/失败」 | 确认横幅是绿色「已加入」；切到前台；点失败气泡重发；退出重进后未确认文本会标为失败可重发 |
| 主控收不到 SOS | 确认主控在前台（或分屏）；分机已入群；分机或其中继链路正常；看分机 SOS 历史状态是否「待补发」 |
| 安装提示「解析包失败」/「与已安装应用签名冲突」 | 系统需 Android 8+；先 `adb uninstall` 旧版再装 |
| 后台收不到消息 | 系统设置 → 电池 → 该应用 → 允许后台运行/不限制；多任务里锁定 |

---

## 9. 免责声明

本应用是 ResilMesh 项目的安卓端参考实现与演练工具，用于教学、技术验证与应急演练流程演示。所有 SOS、官方通知、世界频道/小群消息、事件复核结论与设备状态仅在局域网房间/设备间流转，不构成任何医疗、救援或安全承诺；AI 相关标识与规则结论均需人工复核。因使用本参考实现（包括未经真机验证的安装包）产生的任何直接或间接后果，由使用者自行承担。