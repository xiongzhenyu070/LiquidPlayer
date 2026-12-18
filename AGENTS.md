# LiquidPlayer 多 AI 协作规范 (`AGENTS.md`)

本仓库由多个 AI 工具（Gemini / Muse / Antigravity / 其他 Agent）共同维护。所有进入本仓库的 AI 必须遵守以下规则，避免互相覆盖代码或破坏 `main`。

## 1. 分支与 Worktree 隔离铁律
- **严禁直接提交到 `main`**：`D:\projects\liquid glass` 主目录保持在 `main` 分支，只用于查看、最终合入与发版。
- **每个 AI 使用独立 Worktree 与分支**：统一挂载在 `D:\projects\_worktrees\liquid-glass\<agent>` 下，避免并行修改和并行 `cargo` 编译冲突。
  - 命名规范：
    - Worktree 目录：`D:\projects\_worktrees\liquid-glass\<agent>`（例如 `gemini`、`muse`、`antigravity`）
    - 分支名：`ai/<agent>/<task>`（长期工作分支可用 `ai/<agent>/work`）
  - 新增 Worktree 示例：
    ```powershell
    git -C "D:\projects\liquid glass" worktree add -b ai/<agent>/<task> "D:\projects\_worktrees\liquid-glass\<agent>" main
    ```
  - **共享 `libmpv-2.dll`（零额外磁盘占用）**：`vendor/mpv/libmpv-2.dll` 被 `.gitignore` 忽略，新建 worktree 后可执行目录联接直接复用主目录 DLL：
    ```powershell
    New-Item -ItemType Directory -Force -Path "D:\projects\_worktrees\liquid-glass\<agent>\vendor" | Out-Null
    cmd /c mklink /J "D:\projects\_worktrees\liquid-glass\<agent>\vendor\mpv" "D:\projects\liquid glass\vendor\mpv"
    ```

## 2. 仓库结构与构建底线
- Workspace 成员：`crates/liquid-glass`、`crates/mpv-bridge`、`apps/liquid-player`（Rust 2021，wgpu + glyphon + winit + libmpv）。
- **提交前必须验证**：
  - 至少通过 `cargo check --workspace` 与 `cargo test --workspace`。
  - 发版或大改视觉/渲染后，**清理冗余/废弃的旧代码**，保持仓库整洁。
- **不要提交大文件与构建产物**：`/target`、`/dist`、`vendor/mpv/*.dll`、`assets/demo_aurora.mp4`、`*.log` 均已忽略。

## 3. 交接记录（`HANDOFF.md`）
- 每次完成一个阶段性改动并提交前，在根目录 `HANDOFF.md` 顶部追加一条简短记录（日期、Agent 名称、分支、改动摘要、验证结果、遗留事项）。
- 下一个接手的 AI 先读 `HANDOFF.md` 和 `git log -n 5`，再开始干活。

## 4. 合入 `main`
- 由用户确认后统一将各 `ai/*` 分支合并（merge / squash）回 `main`；未获用户确认不要擅自 `push` 或改写 `main` 历史。
