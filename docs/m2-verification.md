# M2 验收记录

| 项目 | 已复验 | 边界 |
|---|---|---|
| REMOTE-01 | Ubuntu WSL2 / Git 2.43.0：Rust 全量 23 项与 Clippy 通过；真实仓库验证无效 URL、Fetch/Push 分离、已有凭据脱敏、默认设置持久化且 Git config 字节不变、删除预览过期拒绝、移除后原分支尖端不变。Windows Node：类型检查、Vitest 3 项与 Playwright 7 项通过；模拟 IPC 验证两个 URL、默认值和移除确认。 | 仅操作本地配置。新地址支持 HTTPS、SSH 和 `user@host:path`；已有地址只显示协议和主机，不能从预览回填。未联系服务器时保持“未验证”，不填造时间。复杂 Fetch 映射和多 URL 修改拒绝自动处理。 |
