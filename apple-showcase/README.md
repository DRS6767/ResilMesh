# ResilMesh · Apple HIG UI Showcase

按 [`dickwu/apple-design-skill`](https://github.com/dickwu/apple-design-skill)（Apple Human Interface Guidelines）为 ResilMesh 应急自组网场景制作的 Apple 风格单页 UI Showcase。

**主题**：为关键时刻，留出安静。  
**原则**：真实可交互、性能优先、不浪费电量——零外部资源、零模糊滤镜、零持续动画，所有状态都由真实 DOM 与原生控件驱动。

## 本地运行

```bash
cd resilmesh/apple-showcase
python3 -m http.server 8090 --bind 127.0.0.1
# 打开 http://127.0.0.1:8090/index.html
```

也可以直接用浏览器打开 `index.html`（单文件自包含，离线可用）。

## 内容地图

| 分区 | 可交互内容 |
| --- | --- |
| 顶部导航 | 桌面锚点导航 + 当前区高亮；移动端折叠菜单（Esc / 点击外部关闭） |
| 概览 Hero | 世界 / 小组 / 中继频道切换并重建消息；专注模式开关 |
| 字体排版 | 11 级 iOS 字号样张；100% / 115% 预览切换 |
| 颜色系统 | 10 个语义色块，点击复制当前外观解析值；浅 / 深主题实时重算 |
| 按钮 | 主按钮、次按钮、文字按钮、破坏性按钮、禁用按钮；同步加载态、分享复制、收藏 `aria-pressed`、复制摘要、清除记录入口 |
| 卡片切换 | 世界频道 / 附近小组 / 多跳中继三选一，右侧详情与指标同步更新 |
| 输入框与表单 | 姓名 / 邮箱 / 备注，失焦与提交校验、错误紧贴字段、字数计数、实时预览、保存 / 重置 |
| 弹窗与菜单 | 原生 `<dialog>`（焦点循环、Esc、遮罩关闭、焦点归还）；操作菜单（方向键 / Home / End / Esc、复选状态、复制摘要） |
| 开关与设置 | 减少动态效果、高对比度、省电模式真实改变页面；世界频道通知 |
| 图标 | 16 个内联 SVG 图标，搜索、计数、空状态、点击说明 |
| 交互组件 | 分段控件控制密度；滑块 + 步进器同步圆角；确定进度；Toast |
| 优化前 / 优化后 | 同一真实面板一键切换；指标、徽标与两侧控件状态同步更新 |
| 审查摘要 | 关键修复与实测数据；完整报告见 `UI-REVIEW.md` |

## 设计与性能约束

- 浅 / 深色默认跟随系统，`<head>` 内联脚本提前写入 `data-theme` 避免闪烁；顶栏的外观开关仅用于 Showcase 演示。
- 纯色表面与单一强调色；普通内容层没有 `backdrop-filter`、装饰渐变或持续动画；顶栏为不透明纯色。
- 图标全部来自内联 SVG `<symbol>` sprite；无外部字体、图标、图片或脚本请求。
- 过渡只用于事件反馈（0.1–0.25 s），支持 `prefers-reduced-motion`、`prefers-reduced-transparency`、`prefers-contrast`，并提供真实的减少动态 / 高对比度 / 省电模式开关。
- 44 × 44 px 触控目标；语义 HTML、ARIA、键盘操作与可见焦点；触控与布局适配 320 / 390 / 768 / 1440 px。

## 验证结果

- **规范对比度脚本**：浅色 / 深色各 7 对全部通过；9 行 tokens 与 `tokens.md` 一致。
- **真实浏览器自动化**：Chromium 146 无头，**141 / 141 项通过**；桌面 1440 × 900，移动 390 × 844。
  - 主展示区触控目标：桌面 85 项、移动 80 项全部 ≥ 44 × 44 px。
  - 全量渲染文本对比度：浅色最低 4.52:1，深色最低 4.58:1。
  - 外部请求 0；控制台 error 0；`backdrop-filter` 实际应用 0；无限循环动画 0；横向溢出 0（320 / 390 / 768 / 1440）。
- **规范引用**：`UI-REVIEW.md` 中 35 个 `page.md › Heading` 引用全部指向真实存在的页面与小节。
- **截图**：`screenshots/` 56 张，覆盖桌面 / 移动、浅 / 深色、导航展开、弹窗、菜单、对比切换与窄屏边界。

## 文件

- `index.html`：单文件 Showcase（HTML + 内联 CSS + 原生 JS + 内联 SVG sprite）。
- `UI-REVIEW.md`：按 Apple Design Skill 五透镜完成的 UI 审查报告（评级：优秀；无未解决 Critical / High / Medium）。
- `screenshots/`：干净初始态与关键交互态截图。
- 项目内规范副本：`resilmesh/.agents/skills/apple-design/`；上游参考克隆：`.ref-apple-design-skill/`。