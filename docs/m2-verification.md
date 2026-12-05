# M2 验收记录

| 项目 | 已复验 | 边界 |
|---|---|---|
| REMOTE-01 | Ubuntu WSL2 / Git 2.43.0：Rust 全量 23 项与 Clippy 通过；真实仓库验证无效 URL、Fetch/Push 分离、已有凭据脱敏、默认设置持久化且 Git config 字节不变、删除预览过期拒绝、移除后原分支尖端不变。Windows Node：类型检查、Vitest 3 项与 Playwright 7 项通过；模拟 IPC 验证两个 URL、默认值和移除确认。 | 仅操作本地配置。新地址支持 HTTPS、SSH 和 `user@host:path`；已有地址只显示协议和主机，不能从预览回填。未联系服务器时保持“未验证”，不填造时间。复杂 Fetch 映射和多 URL 修改拒绝自动处理。 |
| REMOTE-02（部分） | Ubuntu WSL2 / Git 2.43.0：Rust 全量 24 项、Clippy 通过；真实分叉验证仅领先、仅落后、双向分歧、缺失尖端显示未知；校验目标 OID，并验证设置上游不移动 HEAD。Windows Node：类型检查和 Playwright 7 项通过，覆盖默认预选、分支筛选及设置上游交互。 | 只读取标准 Fetch 映射的本地缓存，只对当前已有提交的本地分支设置上游；不访问服务器，不把缓存读取时间当成在线状态。在线查询和 LOCAL-08 验收未完成，保留未勾选。 |
