# BranchWise
Every branch, in sight.

BranchWise（枝晓）是本地只读工作台，按项目和 Git 工作树查看 Codex 会话动态及未提交变更。

## 安装

在 [GitHub Releases](https://github.com/GitHub-Stephen/BranchWise/releases) 选择对应平台的安装包。

| 平台 | 安装包 | 运行环境 |
| --- | --- | --- |
| macOS Apple Silicon | .dmg | Git、系统 WebView |
| Windows 10/11 x64 | \*-setup.exe | Git for Windows（加入 PATH）、WebView2 Runtime |

使用本机 Codex 数据。默认目录为 macOS 的 `~/.codex` 或 Windows 的 `%USERPROFILE%\.codex`，可通过 `CODEX_HOME` 指定绝对路径。打开会话依赖系统注册的 `codex://` 协议。Windows 首版按原生 Git 和本地盘路径读取。Windows 包未签名，macOS 使用本地签名，未经 Apple 公证。

从 v0.1.1 起，枝晓会在启动时及每隔 24 小时查询 GitHub 最新正式版。发现新版后点击“前往下载”打开官方发布页，或选择“稍后”。版本检查只请求公开发布信息，项目和会话数据保留在本机。

## 本地运行

准备 Git、Rust、Node.js 24 和 pnpm 10。macOS 安装 Apple Command Line Tools。Windows 安装 Visual Studio C++ 桌面开发工具和 Windows SDK，使用 Rust MSVC x64 工具链。在仓库根目录执行

```sh
pnpm install --frozen-lockfile
pnpm tauri dev
```

桌面窗口自动读取项目清单、会话索引和日志。点击项目选择器右侧的文件夹加号，可为本次运行补充本地目录。最近工作显示过去 24 小时有活动或仍有开放轮次的会话，空闲工作树可在「全部工作树」查看。

运行 `pnpm tauri build` 在 macOS 生成 `.app`，在 Windows 生成 NSIS 安装包。产物位于 `src-tauri/target/release/bundle/`。

运行 `cargo test --locked --manifest-path src-tauri/Cargo.toml` 验证临时仓库和会话事件。已安装 Codex 的机器可追加 `-- --include-ignored` 进行本地只读采集验证。

## GitHub Actions 发版

同步更新 `package.json`、`src-tauri/tauri.conf.json` 和 `src-tauri/Cargo.toml` 中的版本，运行 `cargo check --manifest-path src-tauri/Cargo.toml` 并一并提交 Cargo.lock。以 0.1.0 为例，在目标提交上执行

```sh
git tag v0.1.0
git push origin v0.1.0
```

[发版工作流](.github/workflows/release.yml) 在两台原生 runner 上分别运行测试和打包。标签必须与三个版本号一致。两边均成功后，工作流用仓库内置的 GITHUB_TOKEN 上传两个安装包并公开 Release。失败后可在 Actions 重跑，已公开版本跳过上传。工作流进入默认分支后，可在 Actions 手动运行试构建，产物保留 7 天。
