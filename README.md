# Xotify

极简、便携的 Windows 桌面通知与状态浮窗工具（纯 Rust + GPUI + Win32/WinRT）。

## 特性

- **平时桌面零存在感**：托盘常驻，来消息在角落滑出、到时飘走，不抢输入焦点。
- **可调卡片块大小**：支持紧凑 / 标准 / 宽大预设，并可独立微调卡片宽度（`260~560 px`）与内容缩放（`80%~140%`）。
- **5 大数据源**：
  - Windows 原生通知接管（WinRT + WNF 变更监听，配合请勿打扰替代原生横幅）
  - Antigravity 状态监听（只读本地会话库，等待确认 / 完成 / 异常时提醒）
  - EchoMusic 等媒体切歌浮窗（Windows SMTC，支持切歌与暂停播控）
  - 微信 & 钉钉提醒（安全 `HSHELL_FLASH` 任务栏提醒，不修改进程内存）
  - 本地 Named Pipe 推送（`\\.\pipe\xotify`，支持 `xon-v2` 联动推送）
- **All-in-One 绿色便携**：`config.json` 与 `history.json` 直接存放在 `xotify.exe` 同级目录（可用 `XOTIFY_DATA_DIR` 覆盖）。

## 快捷键与交互

- `Alt + N` 或点击托盘图标：打开/关闭右侧历史与设置抽屉
- 左键卡片：激活并切换回对应软件
- 右键卡片 / 点 `×`：直接关闭（同步清除系统通知）
- 悬停卡片：暂停自动消失倒计时

## 本地构建

```bat
scripts\build-release.bat
```
