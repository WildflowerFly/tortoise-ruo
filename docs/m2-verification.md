# M2 验收记录

| 项目 | 已复验 | 边界 |
|---|---|---|
| REMOTE-01 | Ubuntu WSL2 / Git 2.43.0：Rust 全量 23 项与 Clippy 通过；真实仓库验证无效 URL、Fetch/Push 分离、已有凭据脱敏、默认设置持久化且 Git config 字节不变、删除预览过期拒绝、移除后原分支尖端不变。Windows Node：类型检查、Vitest 3 项与 Playwright 7 项通过；模拟 IPC 验证两个 URL、默认值和移除确认。 | 仅操作本地配置。新地址支持 HTTPS、SSH 和 `user@host:path`；已有地址只显示协议和主机，不能从预览回填。未联系服务器时保持“未验证”，不填造时间。复杂 Fetch 映射和多 URL 修改拒绝自动处理。 |
| REMOTE-02 | Ubuntu WSL2 / Git 2.43.0：两项真实仓库测试及 Clippy 通过。真分叉验证仅领先、仅落后、双向分歧、缺失上游尖端显示未知；上游写入固定目标 OID，不移动 HEAD。以本地裸仓库验证在线查询返回不可见于缓存的分支，不更新引用、配置或 FETCH_HEAD。TypeScript、Playwright 10 项通过（UI 使用模拟 IPC）。 | 缓存仅支持标准 Fetch 映射；仅对当前已有提交的本地分支设置上游。在线查询单独展示服务端广告时间和 OID，不 Fetch、不替换缓存；禁用 HTTP 跳转，HTTPS/SSH 认证联调仍由 GATE-20 验收。 |
| REMOTE-03 | Git 2.43.0 裸仓库和两个真实工作树验证：单分支与单远程全分支获取，拒绝符号跟踪引用，HEAD、Index、工作区、标签和 FETCH_HEAD 不变。Rust 32 项、Clippy、TypeScript、Playwright 11 项通过。UI 模拟 IPC 覆盖仅本地刷新、单分支、全远程部分失败、取消排队和跳过未开始的远程。 | 先只下载固定 OID，再在一次带旧值校验的引用事务中更新 `refs/remotes/`；标准映射，不剪枝或获取标签，保留 `origin/HEAD` 等默认符号引用，单远程最多 1024 个分支。正在获取或写引用的操作不强行中断；切换页面不打断已启动的操作，但停止安排批次余下远程。 |
