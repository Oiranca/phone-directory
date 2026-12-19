import type { PropsWithChildren } from "react";
import { useEffect, useRef } from "react";
import { useNavigate, useLocation } from "react-router";
import { useAppStore } from "../../store/useAppStore";
import { NavRail } from "./NavRail";

/**
 * CSS custom property name exposing the app header's rendered height,
 * kept in sync via ResizeObserver below. Pages (e.g. DirectoryPage) read this
 * to position their own sticky elements directly below the header without
 * hardcoding a breakpoint-specific offset.
 */
export const APP_HEADER_HEIGHT_CSS_VAR = "--app-header-height";

/**
 * Renders the last-import watermark as `DD-MM-YYYY HH:mm`.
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
  const hours = pad(date.getHours());
  const minutes = pad(date.getMinutes());

  return `${day}-${month}-${year} ${hours}:${minutes}`;
};

// Alt+N shortcut → route mapping. Documented in docs/KEYBOARD_SHORTCUTS.md;
// intentionally decoupled from NavRail's visual item order (Configuración is
// pinned to the bottom of the rail but keeps its historical Alt+3 binding).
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
        event.preventDefault();
        // Focus the search input of the CURRENT page (T9): use data-page-search attribute first,
        // then fall back to known page-specific IDs.
        const searchInput =
          (document.querySelector<HTMLInputElement>("[data-page-search]")) ??
          (document.getElementById("directory-search") as HTMLInputElement | null) ??
          (document.getElementById("beeper-search") as HTMLInputElement | null);
        if (searchInput) {
          searchInput.focus();
          return;
        }
        // This page has no search: go to Agenda, whose search autofocuses on open.
        // Same guard as Ctrl/Cmd+N so an open form's unsaved work is not discarded.
        if (navigationDisabled || document.querySelector("[data-keyboard-cancel]")) {
          return;
        }
        navigate("/");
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
      <div className="flex min-h-screen">
        {/* Primary navigation lives in the icon rail, docked to the left. It
            is hidden in recovery mode, matching the previous top-nav's
            behavior (the directory is locked and there's nowhere to
            navigate to until recovery completes). */}
        {!isRecoveryMode && <NavRail disabled={navigationDisabled} />}
        <div className="flex min-w-0 flex-1 flex-col pb-[var(--nav-rail-height,72px)] sm:pb-0">
          <header ref={headerRef} className="sticky top-0 z-40 border-b border-slate-200 bg-white/95 backdrop-blur">
            <div className="mx-auto flex max-w-7xl flex-col gap-5 px-4 py-4 sm:px-6 lg:px-8">
              <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
                <div className="min-w-0">
                  <p className="text-[11px] font-semibold uppercase tracking-[0.24em] text-scs-blue">Agenda Hospitalaria</p>
                </div>
                {isRecoveryMode ? (
                  <div className="inline-flex w-fit rounded-full bg-scs-yellow px-3 py-1.5 text-sm font-semibold text-scs-blueDark shadow-xs">
                    Recuperación
                  </div>
                ) : lastImportedAtLabel ? (
                  <p className="w-fit text-xs font-medium text-slate-500">
                    Última actualización: {lastImportedAtLabel}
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
            className="mx-auto w-full max-w-7xl px-4 py-5 focus:outline-hidden sm:px-6 sm:py-6 lg:px-8 lg:py-8"
          >
            {children}
          </main>
        </div>
      </div>
    </div>
  );
};
