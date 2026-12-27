import { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { createIconLoader } from "../repoIcons";
import type { Repo } from "../types";
import { hueFor, initials } from "../utils";

const loadIcon = createIconLoader(api.repoIcon);

interface RepoAvatarProps {
  repo: Repo;
  large?: boolean;
}

/** Repository icon when the project ships one, otherwise its initials tile. */
export function RepoAvatar({ repo, large = false }: RepoAvatarProps) {
  const element = useRef<HTMLDivElement>(null);
  const [src, setSrc] = useState<string | null>(null);
  const { path, lastSeenAt, status } = repo;

  useEffect(() => {
    const node = element.current;
    if (!node || status === "missing") {
      setSrc(null);
      return;
    }

    let alive = true;
    const load = () => {
      void loadIcon(path, lastSeenAt).then((value) => {
        if (alive) setSrc(value);
      });
    };
    const observer = new IntersectionObserver(
      (entries) => {
        if (alive && entries.some((entry) => entry.isIntersecting)) {
          observer.disconnect();
          load();
        }
      },
      { root: node.closest(".table-body, .cards"), rootMargin: "160px 0px" },
    );
    observer.observe(node);
    return () => {
      alive = false;
      observer.disconnect();
    };
  }, [path, lastSeenAt, status]);

  return (
    <div
      ref={element}
      className={`avatar${src ? " avatar-icon" : ""}${large ? " large" : ""}`}
      style={{ ["--hue" as string]: `${hueFor(repo.name)}` }}
    >
      {src ? (
        <img src={src} alt="" draggable={false} onError={() => setSrc(null)} />
      ) : (
        initials(repo.name)
      )}
    </div>
  );
}
