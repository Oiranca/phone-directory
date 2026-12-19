/** Value for `aria-keyshortcuts` on a page search field; mirrors the handler in AppShell. */
export const SEARCH_ARIA_KEYSHORTCUTS = "/ Control+K Meta+K";

/**
 * Visible cue that "/" jumps to the search field. Place it inside a `relative`
 * wrapper around the input; screen readers get the shortcut through
 * `aria-keyshortcuts` on the input, so the text itself is hidden from them.
 */
export const SearchShortcutHint = () => (
  <span
    aria-hidden="true"
    className="pointer-events-none absolute right-4 top-1/2 -translate-y-1/2 rounded-lg border border-slate-300 bg-white px-2 py-1 text-xs font-medium text-slate-600"
  >
    / para buscar
  </span>
);
