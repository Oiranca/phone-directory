import { useDeferredValue, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Link, useParams } from "react-router";
import { useAppStore, selectVisibleRecords } from "../store/useAppStore";
import { getPreferredResultPhone } from "../services/search.service";
import type { PrivacyFlag } from "../services/search.service";
import type { ContactRecord, PhoneContact, SocialPlatform } from "../../shared/types/contact";
import { APP_HEADER_HEIGHT_CSS_VAR } from "../components/layout/AppShell";
import { LoadingStatus } from "../components/feedback/LoadingStatus";
import { StatePanel } from "../components/feedback/StatePanel";
import { normalizeDisplayName } from "../../shared/utils/matching";
import { formatLocationFloor, formatLocationRoom } from "../../shared/utils/contacts";
import { SEARCH_ARIA_KEYSHORTCUTS, SearchShortcutHint } from "../components/inputs/SearchShortcutHint";
import { useFocusOnMount } from "../hooks/useFocusOnMount";
import { useRovingTabIndex } from "../hooks/useRovingTabIndex";
import { DirectoryHighlightCard } from "../components/directory/DirectoryHighlightCard";
import { GENERIC_CCEE_APPOINTMENTS } from "../../shared/constants/directoryHighlights";
import { getVisiblePhoneLabel } from "../utils/phoneLabel";
import { getDirectoryCenterDestination, getHealthCenterName, getHealthCenterNames, matchesDirectoryCenter, matchesHealthCenterName } from "../services/directory-centers";
import { NotFoundPage } from "./NotFoundPage";

// CSS custom property tracking the rendered height of the sticky
// search/filter bar below, kept in sync via ResizeObserver. Used together with
// APP_HEADER_HEIGHT_CSS_VAR to bound the list/detail columns to the actually
// available viewport height instead of a hardcoded per-breakpoint guess.
const FILTER_BAR_HEIGHT_CSS_VAR = "--directory-filterbar-height";

// Residual page-scroll fix: the vertical "chrome" left over once the
// header and filter bar heights are subtracted from 100vh — i.e. <main>'s own
// top+bottom padding (py-5/sm:py-6/lg:py-8 in AppShell) plus the gap-5 this
// page's root <section> puts between the filter bar and the list/detail row.
// This MUST track those exact Tailwind breakpoints or the bounded columns'
// max-height calc silently under-subtracts and the page grows taller than the
// viewport (the previous flat 3.5rem constant undershot the real lg-breakpoint
// total of 5.25rem by 1.75rem, which is exactly the page-level scroll that
// showed up at typical desktop widths, since lg: applies from 1024px width
// regardless of window height). Defined as a real CSS custom property (via
// Tailwind's responsive arbitrary-property syntax on the root <section> below)
// so it resolves with plain CSS media queries — same breakpoints as <main>'s
// padding — instead of a JS media-query guess that could fall out of sync.
const PAGE_CHROME_CSS_VAR = "--directory-page-chrome";

// A service/area value is only worth its own line when it adds
// information beyond the displayName already shown above it — several real
// records (e.g. "Helipuerto (Secretaría)") have a `service` value that is a
// verbatim duplicate of displayName, which otherwise renders as a redundant
// repeated line right under the title. Case/whitespace-insensitive equality
// is enough here — no fuzzy matching needed, this is only meant to catch
// literal duplicates, not near-misses.
const isDuplicateOfDisplayName = (value: string | null | undefined, displayName: string): boolean =>
  typeof value === "string" && value.trim().toLowerCase() === displayName.trim().toLowerCase();

// Exact equality (isDuplicateOfDisplayName) isn't enough to catch
// cases like service="Cocina Francisco Artíles" / displayName="Francisco
// Artíles" — service already contains the full name as a substring, so
// composing "{service} - {displayName}" still renders a visible duplication
// ("Cocina Francisco Artíles - Francisco Artíles"). Compares using the
// shared NFKD normalizer (normalizeDisplayName) so the check is both
// case- and accent-insensitive.
const serviceContainsDisplayName = (service: string, displayName: string): boolean => {
  const normalizedDisplayName = normalizeDisplayName(displayName);
  return normalizedDisplayName.length > 0 && normalizeDisplayName(service).includes(normalizedDisplayName);
};

const isComposedHealthCenterName = (record: ContactRecord): boolean => {
  const center = getHealthCenterName(record);
  const service = record.organization.service;
  return Boolean(center && service && (matchesDirectoryCenter(record, "health-centers") || matchesDirectoryCenter(record, "local-clinics"))) &&
    normalizeDisplayName(record.displayName) === normalizeDisplayName(`${center} - ${service}`);
};

const buildLocationTitleFallback = (location: ContactRecord["location"]): string => {
  const seen = new Set<string>();
  return [
    location?.center,
    location?.building,
    formatLocationFloor(location?.floor),
    formatLocationRoom(location?.room),
    location?.text
  ]
    .filter((value): value is string => {
      const normalized = value ? normalizeDisplayName(value) : "";
      if (!normalized || seen.has(normalized)) {
        return false;
      }
      seen.add(normalized);
      return true;
    })
    .join(" · ");
};

