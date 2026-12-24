import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ContactRecord } from "../../../shared/types/contact";
import { useBackdropClose } from "../../hooks/useBackdropClose";
import { searchRecords } from "../../services/search.service";
import type { DirectoryFilters } from "../../services/search.service";
import { isInServiceDepartments } from "../../services/directory-index";
import type { DirectoryIndexItem } from "../../services/directory-index";
import { StatePanel } from "../feedback/StatePanel";
import { DirectoryPagination, RESULTS_PER_PAGE } from "./DirectoryPagination";
import { DirectoryResultCard } from "./DirectoryResultCard";

const FILTERS: DirectoryFilters = { selectedType: "all", selectedArea: "all", selectedTags: [], showInactive: true };

interface DirectoryServiceModalProps {
  item: DirectoryIndexItem;
  /** The records the Agenda page lists, before any search. */
  records: ContactRecord[];
  /** Called for Cerrar, Escape and backdrop clicks; the caller restores focus. */
  onClose: () => void;
}

// Read-only view of one service's contacts with its own search and pagination.
// It never touches the Agenda page's own search or selection.
export const DirectoryServiceModal = ({ item, records, onClose }: DirectoryServiceModalProps) => {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const titleId = useId();
  const searchId = useId();
  const [innerQuery, setInnerQuery] = useState("");
  const [currentPage, setCurrentPage] = useState(1);
  const backdropClose = useBackdropClose(onClose);

  // A service is the contacts whose department is one of its sheets; the box then searches inside that subset.
  const serviceRecords = useMemo(() => records.filter((record) => isInServiceDepartments(record, item)), [records, item]);
  const results = useMemo(() => searchRecords(serviceRecords, innerQuery, FILTERS), [serviceRecords, innerQuery]);
  const totalPages = Math.max(1, Math.ceil(results.length / RESULTS_PER_PAGE));
  const pageRecords = results.slice((currentPage - 1) * RESULTS_PER_PAGE, currentPage * RESULTS_PER_PAGE);
  const countLabel = `${results.length} ${results.length === 1 ? "resultado" : "resultados"}`;
  const hasSearchText = innerQuery.trim().length > 0;

  useLayoutEffect(() => {
    const dialog = dialogRef.current;
    if (dialog && !dialog.open) dialog.showModal();
    return () => {
      if (dialog?.open) dialog.close();
    };
  }, []);

  useEffect(() => {
    searchRef.current?.focus();
  }, []);

  // The list is the scroll container: a new page or a new query starts at its top.
  useEffect(() => {
    if (listRef.current) listRef.current.scrollTop = 0;
  }, [currentPage, innerQuery]);

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby={titleId}
      {...backdropClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      className="h-[min(90vh,52rem)] w-full max-w-2xl overflow-y-auto rounded-3xl border-0 p-6 shadow-xl backdrop:bg-slate-900/50 focus:outline-hidden"
    >
      <div className="flex h-full flex-col gap-4">
        <div className="flex items-center justify-between gap-4">
          <h2 id={titleId} className="text-xl font-semibold text-scs-ink">{item.label}</h2>
          <button
            type="button"
            onClick={onClose}
            className="focus-ring h-10 rounded-xl border border-slate-200 px-4 text-sm font-semibold text-slate-700 hover:bg-slate-50"
          >
            Cerrar
          </button>
        </div>
        <div>
          <label htmlFor={searchId} className="mb-2 block text-sm font-semibold text-slate-700">Buscar</label>
          <input
            ref={searchRef}
            id={searchId}
            type="search"
            value={innerQuery}
            onChange={(event) => {
              setInnerQuery(event.target.value);
              setCurrentPage(1);
            }}
            placeholder="Buscar contacto o servicio"
            className="h-12 w-full rounded-2xl border border-slate-200 bg-slate-50 px-4 text-sm outline-hidden ring-scs-blue transition focus-visible:border-scs-blue focus-visible:bg-white focus-visible:ring-2"
          />
          {/* With no results the StatePanel below is already the live region, so the count is plain text. */}
          <p
            {...(results.length > 0 ? { role: "status", "aria-live": "polite", "aria-atomic": true } : {})}
            className="mt-2 text-xs font-medium text-slate-500"
          >
            {countLabel}
          </p>
        </div>
        {results.length === 0 ? (
          <div className="flex flex-1 flex-col justify-center">
            <StatePanel
              title="Sin resultados"
              message={hasSearchText ? "No se han encontrado resultados para esta búsqueda." : "No hay contactos en este servicio."}
            />
          </div>
        ) : (
          <ul
            ref={listRef}
            tabIndex={0}
            aria-label={`Resultados de ${item.label}`}
            className="focus-ring -m-2 flex min-h-32 flex-1 flex-col gap-3 overflow-y-auto p-2 [scrollbar-gutter:stable]"
          >
            {pageRecords.map((record) => (
              <DirectoryResultCard key={record.id} record={record} />
            ))}
          </ul>
        )}
        {results.length > RESULTS_PER_PAGE && (
          <DirectoryPagination currentPage={currentPage} totalPages={totalPages} onPageChange={setCurrentPage} />
        )}
      </div>
    </dialog>
  );
};
