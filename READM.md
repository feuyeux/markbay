# MarkBay · 收藏夹工作台

MarkBay 是一个用 Rust 和 Dioxus 构建的桌面应用，用来整理本机 Chrome 和 Edge 的书签。你可以在工作账号里查找重复链接，把选中的资料复制到个人账号，再一次核对所有待保存的更改。

![三栏工作台示意图，左侧切换账号，中间选择目录或重复书签，右侧核对链接和路径](docs/workspace.svg)

## 从源码运行

使用 Rust 1.95 或更高版本和 Cargo。[工作区配置](Cargo.toml) 声明最低版本，[持续集成](.github/workflows/rust.yml) 使用该版本运行测试。

桌面窗口依赖系统 WebView。Windows 需要 WebView2，macOS 使用系统 WebKit，Linux 需要安装 WebKitGTK 4.1 和 GTK 3 开发包。默认已启用 `desktop`，无需安装 Dioxus CLI。

在仓库根目录运行以下命令。

```sh
cargo run --locked -p markbay
```

**首次写回前，请另存一份浏览器书签。** 建议先用测试配置验证保存和恢复，尤其是启用了浏览器同步的账号。

## 整理与复制

1. **选账号。** MarkBay 扫描两个浏览器的默认用户数据目录。一个浏览器配置目录对应一个工作区账号，包括未登录的本地配置。若同时存在 `AccountBookmarks` 和 `Bookmarks`，只使用前者。文件缺失或解析失败时，该账号只读。
2. **找书签。** 搜索范围是当前账号。用空格分隔多个关键词，每个词都要命中标题、网址或文件夹路径中的至少一处。也可以直接查看「重复书签」或「空文件夹」。
3. **整理草稿。** 新建、编辑、拖动、删除或批量移动书签。切换账号会保留本次会话的草稿，支持最多 40 步操作历史。草稿只在内存中，关闭应用前请检查未保存的更改。
4. **复制到其他账号。** 选择书签或文件夹，为每个目标账号指定目录，核对新增和跳过数量后确认。复制会生成新的节点 ID 和 GUID，后续修改互不联动。

重复判断会忽略网址片段，保留查询参数。例如 `/guide#install` 和 `/guide#build` 在同一站点下会归为一组，删除前请核对锚点。复制时会跳过目标目录及其子目录已有的网址。同一批中出现多次的新网址只复制第一条，每个目标账号独立去重。

## 保存与恢复

点击「保存更改」查看**所有有改动的账号**。完全退出涉及的浏览器，包括后台进程，再点「备份并保存」。保存任务在后台按账号执行，期间暂停编辑。同一数据目录一次只允许一个 MarkBay 实例保存。某个账号失败时，其他账号已保存的更改仍然生效。

![单账号保存路径，冲突时保留草稿，检查通过后备份、替换和回读，备份可重新载入草稿](docs/save.svg)

- **磁盘文件变了。** 应用先比较文件的 SHA-256。若只有格式或元数据变化，会尝试保留最新元数据并重新应用草稿。若书签名称、网址、层级或顺序发生变化，则停止写入该账号。重新加载会丢弃未保存的修改，请先记录要保留的内容。
- **保存中途发生变化。** 临时文件写完后，应用再次检查浏览器进程并逐字节核对原文件。若浏览器重启或文件变化，取消替换。其他程序不受 MarkBay 保存锁约束，保存完成前请保持浏览器关闭。
- **回读校验失败。** 应用保留备份和草稿，不会自动回滚。请先核对磁盘内容，再决定是否恢复，以免覆盖其他程序的修改。
- **想撤回已保存的修改。** 打开「备份与恢复」，按原文件路径和时间选择快照，点击「载入草稿」。原路径必须对应已加载且可编辑的账号。检查草稿后再次保存，应用会先备份当前文件。

每份备份包含原始书签文件和 `manifest.json`。载入时会核对原路径、文件长度和 SHA-256 摘要。快照中包含完整网址和标题，请按个人数据保管。

| 系统 | 默认备份目录 |
| --- | --- |
| Windows | `%LOCALAPPDATA%\MarkBay\backups` |
| macOS | `~/Library/Application Support/MarkBay/backups` |
| Linux | `$XDG_DATA_HOME/MarkBay/backups`，未设置时为 `~/.local/share/MarkBay/backups` |

## 代码导航

| 想了解的行为 | 从这里开始 |
| --- | --- |
| 窗口、界面和快捷键 | [main.rs](src/main.rs) · [ui.rs](src/ui.rs) · [keyboard.rs](src/ui/keyboard.rs) · [main.css](assets/main.css) |
| 账号与检索 | [应用状态](src/state.rs) · [账号切换](src/state/accounts.rs) · [索引与搜索](src/state/search.rs) |
| 书签操作 | [编辑](src/state/edit.rs) · [移动](src/state/movement.rs) · [复制](src/state/copy.rs) · [撤销与重做](src/state/history.rs) |
| 保存交互 | [后台任务与弹窗](src/ui/save.rs) · [保存结果与草稿恢复](src/state/save.rs) |
| 配置发现与浏览器进程检测 | [accounts.rs](crates/markbay-core/src/accounts.rs) · [guard.rs](crates/markbay-core/src/guard.rs) |
| 书签结构、JSON 编解码与校验 | [model.rs](crates/markbay-core/src/model.rs) · [codec.rs](crates/markbay-core/src/codec.rs) |
| 去重、跨账号复制与元数据合并 | [ops.rs](crates/markbay-core/src/ops.rs) |
| 加载、保存、备份与文件替换 | [service.rs](crates/markbay-core/src/service.rs) · [fsutil.rs](crates/markbay-core/src/fsutil.rs) |

### 验证改动

```sh
cargo test --locked -p markbay-core
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets
```

只开发书签引擎时可单独运行第一条命令。测试自定义配置目录时，用 `service::load_workspace_from` 传入临时浏览器目录和数据目录。文件格式与平台相关的测试用例见 [核心集成测试](crates/markbay-core/tests/)。
