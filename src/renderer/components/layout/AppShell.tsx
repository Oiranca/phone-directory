import type { CSSProperties, PropsWithChildren } from "react";
import { useEffect, useRef } from "react";
import { useNavigate, useLocation } from "react-router";
import { useAppStore } from "../../store/useAppStore";
import { AgendaServiceRail } from "./AgendaServiceRail";
import { TopNav } from "./TopNav";

/**
 * CSS custom property name exposing the app header's rendered height,
 * kept in sync via ResizeObserver below. Pages (e.g. DirectoryPage) read this
 * to position their own sticky elements directly below the header without
 * hardcoding a breakpoint-specific offset.
 */
export const APP_HEADER_HEIGHT_CSS_VAR = "--app-header-height";

// Gap between header entries: today's compact 2px up to a 1024px window, growing with the
// width and capped at 32px on very wide screens, so 1024px keeps the bar on one row.
const HEADER_ENTRY_GAP = "clamp(0.125rem, calc((100vw - 64rem) / 40), 2rem)";

// The HA mark is pinned to the window's left edge (16px), outside the centered container.
// The container keeps room for it (56px) only while the window is too narrow to leave that margin.
const HEADER_CONTENT_PADDING_LEFT = "max(1.5rem, calc(3.5rem - max(0px, (100vw - 80rem) / 2)))";

/**
 * Renders the last-import watermark as the date `DD-MM-YYYY`.
 * Returns null for an invalid/empty timestamp so the header text is hidden
 * entirely rather than showing a placeholder like "never" or "N/A".
 */
const formatLastImportedAt = (value: string | undefined): string | null => {
  if (!value) {
    return null;
  }

  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return null;
  }

  const pad = (n: number) => String(n).padStart(2, "0");
  const day = pad(date.getDate());
  const month = pad(date.getMonth() + 1);
  const year = date.getFullYear();

  return `${day}-${month}-${year}`;
};

// Alt+N shortcut → route mapping. Documented in docs/KEYBOARD_SHORTCUTS.md;
// intentionally decoupled from the visual item order of TopNav (Configuración
// is last but keeps its historical Alt+3 binding).
const shortcutRoutes: Record<string, string> = {
  Digit1: "/",
  Numpad1: "/",
  Digit2: "/contacts/new",
  Numpad2: "/contacts/new",
  Digit3: "/settings",
  Numpad3: "/settings",
  Digit4: "/beeper",
  Numpad4: "/beeper"
};

const isTextEntryElement = (target: EventTarget | null) => {
  if (!(target instanceof HTMLElement)) {
    return false;
  }

  if (target.isContentEditable) {
    return true;
  }

  const tagName = target.tagName.toLowerCase();
  return tagName === "input" || tagName === "textarea" || tagName === "select";
};

const clickKeyboardCancelTarget = () => {
  const cancelTarget = document.querySelector<HTMLElement>("[data-keyboard-cancel]");
  cancelTarget?.click();
};

const submitKeyboardForm = () => {
  const form = document.querySelector<HTMLFormElement>("form[data-keyboard-submit]");
  form?.requestSubmit();
};

interface AppShellProps extends PropsWithChildren {
  isRecoveryMode?: boolean;
  navigationDisabled?: boolean;
}

