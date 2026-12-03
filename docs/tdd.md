# GitJun 技术设计文档（TDD）

**版本** v1.0 · **日期** 2026-12-01 · **状态** 开发基线，待实现与验证  
**依据** [PRD v1.1.0](./prd.md) · [UI/UX 设计规范](./ui-ux-design.md) · [开发任务 Task](./tasks.md)

## 1. 范围与决策

采用 Tauri 2、React 19、TypeScript、Vite、Tailwind CSS、shadcn/ui、Zustand、Monaco、Lucide、Rust、Git CLI 和 `notify`。首版应用本地运行，无自建服务端或平台账号。使用 JSON 保存少量应用设置与最近仓库，暂不引入 SQLite。仓库、引用和 Git 配置始终以磁盘上的 Git 状态为准。

PRD §2.1 将远程与可视化合并列为 P0，§11 又分三个阶段交付。本设计把 V1.0 本地、V1.1 远程、V1.2 预览与合并视为交付里程碑，全部 P0 验收完成后再宣告首个正式版完整交付。Pull 的 Rebase 策略和冲突恢复属于 P0，独立 Rebase 工作台、Cherry-pick、Reset、Tag 管理及托管平台集成属于后续。Force Push 属于默认关闭的高级入口，纳入 P0 的安全验收。

暂定最低 Git `2.43`，交付前在三平台验证最低版本及所用选项。应用启动检查路径、版本和运行能力，合并预览另做能力探测。低于基线时引导升级或指定有效可执行文件。版本号及功能探测失败均不得降级为修改用户工作区的预览。

## 2. 系统架构

```text
React / Zustand / Monaco
  ▸ 页面、语义视图、草稿、视图级状态
  ↕ Tauri invoke（请求、查询、任务控制） / 定向事件（任务、仓库变化）
Rust 应用层：repository / changes / history / branch / remote / integration / settings
  ↕ RepoRegistry / GitRunner / TaskManager / RepoWatcher / SettingsStore
Git CLI / 文件系统 / 系统凭据管理器与 SSH agent
```

| 目录（拟建） | 职责 |
|---|---|
| `src/app/`、`src/features/` | 桌面布局及按功能分域的页面、控件和状态；编辑器实例不放入全局 Store |
| `src/lib/ipc/`、`src/components/editor/` | DTO、invoke 封装、事件订阅；Monaco Diff、冲突 Result 及主题适配 |
| `src-tauri/src/commands/`、`src-tauri/src/domain/` | 命令边界、参数转换、Git 策略与领域编排；业务不依赖 UI 状态 |
| `src-tauri/src/infra/` | 进程执行、文件监听、仓库注册、锁与任务调度、持久化、脱敏日志 |
| `src-tauri/tests/`、`tests/` | Rust 集成测试与前端／桌面验证；临时真实仓库由测试生成 |

## 3. 契约与状态模型

### 3.1 数据对象

| 对象 | 核心字段与约束 |
|---|---|
| `Repository` / `RepoSnapshot` | `repoId`、展示路径、工作树、Git 目录、共享 Git 目录、`generation`、`HeadState`（分支、detached、unborn）、操作状态、Remote 摘要。`repoId` 对工作树唯一，共享目录用于引用写入互斥 |
| `FileEntry` | `fileId`、显示路径、旧路径、Index 状态、Worktree 状态、Diff 域、分类、可空的新增／删除行数。同一路径可在两个列表拥有不同条目。`fileId` 映射后端原生路径，展示字符串不用于执行路径操作 |
| `DiffRequest` / `DiffResult` | `repoId`、`fileId`、区分联合类型 `DiffSource`、`snapshotId`。结果返回比较标签及实际端点、旧新内容或摘要、语言提示、文件类别、统计、可操作的 `hunkId` 与行范围 |

