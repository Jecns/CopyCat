# CopyCat

轻量原生 Windows 桌面键鼠同步伙伴 —— 桌面上有一只猫坐在小键盘前，你敲键盘它跟着敲（键名冒泡），移动鼠标它会看向你、伸爪握住鼠标，切换窗口时两只猫顶额头"换班"。现在还可以从右键菜单或托盘菜单触发喝水、进食、打滚、撒娇、打瞌睡、伸懒腰和玩毛线球等互动动作。

项目使用 Tauri 2 + Rust 后端和 Canvas 矢量猫动画前端。新增动作直接驱动原有猫咪姿态，角色绘制路径、花纹和配色保持原样；道具与氛围效果采用 Canvas 矢量绘制，不引入风格不一致的替代猫图。

## 运行方式

本仓库压缩包提供源码，不包含预编译的 `dist/CopyCat.exe`。可在 Windows 10/11 上按下方步骤本地构建，也可以推送到 GitHub 后，在 **Actions → Windows Build** 下载 `CopyCat-Windows-x64` 构建产物。运行时需要 Edge WebView2 运行时（Windows 10/11 通常已具备）。

## 目录结构

```
CopyCat/
├── Cargo.toml / Cargo.lock   # Rust 工程（tauri 2.12.7）
├── build.rs / build.bat      # Tauri 构建脚本与本地开发辅助
├── tauri.conf.json           # 应用配置（窗口、CSP、权限）
├── capabilities/default.json # IPC 权限清单
├── icons/                    # ICO 与 Tauri 所需 PNG 图标
├── .github/workflows/        # Windows 自动构建工作流
├── src/
│   ├── main.rs               # 23 个 Tauri 命令 + 托盘/右键菜单 + 窗口管理
│   ├── input.rs              # 全局键鼠 LL 钩子 + 60fps pet-input 事件推送
│   └── settings.rs           # 22 字段 Settings 结构与持久化
├── frontend/                 # 矢量猫前端（Canvas 逐帧绘制，无图片资源）
│   ├── index.html / settings.html
│   ├── cat-actions.js        # 新增猫咪动作控制器
│   └── assets/ (原有 JS / CSS / WAV)
└── tests/cat-actions-smoke.cjs  # 猫咪动作运行时冒烟测试
```

## 从源码构建

前置条件（一次性）：
1. Rust（MSVC 工具链）：`rustup-init.exe`（`RUSTUP_HOME`/`CARGO_HOME` 可自定）
2. Visual Studio Build Tools — "Desktop development with C++"（Windows SDK 会装到 C 盘，其余可指定 D 盘）
3. 安装 Tauri CLI 并构建 NSIS 安装包：

```bat
cargo install tauri-cli --version "^2" --locked
cargo tauri build --features custom-protocol --bundles nsis
```

产物：`target/release/bundle/nsis/` 下的 NSIS 安装包。**注意**：必须启用 `custom-protocol` 特性（否则 WebView 会去连开发服务器而非内嵌前端）。项目原有 `build.bat` 仍用于开发环境的裸 Cargo 构建；完整安装包建议使用上面的 Tauri CLI 命令。

## 功能清单

- 全局键鼠同步（低级钩子，无需焦点，任何窗口打字都同步，60fps 推送）
- 键名冒泡、键帽闪烁、鼠标跟随 + 伸爪握鼠标、CapsLock 提示
- 换班对峙动画（菜单/设置里换猫时，两只猫顶额头 10.6 秒交接）
- 3 款猫：黑猫 / 暹罗猫 / 黄粽子
- 右键猫或托盘：显示/隐藏、换班、猫咪互动、设置、暂停、隐私模式、完全穿透、重置位置
- 猫咪互动：喝水、吃东西、打滚、撒娇、打瞌睡、伸懒腰、玩毛线球；动作结束后自动回到日常状态
- 新动作直接驱动原有 Canvas 猫咪模型，并使用轻量矢量道具/动效；不替换猫咪角色、不改变原有花纹和配色
- 设置窗口（侧边栏布局）：通用 / 键鼠同步 / 隐私与权限 / 关于
- 设置持久化 `%APPDATA%\CopyCat\settings.json`（自动兼容迁移旧数据目录）
- 键鼠音效（青轴/红轴/静电容等 5 种合成音 + 鼠标微动）、猫叫换班音
- 开机自启（设置内开关）
- 工作/视频模式：前台全屏应用命中列表时自动隐藏桌宠

## GitHub Actions 构建

推送代码或创建 Pull Request 后，`.github/workflows/windows-build.yml` 会在 Windows Runner 上构建 NSIS 安装包，并上传 `CopyCat-Windows-x64` 构建产物。也可以在 GitHub Actions 页面手动运行 `Windows Build` 工作流。

## 已知限制

- 自动更新为占位实现（请从仓库 Releases 手动下载）
- 鼠标穿透为整窗开关（猫爪区域精确穿透已预留 `set_hit_regions` 接口）
- 诊断日志：设置环境变量 `COPYCAT_DEBUG=1` 后写 `D:\Cathe\ipc.log`（默认关闭）

## 许可

仅供个人学习使用；后端代码采用 MIT 许可。
