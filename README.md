# FileFound

轻量、快速的本地文件搜索工具 —— **Rust + egui/eframe**，面向 Linux，原生支持 **Wayland** 与 **X11**。

> **FileFound —— 文件，已找到。**

按下快捷键即刻唤起，输入即搜，回车打开，Esc 关闭。无系统托盘、随用随关。

---

## 特性

**搜索**

- 🔎 **快**：内存索引 + `memchr` SIMD 匹配、`rayon` 并行；约 6.5 万文件全量查询约 0.6–1 ms。
- 💾 **秒开**：索引持久化到本地缓存，冷启动约 10 ms；启动时按需后台对账。
- 🔁 **增量对账**：缓存记录目录 mtime，结构无变化则复用缓存、不重建；有变化才重建（缓存格式 v3，带 CRC32 校验）。
- 🧩 **查询语法**：普通子串、`ext:` 扩展名过滤、glob（`*`/`?`），空格分隔 AND、大小写不敏感。

**界面**

- ⌨️ **全键盘**：↑/↓/PgUp/PgDn/Home/End 选择，Enter 打开，Ctrl+Enter 打开所在目录，Ctrl+C 复制路径，Ctrl+D 收藏，Esc 关闭。
- 🎨 **清晰的列表**：系统文件图标（扩展名映射到图标主题 PNG；缺失时回退彩色类型徽标）、命中片段高亮、右侧显示 `大小 · 相对修改时间`。
- ✂️ **长路径可读**：文件名始终可见，目录过长从左侧省略（`…/src/ui/results.rs`），文件名过长中间省略保留扩展名；悬停显示完整路径。
- 🕘 **空查询视图**：展示「最近搜索 / 收藏 / 最近打开」，可点最近搜索重跑、收藏、直接打开；也可配置为显示全部文件。
- ⚙️ **设置窗口**：搜索目录、忽略规则、主题（深/浅）、缓存刷新间隔、立即重建、缓存大小/索引状态、快捷键说明。

**系统集成**

- 🪶 **轻量随用随关**：无系统标题栏；Wayland 下由用户动作新建窗口（自动聚焦），X11 下单实例置前。
- 🔗 **单实例**：私有目录 Unix socket + 握手；X11 置前已有窗口，Wayland 接管旧实例，保证只有一个窗口。
- 🧠 **会话续接**：首次启动空白；用快捷键把“已打开的窗口”置前时恢复上次关键词与高亮。
- 🩹 **不打扰**：不请求焦点、不置 urgency，避免任务栏图标闪烁。

---

## 环境要求

- Linux 桌面：X11 或 Wayland（GNOME / KDE / UOS-DDE 等）
- 构建：较新的 Rust stable（建议 1.85+）
- 构建/运行依赖：`libxkbcommon`、`libwayland`、常见 X11 库、OpenGL（`libgl1`/`libegl1`）

Debian/UOS 系可安装：
```bash
sudo apt install libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev libegl1-mesa-dev
```

---

## 安装

**方式一：一键安装（推荐）**
```bash
./install.sh                 # 编译并安装到 ~/.local/bin，含桌面入口 + 图标
./install.sh --bind-hotkey   # 额外尝试为 GNOME 绑定 Super+Space
```
然后在桌面“键盘快捷键”里设置命令为 `~/.local/bin/filefound`（推荐 `Super+Space`）。

**方式二：`.deb` 包（Debian/UOS）**
```bash
cargo build --release
python3 packaging/build-deb.py
sudo dpkg -i dist/filefound_0.1.0_amd64.deb   # 或 sudo apt install ./dist/filefound_0.1.0_amd64.deb
```

**方式三：仅编译**
```bash
cargo build --release        # 产物：target/release/filefound
```

---

## 使用

打开后直接输入关键词即可实时过滤。

| 操作 | 快捷键 |
|---|---|
| 选择上/下 | `↑` / `↓`（或 `PageUp/PageDown`、`Home/End`） |
| 打开文件 | `Enter` 或 双击 |
| 打开所在文件夹 | `Ctrl+Enter` 或 右键菜单 |
| 复制路径 | `Ctrl+C` 或 右键菜单 |
| 收藏 / 取消收藏 | `Ctrl+D` 或 右键菜单 |
| 关闭窗口 | `Esc` |
| 清除关键词 | 搜索框内 `×` |

### 搜索语法

空格分隔，AND 语义，大小写不敏感：

| 写法 | 含义 |
|---|---|
| `report` | 路径包含子串 |
| `report 2024` | 同时包含两个子串 |
| `ext:rs` / `ext:rs,md` / `ext:.rs` | 按扩展名过滤 |
| `*.rs` / `app*` / `?otes` | glob：`*` 任意串，`?` 单字符（匹配文件名） |
| `*/src/*` | glob 含 `/` 时匹配整个路径 |

示例：`ext:rs config` 查找 `.rs` 且路径含 `config` 的文件。

### 长路径显示

- 文件名**始终完整显示**；目录过长时从左侧省略：`…/src/ui/results.rs`。
- 文件名本身过长时中间省略并保留扩展名：`very_long_descript….pdf`。
- 鼠标悬停显示**完整路径**。

### 空查询视图

默认显示「最近搜索 / 收藏 / 最近打开」（都为空时显示欢迎语）：
- 点击「最近搜索」按钮重跑该搜索；右键可移除。
- 收藏/最近打开行可回车或双击打开，`Ctrl+D` 收藏，右键可移除。
- 可在设置「空搜索时」切换为“显示全部文件”。

