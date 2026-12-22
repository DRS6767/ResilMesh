# Design review: ResilMesh Apple HIG UI Showcase

> **审查对象**：`resilmesh/apple-showcase/index.html`（单文件，原生 HTML / CSS / JS）
> **审查依据**：`dickwu/apple-design-skill`（已安装到 `resilmesh/.agents/skills/apple-design/`）及 `references/hig/` 下的 Apple Human Interface Guidelines 页面
> **平台与框架**：响应式 Web 单页（桌面 1440 × 900、移动 390 × 844；补充 320 × 700 与 768 × 1024）；不是原生 iOS / macOS 应用，因此适用 Apple 的无障碍、颜色、排版、布局、文案等通用原则，原生平台控件约定只作参照
> **设计论点**：把应急自组网控制台做成一个「为关键时刻，留出安静」的界面——系统字体、语义色、克制的纯色表面承载现场信息，唯一强调色只留给主要操作与在线状态
> **审查目标**：按 Apple Design Skill 做一次完整 UI 审查与优化，性能与省电优先，不添加不必要的视觉特效

## Summary

总体评级：**优秀（Excellent）**。最终版本没有未解决的 Critical 或 High 问题，也没有遗留 Medium 问题；剩余建议均为 Low，属于展示页边界与后续产品化注意事项。

这个页面的记忆点很明确：左侧是「为关键时刻，留出安静。」的大字号标题，右侧是真实可操作的「现场控制台」Hero 面板；页面用同一套语义 token 讲清字体、颜色、按钮、卡片、表单、弹窗、菜单、开关、图标与交互组件，并用「优化前 / 优化后」把设计判断直接做成可切换的真实组件，而不是静态图片或说明文字。它不是把 Apple 官网组件拼成通用模板，而是把 HIG 的克制转译成应急现场需要的高可读、低打扰界面。

本轮按五透镜逐项检查并修复了 8 类问题：主题切换未选文字对比度 4.41:1、页脚品牌链接 34 px 触控区、移动端操作菜单越出视口 59 px、无模糊的 96% 半透明顶栏透出滚动文字、favicon 404 控制台报错、固定确认弹窗上的误导性拖拽 grabber、dialog 的 Tab 焦点短暂逃逸到 body、跳转主内容链接未移动焦点。最终真实浏览器验证 141 / 141 项通过，全量渲染文本对比度浅色最低 4.52:1、深色最低 4.58:1。

**范围与局限**：对比度、尺寸、触控区、交互与溢出均在真实 Chromium 146 中测量；没有在真实 iPhone / Android 设备或 VoiceOver / Switch Control 下做屏幕阅读器实测，也没有原生 Dynamic Type 环境。本文只引用实际打开过的 HIG 页面。

## 审查中已修复

| 级别（修复前） | 问题与实测证据 | 修复 |
| --- | --- | --- |
| Medium | 顶栏 `--nav-bg` 为 96% 不透明且没有 `backdrop-filter`，页面滚动后文字在导航栏后形成淡影 | 改为纯色 `#fafafc`（浅色）/ `#161617`（深色），保留导航与内容层次，去掉半透明残影，也不引入模糊开销 |
| Medium | 浅色主题切换未选按钮文字在分段轨道上仅 **4.41:1**，低于 4.5:1 | 新增 `--tab-label`：浅色 `#4c4c52`，深色跟随 `--label-2`；最终全量渲染文本最低 4.52:1（浅）/ 4.58:1（深） |
| Medium | 手机 390 × 844 下，操作菜单 `right: 0` 锚定在按钮容器右侧，`getBoundingClientRect().left = -59px`，菜单左侧被裁切 | 600 px 以下改为 `left: 0; right: auto; max-width: calc(100vw - 32px)`；菜单完整落在视口内 |
| Medium | 移动端确认弹窗画了 grabber，但它是固定高度、不可拖拽也不可调整高度的 `dialog`，形成假操作暗示 | 移除 grabber 与对应样式；保留底部面板形态、遮罩点击关闭、Esc 关闭和明确按钮 |
| Medium | 控制台出现 favicon 404 报错 | `<head>` 加 `data:,` 内联 favicon；控制台 error 归零，仍保持 0 外部请求 |
| Medium | 原生 `dialog` 打开后按 Tab，焦点序列出现 `清除记录 → BODY → 取消`，键盘焦点会短暂逃出模态框到页面 body | 在 `dialog` 上增加 Tab / Shift+Tab 显式循环，只在可见、未禁用的按钮之间首尾相接；空态只剩「完成」时也留在按钮上 |
| Low | 跳转主内容链接激活后滚动到 `#main`，但焦点仍留在 body，下一个 Tab 会从页首重新开始 | 给 `<main id="main">` 增加 `tabindex="-1"`，激活跳转后焦点落到主内容；不加视觉轮廓，保持鼠标点击无干扰 |
| Low | 页脚品牌链接高度 34 px，低于 44 px 触控区；主题切换按钮 38 px、Toast 关闭按钮 36 px（首轮补丁前） | 全部提升到 44 px 触控区；自定义 `.switch` / `.demo-switch` 用 `::before` 把视觉 31 px 的开关命中区扩展 8 × 14 px |

