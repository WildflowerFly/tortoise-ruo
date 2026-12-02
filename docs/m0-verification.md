# M0 验收记录

| 项目 | 已复验 | 尚未取得的证据 |
|---|---|---|
| BASE-01 | Windows Node 22.23.4：`npm test`、`npm run build` 通过，产物包含本地 Monaco worker；Ubuntu 24.04 / WSL2 x64、Rust 1.100.1、Git 2.43.0：Rust fmt、clippy、test、`cargo build --features custom-protocol` 通过，`xvfb-run -a node scripts/smoke-desktop.mjs <binary>` 得到 React 挂载后的原生 IPC 回执。 | Windows、macOS 原生构建和启动日志；三平台矩阵已配置，尚未运行。 |
| BASE-02 | Ubuntu 24.04 / WSL2 x64，Git 2.43.0：`cargo test --manifest-path src-tauri/Cargo.toml --locked --no-default-features` 4 项通过；默认特性 clippy 通过。真实临时库覆盖 NUL 原始字节、中文、空格、Shell 元字符、选项名、pathspec 魔法文本；另验证无 Git、无效路径、低版本和 Git 退出。异常不携带 stderr 或命令参数。 | 版本后缀通过单测核验；Windows/macOS 真实夹具仍需矩阵运行。 |
| BASE-03 | Ubuntu WSL2 / Git 2.43.0：默认特性 `cargo test --manifest-path src-tauri/Cargo.toml --locked` 9 项通过，覆盖生成契约、异常序列化、Worktree 识别、共享引用和工作树锁、恢复与取消；Rust clippy 和原生启动通过。Windows Node：TypeScript 检查与 Vitest 3 项通过，覆盖切库回退、序列及世代拒绝。 | 不开放写入 IPC；取消只用于无副作用探测或排队作业，不承诺终止通用进程树；文件监听在 M1。 |

| BASE-04 | Windows Chromium 145：`npx playwright install chromium` 后运行 `npm run test:ui`，5 项通过。覆盖 1440×900、1200×760、1060×760、820×600；验证栏高、右栏最小宽度、拖拽、键盘调整、复位、分页面宽度、窄屏返回焦点、菜单、主题、状态宣告和产物本地 Monaco worker。各布局与深色截图由用例保存在 `test-results/`。 | 页面为工程壳；真实仓库入口、提交表单、远程操作和 Diff 数据联调不在 M0 范围。 |

复验桌面启动：`npm ci && npm run tauri -- build --debug --no-bundle`，随后执行 `node scripts/smoke-desktop.mjs`（Linux 无显示环境使用 `xvfb-run -a`）。CI 不构建安装包。
