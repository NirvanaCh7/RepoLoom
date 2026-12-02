interface BrandMarkProps {
  size?: number;
  className?: string;
}

export function BrandMark({ size = 34, className }: BrandMarkProps) {
  return (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 64 64"
      role="img"
      aria-label="RepoLoom"
    >
      <rect className="brand-mark-canvas" width="64" height="64" rx="14.5" />
      <g className="brand-mark-warp" fill="none" strokeWidth="3.25" strokeLinecap="round">
        <path d="M20 18v28" />
        <path d="M32 18v28" />
        <path d="M44 18v28" />
      </g>
      <path
        className="brand-mark-weft"
        d="M14.2 32c6-5.9 12.1-5.9 17.8 0s11.8 5.9 17.8 0"
        fill="none"
        strokeWidth="4.5"
        strokeLinecap="round"
      />
      <path className="brand-mark-warp" d="M32 18v28" fill="none" strokeWidth="3.25" strokeLinecap="round" />
    </svg>
  );
}