## What works

- **字体与信息层级**：单一系统字体栈，不加载也不内嵌字体文件，符合 `typography.md › Using system fonts` 中「不要嵌入系统字体」的要求；字号层级 11 级，移动端最小 11 px、正文 17 px，未使用 Light / Thin 细字重（`typography.md › Ensuring legibility`）；大标题、正文、数据与说明靠字号、字重和留白分层，不靠装饰线（`typography.md › Conveying hierarchy`）。字体展示支持 100% / 115% 两档并同步更新卡片。
- **色彩系统**：浅色 / 深色 / 高对比度三套语义 token 对应 Apple 的 label、grouped background、separator、fill 与系统色（`color.md › System colors`）；全页只有一个强调色，Accent 用于主要操作与在线状态，红色只用于破坏性操作与错误（`color.md › Best practices`）；状态从不只靠颜色，在线 / 离线同时有图标、文字或形状（`color.md › Inclusive color`、`accessibility.md › Vision`）。共 10 个色块可点击复制当前外观的解析值，切换主题后读数实时更新。
- **可读性与触控**：`scripts/contrast.mjs` 的语言无关检查中，浅色 / 深色各 7 对文本全部通过，9 行 token 与 `tokens.md` 一致；浏览器内按真实层叠背景合成的全量文本审计中，桌面与移动浅色 0 失败、深色 0 失败，最低为浅色 4.52:1、深色 4.58:1。主展示区 85 个桌面交互元素与 80 个移动交互元素全部达到 44 × 44 px 命中区（`buttons.md › Best practices` 的 44 × 44 pt 规则，`accessibility.md › Mobility` 的 iOS 默认控件尺寸）。「优化前」对比区是特意保留的反例，已从审计中排除并在页面内注明。
- **按钮与反馈**：按钮用样式而不是尺寸区分主次，主按钮每屏不超过一两个（`buttons.md › Style`）；标签以动词开头说明结果（`buttons.md › Content`、`writing.md › Best practices`）；长动作把「同步状态」改为「正在同步…」并禁用，完成后恢复和给出结果，符合 `buttons.md › Mobile (iOS, iPadOS)` 对活动指示与动词标签的说明；收藏用真实 `aria-pressed` 切换，破坏性操作使用深红填充与明确按钮名。
- **表单**：每个字段有持久标签、占位示例和辅助说明；邮箱在失焦时校验，提交时校验姓名与邮箱，错误紧贴字段并用 「请输入邮箱，例如 name@example.com。」说明如何修正，符合 `text-fields.md › Best practices` 的「切换到另一字段时校验邮箱」与 `writing.md › Best practices` 的「把错误放在问题旁边并告知怎么修」；备注有 80 字计数，右侧预览实时同步姓名、首字头像、邮箱与备注，空表单提交会自动聚焦到第一个错误字段。
- **弹窗**：使用原生 `<dialog>.showModal()`，获得真实的焦点约束与 `::backdrop`；标题、说明和最多两个按钮对应 `alerts.md › Content`；只在清除不可撤销记录时出现，其余反馈使用内联状态和 Toast，符合 `alerts.md › Best practices` 的「少用 alert、不要只用来传递信息」；按钮用「取消 / 清除记录」而非 OK / Yes，破坏性按钮在右侧、取消在左侧，符合 `alerts.md › Buttons`；支持 Esc、遮罩点击与取消按钮，关闭后把焦点归还触发按钮。移动端采用底部面板布局并保留底部安全区，不伪造拖拽把手。
- **菜单**：说明文字、分组分隔线、复选状态勾号与键盘操作齐全；`role="menu"` / `menuitem` / `menuitemcheckbox`，支持 ↑ ↓ Home End Esc Tab 与点击外部关闭，操作后焦点回到触发按钮。标签简洁、有分隔线、勾号表达当前状态，对应 `menus.md › Labels`、`menus.md › Organization`、`menus.md › Toggled items`。
- **开关与分段控件**：四个开关只控制二元状态并放在列表行中，状态同时用滑块位置与「开启 / 关闭」文字表达（`toggles.md › Best practices`、`toggles.md › Mobile (iOS, iPadOS)`）；三个开关真实切换页面行为：减少动态效果关闭过渡 / 动画，高对比度提高次要文字与分隔线对比度，省电模式移除阴影与过渡。分段控件只表达互斥选项且每段 2–3 个，符合 `segmented-controls.md › Best practices` 与 `segmented-controls.md › Content`。
- **滑块、步进器、进度与空状态**：圆角滑块与 − / + 步进器双向同步（0–32 px、步长 2 px），对应 `sliders.md › Best practices` 的「滑块配合精确值与步进器」；进度是确定进度 2/4 → 4/4 并有完成、禁用和重置状态；图标搜索支持实时过滤、计数与可清除空状态，空状态直接给出下一步操作（`writing.md › Best practices`）；16 个图标全部是内联 SVG，无外部图标库，每个图标按钮都有可访问名称。
- **性能与省电优先**：0 个外部字体 / 图标 / 图片请求；CSS 中 0 个 `backdrop-filter` 实际应用；0 个无限循环动画；动画只出现在菜单 0.14 s、弹窗 0.22 s、Toast 与按压 0.1–0.25 s 的事件反馈上，并响应 `prefers-reduced-motion`、`prefers-reduced-transparency`、`prefers-contrast`；用户开关还能进一步关闭全部动画与阴影。普通内容层只使用纯色表面，符合 `materials.md › Liquid Glass` 的「不要在内容层使用 Liquid Glass」，也避免在不支持或开启减少透明度时失去层次。
- **真实交互，不用静态图**：Hero 频道切换会重建 3 条消息，专注模式会改变状态文字与徽标；卡片选择器真实切换右侧详情；色块点击真实复制当前计算值；对比区「优化前 / 优化后」切换同一个真实 DOM 面板的 class、指标卡、徽标、说明与控件状态，两侧的同步、详情、自动重连、分段控件都能点击；没有用任何截图伪造交互。
- **可访问性基础**：跳转主内容链接在键盘聚焦时出现；全局 `:focus-visible` 清晰可见；按钮、输入框、菜单、dialog 有可访问名称与 ARIA 关系；图标装饰统一 `aria-hidden="true"`；页面有 `lang="zh-CN"`、合理的 h1 → h2 → h3 层级与 `prefers-color-scheme` 默认跟随系统，且 `<head>` 内联脚本避免主题闪烁。键盘与焦点实测见下方「验证记录」，其中包括跳转链接聚焦与原生 dialog 的 Tab / Shift+Tab 焦点循环。

