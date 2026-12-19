import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { FormEvent } from "react";
import { MemoryRouter, useLocation } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";
import { AppShell } from "./AppShell";
import { useAppStore } from "../../store/useAppStore";

const future = { v7_startTransition: true, v7_relativeSplatPath: true } as const;

const renderShell = (props: { isRecoveryMode?: boolean; navigationDisabled?: boolean } = {}, initialEntries = ["/"]) =>
  render(
    <MemoryRouter initialEntries={initialEntries} future={future}>
      <AppShell {...props}>
        <div>child</div>
      </AppShell>
    </MemoryRouter>
  );

const LocationProbe = () => {
  const location = useLocation();
  return <p data-testid="location">{location.pathname}</p>;
};

afterEach(() => {
  cleanup();
  // Reset settings so the last-import watermark test's setState()
  // doesn't leak into subsequent tests in this file.
  useAppStore.setState({ settings: null });
});

describe("AppShell — default mode", () => {
  it("reserves the measured mobile rail height", () => {
    renderShell();

    expect(screen.getByRole("main").parentElement).toHaveClass("pb-[var(--nav-rail-height,72px)]");
  });

  it("renders nav without a standalone duplicates link", () => {
    renderShell();
    const nav = screen.getByRole("navigation", { name: "Navegación principal" });
    expect(nav).toBeInTheDocument();
    expect(screen.getAllByRole("link", { name: "Agenda" })[0]).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Nuevo registro" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Gestión Buscas" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Configuración" })).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Duplicados" })).not.toBeInTheDocument();
    // "Importar/Exportar" was folded into Configuración; the tab no longer exists.
    expect(screen.queryByRole("link", { name: "Importar/Exportar" })).not.toBeInTheDocument();
  });

  it("nav links have correct hrefs", () => {
    renderShell();
    expect(screen.getAllByRole("link", { name: "Agenda" })[0]).toHaveAttribute("href", "/");
    expect(screen.getByRole("link", { name: "Nuevo registro" })).toHaveAttribute("href", "/contacts/new");
    expect(screen.getByRole("link", { name: "Gestión Buscas" })).toHaveAttribute("href", "/beeper/new");
    expect(screen.getByRole("link", { name: "Configuración" })).toHaveAttribute("href", "/settings");
  });

  it("nav links expose keyboard shortcut hint via title attribute", () => {
    renderShell();
    expect(screen.getAllByRole("link", { name: "Agenda" })[0]).toHaveAttribute("title", "Agenda — Alt+1");
    expect(screen.getByRole("link", { name: "Nuevo registro" })).toHaveAttribute("title", "Nuevo registro — Alt+2");
    expect(screen.getByRole("link", { name: "Configuración" })).toHaveAttribute("title", "Configuración — Alt+3");
    expect(screen.getAllByRole("link", { name: "Buscas" })[0]).toHaveAttribute("title", "Buscas — Alt+4");
    expect(screen.getByRole("link", { name: "Gestión Buscas" })).toHaveAttribute("title", "Gestión Buscas");
  });

  it("nav links keep the shared focus visibility class", () => {
    renderShell();
    expect(screen.getAllByRole("link", { name: "Agenda" })[0]).toHaveClass("focus-ring");
    expect(screen.getByRole("link", { name: "Configuración" })).toHaveClass("focus-ring");
  });

  // The "Local" badge and the big serif "Agenda" heading were removed —
  // only the "AGENDA HOSPITALARIA" eyebrow remains, plus a last-import
  // watermark shown in the badge's place once an import has happened.
  it("does not show a 'Local' badge", () => {
    renderShell();
    expect(screen.queryByText("Local")).not.toBeInTheDocument();
  });

  it("header shows the 'AGENDA HOSPITALARIA' eyebrow, no 'Agenda' heading, and never mentions 'MVP'", () => {
    renderShell();
    const header = screen.getByRole("banner");
    expect(screen.getByText("Agenda Hospitalaria")).toBeInTheDocument();
    expect(screen.queryByRole("heading", { level: 1 })).not.toBeInTheDocument();
    expect(header.textContent).not.toMatch(/MVP/i);
  });

  it("hides the last-import watermark when no import has ever happened", () => {
    renderShell();
    expect(screen.queryByText(/Última actualización/)).not.toBeInTheDocument();
  });

  it("shows the last-import watermark as DD-MM-YYYY HH:mm once an import has happened", () => {
    useAppStore.setState({
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false },
        lastImportedAt: "2026-06-15T09:05:00.000Z"
      } as never
    });

    renderShell();

    // Locale-independent: build the expected label from the same Date the
    // component parses, so this test is stable regardless of the CI runner's
    // timezone.
    const date = new Date("2026-06-15T09:05:00.000Z");
    const pad = (n: number) => String(n).padStart(2, "0");
    const expected = `Última actualización: ${pad(date.getDate())}-${pad(date.getMonth() + 1)}-${date.getFullYear()} ${pad(date.getHours())}:${pad(date.getMinutes())}`;

    expect(screen.getByText(expected)).toBeInTheDocument();
  });

  it("does not show recovery banner", () => {
    renderShell();
    expect(
      screen.queryByText(/bloqueado hasta importar/i)
    ).not.toBeInTheDocument();
  });

  it("renders children in main", () => {
    renderShell();
    expect(screen.getByText("child")).toBeInTheDocument();
  });

  it("main route target remains the skip-link anchor", () => {
    renderShell();
    expect(screen.getByRole("main")).toHaveAttribute("id", "main-content");
    expect(screen.getByRole("main")).toHaveAttribute("tabIndex", "-1");
    // main must suppress the native outline (still true) but must NOT
    // use the shared `focus-ring` utility — with the bounded-height layout, that
    // ring rendered as full-viewport-height vertical blue lines on every route
    // change (main.focus() below always sets focus-visible for this container).
    expect(screen.getByRole("main")).toHaveClass("focus:outline-hidden");
    expect(screen.getByRole("main")).not.toHaveClass("focus-ring");
  });

  it("focuses data-page-search input with slash when focus is not in text entry", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <input data-page-search aria-label="Buscar contactos" />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "/" });

    expect(screen.getByLabelText("Buscar contactos")).toHaveFocus();
  });

  it("prefers data-page-search over the directory-search id fallback when both are present", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          {/* data-page-search is the preferred target (current-page search) */}
          <input data-page-search aria-label="Buscar en página actual" />
          {/* id fallback — should NOT receive focus when data-page-search is present */}
          <input id="directory-search" aria-label="Buscar contactos" />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "/" });

    expect(screen.getByLabelText("Buscar en página actual")).toHaveFocus();
    expect(screen.getByLabelText("Buscar contactos")).not.toHaveFocus();
  });

  it("keeps slash as text input when typing in a text field", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <input data-page-search aria-label="Buscar contactos" />
          <input aria-label="Campo activo" />
        </AppShell>
      </MemoryRouter>
    );
    const activeField = screen.getByLabelText("Campo activo");
    activeField.focus();

    fireEvent.keyDown(activeField, { key: "/" });

    expect(activeField).toHaveFocus();
  });

  it.each([
    ["Ctrl+K", { key: "k", ctrlKey: true }],
    ["Cmd+K", { key: "K", metaKey: true }]
  ])("focuses the page search with %s", (_label, init) => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <input data-page-search aria-label="Buscar contactos" />
        </AppShell>
      </MemoryRouter>
    );

    const notPrevented = fireEvent.keyDown(window, init);

    expect(screen.getByLabelText("Buscar contactos")).toHaveFocus();
    expect(notPrevented).toBe(false);
  });

  it("focuses the page search with Ctrl+K even when another text field has focus", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <input data-page-search aria-label="Buscar contactos" />
          <input aria-label="Campo activo" />
        </AppShell>
      </MemoryRouter>
    );
    const activeField = screen.getByLabelText("Campo activo");
    activeField.focus();

    fireEvent.keyDown(activeField, { key: "k", ctrlKey: true });

    expect(screen.getByLabelText("Buscar contactos")).toHaveFocus();
  });

  it("accepts a slash typed with Shift, as on layouts where slash needs it", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <input data-page-search aria-label="Buscar contactos" />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "/", code: "Digit7", shiftKey: true });

    expect(screen.getByLabelText("Buscar contactos")).toHaveFocus();
  });

  it("goes to Agenda when the current page has no search", () => {
    render(
      <MemoryRouter initialEntries={["/settings"]} future={future}>
        <AppShell>
          <LocationProbe />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });

    expect(screen.getByTestId("location")).toHaveTextContent(/^\/$/);
  });

  it("goes to Agenda with slash when the current page has no search", () => {
    render(
      <MemoryRouter initialEntries={["/settings"]} future={future}>
        <AppShell>
          <LocationProbe />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "/" });

    expect(screen.getByTestId("location")).toHaveTextContent(/^\/$/);
  });

  it("does not leave a page with an open form when it has no search", () => {
    render(
      <MemoryRouter initialEntries={["/contacts/new"]} future={future}>
        <AppShell>
          <LocationProbe />
          <button type="button" data-keyboard-cancel>Cancelar</button>
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });

    expect(screen.getByTestId("location")).toHaveTextContent("/contacts/new");
  });

  it("does not leave the page while navigation is disabled", () => {
    render(
      <MemoryRouter initialEntries={["/settings"]} future={future}>
        <AppShell navigationDisabled>
          <LocationProbe />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });

    expect(screen.getByTestId("location")).toHaveTextContent("/settings");
  });

  it.each([
    ["slash", { key: "/" }],
    ["Ctrl+K", { key: "k", ctrlKey: true }]
  ])("ignores %s while a modal dialog is open", (_label, init) => {
    render(
      <MemoryRouter initialEntries={["/settings"]} future={future}>
        <AppShell>
          <LocationProbe />
          <input data-page-search aria-label="Buscar contactos" />
          <dialog open aria-label="Confirmar">
            <button type="button">Cancelar</button>
          </dialog>
        </AppShell>
      </MemoryRouter>
    );
    const dialogButton = screen.getByRole("button", { name: "Cancelar" });
    dialogButton.focus();

    fireEvent.keyDown(dialogButton, init);

    expect(screen.getByLabelText("Buscar contactos")).not.toHaveFocus();
    expect(screen.getByTestId("location")).toHaveTextContent("/settings");
  });

  it("ignores slash and Ctrl+K while an input method composition is in progress", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <input data-page-search aria-label="Buscar contactos" />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "/", isComposing: true });
    fireEvent.keyDown(window, { key: "Process", ctrlKey: true });

    expect(screen.getByLabelText("Buscar contactos")).not.toHaveFocus();
  });

  it("does not turn Alt+slash into a search shortcut", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <input data-page-search aria-label="Buscar contactos" />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "/", altKey: true });

    expect(screen.getByLabelText("Buscar contactos")).not.toHaveFocus();
  });

  it("keeps focus on a search field that autofocused on a route change", () => {
    const AutofocusSearch = () => (
      <input data-page-search aria-label="Buscar contactos" ref={(node) => node?.focus()} />
    );
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <AutofocusSearch />
        </AppShell>
      </MemoryRouter>
    );

    expect(screen.getByLabelText("Buscar contactos")).toHaveFocus();
  });

  it("opens the new record route with modifier+n", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <LocationProbe />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "n", ctrlKey: true });

    expect(screen.getByTestId("location")).toHaveTextContent("/contacts/new");
  });

  it("consumes navigation shortcuts while navigation is disabled", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell navigationDisabled>
          <LocationProbe />
        </AppShell>
      </MemoryRouter>
    );

    const altNotPrevented = fireEvent.keyDown(window, { code: "Digit3", key: "¡", altKey: true });
    const modifierNotPrevented = fireEvent.keyDown(window, { key: "n", ctrlKey: true });

    expect(altNotPrevented).toBe(false);
    expect(modifierNotPrevented).toBe(false);
    expect(screen.getByTestId("location")).toHaveTextContent("/");
  });

  it("does not steal modifier+n while an in-progress form is open (e.g. Beepers inline form)", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <LocationProbe />
          <button type="button" data-keyboard-cancel>Cancelar</button>
        </AppShell>
      </MemoryRouter>
    );

    // fireEvent returns false when preventDefault was called on the event.
    const notPrevented = fireEvent.keyDown(window, { key: "n", ctrlKey: true });

    expect(screen.getByTestId("location")).toHaveTextContent("/");
    // The keypress must still be consumed so Electron/Chromium's native
    // Ctrl/Cmd+N (new window) can't fire while an unsaved form is open.
    expect(notPrevented).toBe(false);
  });

  it("submits the active keyboard form with modifier+s", () => {
    const onSubmit = vi.fn((event: FormEvent<HTMLFormElement>) => event.preventDefault());
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <form data-keyboard-submit onSubmit={onSubmit}>
            <button type="submit">Guardar</button>
          </form>
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "s", ctrlKey: true });

    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("uses alt number shortcuts for primary routes", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <LocationProbe />
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { code: "Digit3", key: "¡", altKey: true });

    expect(screen.getByTestId("location")).toHaveTextContent("/settings");
  });

  it("ignores alt number route shortcuts inside text entry", () => {
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <LocationProbe />
          <input aria-label="Campo activo" />
        </AppShell>
      </MemoryRouter>
    );
    const activeField = screen.getByLabelText("Campo activo");
    activeField.focus();

    fireEvent.keyDown(activeField, { code: "Digit4", key: "¡", altKey: true });

    expect(activeField).toHaveFocus();
    expect(screen.getByTestId("location")).toHaveTextContent("/");
  });

  it("does not cancel a form while Escape is pressed inside a text field", () => {
    const onCancel = vi.fn();
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <button type="button" data-keyboard-cancel onClick={onCancel}>Cancelar</button>
          <input aria-label="Campo activo" />
        </AppShell>
      </MemoryRouter>
    );
    const activeField = screen.getByLabelText("Campo activo");
    activeField.focus();

    fireEvent.keyDown(activeField, { key: "Escape" });

    expect(onCancel).not.toHaveBeenCalled();
  });

  it("activates the form cancel target with Escape outside text entry", () => {
    const onCancel = vi.fn();
    render(
      <MemoryRouter future={future}>
        <AppShell>
          <button type="button" data-keyboard-cancel onClick={onCancel}>Cancelar</button>
        </AppShell>
      </MemoryRouter>
    );

    fireEvent.keyDown(window, { key: "Escape" });

    expect(onCancel).toHaveBeenCalledTimes(1);
  });
});

