# M1 验收记录

| 项目 | 可复验结果 | 边界 |
|---|---|---|
| LOCAL-01 | Ubuntu 24.04 / WSL2、Git 2.43.0：`cargo test --manifest-path src-tauri/Cargo.toml --locked` 共 14 项通过；其中 `local_repositories` 验证配置重启、失效配置保护、中文空格路径、空仓库、普通与关联工作树、关闭及最近记录移除。fmt、clippy 和 Linux 原生启动通过。Windows Node：Vitest 3 项，Playwright 6 项通过。 | 浏览器仓库交互使用模拟 IPC；Windows/macOS 桌面端目录选择尚未实机验证。最近记录不代表永久信任。 |
| LOCAL-02 | Ubuntu WSL2 / Git 2.43.0：Rust 17 项通过。真实夹具验证 M/A/D/R/?/U、双区独立统计、CRLF 与末尾无换行、二进制、外部提交和 Index；`local_watcher` 验证批量事件合并、关联工作树 HEAD/Index 与共享引用。Windows Node 类型检查、Vitest 3 项、Playwright 6 项通过，涵盖两个区域和手动刷新（模拟 IPC）。 | 监听防抖 250 ms，最长等待 1 s；对遗漏事件，前台每 8 s 补读并在窗口获焦时刷新。未跟踪文件最多读 32 个，每个最多 256 KiB；未统计项单独显示。此处的列表不是可用于写入的原子快照。 |
