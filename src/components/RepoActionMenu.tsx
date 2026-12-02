import { useEffect, useRef, useState, type MouseEvent as ReactMouseEvent, type RefObject } from "react";
import type { Repo } from "../types";
import { copyText, isWindows } from "../utils";
import { Icon } from "./Icon";

export interface RepoMenuState {
  repo: Repo;
  left: number;
  top: number;
}

interface RepoActionMenuProps {
  menu: RepoMenuState | null;
  menuRef: RefObject<HTMLDivElement | null>;
  onClose: () => void;
  onFavorite: (repo: Repo) => void;
  onOpenMode: (id: number, mode: "finder" | "editor" | "terminal") => void;
  onRefresh: (id: number) => void;
  onRemove: (repo: Repo, scope: "index" | "git" | "directory") => void;
}

export function useRepoActionMenu() {
  const [menu, setMenu] = useState<RepoMenuState | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menu) return;
    const onPointerDown = (event: MouseEvent) => {
      if (!menuRef.current?.contains(event.target as Node)) setMenu(null);
    };
    const onScroll = () => setMenu(null);
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenu(null);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("scroll", onScroll, true);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("scroll", onScroll, true);
      document.removeEventListener("keydown", onKey);
    };
  }, [menu]);

  const toggleMenu = (event: ReactMouseEvent<HTMLButtonElement>, repo: Repo) => {
    event.stopPropagation();
    if (menu?.repo.id === repo.id) {
      setMenu(null);
      return;
    }
    const rect = event.currentTarget.getBoundingClientRect();
    const width = 196;
    const height = 320;
    const left = Math.max(8, Math.min(rect.right - width, window.innerWidth - width - 8));
    const top =
      rect.bottom + height > window.innerHeight - 8
        ? Math.max(8, rect.top - height - 6)
        : rect.bottom + 6;
    setMenu({ repo, left, top });
  };

  return { menu, menuRef, toggleMenu, closeMenu: () => setMenu(null) };
}

export function RepoActionMenu({
  menu,
  menuRef,
  onClose,
  onFavorite,
  onOpenMode,
  onRefresh,
  onRemove,
}: RepoActionMenuProps) {
  if (!menu) return null;

  return (
    <div
      ref={menuRef}
      className="row-menu"
      style={{ left: menu.left, top: menu.top }}
      onClick={(event) => event.stopPropagation()}
    >
      <button
        onClick={() => {
          onFavorite(menu.repo);
          onClose();
        }}
      >
        <Icon name="star" size={13} filled={menu.repo.favorite} />
        {menu.repo.favorite ? "取消收藏" : "收藏"}
      </button>
      <button
        onClick={() => {
          void copyText(menu.repo.path);
          onClose();
        }}
      >
        <Icon name="copy" size={13} />
        复制路径
      </button>
      <div className="menu-sep" />
      <button
        onClick={() => {
          onOpenMode(menu.repo.id, "finder");
          onClose();
        }}
      >
        <Icon name="folder" size={13} />
        {isWindows ? "在资源管理器中显示" : "在 Finder 中显示"}
      </button>
      <button
        onClick={() => {
          onOpenMode(menu.repo.id, "editor");
          onClose();
        }}
      >
        <Icon name="code" size={13} />
        用编辑器打开
      </button>
      <button
        onClick={() => {
          onOpenMode(menu.repo.id, "terminal");
          onClose();
        }}
      >
        <Icon name="terminal" size={13} />
        在终端打开
      </button>
      <div className="menu-sep" />
      <button
        onClick={() => {
          onRefresh(menu.repo.id);
          onClose();
        }}
      >
        <Icon name="refresh" size={13} />
        刷新该仓库
      </button>
      <div className="menu-sep" />
      <button
        onClick={() => {
          onRemove(menu.repo, "index");
          onClose();
        }}
      >
        <Icon name="trash" size={13} />
        移出索引
      </button>
      <button
        className="danger"
        onClick={() => {
          onRemove(menu.repo, "git");
          onClose();
        }}
      >
        <Icon name="trash" size={13} />
        删除 .git 并移出索引
      </button>
      <button
        className="danger"
        onClick={() => {
          onRemove(menu.repo, "directory");
          onClose();
        }}
      >
        <Icon name="trash" size={13} />
        删除整个目录
      </button>
    </div>
  );
}