### 会话恢复

首次启动搜索框为空；仅当用快捷键把“已有窗口”置前（接管）时，才恢复上次关键词与高亮。

---

## 运行模型

- **Wayland**：不常驻、不复用旧窗口。每次按快捷键由用户动作触发新窗口（合成器会聚焦）；旧窗口在下次调用时被接管退出，保证只有一个窗口。
- **X11**：单实例；再次启动请求将已有窗口置前（`wmctrl`/`xdotool`，均缺失时退化为 Focus 并记日志）。
- **索引**：优先读缓存秒开；缓存无效或超过刷新间隔时后台**对账**——目录结构未变则复用，变了才重建，完成后原子替换并落盘。

> Wayland 出于安全不允许应用随意抢占焦点，故采用“用户动作新建窗口 + 会话续接”实现“随叫随到”。

---

## 配置与数据

配置文件：`~/.config/filefound/config.toml`（首次运行自动生成）

| 字段 | 说明 |
|---|---|
| `theme` | `dark` / `light` |
| `search_dirs` | 搜索根目录列表 |
| `search_hidden` | 是否搜索隐藏文件 |
| `skip_symlinks` | 是否跳过符号链接 |
| `ignore_names` | 忽略的目录/文件名（精确匹配） |
| `reconcile_minutes` | 缓存超过该分钟数则启动时后台对账（`0` = 不自动） |
| `empty_view` | 空查询显示：`history`（最近/收藏）或 `all`（全部文件） |

数据位置：

| 内容 | 路径 |
|---|---|
| 索引缓存 | `~/.cache/filefound/index.bin` |
| 会话 | `~/.local/state/filefound/session.toml` |
| 收藏/最近打开/最近搜索 | `~/.local/state/filefound/history.toml` |
| 运行日志 | `~/.local/state/filefound/filefound.log`（>1 MiB 自动轮转为 `.1`） |
| 崩溃日志 | `~/.local/state/filefound/panic.log` |
| 单实例 socket | `$XDG_RUNTIME_DIR/filefound.sock`（回退 `~/.cache/filefound/`，0700） |

> 索引缓存为紧凑自描述二进制格式（magic/version/roots/dirs/blob/offsets + CRC32）。版本或配置变化、CRC 不符时自动重建。

---

## 性能

在约 **6.5 万文件**的机器上（`--bench-query`，全量扫描最坏情况）：

```
query "a"   -> 43293 命中   ~0.7 ms/次
query "rs"  ->  1462 命中   ~1.0 ms/次
```

实际速度受磁盘、索引规模与查询词影响；热路径为 SIMD 子串 + 并行扫描，命中 ≤5000 时才打分排序。

---

## 项目结构

```
src/
  main.rs              入口：日志/panic hook/单实例装配
  app.rs               SearchApp：状态、键盘、编排
  debounce.rs          通用去抖（过滤/会话/历史写盘）
  build.rs             后台构建 + 增量对账状态机
  bench.rs             --bench-query 基准
  config.rs            配置读写与路径
  session.rs           会话持久化
  history.rs           收藏 / 最近打开 / 最近搜索
  logging.rs           stderr + 文件日志（轮转）
  fonts.rs             中文字体探测与安装
  index/
    mod.rs             Index 结构与构建
    walk.rs            目录遍历与过滤策略（构建/对账共用）
    query.rs           匹配 / 打分 / ext / glob
    format.rs          紧凑二进制持久化（v3 + CRC32）
  platform/
    mod.rs             再导出
    open.rs            打开文件 / 定位 / URI
    instance.rs        单实例 socket 与接管握手
  ui/
    mod.rs             模块声明
    row.rs             结果行渲染（结果/历史共用）
    text.rs            高亮排版 / 路径缩写 / 大小与时间 / 配色
    theme.rs           视觉常量与明暗语义色
    icons.rs           矢量图标与类型徽标
    search_bar.rs      顶部搜索栏
    results.rs         结果列表
    history_view.rs    空查询视图（最近搜索/收藏/最近打开）
    status.rs          底部状态栏
    settings.rs        设置窗口
assets/                应用图标（svg/png）
packaging/             .desktop 模板、build-deb.py
install.sh             一键安装脚本
```

---

## 开发

```bash
cargo run --release                          # 运行
cargo test                                   # 单元测试（索引/过滤/持久化/实例/历史等）
cargo clippy --all-targets -- -D warnings    # 静态检查
cargo fmt --all -- --check                   # 格式检查
./target/release/filefound --bench-query     # 无头查询基准
```

- CI（`.github/workflows/ci.yml`）：`fmt` → `clippy -D warnings` → `test` → `release build` → 上传二进制产物。
- 发布配置：`opt-level=3`、fat LTO、`codegen-units=1`、`panic=abort`、`strip=true`（性能优先并适度瘦身）。

---

## 已知限制

- 仅索引**文件路径**，不含文件内容/大小等元数据（因此不做“按时间/大小过滤排序”）。
- 内置过滤为子串 / `ext:` / glob；**正则**需引入额外依赖，暂未内置。
- 仅支持 Linux（`platform` 层依赖 X11/Wayland 与 Unix socket）；需要可用的 OpenGL 环境。
- UI 文案为中文，暂无多语言。
- 系统图标采用常见主题（hicolor/Adwaita/Yaru/breeze/Papirus/deepin…）的 **PNG**；主题只有 SVG 或未覆盖的类型会回退为类型徽标。

---

## 许可

MIT，详见 [LICENSE](LICENSE)。