export const AppShell = ({ children, isRecoveryMode = false, navigationDisabled = false }: AppShellProps) => {
  const navigate = useNavigate();
  const location = useLocation();
  const lastImportedAtLabel = useAppStore((state) => formatLastImportedAt(state.settings?.lastImportedAt));
  const headerRef = useRef<HTMLElement>(null);

  // T1: move focus to #main-content on route change so keyboard users
  // land at the top of the new page content instead of retaining stale focus.
  useEffect(() => {
    const main = document.getElementById("main-content");
    // A page that autofocused its own search field already moved focus into
    // <main> (child effects run before this one); do not pull it back out.
    if (main && !main.contains(document.activeElement)) {
      main.focus();
    }
  }, [location.pathname]);

  // Keep --app-header-height in sync with the header's real rendered
  // height (it varies as nav wraps to 2 rows on narrow viewports, or the
  // recovery banner appears/disappears). Consumers (DirectoryPage's sticky
  // filter bar) read this instead of a hardcoded per-breakpoint offset.
  // Guarded for environments without ResizeObserver (e.g. jsdom in tests) —
  // the CSS var simply stays unset there, which is harmless (calc() falls
  // back to the provided default of 0px at each call site).
  useEffect(() => {
    const headerEl = headerRef.current;
    if (!headerEl || typeof ResizeObserver === "undefined") {
      return;
    }

    const applyHeight = () => {
      document.documentElement.style.setProperty(APP_HEADER_HEIGHT_CSS_VAR, `${headerEl.getBoundingClientRect().height}px`);
    };

    applyHeight();
    const observer = new ResizeObserver(applyHeight);
    observer.observe(headerEl);

    return () => observer.disconnect();
  }, [isRecoveryMode]);

  useEffect(() => {
    if (isRecoveryMode) {
      return;
    }

    const handleKeyDown = (event: KeyboardEvent) => {
      const isModifierShortcut = event.metaKey || event.ctrlKey;
      const key = event.key.toLowerCase();

      const shortcutRoute = shortcutRoutes[event.code];
      if (event.altKey && shortcutRoute && !isTextEntryElement(event.target)) {
        event.preventDefault();
        if (navigationDisabled) {
          return;
        }
        navigate(shortcutRoute);
        return;
      }

      if (isModifierShortcut && key === "n") {
        event.preventDefault();
        if (navigationDisabled) {
          return;
        }
        // Ctrl/Cmd+N always jumps to "Nuevo registro", but some pages (e.g. Beepers'
        // inline create/edit form, or an existing contact being edited) keep unsaved
        // work in local component state that isn't tied to the URL and has no
        // dirty-check guard yet. Reuse the same `[data-keyboard-cancel]` marker the
        // Escape shortcut already relies on to detect "there is an open form on this
        // screen right now" and suppress the navigation in that case instead of
        // silently discarding it. When no such form is open, the shortcut behaves as
        // before and navigates immediately.
        const hasOpenForm = document.querySelector<HTMLElement>("[data-keyboard-cancel]");
        if (hasOpenForm) {
          return;
        }

        navigate("/contacts/new");
        return;
      }

      if (isModifierShortcut && key === "s") {
        const form = document.querySelector<HTMLFormElement>("form[data-keyboard-submit]");
        if (form) {
          event.preventDefault();
          submitKeyboardForm();
        }
        return;
      }

      // Search shortcut: "/" outside text entry, or Ctrl/Cmd+K anywhere. Matched on
      // `event.key` (not the physical key) so it follows the active keyboard layout,
      // and skipped during IME composition, which reports key "Process".
      const isSlashSearch = event.key === "/" && !event.ctrlKey && !event.metaKey && !event.altKey && !isTextEntryElement(event.target);
      const isModifierSearch = isModifierShortcut && !event.altKey && key === "k";
      if ((isSlashSearch || isModifierSearch) && !event.isComposing && !document.querySelector("dialog[open]")) {
        // Focus the search input of the CURRENT page (T9): use data-page-search attribute first,
        // then fall back to known page-specific IDs. A page without a search ignores the
        // shortcut: navigating away could discard unsaved work (dirty settings, a staged import).
        const searchInput =
          (document.querySelector<HTMLInputElement>("[data-page-search]")) ??
          (document.getElementById("directory-search") as HTMLInputElement | null) ??
          (document.getElementById("beeper-search") as HTMLInputElement | null);
        if (searchInput) {
          event.preventDefault();
          searchInput.focus();
        }
        return;
      }

      if (event.key === "Escape" && !isTextEntryElement(event.target)) {
        const cancelTarget = document.querySelector<HTMLElement>("[data-keyboard-cancel]");
        if (cancelTarget) {
          event.preventDefault();
          clickKeyboardCancelTarget();
        }
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isRecoveryMode, navigationDisabled, navigate]);

  return (
    <div className="min-h-screen bg-gradient-to-br from-scs-mist via-white to-slate-100 text-scs-ink">
      <a
        href="#main-content"
        className="sr-only left-4 top-4 z-[60] rounded-full bg-scs-blue px-4 py-2 text-sm font-semibold text-white focus:not-sr-only focus:fixed"
      >
        Saltar al contenido principal
      </a>
      <header ref={headerRef} className="relative z-40 border-b border-slate-200 bg-white/95 backdrop-blur sm:sticky sm:top-0">
        {/* Decorative brand mark, pinned to the window's left edge. */}
        <div aria-hidden="true" className="absolute left-4 top-2 flex h-8 w-8 items-center justify-center rounded-lg bg-scs-blue text-[11px] font-bold text-white">
          HA
        </div>
        <div className="mx-auto flex max-w-7xl flex-col gap-3 py-2 pr-4 sm:pr-6" style={{ paddingLeft: HEADER_CONTENT_PADDING_LEFT }}>
          <div
            className="flex min-h-8 flex-wrap items-center gap-y-0.5"
            style={{ "--nav-gap": HEADER_ENTRY_GAP, columnGap: "var(--nav-gap)" } as CSSProperties}
          >
            {/* Primary navigation is hidden in recovery mode: the directory is
                locked and there is nowhere to navigate to until recovery completes. */}
            {!isRecoveryMode && <TopNav disabled={navigationDisabled} />}
            {isRecoveryMode ? (
              <div className="ml-auto inline-flex w-fit rounded-full bg-scs-yellow px-3 py-1.5 text-sm font-semibold text-scs-blueDark shadow-xs">
                Recuperación
              </div>
            ) : lastImportedAtLabel ? (
              <p className="w-fit shrink-0 pl-2 text-xs font-medium text-slate-500">
                Actualizado {lastImportedAtLabel}
              </p>
            ) : null}
          </div>
          {isRecoveryMode ? (
            <div className="rounded-2xl border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950">
              El directorio está bloqueado hasta importar una copia JSON válida o restablecer el directorio vacío.
            </div>
          ) : null}
        </div>
      </header>
      <div className="flex min-h-[calc(100vh-var(--app-header-height,0px))] flex-col sm:flex-row">
        {/* The Agenda page is the only one with the service list: a left rail from sm up, stacked above the page below it. */}
        {!isRecoveryMode && location.pathname === "/" && <AgendaServiceRail disabled={navigationDisabled} />}
        <main
          id="main-content"
          tabIndex={-1}
          // `<main>` receives programmatic focus on every route change
          // (T1, above) purely so assistive tech announces the new page — it must
          // NOT show the shared `focus-ring` visual treatment. Since this element's
          // height is bounded to (almost exactly) the viewport, that ring's
          // left/right edges rendered as two full-viewport-height vertical blue
          // lines flanking the page on every load. `focus:outline-hidden` alone still
          // suppresses the native focus outline without introducing a visible ring.
          className="mx-auto w-full min-w-0 max-w-7xl flex-1 px-4 py-5 focus:outline-hidden sm:px-6 sm:py-6 lg:px-8 lg:py-8"
        >
          {children}
        </main>
      </div>
    </div>
  );
};
