#!/bin/bash
set -u

APP="/Applications/RepoLoom.app"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
DMG_APP="$SCRIPT_DIR/RepoLoom.app"

pause() {
  read -r -p "按回车键关闭此窗口…" _
}

if [[ ! -d "$APP" ]]; then
  echo "未在「应用程序」中找到 RepoLoom.app。"
  echo "请先把 RepoLoom.app 拖入「应用程序」，再双击本脚本。"
  if [[ -d "$DMG_APP" ]]; then
    echo "当前脚本旁边的 RepoLoom.app 位于只读磁盘映像中，无法直接清除隔离标记。"
  fi
  pause
  exit 1
fi

echo "正在清除隔离标记：$APP"
if xattr -dr com.apple.quarantine "$APP"; then
  echo "完成。现在可以正常打开 RepoLoom。"
else
  echo "自动清除失败。请打开「终端」，手动执行："
  echo "xattr -dr com.apple.quarantine \"$APP\""
fi

pause