## Craft notes

- **观点与记忆点**：这个 Showcase 的记忆点是「安静的控制台」——不是把 Apple 的玻璃、渐变或大圆角当成风格标签，而是把「强光、弱网、高压环境下依然清晰、可达、省电」写进版式。左侧大标题和右侧真实控制台并置，让规范展示和 ResilMesh 的产品语境发生关系；蓝色只出现在主操作与在线状态，其余全部让位给黑 / 白 / 灰和留白。`assets/exemplo.html` 只作为 token 与组件起点，整体结构与内容组织都是为这个应急自组网主题重写的。
- **排版与结构**：超大中文标题承担品牌语气，界面控件与数据回到系统字体的中性表达；Hero 的 12 / 3 / 4 统计块、字号样张、指标表都带有真实现场数据，不是装饰性的 01 / 02 / 03。优化前区域故意放大噪音：5 种强调色、三色渐变、4 层阴影、36 px 按钮、仅靠颜色；优化后区域用纯色语义背景、0 层装饰阴影、单一强调色、44 px 按钮和图标加文字，形成可直接观察的设计批评，而不是文字自夸。
- **克制**：最初版本已经移除了 `backdrop-filter`、持续动画和装饰渐变；这一轮又拿掉了顶栏最后 4% 的半透明残影和弹窗上无功能的 grabber。现在剩下的阴影只用于浮层（Toast、菜单、弹窗、移动端面板），内容卡片用边框区分层级；没有继续可删而不损失功能的装饰。
- **动效**：所有过渡都是事件驱动，且不阻塞下一步操作；最长的弹窗进入动画 0.22 s，不接近 0.3–0.4 s 的上限；没有视差、没有呼吸光、没有持续脉冲。`motion.md › Providing feedback` 强调反馈动画应简短精确；`motion.md › Best practices` 提醒不要为了动而动。页面把这一条同时落实为默认策略和用户可关闭的真实设置。

