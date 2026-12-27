#!/bin/bash
set -u

APP="/Applications/RepoLoom.app"
result=1
echo "本脚本只检查应用签名，不会修改文件或安全设置。"
if [[ ! -d "$APP" ]]; then
  echo "请先把 RepoLoom.app 拖入「应用程序」。"
elif /usr/bin/codesign --verify --deep --strict "$APP"; then
  echo "应用签名完整。临时签名无法证明发布者身份，请另行确认下载来源。"
  result=0
else
  echo "应用签名检查失败。请勿运行，建议从项目发布页重新核对下载文件。"
fi
read -r -p "按回车键关闭此窗口…" _
exit "$result"
