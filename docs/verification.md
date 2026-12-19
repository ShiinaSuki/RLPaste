# RLPaste 0.1.4 验证记录

测试环境为 Windows 10 x64 19045，使用 Rust 1.100.1 MSVC 和 GPUI 的 D3D11 后端。SQLite 随程序静态编译。测试使用临时数据和示例素材。

## 复现测试

在项目根目录运行以下 PowerShell 命令。首次构建需要下载依赖，已缓存后可追加 `--offline`。Windows 原生测试依赖可用的 D3D11 设备。

```powershell
cargo fmt --all -- --check
cargo clippy --locked --features render-tests --all-targets -- -D warnings
cargo test --locked --features render-tests -- --test-threads=1 --include-ignored --nocapture
.\scripts\test-window.ps1
```

- `render-tests` 让每个离屏测试在独立进程中创建 D3D11 设备。截图输出到 `target/ui-check`。
- `test-window.ps1` 另行运行原生窗口测试。脚本需要本地 Cargo 缓存，先完成上面的编译与测试。

## 中英文切换

- 在独立的 GPUI 测试进程中，以 100%、125%、150%、200% 缩放依次单击 English、跟随系统和简体中文。检查界面立即刷新、保留查询和选中结果、重开测试库恢复语言偏好。检查 Windows 中文语言标识、其他语言和显式偏好的优先顺序。
- 加载不含语言字段的旧设置，检查主题、快捷键、单击动作、自动关闭和历史上限。使用临时数据库测试两种语言间的备份合并、原样回贴和收藏保留。特意复制“空白文本”“富文本片段”等与程序占位文字相同的原文，并检查中文文件名和英文类型搜索。
- 在非交互 Win32 窗口站中实际点击简体中文和 English，再测试返回、右键编辑、拖动和重复开关。测试没有创建桌面托盘图标，Windows 自带的文件对话框按钮等仍由系统决定语言。
- 对照[英文面板](preview/en/history.png)、[英文设置](preview/en/settings.png)和[中文设置](preview/settings.png)。英文和中文演示分别使用各自语言的临时样例，不读取真实剪贴板。

## 自动粘贴

- 用独立窗口站的 Windows EDIT 输入框检查焦点延迟恢复的情况。选择含中文、表情和换行的记录后，目标控件收到完整文字且仅收到一次。还验证了输入框只读、剪贴板占用、内容被替换、切换到其他窗口和中途取消。
- `scripts/test-window.ps1` 增加了第三个原生窗口场景。测试从唤起面板的事件开始，单击历史记录，从 SQLite 读取内容并写入独立剪贴板。刻意延迟原输入框的焦点恢复后，读取控件内容核对粘贴结果。自动关闭开启和关闭两种情况均通过。
- 在这个测试环境中，后台线程曾持续读不到正确的活动窗口。将等待和确认焦点的步骤移回 GPUI 窗口线程后，同一场景通过。非交互窗口站不提供系统前台窗口，测试适配器用测试线程的活动窗口代替。正式版仍检查系统前台窗口、进程、线程和输入焦点。
- Win + V 的按键匹配、延迟松键、焦点稳定检查及 Ctrl + V 的按键序列由逻辑测试覆盖。未使用真实桌面全局输入，未对第三方软件发送按键。第三方应用的实际粘贴行为还取决于其输入控件和权限。

## 窗口显示与鼠标交互

- 在非交互窗口站复现了帧更新滞后的情况。旧实现的窗口打开 650 毫秒后，动画时间已到终点，实际绘制仍停在约 6% 的不透明度。此环境能复现丢帧的表现，无法据此确认用户桌面上的具体成因。
- 自 0.1.2 起使用 D3D11 的不透明 HWND 交换链和实色背景，单独过渡内容。检查浅色、深色在打开和关闭各阶段的背景像素，均保持完全不透明。常规帧到达时会取消备用绘制计时器，测试检查静止后不再持续刷新。
- `scripts/test-window.ps1` 在 `target/private-window-test` 内生成只用于测试的 GPUI Windows 适配器，将初始化限制在非交互的独立测试窗口站中。正式包仍使用 Cargo.lock 锁定的上游依赖。测试使用临时数据库，不注册全局热键或托盘，不向桌面发送系统输入。
- 分别测试直接启动并显示记录、隐藏启动后打开空库。对测试程序自身的 Win32 窗口检查了鼠标命中、两段拖动后的实际坐标、松手、取消捕获、搜索、清空、设置、右键菜单、编辑、图钉、分类和反复开关。两个场景都完成了三次隐藏和重开。

## 验证范围