本地 `get_diff` 当前接受 `staged`（HEAD → Index）和 `worktree`（Index → 工作区）来源，其他来源待对应里程碑接入。首次读取的 `snapshotId` 为空，服务端返回绑定仓库、文件、世代和端点内容的快照 ID；重复读取携带 ID 时，变化返回 `SnapshotExpired`。不可预览类型返回摘要。`change_local_hunks` 接受原 Diff 请求及所选 `hunkIds`，通过统一工作树写入队列更新 Index。
| `Commit` / `BranchRef` | OID（不假设固定长度）、父提交、作者与提交时间、引用位置；分支使用完整引用名、尖端 OID、上游及可空的 Ahead / Behind |
| `Remote` / `RemoteBranch` | 名称、脱敏的 Fetch/Push URL、默认标记、最近联系状态及时间。远程分支返回完整源引用、已知 OID、跟踪引用及数据时间，区分本地缓存与在线结果 |
| `OperationPlan` / `MergePreview` | `planId`、源／目标引用及固定 OID、工作树状态、策略、共同祖先、变更统计、潜在冲突及能力限制。预览计划有时效，执行前重新验证 |
| `ConflictFile` / `ConflictDraft` | `fileId`、阶段 1/2/3 的 blob、模式和是否存在、冲突类别、`conflictVersion`、草稿文本或整文件结果、已确认块。不同操作下 Ours/Theirs 使用操作语义标注 |
| `OperationState` | `idle`、`merge`、`rebase`、`revert`、`unsupported`；在受支持操作内区分冲突、待继续及进行中。状态从 Git 管理目录及未合并索引恢复，不能只读 UI 内存 |

`DiffSource` 定义为工作区对暂存区、暂存区对 HEAD、两个明确的提交端点、两个分支快照／共同祖先范围、已有合并预览的结果。前端传入选择意图，后端验证引用并在查询开始时固定端点。空仓库用空树作为「无 HEAD」侧，不把未创建的分支当作可合并的提交。原始路径用平台原生表示及 NUL 协议解析；遇到低层 API 无法无损传递的路径时允许显示，禁用受影响的操作并说明原因。

### 3.2 IPC 接口

