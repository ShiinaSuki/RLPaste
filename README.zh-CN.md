<div align="center">
  <p><a href="README.md">English</a> &nbsp; · &nbsp; <strong>简体中文</strong></p>
  <img src="assets/mark.svg" width="64" height="64" alt="">
  <h1>RLPaste</h1>
  <p><strong>先把需要的都复制好，粘贴时再挑。</strong></p>
  <p>用 <kbd>Win</kbd> + <kbd>V</kbd> 找回文字、链接、截图和文件，直接贴回原来的输入框。</p>
  <p><sub>Windows 10 / 11 x64 &nbsp; · &nbsp; 简体中文 / English &nbsp; · &nbsp; Rust &nbsp; · &nbsp; GPUI &nbsp; · &nbsp; SQLite</sub></p>
  <p>
    <a href="https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.4/RLPaste-0.1.4-Windows-x64.zip"><strong>下载普通版</strong></a>
    &nbsp; · &nbsp;
    <a href="https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.4/RLPaste-0.1.4-Portable-x64.zip"><strong>下载便携版</strong></a>
    &nbsp; · &nbsp;
    <a href="https://github.com/ChunchunOwO/RLPaste/releases/tag/v0.1.4">v0.1.4 更新说明</a>
  </p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/preview/history.png">
    <img src="docs/preview/light.png" width="466" alt="RLPaste 历史列表，包含一条消息、链接、截图、Word 富文本、视频和文件">
  </picture>
  <p>
    <a href="docs/preview/RLPaste.mp4">看 11 秒演示</a>
    &nbsp; · &nbsp;
    <a href="docs/guide.md">使用手册</a>
    &nbsp; · &nbsp;
    <a href="docs/verification.md">测试记录</a>
  </p>
</div>

**切换语言** · 按 <kbd>Ctrl</kbd> + <kbd>,</kbd> 打开[设置](docs/preview/settings.png)，第一行可选「跟随系统」「English」「简体中文」。默认跟随 Windows 显示语言，中文系统显示简体中文，其他系统显示英文。切换立即生效，选择会保存在当前数据目录中。

## 连续复制三样，先粘第一样

先复制一段话，再复制一个链接，最后截一张图。要把第一段话贴进聊天框，按 <kbd>Win</kbd> + <kbd>V</kbd> 打开面板，松开按键，再按 <kbd>Alt</kbd> + <kbd>3</kbd>。数字对应当前列表里的位置。

隔了几天才想起来？

1. 打开面板，直接输入记得的几个字。
2. **单击一条记录**，面板会自动收起，内容粘贴回原输入框。也可以用方向键选中，再按 <kbd>Enter</kbd>。
3. 需要连续粘贴时，点亮右上角的图钉。按 <kbd>Ctrl</kbd> + <kbd>,</kbd> 可以分别设置单击动作和粘贴后是否关闭。

搜索可以混用内容、来源应用、文件名和路径。比如输入 `chrome rust`，就能找出从 Chrome 复制过的 Rust 链接。只匹配到一条记录时，面板就收起到一行。

<p align="center">
  <img src="docs/preview/search.png" width="466" alt="搜索 rust 后，窗口收起到只显示一条匹配的链接">
</p>

## 粘贴前，顺手改一下时间

把“下午三点”改成“下午四点半”，再补一句“请带上相机和电池”。右键选**编辑内容**，改完按 <kbd>Ctrl</kbd> + <kbd>Enter</kbd> 保存并粘贴。想保留原话，可以另存为新记录。编辑富文本时会自动另存纯文本，原来的排版还在。

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/preview/editor.png">
    <img src="docs/preview/edit.webp" width="466" alt="在内置编辑器里把三点改成四点半，再补上一行文字">
  </picture>
  <br>
  <sub><a href="docs/preview/context-text.png">右键菜单</a> &nbsp; · &nbsp; <a href="docs/preview/editor.png">静态截图</a></sub>
</p>

## 不同内容，按需取用

| 复制的内容 | 可以怎么用 |
| --- | --- |
| 文本、链接 | 直接搜索、收藏、编辑，或用默认浏览器打开网址。相同内容和格式再次复制时合并计数。 |
| Word、网页片段 | 保留 HTML、RTF 和可用的纯文本。按 <kbd>Shift</kbd> + <kbd>Enter</kbd> 去掉格式再贴。 |
| 截图、图片文件 | 按空格看大图。截图按图像粘贴，从资源管理器复制的图片按文件粘贴。 |
| 视频文件 | 查看封面和时长，静音预览，拖动进度条找画面。预览依赖系统解码器。 |
| 一组文件 | 整组粘贴，或从右键菜单挑一个打开、定位到文件夹。按 <kbd>Shift</kbd> + <kbd>Enter</kbd> 粘贴路径。 |

