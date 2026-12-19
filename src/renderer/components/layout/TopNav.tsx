import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import type { KeyboardEvent, MouseEvent } from "react";
import { NavLink, useLocation } from "react-router";
import { useAppStore } from "../../store/useAppStore";
import { DIRECTORY_CENTER_DESTINATIONS } from "../../services/directory-centers";

interface NavItem {
  to: string;
  label: string;
  title: string;
  /** Alt+N shortcut handled by AppShell; mirrored in the title and aria-keyshortcuts. */
  shortcut?: string;
}

const agendaNavItem: NavItem = { to: "/", label: "Agenda", title: "Agenda — Alt+1", shortcut: "Alt+1" };

const centerNavItems: NavItem[] = DIRECTORY_CENTER_DESTINATIONS.filter((center) => center.id !== "hugcdn").map((center) => ({
  to: `/centers/${center.id}`,
  label: center.label,
  title: center.title
}));

const getCenterNavItem = (id: string) => {
  const item = centerNavItems.find((center) => center.to === `/centers/${id}`);
  if (!item) throw new Error(`Missing navigation item for ${id}`);
  return item;
};

const buscasNavItem: NavItem = { to: "/beeper", label: "Buscas", title: "Buscas — Alt+4", shortcut: "Alt+4" };

const usmItems: NavItem[] = ["usm-canalejas", "usm-casa-del-mar", "usm-costa-ayala", "usm-la-feria"].map((id) => {
  const item = getCenterNavItem(id);
  return { ...item, label: `USM · ${item.label.replace("Unidad de Salud Mental de ", "")}` };
});

interface NavGroup {
  label: string;
  items: NavItem[];
}

// Two direct links, then one dropdown per group of centers (a dropdown only
// where a group has more than one entry), then the actions.
const directItems: NavItem[] = [agendaNavItem, buscasNavItem];
const navGroups: NavGroup[] = [
  {
    label: "Otros centros",
    items: [
      { ...getCenterNavItem("hospital-polivalente"), label: "Polivalente" },
      getCenterNavItem("hjci"),
      getCenterNavItem("hsrg"),
      getCenterNavItem("cae-arucas"),
      getCenterNavItem("cae-galdar")
    ]
  },
  { label: "Centros de salud", items: [getCenterNavItem("health-centers"), getCenterNavItem("local-clinics")] },
  { label: "Salud mental", items: usmItems }
];

// The three actions close the list, aligned to the right of the bar and set apart from the centers.
const actionItems: NavItem[] = [
  { to: "/contacts/new", label: "Nuevo registro", title: "Nuevo registro — Alt+2", shortcut: "Alt+2" },
  { to: "/beeper/new", label: "Gestión Buscas", title: "Gestión Buscas" },
  { to: "/settings", label: "Configuración", title: "Configuración — Alt+3", shortcut: "Alt+3" }
];

// Every label the navigation shows, so other features can avoid duplicating one.
export const NAV_LABELS: readonly string[] = [
  ...directItems.map((item) => item.label),
  ...navGroups.flatMap((group) => [group.label, ...group.items.map((item) => item.label)]),
  ...actionItems.map((item) => item.label)
];

const itemClasses =
  "focus-ring inline-flex min-h-7 items-center gap-1.5 rounded-lg px-1.5 py-1 text-xs font-semibold leading-tight transition-colors motion-reduce:transition-none";
// The active entry (and an active dropdown trigger) has no fill: a 2px blue underline under the label, darker text.
const activeClasses = "text-scs-blueDark underline decoration-scs-blue decoration-2 underline-offset-4";
const inactiveClasses = "text-slate-600 hover:bg-slate-100 hover:text-scs-blueDark";
const disabledClasses = "cursor-not-allowed text-slate-400";

