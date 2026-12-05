# 本地构建与验收记录

目前交付的是开发版本。默认 Tauri 配置关闭安装包构建；`--no-bundle` 的可执行文件不是发行安装包。以下步骤不包含签名、公证或发布。

## 开发与启动

- 安装 Git 2.43 或更新版本，并将 Git 加入 PATH；也可在应用设置中指定 Git 的绝对路径。
- Node 版本见 [`.nvmrc`](../.nvmrc)。Rust 使用稳定版工具链，CI 按 `Cargo.lock` 编译。预览缓存锁使用 Rust 1.89 引入的标准库 API；锁定依赖可能要求更新版。
- Windows 安装 Visual Studio C++ Build Tools 和 WebView2 Runtime；macOS 安装 Xcode Command Line Tools；Ubuntu 24.04 安装 `libwebkit2gtk-4.1-dev`、`libayatana-appindicator3-dev`、`librsvg2-dev`，无头冒烟还需 `xvfb`、`xauth`。当前 CI 目标见 [desktop.yml](../.github/workflows/desktop.yml)，不等同于对所有系统版本的安装支持声明。

```sh
npm ci
npm run tauri -- dev
```

在打开仓库前，请确认信任该目录。应用的远程浏览与 Fetch 使用系统 Git 配置的 HTTPS 凭据助手或 SSH agent；按组织策略在 Git 外部配置凭据。不要把密码、令牌写进远程 URL 或附在问题日志中。刷新仅重新读取本地状态，不发起网络请求，也不等同于 Fetch。

实际合并或 Revert 出现冲突时，应用保留 Git 现场。当前版本没有完整的可视化恢复流程：先在该工作树用 `git status` 核实具体操作与未合并路径，再按对应 Git 操作处理。中止可能丢弃本次冲突解决结果；不要在结果未知时直接重试写操作或执行硬重置。

## 复验

```sh
npm run typecheck
npm test
npx playwright install chromium
npm run test:ui
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
npm run tauri -- build --debug --no-bundle
node scripts/smoke-desktop.mjs
```

Linux 无图形会话时，最后一步用 `xvfb-run -a node scripts/smoke-desktop.mjs`。如果另设了 `CARGO_TARGET_DIR`，把实际桌面二进制路径传作该脚本的第一个参数。

| 验证层 | 当前证据 | 尚未验证 |
| --- | --- | --- |
| 真实 Git 和桌面 IPC | Git 2.43.0 / Ubuntu WSL2：Rust 35 项通过；Linux x86_64 原生桌面冒烟观察到就绪标记 | Windows 与 macOS 原生启动；三平台安装后端到端测试 |
| 前端 | Windows Node：TypeScript 和 Vitest 3 项通过。Playwright 全量 11 项通过，包含 Fetch、比较和合并确认 | 浏览器测试为模拟 IPC，不能替代真实 Git 与桌面安装验证 |
| 远程与发布 | 裸仓库与本地克隆环境覆盖 Fetch；详见 [远程验证记录](m2-verification.md) 和 [合并验证记录](m3-verification.md) | 受控 HTTPS/SSH 认证、断网、Pull/Push 闭环；三平台安装包、签名、公证与正式版签收 |

未通过或无证据的项目仍保留在[交付清单](tasks.md)。
