# M1 验收记录

| 项目 | 可复验结果 | 边界 |
|---|---|---|
| LOCAL-01 | Ubuntu 24.04 / WSL2、Git 2.43.0：`cargo test --manifest-path src-tauri/Cargo.toml --locked` 共 14 项通过；其中 `local_repositories` 验证配置重启、失效配置保护、中文空格路径、空仓库、普通与关联工作树、关闭及最近记录移除。fmt、clippy 和 Linux 原生启动通过。Windows Node：Vitest 3 项，Playwright 6 项通过。 | 浏览器仓库交互使用模拟 IPC；Windows/macOS 桌面端目录选择尚未实机验证。最近记录不代表永久信任。 |
