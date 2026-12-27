import type { ReactElement } from "react";

interface IconProps {
  name: IconName;
  size?: number;
  filled?: boolean;
}

export type IconName =
  | "search"
  | "github"
  | "bell"
  | "inbox"
  | "lock"
  | "download"
  | "bill"
  | "zip"
  | "scan"
  | "plus"
  | "close"
  | "star"
  | "folder"
  | "external"
  | "terminal"
  | "code"
  | "copy"
  | "check"
  | "branch"
  | "refresh"
  | "trash"
  | "chevron"
  | "sun"
  | "moon"
  | "monitor"
  | "more"
  | "list"
  | "grid"
  | "settings"
  | "backup"
  | "server";

const PATHS: Record<IconName, ReactElement> = {
  bell: <path d="M6 9a6 6 0 0 1 12 0v4l2 4H4l2-4zM10 20a2.5 2.5 0 0 0 4 0" />,
  inbox: <path d="M3 13l3-9h12l3 9v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1zM3 13h5l1.5 3h5l1.5-3h5" />,
  github: (
    <path d="M9 21.5v-3.7c0-1 .3-1.6.8-2-3.1-.3-6.3-1.5-6.3-6.6 0-1.5.5-2.7 1.4-3.7-.2-.5-.6-1.9.2-3.5 0 0 1.2-.3 4 1.4A14 14 0 0 1 12 3a14 14 0 0 1 2.9.4c2.8-1.7 4-1.4 4-1.4.8 1.6.4 3 .2 3.5.9 1 1.4 2.2 1.4 3.7 0 5.1-3.2 6.3-6.3 6.6.5.4.8 1 .8 2v3.7M9 19c-3 1-4-.6-4.8-1.9-.5-.8-1.2-1.2-2-1.3" />
  ),
  lock: (
    <>
      <rect x="5" y="10" width="14" height="11" rx="2" />
      <path d="M8 10V7a4 4 0 0 1 8 0v3m-4 5v2" />
    </>
  ),
  download: <path d="M12 3v12m-5-5 5 5 5-5M4 16v3a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-3" />,
  bill: (
    <>
      <path d="M5 3h14v18l-3-2-4 2-4-2-3 2z" />
      <path d="M9 8h6m-6 4h6m-6 4h3" />
    </>
  ),
  zip: (
    <>
      <path d="M5 3h10l4 4v14H5zM10 3v2h2v2h-2v2h2v2h-2" />
      <rect x="9" y="13" width="4" height="4" rx="1" />
    </>
  ),
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="M16.5 16.5 21 21" />
    </>
  ),
  scan: (
    <>
      <path d="M20.5 11.5A8.5 8.5 0 0 0 6.2 6.6" />
      <path d="M3.5 12.5A8.5 8.5 0 0 0 17.8 17.4" />
      <path d="M20.5 4.5v6h-6" />
      <path d="M3.5 19.5v-6h6" />
    </>
  ),
  plus: (
    <>
      <path d="M12 5v14" />
      <path d="M5 12h14" />
    </>
  ),
  close: (
    <>
      <path d="M6 6l12 12" />
      <path d="M18 6 6 18" />
    </>
  ),
  star: (
    <path d="m12 3.6 2.6 5.3 5.9.9-4.3 4.2 1 5.8-5.2-2.8-5.2 2.8 1-5.8L3.5 9.8l5.9-.9z" />
  ),
  folder: (
    <path d="M3.5 7.5a2 2 0 0 1 2-2h3.6l2 2H18.5a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" />
  ),
  external: (
    <>
      <path d="M14 4h6v6" />
      <path d="M20 4 11 13" />
      <path d="M18 14.5v4a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10" />
    </>
  ),
  terminal: (
    <>
      <rect x="3" y="5" width="18" height="14" rx="2" />
      <path d="m7 10 3 2.2-3 2.2" />
      <path d="M13.5 14.4H17" />
    </>
  ),
  code: (
    <>
      <path d="M9 8 4.5 12 9 16" />
      <path d="M15 8l4.5 4L15 16" />
    </>
  ),
  copy: (
    <>
      <rect x="9" y="9" width="11" height="11" rx="2" />
      <path d="M5 14.5V6.5A1.5 1.5 0 0 1 6.5 5h8" />
    </>
  ),
  check: <path d="m5 12.5 4.5 4.5L19 7" />,
  branch: (
    <>
      <circle cx="6.5" cy="6" r="2.5" />
      <circle cx="6.5" cy="18" r="2.5" />
      <circle cx="17.5" cy="9.5" r="2.5" />
      <path d="M6.5 8.5v7" />
      <path d="M17.5 12c0 3-2 4.5-6 4.8" />
    </>
  ),
  refresh: (
    <>
      <path d="M20 6.5v5h-5" />
      <path d="M4 17.5v-5h5" />
      <path d="M19.4 11.5a7.6 7.6 0 0 0-13-4.2L4 9.5" />
      <path d="M4.6 12.5a7.6 7.6 0 0 0 13 4.2L20 14.5" />
    </>
  ),
  trash: (
    <>
      <path d="M4 7h16" />
      <path d="M9.5 7V5h5v2" />
      <path d="M6 7l.8 12a1.5 1.5 0 0 0 1.5 1.4h7.4a1.5 1.5 0 0 0 1.5-1.4L18 7" />
    </>
  ),
  chevron: <path d="m6 9 6 6 6-6" />,
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M18.7 5.3l-1.4 1.4M6.7 17.3l-1.4 1.4" />
    </>
  ),
  moon: <path d="M20 14.4A8.2 8.2 0 0 1 9.6 4a8.3 8.3 0 1 0 10.4 10.4z" />,
  monitor: (
    <>
      <rect x="3" y="4.5" width="18" height="12" rx="2" />
      <path d="M9 20.5h6M12 16.5v4" />
    </>
  ),
  more: (
    <>
      <circle cx="5.5" cy="12" r="1.1" fill="currentColor" stroke="none" />
      <circle cx="12" cy="12" r="1.1" fill="currentColor" stroke="none" />
      <circle cx="18.5" cy="12" r="1.1" fill="currentColor" stroke="none" />
    </>
  ),
  list: (
    <>
      <path d="M9 6h11M9 12h11M9 18h11" />
      <circle cx="4.5" cy="6" r="1.1" fill="currentColor" stroke="none" />
      <circle cx="4.5" cy="12" r="1.1" fill="currentColor" stroke="none" />
      <circle cx="4.5" cy="18" r="1.1" fill="currentColor" stroke="none" />
    </>
  ),
  grid: (
    <>
      <rect x="4" y="4" width="6.5" height="6.5" rx="1" />
      <rect x="13.5" y="4" width="6.5" height="6.5" rx="1" />
      <rect x="4" y="13.5" width="6.5" height="6.5" rx="1" />
      <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1" />
    </>
  ),
  settings: (
    <>
      <path d="M4 7h7M15.5 7h4.5" />
      <circle cx="13" cy="7" r="2.2" />
      <path d="M4 17h4.5M12.5 17h7.5" />
      <circle cx="10" cy="17" r="2.2" />
    </>
  ),
  backup: (
    <>
      <path d="M4 8.5 7 4h10l3 4.5" />
      <path d="M4 8.5h16v10.5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1Z" />
      <path d="M12 17V11" />
      <path d="m9.5 13.5 2.5-2.5 2.5 2.5" />
    </>
  ),
  server: (
    <>
      <rect x="4" y="5" width="16" height="5.5" rx="1.2" />
      <rect x="4" y="13.5" width="16" height="5.5" rx="1.2" />
      <circle cx="8" cy="7.7" r="0.9" fill="currentColor" stroke="none" />
      <circle cx="8" cy="16.2" r="0.9" fill="currentColor" stroke="none" />
    </>
  ),
};

export function Icon({ name, size = 16, filled = false }: IconProps) {
  return (
    <svg
      className={filled ? "icon filled" : "icon"}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={filled ? "currentColor" : "none"}
      stroke="currentColor"
      strokeWidth={1.7}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {PATHS[name]}
    </svg>
  );
}