const TopNavLink = ({ item, disabled = false, inPanel = false, onSelect }: { item: NavItem; disabled?: boolean; inPanel?: boolean; onSelect?: () => void }) => {
  const setQuery = useAppStore((state) => state.setQuery);
  // A text mark (not colour alone) on Configuración while an automatic backup failure is pending.
  const hasBackupAlert = useAppStore((state) => state.autoBackupFailure !== null) && item.to === "/settings";
  const clearsSearch = item.to === "/" || item.to.startsWith("/centers/") || item.to === "/beeper";

  const handleClick = (event: MouseEvent<HTMLAnchorElement>) => {
    if (disabled) {
      event.preventDefault();
      return;
    }
    if (clearsSearch) setQuery("");
    onSelect?.();
  };

  return (
    <NavLink
      to={item.to}
      end={item.to === "/beeper"}
      title={
        disabled
          ? `${item.title} — No disponible durante la migración`
          : hasBackupAlert
            ? `${item.title} — aviso de copia`
            : item.title
      }
      aria-keyshortcuts={item.shortcut}
      aria-disabled={disabled || undefined}
      aria-label={disabled ? `${item.label} no disponible durante la migración` : hasBackupAlert ? `${item.label}, aviso de copia` : undefined}
      tabIndex={disabled ? -1 : undefined}
      onClick={handleClick}
      // Disabled only blocks and dims: the current page keeps its active style.
      className={({ isActive }) =>
        [itemClasses, inPanel ? "w-full" : "", isActive ? activeClasses : disabled ? disabledClasses : inactiveClasses, disabled ? "cursor-not-allowed" : ""].join(" ")
      }
    >
      <span className={hasBackupAlert ? "whitespace-nowrap" : undefined}>{item.label}</span>
      {hasBackupAlert && !disabled && (
        <span aria-hidden="true" data-backup-alert className="flex h-5 min-w-5 shrink-0 items-center justify-center rounded-full bg-scs-yellow px-1 text-xs font-bold leading-none text-scs-blueDark">
          !
        </span>
      )}
    </NavLink>
  );
};

const ChevronIcon = ({ open }: { open: boolean }) => (
  <svg aria-hidden="true" viewBox="0 0 20 20" className={`h-3.5 w-3.5 shrink-0 transition-transform motion-reduce:transition-none ${open ? "rotate-180" : ""}`} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
    <path d="m5 8 5 5 5-5" />
  </svg>
);

const PANEL_WIDTH_PX = 224;
const VIEWPORT_MARGIN_PX = 8;

interface TopNavGroupProps {
  group: NavGroup;
  disabled: boolean;
  isOpen: boolean;
  onOpenChange: (open: boolean) => void;
}

