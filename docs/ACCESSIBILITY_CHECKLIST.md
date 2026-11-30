# 治理面无障碍检查清单

适用于 2.1.0 的 Web 与 Linux 九页治理面。Windows 提供完整运行时与安装器但未做无障碍认证；macOS 只有源码外壳，iOS/Android 不在范围。
未执行的实机走查一律标记 `Deferred`，不伪造通过。

## 0. 总览

| 端 | 静态契约 | 无头/真实守护进程 | 实机屏幕阅读器 | 结论 |
| --- | --- | --- | --- | --- |
| Web | 已执行（`surfaces/web/tests`） | 已执行（Playwright + 真实 `quetzalcoatld`） | 延后（NVDA/JAWS/Safari VoiceOver） | 部分完成 |
| Linux | 已执行（`surfaces/linux/tests`） | 已执行（`--self-test`） | 延后（Orca / AT-SPI） | 部分完成 |
| macOS / Windows | 最小治理外壳源码 | CI 编译 | 延后 | 非 GA 安装平台 |
| iOS / Android | 不在 GA 范围 | — | — | 未交付 |

## 1. Web

- [x] 状态与错误使用 `role="status"` / `role="alert"`；正文区域不重复朗读。
- [x] 九页导航键盘可达；当前页有 `aria-current`。
- [x] 320px 视口与 200% 字号无横向溢出、无文本裁切。
- [x] 守护进程离线时保留上次内容，写动作停用，并给出可执行的下一步。
- [x] 抹除与吊销二次确认，写明不可恢复。
- [ ] **Deferred**：NVDA / JAWS / Safari VoiceOver 实机朗读与焦点顺序走查。

## 2. Linux

- [x] 原生控件设置 `GtkAccessible` 标签；颜色之外总有文字。
- [x] 抹除与吊销二次确认。
- [x] 守护进程联系不上时顶部显示状态词与下一步，写动作停用。
- [x] 无头自检可运行：`xvfb-run -a quetzalcoatl-desktop --self-test --home <tmp>`。
- [ ] **Deferred**：Orca + AT-SPI 实机朗读、键盘焦点顺序、200% 缩放视觉效果走查。
- [ ] **Deferred**：页面内容变化（写动作完成、断线）的屏幕阅读器播报。

## 3. macOS / Windows

按 000 号铁律只剩打开 `qz open` 的最小治理外壳，不是 GA 安装平台。VoiceOver/Narrator 实机走查延后。

## 4. 通用回归清单（每次发版前）

1. 治理面不出现聊天输入框；技术细节只出现在需要的位置。
2. 主要按钮触点 ≥64pt/px；键盘可达；焦点顺序与视觉顺序一致。
3. 320px 宽度与 200% 字号下不裁切、不横向滚动。
4. 连接状态与错误各有独立可朗读通道，无重复朗读。
5. 守护进程不可用、断网、空列表、超长正文四种降级状态都有说明。
6. 实机走查记录写明系统版本、屏幕阅读器版本与操作步骤；未执行不勾选。
