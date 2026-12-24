import { useState } from "react";
import type { MouseEvent } from "react";
import { Link, useSearchParams } from "react-router";
import { useRovingTabIndex } from "../../hooks/useRovingTabIndex";
import { DIRECTORY_INDEX_ITEMS, SERVICE_LINK_STATE, SERVICE_SEARCH_PARAM } from "../../services/directory-index";

const linkClasses =
  "focus-ring block rounded-md px-2 py-1 text-xs leading-snug break-words transition-colors";
const activeClasses = "bg-white/10 font-semibold text-white underline underline-offset-2";
const inactiveClasses = "text-slate-200 hover:text-white";
const disabledClasses = "cursor-not-allowed text-white/40";

const itemIds = DIRECTORY_INDEX_ITEMS.map((item) => item.slug);

// The Agenda page's service index: a sticky left rail from sm up and, below sm,
// the same list stacked above the page in two columns. One Tab stop; Arrow
// Up/Down and Home/End move between the links, and each link opens that
// service's read-only modal through the URL.
export const AgendaServiceRail = ({ disabled = false }: { disabled?: boolean }) => {
  const [searchParams] = useSearchParams();
  const activeSlug = searchParams.get(SERVICE_SEARCH_PARAM);
  const [tabStopSlug, setTabStopSlug] = useState(itemIds[0]!);
  const handleKeyDown = useRovingTabIndex({ enableHomeEnd: true });

  return (
    <nav
      aria-label="Servicios de la agenda"
      data-service-rail
      className="bg-scs-ink px-4 py-3 sm:sticky sm:top-[var(--app-header-height,0px)] sm:h-[calc(100vh-var(--app-header-height,0px))] sm:w-[208px] sm:shrink-0 sm:overflow-y-auto sm:overflow-x-hidden sm:px-[10px] sm:py-[14px]"
    >
      {/* -m-1/p-1 give the 4px focus ring room inside the scroll box without moving anything. */}
      <ul
        role="list"
        onKeyDown={(event) =>
          handleKeyDown(event, {
            itemIds,
            fallbackId: tabStopSlug,
            dataAttribute: "data-service-link",
            onNavigate: (slug) => {
              setTabStopSlug(slug);
              event.currentTarget.querySelector<HTMLElement>(`[data-service-link="${slug}"]`)?.focus();
            }
          })
        }
        className="-m-1 grid grid-cols-2 gap-x-2 gap-y-0.5 p-1 sm:flex sm:flex-col"
      >
        {DIRECTORY_INDEX_ITEMS.map((item) => {
          const isActive = item.slug === activeSlug;
          return (
            <li key={item.slug}>
              <Link
                to={{ pathname: "/", search: `?${SERVICE_SEARCH_PARAM}=${item.slug}` }}
                state={SERVICE_LINK_STATE}
                data-service-link={item.slug}
                aria-current={isActive ? "true" : undefined}
                aria-disabled={disabled || undefined}
                tabIndex={disabled || item.slug !== tabStopSlug ? -1 : 0}
                onFocus={() => setTabStopSlug(item.slug)}
                onClick={(event: MouseEvent<HTMLAnchorElement>) => {
                  if (disabled) event.preventDefault();
                }}
                className={[linkClasses, disabled ? disabledClasses : isActive ? activeClasses : inactiveClasses].join(" ")}
              >
                {item.label}
              </Link>
            </li>
          );
        })}
      </ul>
    </nav>
  );
};
