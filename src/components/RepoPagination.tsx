import { memo } from "react";
import { Icon } from "./Icon";

interface RepoPaginationProps {
  total: number;
  offset: number;
  pageSize: number;
  loading: boolean;
  onChange: (offset: number) => void;
}

export const RepoPagination = memo(function RepoPagination({
  total,
  offset,
  pageSize,
  loading,
  onChange,
}: RepoPaginationProps) {
  if (total <= pageSize) return null;
  return (
    <nav className="pagination" aria-label="仓库分页">
      <button disabled={loading || offset === 0} onClick={() => onChange(offset - pageSize)}>
        上一页
      </button>
      <div className="select-wrap">
        <select
          aria-label="跳转到仓库页"
          disabled={loading}
          value={offset}
          onChange={(event) => onChange(Number(event.target.value))}
        >
          {Array.from({ length: Math.ceil(total / pageSize) }, (_, i) => {
            const start = i * pageSize;
            const end = Math.min(total, start + pageSize);
            return (
              <option key={start} value={start}>
                {start + 1 === end ? end : `${start + 1}–${end}`} / {total}
              </option>
            );
          })}
        </select>
        <Icon name="chevron" size={12} />
      </div>
      <button disabled={loading || offset + pageSize >= total} onClick={() => onChange(offset + pageSize)}>
        下一页
      </button>
    </nav>
  );
});