## Improvements（剩余，均为 Low）

- **Low — 展示用的外观切换不要让生产 App 照搬。** 顶栏的浅色 / 深色分段开关是为了让评审者在一个页面里检查两套外观，属于展示例外；`dark-mode.md › Best practices` 明确建议不要提供 App 专属外观开关，`web-build.md › What does not look like Apple` 也把它列为 Web 构建的反例。页面默认已跟随 `prefers-color-scheme`，生产版 ResilMesh 应只保留系统跟随，把该开关留在 Showcase。
- **Low — 图标集来源在复用时要写清。** 16 个图标是自绘的内联 SVG 线性图标（24 px 网格、1.8 px 描边、圆角端点），换来零外部请求与完整描边控制；`web-build.md › Limits` 建议 Web 使用免费图标集并写出名称。当前图标区已经写明网格与描边规格；如果这些 SVG 要进入生产 App 或开源仓库，建议补一份来源 / 许可说明，或换成 Lucide 等 ISC 许可图标集的内联子集。这是建议，不是当前页面的缺陷。
- **Low — 文本放大验证可以继续扩展到 200%。** 页面用 `rem` 与系统字体栈，字号样张可切到 115%，并在 320 px 宽度下无横向溢出；但 `typography.md › Supporting Dynamic Type` 与 `accessibility.md › Vision` 期望布局承受更大的辅助字号。Web 端下一步可用浏览器 200% 缩放和 200% 默认字号再跑一轮，把「评测器 115%」与「用户浏览器缩放」分开记录。
- **Low — 对比度余量偏紧，改色时必须重跑脚本。** 全量渲染文本最低值是浅色 4.52:1、深色 4.58:1（禁用按钮与 tinted 按钮），都过 4.5:1 但余量不到 0.1；Accent Fill 浅色 `#0071ec` / 深色 `#0974df` 配白字都是 4.59:1。以后改 Accent、placeholder 或禁用态颜色时，请同时跑 `scripts/contrast.mjs` 与真实渲染的合成对比度检查，不要只凭眼睛判断。
- **Low — 如果弹窗未来变成可调整高度的 sheet，再补 grabber 与下滑关闭。** 当前确认弹窗内容短、固定高度、只做一次决定，所以没有 grabber 是正确的；如果以后装入可滚动内容或支持 medium / large detent，应按 `sheets.md › Mobile (iOS, iPadOS)` 补 grabber、下滑关闭与明确出口，并保留当前「取消 / 清除记录」的按钮顺序。

## Platform notes