describe("AppShell — recovery mode", () => {
  it("hides nav when isRecoveryMode=true", () => {
    renderShell({ isRecoveryMode: true });
    expect(
      screen.queryByRole("navigation", { name: "Navegación principal" })
    ).not.toBeInTheDocument();
  });

  it("shows recovery banner text", () => {
    renderShell({ isRecoveryMode: true });
    expect(
      screen.getByText(
        "El directorio está bloqueado hasta importar una copia JSON válida o restablecer el directorio vacío."
      )
    ).toBeInTheDocument();
  });

  it("shows Recuperación badge", () => {
    renderShell({ isRecoveryMode: true });
    expect(screen.getByText("Recuperación")).toBeInTheDocument();
  });
});

describe("AppShell — active NavLink", () => {
  it("active link at / gets aria-current=page", () => {
    renderShell({}, ["/"]);
    expect(screen.getAllByRole("link", { name: "Agenda" })[0]).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "Configuración" })).not.toHaveAttribute("aria-current");
  });

  it("active link at /settings gets aria-current=page", () => {
    renderShell({}, ["/settings"]);
    expect(screen.getByRole("link", { name: "Configuración" })).toHaveAttribute("aria-current", "page");
    expect(screen.getAllByRole("link", { name: "Agenda" })[0]).not.toHaveAttribute("aria-current");
  });

  it("active link at /contacts/new gets aria-current=page", () => {
    renderShell({}, ["/contacts/new"]);
    const link = screen.getByRole("link", { name: "Nuevo registro" });
    expect(link).toHaveAttribute("aria-current", "page");
  });

  it("inactive links do not get aria-current", () => {
    renderShell({}, ["/contacts/new"]);
    expect(screen.getByRole("link", { name: "Nuevo registro" })).toHaveAttribute("aria-current", "page");
    expect(screen.getAllByRole("link", { name: "Agenda" })[0]).not.toHaveAttribute("aria-current");
    expect(screen.getByRole("link", { name: "Configuración" })).not.toHaveAttribute("aria-current");
  });
});