// The service alone (e.g. "Alergia") is often the detail that makes
// a contact identifiable at a glance, but it was buried inside the card body
// instead of the title. Compose "{service} - {displayName}" when the service
// adds real context beyond what it already states.
//
// "Adds real context" means service does NOT already contain
// displayName as a substring (case/accent-insensitive) — a strict superset
// of the exact-equality case above, so "Helipuerto (Secretaría)" (whose
// service exactly duplicates displayName) still keeps its title unchanged,
// and "Cocina Francisco Artíles" (whose service merely contains displayName)
// now renders as just "Cocina Francisco Artíles" instead of duplicating the
// name a second time.
const buildDisplayTitle = (record: ContactRecord): string => {
  const { displayName, location, organization } = record;
  const { service } = organization;
  if (!service) {
    return displayName;
  }

  // Imported rows without Nombre store Servicio as displayName. In that case,
  // use location as the secondary title context; a genuine name still wins.
  if (!displayName.trim() || isDuplicateOfDisplayName(service, displayName)) {
    const locationFallback = buildLocationTitleFallback(location);
    return locationFallback && !isDuplicateOfDisplayName(service, locationFallback)
      ? `${service} - ${locationFallback}`
      : service;
  }

  if (isComposedHealthCenterName(record)) {
    return displayName;
  }

  return serviceContainsDisplayName(service, displayName) ? service : `${service} - ${displayName}`;
};

// The offset at which the sticky filter bar itself should stick — right below
// the sticky app header. Must NOT include the filter bar's own height, or the
// bar would push itself further down by that amount every time it renders.
const FILTER_BAR_STICKY_TOP = `var(${APP_HEADER_HEIGHT_CSS_VAR}, 0px)`;

// The offset at which the results list / detail panel should start (right
// below the sticky app header + sticky filter bar), and the vertical breathing
// room (page padding + inter-section gaps) to subtract from 100vh when
// bounding their max-height.
const STICKY_CONTENT_TOP = `calc(var(${APP_HEADER_HEIGHT_CSS_VAR}, 0px) + var(${FILTER_BAR_HEIGHT_CSS_VAR}, 0px) + 1.5rem)`;
const BOUNDED_CONTENT_MAX_HEIGHT = `calc(100vh - var(${APP_HEADER_HEIGHT_CSS_VAR}, 0px) - var(${FILTER_BAR_HEIGHT_CSS_VAR}, 0px) - var(${PAGE_CHROME_CSS_VAR}, 3.75rem))`;

// Wording of the center select, per aggregated-center route.
const CENTER_FILTER_WORDING = {
  "health-centers": { label: "Centro de salud", allOption: "Todos los centros" },
  "local-clinics": { label: "Consultorio local", allOption: "Todos los consultorios" }
} as const;

// Quick-search shortcuts for the 8 known ODS "book" sheets that are
// already tagged via `organization.department` (an indexed, weight-5
// Fuse.js search key — see search.service.ts). These are plain shortcuts
// that set the SAME `query` state the free-text search input controls; no
// new filter mechanism is introduced. Order matches the source ODS sheets.
const BOOK_SHORTCUTS = [
  "Sindicatos",
  "UMI",
  "Rehabilitación",
  "Quirófanos",
  "Corporativos",
  "Telecomunicaciones",
  "Almacenes",
  "Juan Carlos 1º"
] as const;

const RESULTS_PER_PAGE = 10;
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

const socialPlatformLabels: Record<SocialPlatform, string> = {
  instagram: "Instagram",
  twitter: "Twitter / X",
  facebook: "Facebook",
  linkedin: "LinkedIn",
  youtube: "YouTube",
  tiktok: "TikTok",
  web: "Sitio web",
  other: "Otro"
};

const EditIcon = () => (
  <svg aria-hidden="true" viewBox="0 0 24 24" className="size-5" fill="none" stroke="currentColor" strokeWidth="2">
    <path strokeLinecap="round" strokeLinejoin="round" d="M16.862 4.487 19.5 7.125M6.75 20.25H3.75v-3L15.878 5.122a1.864 1.864 0 0 1 2.637 0l.363.363a1.864 1.864 0 0 1 0 2.637L6.75 20.25Z" />
  </svg>
);

// Card and detail flags describe every phone, including non-preferred ones.
const getPhoneInlinePrivacyFlags = (phones: PhoneContact[]): PrivacyFlag[] => {
  const flags: PrivacyFlag[] = [];

  if (phones.some((phone) => phone.confidential)) {
    flags.push("Confidencial");
  }

  if (phones.some((phone) => phone.noPatientSharing)) {
    flags.push("No facilitar a pacientes");
  }

  return flags;
};

