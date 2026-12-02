import { useEffect, useState } from "react";
import { api } from "../api";
import type { Repo } from "../types";
import { hueFor, initials } from "../utils";

const iconCache = new Map<string, Promise<string | null>>();

function loadIcon(repo: Repo): Promise<string | null> {
  const key = `${repo.path}:${repo.lastSeenAt}`;
  const cached = iconCache.get(key);
  if (cached) return cached;
  const request = api
    .repoIcon(repo.path)
    .catch(() => null)
    .then((value) => {
      if (!value) iconCache.delete(key);
      return value;
    });
  iconCache.set(key, request);
  return request;
}

interface RepoAvatarProps {
  repo: Repo;
  large?: boolean;
}

/** Repository icon when the project ships one, otherwise its initials tile. */
export function RepoAvatar({ repo, large = false }: RepoAvatarProps) {
  const [src, setSrc] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setSrc(null);
    void loadIcon(repo).then((value) => {
      if (alive) setSrc(value);
    });
    return () => {
      alive = false;
    };
  }, [repo.path, repo.lastSeenAt]);

  if (src) {
    return (
      <div className={`avatar avatar-icon${large ? " large" : ""}`}>
        <img
          src={src}
          alt=""
          draggable={false}
          onError={() => setSrc(null)}
        />
      </div>
    );
  }

  return (
    <div
      className={`avatar${large ? " large" : ""}`}
      style={{ ["--hue" as string]: `${hueFor(repo.name)}` }}
    >
      {initials(repo.name)}
    </div>
  );
}