- `cargo fmt --all -- --check` 和 `cargo clippy --locked --offline --all-targets --features render-tests -- -D warnings` 通过。
- `cargo test --locked --offline --features render-tests -- --test-threads=1 --include-ignored --nocapture` 共 48 项，全部通过，包含独立窗口站剪贴板读写、剪贴板更新通知、取消写入、敏感标记、Unicode、RTF、HTML、位图、多文件列表、归档、迁移、搜索、设置持久化、滚动和 GPUI 交互。
- 复制的 MP4 样例被归档并导出，在测试目录删除原文件后导入另一份库。预览可读取不同时刻的画面，回贴文件与测试原件逐字节一致。
- 在 GPUI TestWindow 中分别以 100%、125%、150%、200% 缩放滚动列表、搜索到单条结果、清空关键词。列表起点始终在顶边下方 53 个逻辑像素处，正好接在 1 像素边框和 52 像素搜索栏之后。单条结果时面板高 112 个逻辑像素，显示 8 条时高 476 个逻辑像素。
- 在离屏设置页单击“粘贴后自动关闭”和“单击记录”各选项，确认两项设置互不影响，退出后可从数据库读回。另检查单击粘贴后隐藏、固定窗口、仅复制、预览和收藏按钮不触发粘贴。预览图使用演示数据库。
- 在离屏列表和预览页右键，覆盖单条结果、编辑入口、输入法组合编辑、UTF-16 表情选区、跨行选择、长文软换行、空行、撤销重做、草稿隐藏和恢复、保存失败保留输入、保存并粘贴、富文本另存和多文件选择。
- 在隔离数据库中检查保存后的索引、类型、收藏、来源、复制时间与次数、冲突检测及备份迁移。验证外部打开前的 URL、原始分辨率 PNG、文本副本、丢失原件恢复、逐项选择和非文档文件限制。测试模式拦截最后一步系统启动，未调用真实浏览器、编辑器、资源管理器或 Windows 应用选择窗口。
- 非交互窗口站中的测试使用 Win32 剪贴板 API。Win + V 匹配和重复按键抑制通过逻辑测试。没有在用户桌面上实际发送 Win + V 或向外部应用发送粘贴按键。真实键盘拦截、应用间焦点切换、常驻托盘和多显示器混合 DPI 仍需要实机交互验收。
- 静态运行库版本通过 `--version`、PE x64 GUI 子系统、导入依赖、压缩包内容、CRC 和 SHA-256 校验。程序未签名。

## 数据库性能参考（0.1.3）

在独立临时库逐条写入 5,000 条中英文合成记录，发布配置下耗时 3.17 秒。每组查询运行 32 次，以下为本次运行的数据库读取耗时。结果包含行数据构造，不包含窗口显示、剪贴板写入和外部应用响应。

| 查询 | 匹配条数 | P50 | P95 |
| --- | ---: | ---: | ---: |
| 全部 | 5,000 | 6.54 ms | 10.33 ms |
| 测试 #case2189 | 1 | 9.14 ms | 12.05 ms |
| Word second | 2,500 | 8.50 ms | 9.94 ms |
| 无匹配 | 0 | 7.49 ms | 9.26 ms |

文本记录读取 P50 为 21 μs，P95 为 30 μs。可用 `cargo test --release --locked -- --ignored --nocapture` 重跑。

## 预览

[文本右键菜单](preview/context-text.png) · [链接菜单](preview/context-link.png) · [文件菜单](preview/context-file.png) · [编辑页](preview/editor.png) · [浅色长文](preview/editor-light.png) · [富文本另存](preview/editor-rich.png) · [编辑动图](preview/edit.webp)

[主界面](preview/history-1x.png) · [浅色](preview/light.png) · [空库](preview/empty.png) · [筛选](preview/filters.png) · [悬停操作](preview/actions.png) · [富文本](preview/rich.png) · [单条搜索结果](preview/search.png) · [设置](preview/settings.png) · [数据与迁移](preview/storage.png) · [过渡动效](preview/RLPaste.mp4)

视频是按固定时钟离屏重放的 GPUI 场景，包含 684 帧，11.4 秒，编码为 60 fps。第 6.3 秒开始展示右键修改、换行与保存。它展示的是动画设计，实际帧率还取决于设备和系统负载。若需要重新生成预览，在装有 FFmpeg 的开发环境运行以下命令，应用本身不依赖 FFmpeg。

```powershell
$env:RLPASTE_MOTION_FILE = "target/ui-check/RLPaste.mp4"
cargo test --locked --features render-tests motion_replay -- --nocapture
$env:RLPASTE_MOTION_LANGUAGE = "en"
$env:RLPASTE_MOTION_FILE = "target/ui-check/RLPaste-en.mp4"
cargo test --locked --features render-tests motion_replay -- --nocapture
Remove-Item Env:RLPASTE_MOTION_FILE, Env:RLPASTE_MOTION_LANGUAGE
```
