# 立绘邮差 · PortraitPost

eratw 立绘导入工具：给普通玩家用的小工具，把立绘图片填充进蛇版 eratw（PC / 安卓）。

## 功能

- 自动识别游戏目录与角色列表，支持 4.981（CSV）与 4.980 画蛇添足版（XML）资源表。
- 拖拽或选择图片加入待装清单，在格子清单里勾选，或把图片卡片拖到格子上填充。
- 按差分筛选（差分0 / 差分1…），可为角色新建自己的差分（完整模板 / 基础模板）。
- 差分按钮右键：设置备注（4.981，游戏内悬停差分时显示）、复制差分、整套删除。
- 单格删除与批量删除；已填充过的格子可清除回游戏原图。
- 所有写入前自动备份，支持「撤销上次导入」。
- 手机版可导出素材包 zip，在游戏「设置 → 素材导入」中导入。
- 内置「关于」页：开发者 GitHub 主页与项目地址。

## 构建

需要 Rust 工具链、Node.js 与 Tauri 2 环境。

```bash
cd src-tauri
cargo build --release --bins
```

前端在 `dist/`（纯 HTML / CSS / JS，无需打包），Rust 引擎与 Tauri 宿主在 `src-tauri/src/`，命令行版入口为 `src-tauri/src/bin/portrait-cli.rs`。

## 作者

- GitHub：[@Poboking](https://github.com/Poboking)
- 项目地址：<https://github.com/Poboking/eratw-portrait-post>