// Disclosure group: a button toggles a panel of real links. Closes on Escape
// (focus returns to the button), on a click outside, when a link is chosen, and
// when focus leaves the group.
const TopNavGroup = ({ group, disabled, isOpen, onOpenChange }: TopNavGroupProps) => {
  const { pathname } = useLocation();
  const panelId = useId();
  const triggerRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLUListElement>(null);
  const focusFirstOnOpen = useRef(false);
  // Horizontal offset of the panel from its trigger, so it never leaves the viewport.
  const [panelOffset, setPanelOffset] = useState(0);
  const isActive = group.items.some((item) => item.to === pathname);

  useEffect(() => {
    if (!isOpen) return;
    const closeOnOutsidePointer = (event: globalThis.MouseEvent) => {
      if (!triggerRef.current?.parentElement?.contains(event.target as Node)) onOpenChange(false);
    };
    document.addEventListener("mousedown", closeOnOutsidePointer);
    return () => document.removeEventListener("mousedown", closeOnOutsidePointer);
  }, [isOpen, onOpenChange]);

  useEffect(() => {
    if (isOpen && focusFirstOnOpen.current) {
      panelRef.current?.querySelector<HTMLElement>("a")?.focus();
    }
    focusFirstOnOpen.current = false;
  }, [isOpen]);

  const open = () => onOpenChange(true);

  // Align the panel with its trigger, clamped to the viewport margins (recomputed while open and on resize).
  useLayoutEffect(() => {
    if (!isOpen) return;
    const place = () => {
      const { left } = triggerRef.current!.getBoundingClientRect();
      // clientWidth excludes a vertical scrollbar, which the panel must not slide under.
      const viewportWidth = Math.min(window.innerWidth, document.documentElement.clientWidth || window.innerWidth);
      const width = Math.min(PANEL_WIDTH_PX, viewportWidth - 2 * VIEWPORT_MARGIN_PX);
      const clamped = Math.max(VIEWPORT_MARGIN_PX, Math.min(left, viewportWidth - VIEWPORT_MARGIN_PX - width));
      setPanelOffset(clamped - left);
    };
    place();
    window.addEventListener("resize", place);
    return () => window.removeEventListener("resize", place);
  }, [isOpen]);

  const handleTriggerKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === "ArrowDown" && !disabled) {
      event.preventDefault();
      focusFirstOnOpen.current = true;
      if (isOpen) panelRef.current?.querySelector<HTMLElement>("a")?.focus();
      else open();
    }
  };

  return (
    <li
      className="relative"
      onKeyDown={(event) => {
        if (event.key === "Escape" && isOpen) {
          event.stopPropagation();
          onOpenChange(false);
          triggerRef.current?.focus();
        }
      }}
      onBlur={(event) => {
        // A null relatedTarget (WebKit does not focus buttons on click) must not close the panel.
        const next = event.relatedTarget as Node | null;
        if (next && !event.currentTarget.contains(next)) onOpenChange(false);
      }}
    >
      <button
        ref={triggerRef}
        type="button"
        aria-expanded={isOpen}
        aria-controls={panelId}
        aria-current={isActive ? "true" : undefined}
        aria-disabled={disabled || undefined}
        aria-label={disabled ? `${group.label} no disponible durante la migración` : undefined}
        title={disabled ? `${group.label} — No disponible durante la migración` : undefined}
        tabIndex={disabled ? -1 : undefined}
        onClick={() => {
          if (disabled) return;
          if (isOpen) onOpenChange(false);
          else open();
        }}
        onKeyDown={handleTriggerKeyDown}
        className={[itemClasses, isActive ? activeClasses : disabled ? disabledClasses : inactiveClasses, disabled ? "cursor-not-allowed" : ""].join(" ")}
      >
        {group.label}
        <ChevronIcon open={isOpen} />
      </button>
      {isOpen && !disabled && (
        <ul
          ref={panelRef}
          id={panelId}
          role="list"
          // Focusable by click only, so a click on the panel's padding keeps focus inside the group (and Escape still works).
          tabIndex={-1}
          style={{ left: panelOffset }}
          className="absolute top-full z-50 mt-1 w-56 focus:outline-hidden max-w-[calc(100vw-1rem)] rounded-xl border border-slate-200 bg-white p-1 shadow-panel"
        >
          {group.items.map((item) => (
            <li key={item.to}>
              <TopNavLink
                item={item}
                inPanel
                onSelect={() => {
                  // Re-choosing the current page would otherwise leave focus on <body> once the panel unmounts.
                  triggerRef.current?.focus();
                  onOpenChange(false);
                }}
              />
            </li>
          ))}
        </ul>
      )}
    </li>
  );
};

// Primary navigation. `contents` lets the entries share the header's wrapping
// row with the brand mark and the last-update label, so the bar uses as few
// rows as possible.
export const TopNav = ({ disabled = false }: { disabled?: boolean }) => {
  const [openGroup, setOpenGroup] = useState<string | null>(null);

  // Disabling navigation closes any open group (and re-enabling does not reopen it).
  useEffect(() => {
    if (disabled) setOpenGroup(null);
  }, [disabled]);

  return (
    <nav aria-label="Navegación principal" className="contents">
      <ul role="list" className="contents">
        {directItems.map((item) => (
          <li key={item.to}>
            <TopNavLink item={item} disabled={disabled} />
          </li>
        ))}
        {navGroups.map((group) => (
          <TopNavGroup
            key={group.label}
            group={group}
            disabled={disabled}
            isOpen={openGroup === group.label}
            onOpenChange={(open) => setOpenGroup((current) => (open ? group.label : current === group.label ? null : current))}
          />
        ))}
        {/* One flex item, so the actions wrap together and stay right-aligned instead of splitting across rows. */}
        <li className="ml-auto">
          <ul role="list" className="flex flex-wrap items-center gap-x-[var(--nav-gap,0.125rem)]">
            <li aria-hidden="true" className="mr-1 h-5 w-px bg-slate-300" />
            {actionItems.map((item) => (
              <li key={item.to}>
                <TopNavLink item={item} disabled={disabled} />
              </li>
            ))}
          </ul>
        </li>
      </ul>
    </nav>
  );
};
