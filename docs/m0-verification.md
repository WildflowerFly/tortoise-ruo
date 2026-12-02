# M0 验收记录

| 项目 | 已复验 | 尚未取得的证据 |
|---|---|---|
| BASE-01 | Windows Node 22.23.4：`npm test`、`npm run build` 通过，产物包含本地 Monaco worker；Ubuntu 24.04 / WSL2 x64、Rust 1.100.1、Git 2.43.0：Rust fmt、clippy、test、`cargo build --features custom-protocol` 通过，`xvfb-run -a node scripts/smoke-desktop.mjs <binary>` 得到 React 挂载后的原生 IPC 回执。 | Windows、macOS 原生构建和启动日志；三平台矩阵已配置，尚未运行。 |

复验桌面启动：`npm ci && npm run tauri -- build --debug --no-bundle`，随后执行 `node scripts/smoke-desktop.mjs`（Linux 无显示环境使用 `xvfb-run -a`）。CI 不构建安装包。