下表为命名基线。除 Git 检测、设置及最近仓库外，所有仓库接口显式接收 `repoId`。查询直接返回 DTO；写入及耗时请求返回任务标识，终态通过事件和任务查询获取。精确到页面的错误展示遵循 [UI/UX §6](./ui-ux-design.md#6-状态文案与无障碍)。

| 分域 | Tauri Commands |
|---|---|
| 环境、仓库和设置 | `check_git_installation`、`open_repository`、`create_repository`、`close_repository`、`get_repository_status`、`get_recent_repositories`、`remove_recent_repository`、`get_settings`、`update_settings` |
| 变更与 Diff | `get_changed_files`、`get_file_diff`、`stage_file`、`unstage_file`、`stage_all`、`unstage_all`、`stage_hunk`、`unstage_hunk`、`discard_file_changes`、`open_repo_file`、`reveal_repo_file` |
| 提交与历史 | `commit_changes`、`amend_commit`、`get_commit_history`、`get_commit_detail`、`compare_commits`、`checkout_commit`、`revert_commit` |
| 分支 | `get_local_branches`、`get_remote_branches`、`create_branch`、`checkout_branch`、`delete_branch`、`set_branch_upstream`、`get_branch_tracking_status` |
| 远程 | `get_remotes`、`add_remote`、`update_remote`、`remove_remote`、`set_default_remote`、`fetch_remote`、`fetch_remote_branch`、`get_remote_branch_status`、`get_remote_sync_plan`、`pull_remote_branch`、`push_branch`、`delete_remote_branch` |
| 比较与整合 | `compare_branches`、`get_merge_preview`、`execute_merge`、`get_conflict_files`、`get_conflict_details`、`resolve_conflict`、`mark_conflict_resolved`、`continue_operation`、`abort_operation` |
| 任务 | `get_task`、`cancel_task` |

M0 已接入 `check_git_installation`、`open_repository`、`close_repository`、`get_repository_status`、`start_repository_probe`、`get_task` 与 `cancel_task`，其余命令是后续接口基线。`open_repository` 首次请求尚无 `repoId`，必须明确确认信任并返回注册后的 ID。探测通过 `task-progress` 通知，遗漏可用原 `repoId + taskId` 查询；桌面事件桥积压时发 `task-resync`。运行期保留最多 512 条记录，满时优先移除最旧终态，不跨进程恢复。M0 只运行无外部 helper 的探测，不将写入调度器开放给前端。`RepoSnapshot.remotes: null` 表示尚未读取，不能作为“没有 Remote”的结论。

TypeScript DTO 由 Rust 导出，使用 `cargo run --manifest-path src-tauri/Cargo.toml --no-default-features --example export_ipc > src/lib/ipc/dto.ts` 更新，测试检查生成内容与提交版本一致。

`execute_merge` 是 PRD 中 `merge_branch` 的统一入口；`continue_operation` / `abort_operation` 按可核验的 `OperationState` 分流为 Merge、Rebase 或 Revert 的 Git 命令。`push_branch` 以显式 `mode` 区分普通与强推，后端独立检查高级设置和二次确认凭据。

- 统一结果结构：`Result<T, AppError>`，异常包含 `code`、`messageKey`、`details`、`retryable`、`repoId`（适用时）和 `taskId`（适用时）。分类包括 Git 缺失、仓库无效、工作区有改动、快照过期、冲突、认证、网络、非快进、钩子失败、Git 锁和超时。优先依据退出码、机器可读输出与实际仓库状态，无法稳定分类时保留脱敏诊断并返回通用错误。
- 任务接收 `{ taskId, repoId }`。事件 `task-progress` 携带 `taskId`、`repoId`、单调递增的 `seq`、`phase`、`cancellable`、可空进度与脱敏消息；终态为成功、失败、取消、待解决冲突、部分完成或待确认结果。终态和主要阶段保存在运行期任务表，订阅遗漏时通过 `get_task` 恢复。事件 `repo-invalidated` 携带 `repoId`、`generation` 和受影响的数据域；切库或更新时丢弃旧请求的响应。
- 写操作只允许后端定义的动作及参数，不提供通用 Git 命令。危险确认绑定 `repoId`、动作、快照与完整对象。执行前重新读取关键引用、工作状态及权限，确认已过期时重新生成方案。前端用契约校验及测试阻止 Rust DTO 与 TypeScript 定义漂移。

## 4. 本地 Git 管线

### 4.1 仓库、配置与监听

使用 `git rev-parse` 获取真实工作树、Git 目录及共享 Git 目录。常规仓库和关联 Worktree 均可打开，裸仓库可用作远程但不作为工作树打开。新建时校验初始分支并使用 `git init --initial-branch`，成功后走同一打开流程。仓库切换重新验证路径和状态，状态以 registry 注册的根路径为准。

`notify` 监听活跃工作树和实际 Git 元数据（如 HEAD、index、合并状态，并覆盖共享引用变化），过滤对象库、临时文件和不相关自有日志。按仓库合并事件，初始防抖 250 ms、连续事件最多等待 1 s。应用写入完成后主动失效对应数据，窗口重新获得焦点及监听失效时补刷新。刷新已有同域任务时合并请求。`get_local_status(repoId)` 返回仓库状态，以及工作区和暂存区各自的文件、增删统计与未计数项；监听消息只表示数据失效，不传文件内容。当前前台每 8 秒补读以处理监听遗漏，未跟踪文件行数按每轮最多 32 个、每个最多 256 KiB 的预算读取。状态列表仅供展示，不作为写入的快照凭证。被 Git 锁阻塞时限量退避，禁止擅自删除锁。

设置 JSON 存入平台应用数据目录，含 `schemaVersion`，通过同目录临时文件和平台支持的原子替换保存。设置包括主题、面板大小、Git 路径、初始化默认分支、默认 Remote、快捷键及高级操作开关。最近仓库保存路径和最后访问时间；损坏配置保留备份并恢复默认。提交草稿和冲突草稿不进入日志或设置。

### 4.2 文件状态、Diff 与暂存

- 以 `git status --porcelain=v2 -z` 解析 XY、重命名及冲突。分别用工作区和暂存区的 `git diff --numstat -z` 补统计，未跟踪文本按读取得到的内容计算。二进制和超限统计可空。提交端点差异使用对应树的 `--name-status -z` 和 `--numstat -z`，同一个 rename 策略贯穿列表、统计与详情。
- 工作区 Diff 取 Index 与工作区版本，暂存区 Diff 取 HEAD 与 Index。树版本使用 Git blob 读取，工作区内容由受控文件服务读取，适配 symlink、submodule、二进制与无法解码的路径或内容。Git Diff 禁用外部 Diff 和 textconv，并独立处理文件末尾无换行、CRLF 与过滤器造成的表示差异。Monaco 的展示结果不作为补丁来源。
- 单文件或全部暂存使用经过校验的路径范围，覆盖删除与重命名。重命名的文件级操作在需要时同时处理旧、新路径。取消暂存只动 Index，区分普通 HEAD 与 unborn HEAD；未跟踪文件、Index 中不存在的路径和冲突状态单独判定。丢弃默认恢复工作区至 Index，不修改已暂存内容。删除未跟踪文件只操作已确认的单个文件，不递归清理整个仓库。`change_local_files({ repoId, generation, action, fileIds, confirmed })` 在工作树写锁内检查世代和当前 Git 状态，从对应区域重查不透明文件 ID；使用 NUL 分隔的字面路径输入，批量操作不按前端筛选缩小范围。丢弃只接收一个明确确认的 ID；不从符号链接父目录删除文件。`open_local_file(repoId, fileId, reveal)` 不接收任意路径，打开仅支持常见文本扩展名，定位与打开均不跟随链接。
- Hunk 仅处理可稳定映射的普通文本内容变更。`hunkId` 绑定比较域、原始路径、两个端点的内容快照及精确行范围。实现使用 `index.lock` 下的精确字节重建，而非可能偏移匹配的补丁：重读并匹配快照和 Index 对象 ID，按选择将字节范围替换到暂存端点，用 Git 的 `hash-object` 与 `update-index` 验证并写入临时 Index，末次确认快照后原子替换正式 Index；保留 Index 里的文件模式和未选内容，不写入工作树。锁拒绝其它 Git 写入，不能阻止外部编辑器在末次检查后改写文件；失败可能留下不可达 blob。二进制、未跟踪、改名、子模块、冲突、稀疏检出及需要内容过滤的文件回退到文件级操作。验收覆盖同一文件同时 staged/unstaged、相邻 Hunk、CRLF 与外部改写。
- 提交前后端均校验摘要、暂存项和仓库状态，消息通过标准输入交给 Git 保留多行。Amend 有独立确认，不要求为纯消息修改制造暂存变更；仓库必须有 HEAD，整合流程期间禁用。保留 Git 身份检查和钩子行为，失败不清空草稿。成功后重新读取状态及历史。

### 4.3 提交图谱与分支

- 历史查询从可见引用及 detached HEAD 的固定 OID 集合开始，返回拓扑顺序的父链和分页游标。页间传递轨道边界状态，保证跨页父子关系一致。引用或查询条件改变时换快照，避免插入导致重复。普通提交与合并由父数区分，当前、本地、远程及标签徽标指向真实 OID。Git 不可靠地保留分支创建事件，图谱显示可推断的分叉点，不将其标成确切创建时间。
- 变更文件数随可见页批量或按需计算，允许暂缺，不阻塞历史首屏；合并提交默认以第一父节点作为统计和详情的比较基准，首提交比较空树。选择任意两个提交时直接按对应快照比较。
- 分支用 `for-each-ref` 读取完整引用、上游和尖端；Ahead / Behind 通过两侧独有提交数计算，缺少上游显示未知。创建分支可指定起始提交并选择切换。切换时由 Git 拒绝会覆盖本地改动的操作，不自动 stash 或强制覆盖。分支若被其他 Worktree 检出则保留 Git 的保护。删除本地分支默认使用安全删除；未合并时拒绝并给出差异摘要。Checkout Commit 需确认 detached HEAD。Revert 失败时按实际 Git 状态进入继续或取消；合并提交的 Revert 需用户明确选择主线父提交。

## 5. 远程同步

| 操作 | 执行规则 |
|---|---|
| Remote 管理 | 支持配置 Fetch/Push URL 和应用默认 Remote。地址更新前验证协议和输入，不自动连接或修改上游。移除前列出受影响的跟踪关系。默认 Remote 仅预选 UI，不覆盖 Git 配置 |
| Refresh / Fetch | Refresh 只刷新本地数据。Fetch 更新远程跟踪引用和按 Git 配置获取的标签，不修改当前分支或工作区。指定分支时显式使用已校验的源分支到该 Remote 对应跟踪引用的 refspec；未配置可安全映射的目标时提示配置。全部 Remote 记录逐项结果，允许部分完成 |
| 远程分支浏览 | 默认读取本地跟踪引用。需要在线确认时使用 `ls-remote --heads`，显示在线可见性和更新时间。没有 Fetch 的对象不能用于完整差异或待推送计数。显示的分支更新时间为尖端提交时间或最后联系时间，两者分别标注 |
| Pull | 读取并验证 `Remote + 源引用 + 本地目标 + 策略`。预览后 Fetch 到对应跟踪引用，比较实际尖端与确认的 OID；若前进则重新确认。目标为当前分支时整合到当前工作树；目标为其他本地分支时明确确认切换，要求干净的工作区；目标为新分支时从查询到的远程尖端创建并设置上游，可按确认切换。已有目标以固定的远程 OID 执行 Merge 或 Rebase，失败后报告已完成的阶段，不做自动破坏性回滚 |
| Push | 对指定本地源和远程目标生成显式 refspec，比较目标状态并展示待推送提交数。远程不可比较时要求先 Fetch；目标不存在时标注为新分支。执行前在线重验目标，普通 Push 保留 Git 的非快进保护。支持设置源本地分支的上游；上游设置失败时分别报告结果。Force Push 仅允许以确认的远程 OID 做精确 lease，拒绝无保护强推或目标变化 |
| 远程分支删除 | 明确展示 Remote、分支与影响，二次确认，优先拒绝无可核验目标的删除；使用绑定目标 OID 的 lease，防止删除确认后已更新的分支 |

Pull 默认策略读取目标分支适用的 `branch.<name>.rebase`、`pull.rebase`、`pull.ff` 和适用的 Merge 配置，界面展示来源。显式 Merge／Rebase 以用户选择为准；快进限制及 Rebase 模式需在计划中体现。未配置或遇到无法等价执行的配置时要求用户明确选策略并说明限制，避免静默改写历史。分支型 Fetch 和 Push 不接受由前端拼装的 refspec。Pull/Rebase 的 Continue 与 Abort 须在远程及可视化冲突模块联调通过后完成 P0 验收。

## 6. 分支比较、合并预览与冲突

### 6.1 比较与预览

- 分支比较先解析双方到固定 OID，计算 `merge-base --all` 与互相可达关系。默认展示「共同祖先 → Compare」的代码和双向独有提交数，允许切到「Base → Compare」两端快照。多个共同祖先时明确标示并默认用两端快照，避免把任选祖先当作模拟合并基准；无共同祖先只提供快照比较，阻止首版合并。
- 合并预览使用应用私有临时裸仓库，匹配源仓库对象格式，只读引用源仓库对象库，写入对象只落在临时库。以双方固定 OID 运行 `git merge-tree --write-tree --messages -z`，按机器可读结果区分干净、可预见冲突和失败。禁止对真实仓库写入 Index、引用、对象或工作文件。预览关闭、任务失败或进程重启后，按应用自有目录和元数据清理；清理不删除源仓库引用或路径。
- 无冲突时按目标 OID 与预览树计算将变化的文件和行数；有冲突时区分确定的变更、预计值和待人工解决路径，不把冲突标记当用户改动计入最终统计。配置依赖自定义合并驱动等不能安全复现时标「未完成验证」，不可显示「无冲突」。遇到不支持的合并策略时阻止执行或改用用户确认且可预览的策略。预览内容缓存于有生命周期的计划，清理后重建，不提供失效的结果句柄。
- 真正合并前检查工作区无未提交改动、没有其他整合任务、当前分支和双方 OID 与预览一致。允许按 Git 配置、仅快进或强制合并提交三种执行意图。无共同祖先或预览失效时阻止写入。执行后的仓库状态才是成功或冲突的最终依据。

### 6.2 冲突生命周期

1. 通过 `git ls-files -u -z` 获取未合并的 Index 项：stage 1 Base、stage 2 Ours、stage 3 Theirs。某一侧可缺失。`MERGE_HEAD`、Rebase 状态目录和 `REVERT_HEAD` 等用于识别当前操作。Rebase 中 stage 2 通常是已变基的目标线，stage 3 是正在重放的提交，不沿用普通 Merge 的「当前分支」文案。
2. UI 读出三方数据和工作区结果，按冲突标记识别文本块；无法可靠切块时以整文件编辑或版本选择为后备。块内接受或确认只变更前端草稿。保存时使用 `conflictVersion` 重新核对阶段、内容及路径，在支持的平台以安全的同目录替换写入。Result 默认保持可判定的编码及换行风格。二进制、缺侧、修改/删除冲突可选择现存版本或显式确认删除。特殊路径结构冲突无法原位解决时，提供可执行的人工处理提示，不标记为成功。
3. `mark_conflict_resolved` 再次校验保存结果与冲突版本，检查未处理的文本块及目标文件，确认后 `git add` 或按已确认删除更新 Index。工作树内容变化时拒绝暂存。完成后以未合并索引项是否为零为准，而非前端计数。
4. Continue / Abort 按当前操作调用对应 Git CLI；继续 Rebase 可能停在下一组冲突，须重复流程。继续前再次展示最终结果。Abort 重新确认操作范围，执行后刷新工作区、引用和历史。应用重启恢复 Git 的真实操作状态，不自动中止或提交。

## 7. 并发、取消与安全

- Rust 使用异步进程和有界调度，Git 写操作按工作树串行；可能触及共享引用的操作同时使用共享 Git 目录的写入锁，锁按固定顺序取得。全局并行读限制初始为 4 个，按领域失效并合并重复读取。应用内互斥无法阻止外部 Git，执行前后以 Git 自身的锁和快照校验兜底。
- 阶段可取消性由后端声明：排队可移除，读取和安全的准备阶段可终止进程树；可能修改工作区、Index、引用或远端的执行阶段禁止硬取消，尽可能在阶段边界停止。超时/退出导致远端结果未知时展示「待确认结果」，不自动重试或回滚；本地重新读状态，远端以在线引用核验。关闭窗口时提醒等待或安全取消，恢复启动时检查整合状态及应用临时资源。
- `GitRunner` 以固定子命令和参数数组运行经过验证的绝对路径，不经 Shell，不继承可能重定向仓库、Index、对象目录的 Git 环境变量。区分字面路径与 Git pathspec，校验引用和 Remote 名称、显式划定参数边界、拒绝前端传入任意选项。处理 symlink/junction 等间接路径，防止打开或写入逃出工作树；对高风险写入在落盘前再次核验边界及结果对象。
- 功能限定在 Tauri 本地界面，通过最小化 capability、CSP 和类型化 IPC 隔离；Monaco worker 随包发布，不从 CDN 执行脚本。不暴露通用 Shell、文件或执行权限给前端。仓库文本、提交消息、远程进度等均按数据渲染并限制长度。
- 首次打开未知仓库先提示信任边界，不在用户确认前运行可能触发仓库配置、hooks、过滤器、外部 Diff 或自定义驱动的命令；确认后真实写操作保留用户已有的安全 Git 工作流和钩子行为，不覆盖 `safe.directory`。预览不执行仓库脚本。拒绝不支持的远程 helper（如 `ext::`）及外部协议载入，允许 HTTPS、SSH（含 SCP 风格）及显式选定的本地路径。执行前复核解析后的 Fetch/Push 目的地，避免重写配置造成界面与实际目标不一致。
- 凭据走系统 Git credential helper、SSH agent 或受支持的系统认证 UI，不保存账号口令或私钥，无交互能力时提示用户配置认证。默认不等待终端输入，认证等待和超时可识别。URL 密码、令牌、认证请求头、临时认证数据及用户代码不得写入日志。拒绝带明文凭据的新增地址，已存在的地址仅返回脱敏展示值。默认日志只记录阶段、耗时、错误码和任务 ID。

## 8. 性能与验证基线

| 关注项 | 初始预算或验收方式 |
|---|---|
| 仓库状态 | 固定基准仓库（约 10,000 个跟踪文件、100 个变更）热刷新 P95 ≤ 1 s。记录三平台机器、Git 版本与仓库参数，区分冷启动与热刷新 |
| 文本差异 | 单侧超过 1 MiB 或 20,000 行时默认显示摘要；用户主动加载时单侧硬限制 4 MiB 或 80,000 行，读取和计算需有界。正常文本样本（约 5,000 行、100 KiB/侧）选中到可阅读 P95 ≤ 800 ms |
| 分页及内存 | 历史初始每页 100 条、虚拟列表；同步任务输出有上限。切换仓库、文件或视图后释放过期 Monaco models、订阅和临时预览 |
| 数据正确性 | 解析器单测覆盖 NUL、重命名、双区状态、无 HEAD 和哈希长度。真实 Git 集成测试验证前后 HEAD、引用、Index、工作树内容，并校验 Fetch 和预览不改动受保护状态 |
| 远程和冲突 | 用本地裸仓库和多个克隆测试真实同步、分叉、引用竞态和非快进，另用受控 HTTPS/SSH 测试环境验证认证、网络中断及取消。冲突覆盖 Merge、Pull Rebase 和 Revert 的继续、取消与重启恢复 |
| 应用与发布 | TypeScript 类型检查、前端组件测试、Rust fmt/clippy/test、三平台 CI 构建。桌面实测覆盖原生对话框、中文空格路径、Worktree、主题与快捷键。安装后用真实仓库走完本地、远程和合并流程 |

任务依赖、里程碑和发布验收记录见 [开发任务清单](./tasks.md)。
