#!/usr/bin/env bash
# FileFound 安装脚本：编译并安装到用户目录，注册桌面入口与图标，可选绑定快捷键
set -euo pipefail

APP="filefound"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_DIR="${HOME}/.local/share/icons/hicolor/scalable/apps"
PNG_DIR="${HOME}/.local/share/icons/hicolor/128x128/apps"

BIND_HOTKEY=0
for arg in "$@"; do
    case "$arg" in
        --bind-hotkey) BIND_HOTKEY=1 ;;
        -h|--help)
            echo "用法: ./install.sh [--bind-hotkey]"
            echo "  --bind-hotkey  尝试为 GNOME 绑定 Super+Space 启动 FileFound"
            exit 0
            ;;
    esac
done

echo "==> 编译 release"
cargo build --release --manifest-path "${ROOT}/Cargo.toml"

mkdir -p "${BIN_DIR}" "${APP_DIR}" "${ICON_DIR}" "${PNG_DIR}"

echo "==> 安装可执行文件 -> ${BIN_DIR}/${APP}"
install -Dm755 "${ROOT}/target/release/${APP}" "${BIN_DIR}/${APP}"

echo "==> 安装图标 -> ${ICON_DIR}/${APP}.svg + ${PNG_DIR}/${APP}.png"
install -Dm644 "${ROOT}/assets/${APP}.svg" "${ICON_DIR}/${APP}.svg"
install -Dm644 "${ROOT}/assets/${APP}.png" "${PNG_DIR}/${APP}.png"

echo "==> 生成桌面入口 -> ${APP_DIR}/${APP}.desktop"
# 用 index/substr 做纯字面替换：& \ | @ 等字符都不会被特殊解释
awk -v exe="${BIN_DIR}/${APP}" '{
    i = index($0, "@EXEC@");
    if (i > 0) print substr($0, 1, i - 1) exe substr($0, i + 6);
    else print;
}' "${ROOT}/packaging/${APP}.desktop.in" > "${APP_DIR}/${APP}.desktop"
chmod 644 "${APP_DIR}/${APP}.desktop"

# 刷新桌面数据库 / 图标缓存（存在则执行）
command -v update-desktop-database >/dev/null 2>&1 && \
    update-desktop-database "${APP_DIR}" >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && \
    gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" >/dev/null 2>&1 || true

bind_gnome_hotkey() {
    local schema="org.gnome.settings-daemon.plugins.media-keys"
    local kb_path="/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/filefound/"
    local kb="${schema}.custom-keybinding:${kb_path}"

    local current
    current="$(gsettings get "${schema}" custom-keybindings 2>/dev/null || echo "@as []")"
    if ! printf '%s' "${current}" | grep -q "${kb_path}"; then
        if [ "${current}" = "@as []" ] || [ "${current}" = "[]" ]; then
            gsettings set "${schema}" custom-keybindings "['${kb_path}']"
        else
            local new
            new="$(printf '%s' "${current}" | sed "s|]\$|, '${kb_path}']|")"
            gsettings set "${schema}" custom-keybindings "${new}"
        fi
    fi
    gsettings set "${kb}" name 'FileFound' 2>/dev/null || true
    gsettings set "${kb}" command "${BIN_DIR}/${APP}" 2>/dev/null || true
    gsettings set "${kb}" binding '<Super>space' 2>/dev/null || true
    echo "已尝试为 GNOME 绑定 Super+Space -> ${BIN_DIR}/${APP}"
}

if [ "${BIND_HOTKEY}" = "1" ]; then
    if command -v gsettings >/dev/null 2>&1 && \
       printf '%s' "${XDG_CURRENT_DESKTOP:-}" | grep -qi gnome; then
        bind_gnome_hotkey || echo "（自动绑定失败，请参考下方手动说明）"
    else
        echo "（非 GNOME 或缺少 gsettings，跳过自动绑定，请参考下方手动说明）"
    fi
fi

echo ""
echo "✅ 安装完成："
echo "   可执行： ${BIN_DIR}/${APP}"
echo "   入口：   ${APP_DIR}/${APP}.desktop"
echo ""
echo "提示："
echo "  - 若 ${BIN_DIR} 不在 PATH 中，请把下面一行加入 ~/.bashrc / ~/.zshrc："
echo "      export PATH=\"\$HOME/.local/bin:\$PATH\""
echo "  - 绑定快捷键（任意桌面环境）：设置一个自定义快捷键，命令填"
echo "      ${BIN_DIR}/${APP}"
echo "    推荐按键 Super+Space（GNOME 可用 ./install.sh --bind-hotkey 自动绑定）"