- **桌面 1440 × 900（`designing-for-macos.md › Best practices`）**：顶部导航常驻且当前区高亮，最大内容宽 1200 px，大量留白承载 12 个分区；菜单完整支持键盘方向键、Home / End 与 Esc，关闭后焦点回触发按钮；弹窗居中显示；鼠标悬停有颜色或边框反馈。它不是 macOS 原生菜单栏应用，键盘快捷键只覆盖该 Web 页面的必要操作，没有伪造 `⌘` 菜单栏。
- **手机 390 × 844 / 320 × 700（`designing-for-ios.md › Best practices`）**：顶栏缩为 60 px，保留品牌、双图标外观切换与 44 px 菜单按钮；导航折叠为顶栏下方的展开面板，点击链接、Esc 或点击外部关闭；320 px 下两个主按钮改为整行堆叠；弹窗改为底部面板并保留 `env(safe-area-inset-bottom)` 的底部留白；操作菜单左对齐于触发按钮且不超出视口。四个视口 320 / 390 / 768 / 1440 的横向溢出均为 0。页面是单页文档型 Showcase，所以用可折叠顶部导航而不是原生 tab bar；若把它当产品 Shell，应按 `designing-for-ios.md › Best practices` 把一级入口收敛为 tab bar 或侧边栏。
- **Web 与原生边界**：本页是 HTML Showcase，不能验证原生 VoiceOver 朗读顺序、Switch Control、触觉反馈、原生 Dynamic Type、Liquid Glass 系统材质或键盘命令栏；这些需要回到 ResilMesh 原生 Android / iOS 工程或真机验证。当前能验证且已通过的是：语义 HTML、可访问名称、焦点可见与归还、键盘操作、减少动态 / 透明 / 高对比度媒体查询、44 px 触控目标、两种外观与四个宽度。
- **性能边界**：文件为单 HTML 约 152 KB（含 60 KB 内联 CSS 与全部 JS / SVG），无外部依赖；在离线或弱网中只需加载这一个文档即可交互。没有 Service Worker、没有持久化后台任务、没有轮询或定时动画，Toast 自动收起是唯一的 JS 计时器（约 3 秒）且带关闭按钮与内联状态反馈，不依赖它传达唯一信息。

## 验证记录

- **规范对比度脚本**：`node scripts/contrast.mjs /tmp/showcase.css --tokens references/tokens.md` → 浅色 7 对全部通过（4.59–18.82:1），深色 7 对全部通过（4.58–21.00:1），9 行 tokens 与 `tokens.md` 全部一致。
- **真实浏览器自动化**：Chromium 146.0.7680.31（puppeteer-core 24，无头），`http://127.0.0.1:8090/index.html`，**141 / 141 项通过**。
  - 桌面 1440 × 900：主题切换与 token 重算、Hero 频道与专注模式、字号 100% / 115%、色块复制、全部按钮（含 700 ms 同步加载态与收藏 `aria-pressed`）、三张卡片切换、表单失焦 / 提交 / 预览 / 重置、原生 dialog 打开 / Esc / 确认 / 空态 / 焦点归还 / Tab 与 Shift+Tab 循环、跳转主内容链接、菜单键盘与复选状态、四个开关真实 DOM 效果、图标搜索 / 空态 / 选中、分段控件、滑块与步进器边界、进度 0→100→重置、Toast、优化前 / 后切换与对比区控件。
  - 触控区：主展示区桌面 85 个、移动 80 个交互元素全部 ≥ 44 × 44 px；优化前反例排除。
  - 对比度：真实渲染文本对按层叠背景合成后，浅色 / 深色 / 移动浅色均 0 失败；最低浅色 4.52:1（禁用按钮），深色 4.58:1（tinted 按钮）。
  - 性能 / 稳定性：外部请求 0；控制台 error 0；未捕获异常 0；实际应用 `backdrop-filter` 的元素 0；无限循环动画 0；桌面 / 移动横向溢出 0；320 / 768 宽度横向溢出 0。
  - 媒体偏好：`prefers-reduced-motion: reduce` 下开关默认开启并写入 `data-reduce-motion="true"`；高对比度开关写入 `data-contrast="more"` 后次要文字 token 实际变为 0.88 透明度。
- **截图**：`screenshots/` 下 56 张干净初始态截图，覆盖桌面浅 / 深色完整分区、移动浅 / 深色完整分区、导航展开、弹窗、菜单、优化前 / 后对比、320 px 与 768 px 顶部视图。
- **本地运行**：`cd resilmesh/apple-showcase && python3 -m http.server 8090 --bind 127.0.0.1`，访问 `http://127.0.0.1:8090/index.html`。
- **复核方式**：重新运行 `node /home/user/.cache/apple-test/test.mjs` 可复现 141 项检查；`shots.mjs` 可重新生成截图集；`/home/user/.cache/apple-test/report.json` 保存了最后一次机器可读结果。