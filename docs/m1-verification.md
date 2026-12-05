# M1 验收记录

| 项目 | 可复验结果 | 边界 |
|---|---|---|
| LOCAL-01 | Ubuntu 24.04 / WSL2、Git 2.43.0：`cargo test --manifest-path src-tauri/Cargo.toml --locked` 共 14 项通过；其中 `local_repositories` 验证配置重启、失效配置保护、中文空格路径、空仓库、普通与关联工作树、关闭及最近记录移除。fmt、clippy 和 Linux 原生启动通过。Windows Node：Vitest 3 项，Playwright 6 项通过。 | 浏览器仓库交互使用模拟 IPC；Windows/macOS 桌面端目录选择尚未实机验证。最近记录不代表永久信任。 |
| LOCAL-02 | Ubuntu WSL2 / Git 2.43.0：Rust 17 项通过。真实夹具验证 M/A/D/R/?/U、双区独立统计、CRLF 与末尾无换行、二进制、外部提交和 Index；`local_watcher` 验证批量事件合并、关联工作树 HEAD/Index 与共享引用。Windows Node 类型检查、Vitest 3 项、Playwright 6 项通过，涵盖两个区域和手动刷新（模拟 IPC）。 | 监听防抖 250 ms，最长等待 1 s；对遗漏事件，前台每 8 s 补读并在窗口获焦时刷新。未跟踪文件最多读 32 个，每个最多 256 KiB；未统计项单独显示。此处的列表不是可用于写入的原子快照。 |
| LOCAL-03 | Ubuntu WSL2 / Git 2.43.0：Rust 19 项、fmt、clippy 和原生启动通过。`local_file_actions` 用真实仓库验证 unborn HEAD 批量暂存和取消、改名双路径、删除暂存、过期世代、已暂存内容保留，以及未跟踪文件删除范围。Windows Node：Vite 构建、Vitest 3 项、Playwright 6 项通过，包含搜索、筛选、确认取消及确认后只刷新工作区（模拟 IPC）。 | 打开仅接受常见文本扩展名，定位仅接受仓库内现存普通文件；原生系统应用关联及文件管理器在三平台的行为未做实机验收。不支持在冲突或其他 Git 操作进行中执行普通文件写入；拒绝丢弃改名组合。世代检查不能替代供外部 Git 进程使用的事务锁。 |
| LOCAL-04 | Ubuntu WSL2 / Git 2.43.0：Rust 20 项、clippy 通过。`local_diff` 真实夹具断言 HEAD → Index 与 Index → 工作区、改名、空文件与不存在的区别、删除、CRLF、末尾无换行、同状态内容变化导致快照拒绝、大文件及二进制回退。Windows Node：类型检查、Vite 构建、Vitest 3 项、Playwright 6 项通过；模拟 IPC 使用真实本地 Monaco 验证查找、差异跳转、统一模式和折叠。 | Diff 为只读；单侧 512 KiB / 12,000 行限制；非 UTF-8、符号链接、子模块、冲突不进入文本编辑器。工作区读取不是对外部进程的原子快照；Hunk 写入不在本项范围。 |
| LOCAL-05 | Ubuntu WSL2 / Git 2.43.0：Rust 21 项，含相邻差异、两区混合、CRLF、末尾无换行、外部改写及既存 Index 锁的真实夹具；clippy 通过。Windows Node：类型检查和 Playwright 6 项通过，模拟 IPC 验证过期提示、禁用重试及重新读取入口。 | 仅支持可无损映射的普通文本块；工作树不写入。外部编辑器在末次检查后仍可改写工作文件；Index 由原生 Git 锁隔离。 |
| LOCAL-06 | Ubuntu WSL2 / Git 2.43.0：Rust 22 项、clippy 通过；真实 Git 覆盖空摘要、无暂存、显式空身份、钩子失败及诊断不外泄、只提交 Index、多行消息和无新增暂存的 Amend。Windows Node：Vitest 3 项、Playwright 6 项通过（模拟 IPC 验证草稿保留、修订确认、显示哈希、成功清空）。 | 提交和修订保留原生 Git 钩子及签名策略；失败细节不直接显示。如果写入结果无法确认，不自动重试。已发出历史与引用刷新事件；历史页面在 LOCAL-07 接入。 |
| LOCAL-07 | Git 2.43.0 两项真实仓库测试验证 104 个提交的拓扑分页、两端快照、过期游标、根提交 Diff、分离 HEAD、真实反做与冲突分类；Clippy、TypeScript 和 Playwright 9 项通过。 | 合并提交的差异按第一父节点计算；反做合并提交需要选择主线，目前不提供。冲突恢复由 MERGE-04 / MERGE-05 验收。 |
| LOCAL-08 | Git 2.43.0 真实仓库覆盖从当前和历史提交创建、带中文分支名、上游展示、目标 OID 过期、脏树不覆盖、关联工作树占用、拒删未合并及当前分支，以及安全删除。Clippy、TypeScript 和 Playwright 10 项通过；浏览器验证使用模拟 IPC。 | 切换保守要求工作区与暂存区干净；删除只调用原生非强制删除。外部 Git 不共享应用写锁，世代检查不能把外部命令纳入同一事务。 |
