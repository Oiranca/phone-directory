export const RESULTS_PER_PAGE = 10;
const PAGINATION_WINDOW = 3;

const getPageRange = (startPage: number, length: number): number[] =>
  Array.from({ length }, (_, index) => startPage + index);

const getPaginationItems = (currentPage: number, totalPages: number): Array<number | "ellipsis-left" | "ellipsis-right"> => {
  if (totalPages <= PAGINATION_WINDOW + 2) {
    return getPageRange(1, totalPages);
  }

  if (currentPage <= PAGINATION_WINDOW) {
    return [...getPageRange(1, PAGINATION_WINDOW), "ellipsis-right", totalPages];
  }

  const trailingWindowStart = totalPages - (PAGINATION_WINDOW - 1);
  if (currentPage >= trailingWindowStart) {
    return [1, "ellipsis-left", ...getPageRange(trailingWindowStart, PAGINATION_WINDOW)];
  }

  const middleWindowStart = currentPage - Math.floor(PAGINATION_WINDOW / 2);
  return [1, "ellipsis-left", ...getPageRange(middleWindowStart, PAGINATION_WINDOW), "ellipsis-right", totalPages];
};

interface DirectoryPaginationProps {
  currentPage: number;
  totalPages: number;
  onPageChange: (page: number) => void;
}

export const DirectoryPagination = ({ currentPage, totalPages, onPageChange }: DirectoryPaginationProps) => {
  const paginationItems = getPaginationItems(currentPage, totalPages);
  return (
    <nav aria-label="Paginación de resultados" className="shrink-0 rounded-2xl border border-slate-200 bg-white p-2">
      <div className="flex flex-wrap items-center justify-center gap-1.5">
        <button
          type="button"
          onClick={() => onPageChange(Math.max(1, currentPage - 1))}
          disabled={currentPage === 1}
          aria-label="Página anterior"
          className="focus-ring flex h-10 w-10 items-center justify-center rounded-xl text-slate-600 transition hover:bg-slate-50 hover:text-slate-700 disabled:cursor-default disabled:opacity-30"
        >
          <svg aria-hidden="true" viewBox="0 0 20 20" className="h-5 w-5">
            <path d="m12.5 4.5-5 5 5 5" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.8" />
          </svg>
        </button>
        <div className="flex flex-wrap items-center justify-center gap-1.5">
          {paginationItems.map((item) => {
            if (typeof item !== "number") {
              return (
                <span key={item} aria-hidden="true" className="px-1 text-sm font-semibold text-slate-400">
                  ...
                </span>
              );
            }

            return (
              <button
                key={item}
                type="button"
                onClick={() => onPageChange(item)}
                aria-current={item === currentPage ? "page" : undefined}
                aria-label={`Ir a la página ${item}`}
                className={[
                  "focus-ring flex h-10 min-w-10 items-center justify-center rounded-xl px-3 text-sm font-semibold transition",
                  item === currentPage
                    ? "bg-scs-blue text-white shadow-xs"
                    : "text-slate-500 hover:bg-slate-50 hover:text-slate-900"
                ].join(" ")}
              >
                {item}
              </button>
            );
          })}
        </div>
        <button
          type="button"
          onClick={() => onPageChange(Math.min(totalPages, currentPage + 1))}
          disabled={currentPage === totalPages}
          aria-label="Página siguiente"
          className="focus-ring flex h-10 w-10 items-center justify-center rounded-xl text-slate-600 transition hover:bg-slate-50 hover:text-slate-700 disabled:cursor-default disabled:opacity-30"
        >
          <svg aria-hidden="true" viewBox="0 0 20 20" className="h-5 w-5">
            <path d="m7.5 4.5 5 5-5 5" fill="none" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.8" />
          </svg>
        </button>
      </div>
    </nav>
  );
};