<details>
<summary>查看更多界面 · 富文本预览、文件操作、设置与迁移</summary>

<p align="center">
  <img src="docs/preview/rich.png" width="46%" alt="带标题和项目列表的富文本预览">
  <img src="docs/preview/context-file.png" width="46%" alt="多文件记录的打开方式和路径操作">
  <br>
  <img src="docs/preview/settings.png" width="46%" alt="语言、外观、单击行为和快捷键设置">
  <img src="docs/preview/storage.png" width="46%" alt="历史上限、附件归档和备份迁移">
</p>

</details>

## 选一个版本，解压运行

两个版本都只需解压后运行 `RLPaste.exe`，无需安装 Rust 或 SQLite。**从托盘退出旧版**后再切换。首次运行从新复制的内容开始记录，不导入 Windows 现有历史。

| 版本 | 适合 | 数据位置 |
| --- | --- | --- |
| [普通版][standard] | 日常使用，程序可以移到其他目录 | `%LOCALAPPDATA%\RLPaste` |
| [便携版][portable] | 把程序和数据放在一起，整个文件夹带走 | 程序旁的 `Data`，请保留 `portable.flag` |

- **只想先看看** · 在解压目录运行 `.\RLPaste.exe --demo`，使用临时样例库，不监听系统剪贴板，也不接管快捷键。
- **快捷键冲突** · 备用键是 <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>V</kbd>。在设置中可关闭 Win + V 接管，退出程序后也会释放。登录自启动默认关闭。
- **校验文件** · 发布包未签名。可用 PowerShell 的 `Get-FileHash` 对照 [SHA-256 校验值][checksums]。

## 数据留在哪里

历史、收藏和已归档附件都在本地 SQLite 数据库 `history.sqlite3` 里。默认保留最近 **1,000 条未收藏记录**，未收藏内容另有约 **2 GiB** 的容量预算。收藏不参与自动清理。

**换电脑**时，在「设置 → 数据与迁移」导出一个 `.rlpaste` 文件，在新电脑上选「合并备份」。已有记录会去重，收藏和缺失的附件会合并，保留新电脑的设置。

单条记录默认最多归档 **128 MiB** 本地文件。标有“仅路径”的文件仍需原件，迁移时请一并带走。网页视频链接只保存网址。

> [!IMPORTANT]
> 历史和备份都是**本地明文**。复制密码、密钥等敏感内容前，可从托盘暂停记录。右键记录可以忽略该来源应用。RLPaste 不会更改 Windows 自带的历史或云同步设置。

## 源码与构建

Windows x64 开发环境需要 rustup、Visual Studio 2022 C++ Build Tools 和 Windows SDK。仓库通过 `rust-toolchain.toml` 固定 Rust 工具链。

```powershell
git clone https://github.com/ChunchunOwO/RLPaste.git
cd RLPaste
cargo build --locked --release
.\target\release\rlpaste.exe --demo
```

- [虚拟列表](src/ui/list.rs) · GPUI + D3D11 渲染，列表按可见范围生成，静止时无需持续刷新。
- [焦点恢复](src/native/paste.rs) · 粘贴前复核原窗口、输入焦点和剪贴板。用户切换应用时取消自动粘贴，避免贴错位置。
- [存储与迁移](src/store/transfer.rs) · SQLite WAL、一致性快照和事务合并。大附件的读取和写入在后台完成。

[完整快捷键与命令行](docs/guide.md) · [测试方法与验证范围](docs/verification.md) · [Windows 打包脚本](scripts/package.ps1) · [报告问题](https://github.com/ChunchunOwO/RLPaste/issues/new)

反馈粘贴问题时，请附上版本号、目标应用、内容类型和提示原文。用示例文字复现即可，请勿上传真实剪贴板记录或数据库。

[standard]: https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.4/RLPaste-0.1.4-Windows-x64.zip
[portable]: https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.4/RLPaste-0.1.4-Portable-x64.zip
[checksums]: https://github.com/ChunchunOwO/RLPaste/releases/download/v0.1.4/SHA256SUMS.txt