export const DirectoryPage = () => {
  const { centerId } = useParams();
  const centerDestination = getDirectoryCenterDestination(centerId);
  const centerDestinationId = centerDestination?.id;
  const directoryTitle = centerDestination?.id === "hugcdn" ? "Agenda" : (centerDestination?.title ?? "");
  const {
    contacts,
    settings,
    query,
    selectedRecordId,
    setQuery,
    setSelectedRecordId,
    isLoading,
    ensureBootstrapLoaded
  } = useAppStore();
  const [currentPage, setCurrentPage] = useState(1);
  const [selectedHealthCenter, setSelectedHealthCenter] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);
  // Focus the search on open and again whenever the center changes.
  useFocusOnMount(searchRef, !isLoading && contacts && settings && centerDestinationId);

  useEffect(() => {
    void ensureBootstrapLoaded();
  }, [ensureBootstrapLoaded]);
  const deferredQuery = useDeferredValue(query);
  const healthCenterNames = useMemo(
    () => centerDestinationId === "local-clinics"
      ? getHealthCenterNames(contacts?.records ?? [], "local-clinics")
      : centerDestinationId === "health-centers"
        ? getHealthCenterNames(contacts?.records ?? [])
        : [],
    [contacts, centerDestinationId]
  );
  // Type, area, and tag filters remain hidden; health-center routes add a center selector.
  // `showInactive: true` keeps every record (active + inactive) visible since
  // there is no longer any UI control to distinguish or hide by status.
  const visibleRecords = useMemo(
    () =>
      selectVisibleRecords(
        (contacts?.records ?? []).filter((record) =>
          (record.contactMethods.phones.length > 0 || record.beepers.length === 0) &&
          matchesDirectoryCenter(record, centerDestinationId) &&
          matchesHealthCenterName(record, selectedHealthCenter)
        ),
        deferredQuery,
        { selectedType: "all", selectedArea: "all", selectedTags: [], showInactive: true }
      ),
    [contacts, deferredQuery, centerDestinationId, selectedHealthCenter]
  );
  const totalPages = Math.max(1, Math.ceil(visibleRecords.length / RESULTS_PER_PAGE));
  const pageStart = (currentPage - 1) * RESULTS_PER_PAGE;
  const currentPageRecords = useMemo(
    () => visibleRecords.slice(pageStart, pageStart + RESULTS_PER_PAGE),
    [visibleRecords, pageStart]
  );
  const paginationItems = getPaginationItems(currentPage, totalPages);

  useEffect(() => {
    setCurrentPage(1);
  }, [deferredQuery, centerDestinationId]);

  useEffect(() => {
    setSelectedHealthCenter("");
  }, [centerDestinationId]);

  useEffect(() => {
    setCurrentPage(1);
  }, [selectedHealthCenter]);

  useEffect(() => {
    setCurrentPage((page) => Math.min(page, totalPages));
  }, [totalPages]);

  useEffect(() => {
    if (currentPageRecords.length === 0) {
      if (selectedRecordId !== null) {
        setSelectedRecordId(null);
      }
      return;
    }

    const hasSelectedRecordOnPage = currentPageRecords.some((record) => record.id === selectedRecordId);

    if (!hasSelectedRecordOnPage) {
      setSelectedRecordId(currentPageRecords[0]!.id);
    }
  }, [currentPageRecords, selectedRecordId, setSelectedRecordId]);

  const listRef = useRef<HTMLUListElement>(null);
  const detailRef = useRef<HTMLElement>(null);
  const filterBarRef = useRef<HTMLDivElement>(null);

  // Keep --directory-filterbar-height in sync with the sticky filter
  // bar's real rendered height (it grows when active-filter chips appear).
  // Guarded for environments without ResizeObserver (e.g. jsdom in tests).
  useLayoutEffect(() => {
    const filterBarEl = filterBarRef.current;
    if (!filterBarEl || typeof ResizeObserver === "undefined") {
      return;
    }

    const applyHeight = () => {
      document.documentElement.style.setProperty(FILTER_BAR_HEIGHT_CSS_VAR, `${filterBarEl.getBoundingClientRect().height}px`);
    };

    applyHeight();
    const observer = new ResizeObserver(applyHeight);
    observer.observe(filterBarEl);

    return () => observer.disconnect();
  }, []);

  // Focuses (and smooth-scrolls into view) the list item button for
  // `recordId`, deferred to the next animation frame so the DOM has settled
  // after the selection state update that precedes this call.
  const focusRecordButton = (recordId: string) => {
    requestAnimationFrame(() => {
      const button = listRef.current?.querySelector<HTMLButtonElement>(
        `[data-record-id="${CSS.escape(recordId)}"]`
      );
      button?.focus();
      if (button && typeof button.scrollIntoView === "function") {
        button.scrollIntoView({ block: "nearest", behavior: "smooth" });
      }
    });
  };

  const handleRovingKeyDown = useRovingTabIndex({ enableHomeEnd: true });

  const handleListKeyDown = (event: React.KeyboardEvent<HTMLUListElement>) => {
    handleRovingKeyDown(event, {
      itemIds: currentPageRecords.map((record) => record.id),
      fallbackId: selectedRecordId,
      onNavigate: (id) => {
        setSelectedRecordId(id);
        focusRecordButton(id);
      },
      onEnter: () => {
        // Do not call preventDefault() here — let native button activation (Enter/Space) proceed.
        // Schedule scroll via setTimeout macrotask to execute after the button click handler completes.
        setTimeout(() => {
          if (detailRef.current && typeof detailRef.current.scrollIntoView === "function") {
            detailRef.current.scrollIntoView({ block: "nearest", behavior: "smooth" });
          }
        }, 0);
      },
      onEscape: () => {
        if (selectedRecordId !== null) {
          const activeButton = listRef.current?.querySelector<HTMLButtonElement>(
            `[data-record-id="${CSS.escape(selectedRecordId)}"]`
          );
          activeButton?.focus();
        }
      }
    });
  };

  const handleDetailKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === "Escape" && selectedRecordId !== null) {
      event.preventDefault();
      const selectedButton = listRef.current?.querySelector<HTMLButtonElement>(
        `[data-record-id="${CSS.escape(selectedRecordId)}"]`
      );
      selectedButton?.focus();
    }
  };

  if (isLoading || !contacts || !settings) {
    return <LoadingStatus message="Cargando datos locales…" busy />;
  }

  const selectedRecord =
    currentPageRecords.find((record) => record.id === selectedRecordId) ?? currentPageRecords[0] ?? null;
  const selectedRecordLocation = selectedRecord ? buildLocationTitleFallback(selectedRecord.location) : "";
  if (!centerDestination) {
    return <NotFoundPage />;
  }
  return (
    <section
      aria-labelledby="directory-page-title"
      // --directory-page-chrome mirrors AppShell's <main> vertical
      // padding (py-5 / sm:py-6 / lg:py-8) plus this section's own gap-5,
      // breakpoint-for-breakpoint, so BOUNDED_CONTENT_MAX_HEIGHT's 100vh
      // subtraction always matches the real rendered chrome — see the
      // PAGE_CHROME_CSS_VAR comment above for the exact math.
      className="flex flex-col gap-5 [--directory-page-chrome:3.75rem] sm:[--directory-page-chrome:4.25rem] lg:[--directory-page-chrome:5.25rem]"
    >
      {/* Search Header — sticky only from lg up, where the two columns are
          viewport-bounded. Below lg the page scrolls as one column and a
          ~200px sticky bar would cover the pinned card and list cards. */}
      <div
        ref={filterBarRef}
        style={{ top: FILTER_BAR_STICKY_TOP }}
        className="z-30 rounded-3xl bg-white p-4 shadow-panel sm:p-5 lg:sticky"
      >
        <div className="flex flex-col gap-4">
          <h2 id="directory-page-title" className="font-semibold text-scs-blueDark">{directoryTitle}</h2>
          {/* Free-text search plus a center selector on the aggregated health-center route. */}
          <div className="flex flex-col gap-3 md:flex-row md:items-end">
            <div className="flex-1">
              <label htmlFor="directory-search" className="mb-2 block text-sm font-semibold text-slate-700">
                Buscar
              </label>
              <div className="relative">
                <input
                  ref={searchRef}
                  id="directory-search"
                  data-page-search
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="Buscar contacto o servicio"
                  type="search"
                  aria-keyshortcuts={SEARCH_ARIA_KEYSHORTCUTS}
                  title={`Buscar en ${directoryTitle} — pulsa / para enfocar`}
                  className="h-12 w-full rounded-2xl border border-slate-200 bg-slate-50 pl-4 pr-32 text-sm outline-hidden ring-scs-blue transition focus-visible:border-scs-blue focus-visible:bg-white focus-visible:ring-2"
                />
                {!query && <SearchShortcutHint />}
              </div>
            </div>
          {(centerDestination.id === "health-centers" || centerDestination.id === "local-clinics") && (
              <div className="md:w-72">
                <label htmlFor="health-center-filter" className="mb-2 block text-sm font-semibold text-slate-700">
                  {CENTER_FILTER_WORDING[centerDestination.id].label}
                </label>
                <select
                  id="health-center-filter"
                  value={selectedHealthCenter}
                  onChange={(event) => setSelectedHealthCenter(event.target.value)}
                  className="focus-ring h-12 w-full rounded-2xl border border-slate-200 bg-slate-50 px-4 text-sm text-slate-700"
                >
                  <option value="">{CENTER_FILTER_WORDING[centerDestination.id].allOption}</option>
                  {healthCenterNames.map((name) => <option key={name} value={name}>{name}</option>)}
                </select>
              </div>
            )}
          </div>
          {centerDestination.id === "hugcdn" && <>
          {/* Quick-search shortcuts for the 8 known ODS "book" sheets.
              Clicking a chip sets `query` (the same state the search input above
              controls) to the exact department name, reusing the existing
              free-text search — no new filter mechanism. Clicking the active
              chip again clears the query back to an unfiltered view. */}
          <div className="flex flex-wrap gap-2" role="group" aria-label="Accesos rápidos por libro">
            {BOOK_SHORTCUTS.map((book) => {
              const isActive = query === book;
              return (
                <button
                  key={book}
                  type="button"
                  onClick={() => setQuery(isActive ? "" : book)}
                  aria-pressed={isActive}
                  className={[
                    "focus-ring rounded-full border px-3 py-1.5 text-xs font-semibold transition",
                    isActive
                      ? "border-scs-blue bg-scs-blue text-white shadow-xs"
                      : "border-slate-200 bg-white text-slate-600 hover:border-slate-300 hover:bg-slate-50"
                  ].join(" ")}
                >
                  {book}
                </button>
              );
            })}
          </div>
          </>}
          <p
            role="status"
            aria-live="polite"
            aria-atomic="true"
            className="text-xs font-medium text-slate-500"
          >
            {visibleRecords.length} resultados
          </p>
        </div>
      </div>

      {/* Main Layout: List (Left) / Detail (Right) */}
      <div className="grid min-w-0 items-start gap-6 lg:grid-cols-[340px_minmax(0,1fr)] xl:grid-cols-[380px_minmax(0,1fr)]">
        
        {/* Left Column: Results List */}
        {/* The height budget is bounded on THIS column, not just the
            <ul>, so the pagination nav below is always part of the same bounded
            box and never pushed below the fold. The <ul> is a flex child
            (flex-1 min-h-0) that only shrinks and scrolls internally for the
            leftover space once the (always-visible) pagination nav is accounted
            for — previously the nav sat outside the bounded area entirely, so it
            was only reachable via page-level scroll that the internal list's own
            scrollbar silently absorbed. */}
        <div style={{ maxHeight: BOUNDED_CONTENT_MAX_HEIGHT }} className="flex min-h-0 min-w-0 flex-col gap-3">
          {(centerDestination.id === "hugcdn" || centerDestination.id === "cae-arucas" || centerDestination.id === "cae-galdar") && (
            <DirectoryHighlightCard highlight={GENERIC_CCEE_APPOINTMENTS} />
          )}
          <ul
            ref={listRef}
            onKeyDown={handleListKeyDown}
            aria-label="Resultados del directorio"
            // overflow-y-auto turns this into a scroll container, which
            // also computes overflow-x to "auto" per spec and clips any ink outside the
            // padding box — including the selected card's `ring-1 ring-scs-blue` box
            // shadow, which was getting cut off on the left/right edges since the list
            // previously had 0 left padding and only 4px (pr-1) on the right. `px-1`
            // gives the 1px ring room to render fully on both sides; `-mx-1` cancels
            // that padding back out at the box level so the cards stay visually flush
            // with the pagination nav and other siblings below (same rendered width).
            //
            // Follow-up: the same clipping happens on the TOP/BOTTOM edges
            // — the scroll container's padding-box boundary (where scrolling starts
            // and ends) clips the ring's box-shadow there too, most visibly on the
            // first/last card. `py-1 -my-1` mirrors the horizontal fix vertically.
            // This <ul> is `flex-1` with `flex-basis: 0%` inside a `min-h-0` flex
            // column, so its rendered (margin-box) height is whatever main-axis space
            // is left over after the sibling empty-state/pagination nav and `gap-3`
            // are accounted for — that leftover amount is fixed by the flex layout,
            // not by this element's own padding/margin. Pulling in `-my-1` frees up
            // 4px top+bottom from the margin box, which flex-grow then hands straight
            // back to this item's border-box height (net height unchanged), and
            // `py-1` claims that same 4px as padding so the ring has room to render.
            // The <ul>'s outer edges — and therefore the overall bounded column's
            // height budget from BOUNDED_CONTENT_MAX_HEIGHT — are unaffected, so this
            // cannot reintroduce the page-level scroll fixed by the max-height/
            // min-h-0/overflow-y-auto pattern above (verified by the zero-page-scroll
            // e2e assertion).
            className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-2 -m-2"
          >
          {currentPageRecords.map((record) => {
            const primaryPhone = getPreferredResultPhone(record);
            const isSelected = record.id === selectedRecord?.id;
            const privacyFlags = getPhoneInlinePrivacyFlags(record.contactMethods.phones);
            const showPhoneOnCard = Boolean(primaryPhone && !primaryPhone.noPatientSharing);
            const listContext = [record.organization.department, buildLocationTitleFallback(record.location)]
              .filter((value, contextIndex, values) => Boolean(value?.trim()) && values.indexOf(value) === contextIndex)
              .join(" · ");
            // Subtitle combines the contact's name (unless it's just a
            // duplicate of organization.service, which happens for ODS-imported
            // records whose blank "Nombre" column fell back to the service
            // value) and their role/job title (ODS "Categoría"), joined with
            // " · " when both are present. Degrades gracefully to nothing when
            // neither is set.
            const nameLine = record.type === "department" ||
              isDuplicateOfDisplayName(record.organization.service, record.displayName) ||
              isComposedHealthCenterName(record)
              ? null
              : record.displayName;
            const categoryLine = record.organization.role || null;
            const subtitle = [nameLine, categoryLine].filter(Boolean).join(" · ");

            return (
              <li key={record.id} className="rounded-2xl border border-slate-200 bg-white shadow-panel">
                <button
                  type="button"
                  data-record-id={record.id}
                  onClick={() => setSelectedRecordId(record.id)}
                  aria-pressed={isSelected}
                  className={[
                    "w-full scroll-my-2 rounded-2xl p-4 text-left transition focus:outline-hidden focus-visible:ring-2 focus-visible:ring-scs-blue focus-visible:ring-offset-2",
                    isSelected
                      ? "bg-scs-mist shadow-xs ring-1 ring-scs-blue"
                      : "hover:bg-slate-50"
                  ].join(" ")}
                >
                  <div className="min-w-0">
                    {/* Prefix the title with the service when it adds context
                        beyond displayName (see buildDisplayTitle). */}
                    <h3 className="truncate font-semibold text-scs-blueDark">
                      {buildDisplayTitle(record)}
                    </h3>
                    {listContext && <p className="mt-1 truncate text-xs font-medium text-slate-500">{listContext}</p>}
                  {/* Subtitle: name (unless duplicate of service) and role,
                      joined with " · ". Omitted when empty — an empty <p>
                      would still add its top margin as a blank gap. */}
                  {subtitle && <p className="mt-2 truncate text-sm text-slate-600">{subtitle}</p>}
                    <div className="mt-3 flex flex-wrap items-center gap-2 text-sm">
                    <span className="font-medium text-slate-700">{showPhoneOnCard ? primaryPhone?.number : primaryPhone ? "Ver teléfono en detalle" : "Sin teléfono"}</span>
                    {showPhoneOnCard && primaryPhone.extension && <span className="font-medium text-slate-600">Corto: {primaryPhone.extension}</span>}
                    <span className="rounded-full bg-slate-100 px-2 py-1 text-xs font-semibold text-slate-600">{record.status === "active" ? "Activo" : "Inactivo"}</span>
                    {privacyFlags.map((flag) => (
                      <span
                        key={flag}
                        className={flag === "Confidencial"
                          ? "rounded-full bg-red-100 px-2.5 py-1 text-xs font-semibold text-red-700"
                          : "rounded-full bg-amber-100 px-2.5 py-1 text-xs font-semibold text-amber-900"}
                      >
                        {flag}
                      </span>
                    ))}
                  </div>
                  </div>
                </button>
              </li>
            );
          })}
          </ul>
          {visibleRecords.length === 0 && contacts.records.length === 0 && (
            <StatePanel title="Sin contactos" message="La agenda está vacía. Añade el primer contacto para empezar." />
          )}
          {visibleRecords.length === 0 && contacts.records.length > 0 && (
            <StatePanel title="Sin resultados" message="No se han encontrado resultados para esta búsqueda." />
          )}
          {visibleRecords.length > RESULTS_PER_PAGE && (
            <nav aria-label="Paginación de resultados" className="shrink-0 rounded-2xl border border-slate-200 bg-white p-2">
              <div className="flex flex-wrap items-center justify-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setCurrentPage((page) => Math.max(1, page - 1))}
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
                      onClick={() => setCurrentPage(item)}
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
                  onClick={() => setCurrentPage((page) => Math.min(totalPages, page + 1))}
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
          )}
        </div>

        {/* Right Column: Detail View (Sticky) */}
        <section
          ref={detailRef}
          aria-label="Detalle del registro seleccionado"
          onKeyDown={handleDetailKeyDown}
          style={{ top: STICKY_CONTENT_TOP }}
          className="min-w-0 lg:sticky"
        >
          {/* Bounded to the available viewport height with overflow-y-auto
              — no scrollbar appears while content fits; it only scrolls internally
              (never growing the page) when a record has enough phones/emails/socials
              to genuinely overflow. */}
          <div
            style={{ maxHeight: BOUNDED_CONTENT_MAX_HEIGHT }}
            className="overflow-y-auto rounded-3xl bg-white p-6 shadow-panel sm:p-8"
          >
            <div className="mb-5 flex items-center justify-between gap-4">
              <h3 className="text-xs font-semibold uppercase tracking-[0.22em] text-slate-600">Detalle del registro</h3>
              {selectedRecord && (
                <Link
                  to={`/contacts/${selectedRecord.id}/edit`}
                  reloadDocument
                  aria-label={`Editar: ${selectedRecord.displayName}`}
                  className="focus-ring inline-flex size-11 shrink-0 items-center justify-center rounded-full text-scs-blue transition hover:bg-scs-mist"
                >
                  <EditIcon />
                </Link>
              )}
            </div>
            {selectedRecord ? (
              <div className="space-y-6">
                <div className="rounded-[28px] bg-slate-50/80 p-5 ring-1 ring-slate-100 sm:p-6">
                  <div className="flex flex-col gap-5 lg:flex-row lg:items-start lg:justify-between">
                    <div className="min-w-0">
                      {/* Prefix the title with the service when it adds context
                          beyond displayName (see buildDisplayTitle). */}
                      <h4 className="max-w-4xl text-xl font-semibold leading-tight text-scs-blueDark sm:text-2xl">
                        {buildDisplayTitle(selectedRecord)}
                      </h4>
                      {/* Role/job title (ODS "Categoría") shown alongside the
                          detail header so it's visible without extra clicks. */}
                      {selectedRecord.organization.role ? (
                        <p className="mt-1 text-sm font-medium text-slate-600">{selectedRecord.organization.role}</p>
                      ) : null}
                    </div>
                  </div>
                </div>

                {/* The composed title (buildDisplayTitle) can obscure or reshape
                    a real raw name, so render it separately when it carries data.

                    Regression fix: an earlier version rendered selectedRecord.displayName
                    unconditionally, which duplicates the Servicio value whenever
                    displayName is not a genuinely distinct name (e.g. a blank ODS
                    "Nombre" column falls back to the service label itself — see
                    normalizeServiceSheet).

                    Follow-up correction: that regression fix gated this on serviceContainsDisplayName
                    (the broader substring check meant only for title-composition
                    dedup in buildDisplayTitle), which wrongly hid genuine names whose
                    service happens to contain them as a substring for unrelated
                    data-entry reasons (e.g. displayName="Francisco Artíles" /
                    service="Cocina Francisco Artíles" — a real, distinct name, not a
                    fallback copy). The "blank Nombre column falls back to service
                    verbatim" case always produces an EXACT match, never a partial
                    one, so the correct check here is isDuplicateOfDisplayName
                    (the exact-equality helper above), not serviceContainsDisplayName.
                    buildDisplayTitle's use of serviceContainsDisplayName for title
                    composition is a separate concern and is unaffected. */}
                {selectedRecord.displayName.trim() &&
                  !isDuplicateOfDisplayName(selectedRecord.organization.service, selectedRecord.displayName) &&
                  !isComposedHealthCenterName(selectedRecord) && (
                  <div className="rounded-2xl border border-slate-200 bg-white p-5">
                    <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Nombre y Apellidos</p>
                    <p className="mt-3 break-words text-sm font-medium leading-6 text-slate-800 [overflow-wrap:anywhere]">
                      {selectedRecord.displayName}
                    </p>
                  </div>
                )}

                {selectedRecord.organization.schedule?.trim() && (
                  <div className="rounded-2xl border border-slate-200 bg-white p-5">
                    <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Horario</p>
                    <p className="mt-3 break-words text-sm font-medium leading-6 text-slate-800 [overflow-wrap:anywhere]">
                      {selectedRecord.organization.schedule}
                    </p>
                  </div>
                )}

                {selectedRecordLocation && (
                  <div className="rounded-2xl border border-slate-200 bg-white p-5">
                    <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Ubicación</p>
                    <p className="mt-3 break-words text-sm font-medium leading-6 text-slate-800 [overflow-wrap:anywhere]">
                      {selectedRecordLocation}
                    </p>
                  </div>
                )}

                {selectedRecord.contactMethods.phones.length > 0 && (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between gap-3">
                      <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Teléfonos</p>
                      <p className="text-xs font-medium text-slate-600">
                        {selectedRecord.contactMethods.phones.length}{" "}
                        {selectedRecord.contactMethods.phones.length === 1 ? "disponible" : "disponibles"}
                      </p>
                    </div>
                    <div className="grid gap-3 xl:grid-cols-2">
                      {selectedRecord.contactMethods.phones.map((phone) => (
                        <div key={phone.id} data-testid={`contact-phone-${phone.id}`} className="rounded-2xl border border-slate-200 bg-white p-4">
                          <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                            <div className="min-w-0">
                            <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">{getVisiblePhoneLabel(phone.label) ?? "Teléfono"}</p>
                            <p className="mt-2 text-3xl font-semibold leading-none text-scs-blueDark">{phone.number}</p>
                            {phone.extension && <p className="mt-1 text-sm font-medium text-slate-600">Número corto: {phone.extension}</p>}
                            {phone.notes && <p className="mt-1 break-words text-sm text-slate-500 [overflow-wrap:anywhere]">{phone.notes}</p>}
                          </div>
                            <div className="flex flex-wrap gap-2 shrink-0">
                              {phone.isPrimary && (
                                <span className="rounded-full bg-scs-mist px-3 py-1.5 text-xs font-semibold text-scs-blueDark">
                                  Principal
                                </span>
                              )}
                            </div>
                          </div>
                          <div className="mt-4 flex flex-wrap gap-2">
                            {phone.confidential && (
                              <span className="rounded-full bg-red-100 px-3 py-1 text-xs font-semibold text-red-700 border border-red-200">
                                Confidencial
                              </span>
                            )}
                            {phone.noPatientSharing && (
                              <span className="rounded-full border border-amber-200 bg-amber-100 px-3 py-1 text-xs font-semibold text-amber-900">
                                No facilitar a pacientes
                              </span>
                            )}
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {selectedRecord.contactMethods.emails.length > 0 && (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between gap-3">
                      <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Correos electrónicos</p>
                      <p className="text-xs font-medium text-slate-600">
                        {selectedRecord.contactMethods.emails.length}{" "}
                        {selectedRecord.contactMethods.emails.length === 1 ? "disponible" : "disponibles"}
                      </p>
                    </div>
                    <div className="grid gap-3 xl:grid-cols-2">
                      {selectedRecord.contactMethods.emails.map((email) => (
                        <div key={email.id} className="rounded-2xl border border-slate-200 bg-white p-4">
                          <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                            <div className="min-w-0">
                              <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">{email.label ?? "Correo electrónico"}</p>
                              <p className="mt-2 break-words text-lg font-semibold text-scs-blueDark [overflow-wrap:anywhere]">
                                {email.address}
                              </p>
                            </div>
                            <div className="flex flex-wrap gap-2 shrink-0">
                              {email.isPrimary ? (
                                <span className="rounded-full bg-scs-mist px-3 py-1.5 text-xs font-semibold text-scs-blueDark">
                                  Principal
                                </span>
                              ) : null}
                            </div>
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {(selectedRecord.contactMethods.socials ?? []).length > 0 && (
                  <div className="space-y-3">
                    <div className="flex items-center justify-between gap-3">
                      <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Redes sociales</p>
                      <p className="text-xs font-medium text-slate-600">
                        {(selectedRecord.contactMethods.socials ?? []).length}{" "}
                        {(selectedRecord.contactMethods.socials ?? []).length === 1 ? "disponible" : "disponibles"}
                      </p>
                    </div>
                    <div className="grid gap-3 xl:grid-cols-2">
                      {(selectedRecord.contactMethods.socials ?? []).map((social) => (
                        <div key={social.id} className="rounded-2xl border border-slate-200 bg-white p-4">
                          <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                            <div className="min-w-0">
                              <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">
                                {social.label ?? socialPlatformLabels[social.platform]}
                              </p>
                              <p className="mt-2 break-words text-base font-semibold text-scs-blueDark [overflow-wrap:anywhere]">
                                {social.handle ?? social.url ?? "—"}
                              </p>
                            </div>
                            <div className="flex flex-wrap gap-2 shrink-0">
                              {social.isPrimary ? (
                                <span className="rounded-full bg-scs-mist px-3 py-1.5 text-xs font-semibold text-scs-blueDark">
                                  Principal
                                </span>
                              ) : null}
                            </div>
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {(selectedRecord.customFields ?? []).length > 0 && (
                  <div className="rounded-2xl border border-slate-200 bg-white p-5">
                    <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Campos personalizados</p>
                    <dl className="mt-3 grid gap-3 sm:grid-cols-2">
                      {selectedRecord.customFields!.map((field) => (
                        <div key={field.id} className="min-w-0 rounded-xl bg-slate-50 px-3 py-2">
                          <dt className="text-xs font-semibold text-slate-600">{field.key}</dt>
                          <dd className="mt-1 break-words text-sm font-medium leading-6 text-slate-800 [overflow-wrap:anywhere]">
                            {field.value}
                          </dd>
                        </div>
                      ))}
                    </dl>
                  </div>
                )}

                {selectedRecord.notes && (
                  <div className="rounded-2xl border border-slate-200 bg-slate-50/80 p-5">
                    <p className="text-xs font-semibold uppercase tracking-[0.18em] text-slate-500">Notas</p>
                    <p className="mt-3 break-words whitespace-pre-wrap text-sm font-medium leading-6 text-slate-800 [overflow-wrap:anywhere]">
                      {selectedRecord.notes}
                    </p>
                  </div>
                )}

              </div>
            ) : (
              <div className="flex h-64 flex-col items-center justify-center text-center">
                <div className="rounded-full bg-slate-50 p-4 mb-4">
                  <svg aria-hidden="true" className="h-8 w-8 text-slate-400" fill="none" viewBox="0 0 24 24" stroke="currentColor">
                    <path strokeLinecap="round" strokeLinejoin="round" strokeWidth={1.5} d="M15 15l-2 5L9 9l11 4-5 2zm0 0l5 5M7.188 2.239l.777 2.897M5.136 7.965l-2.898-.777M13.95 4.05l-2.122 2.122m-5.657 5.656l-2.12 2.122" />
                  </svg>
                </div>
                <p className="text-base font-medium text-slate-600">Selecciona un registro</p>
                <p className="mt-1 text-sm text-slate-500">Haz clic en un resultado de la lista para ver su detalle.</p>
              </div>
            )}
          </div>
        </section>
      </div>
    </section>
  );
};
