import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, it } from "vitest";
import { DIRECTORY_CENTER_DESTINATIONS } from "../../services/directory-centers";
import { TopNav } from "./TopNav";
import { useAppStore } from "../../store/useAppStore";

const future = { v7_startTransition: true, v7_relativeSplatPath: true } as const;

const renderNav = (initialEntries = ["/"], disabled = false) =>
  render(
    <MemoryRouter initialEntries={initialEntries} future={future}>
      <TopNav disabled={disabled} />
      <button type="button">Outside</button>
    </MemoryRouter>
  );

const nav = () => screen.getByRole("navigation", { name: "Navegación principal" });
const trigger = (name: string) => within(nav()).getByRole("button", { name: new RegExp(`^${name}`) });
const panelOf = (name: string) => document.getElementById(trigger(name).getAttribute("aria-controls")!);
const open = (name: string) => fireEvent.click(trigger(name));

const GROUPS: Record<string, string[]> = {
  "Otros centros": ["Polivalente", "Juan Carlos I", "San Roque Guía", "CAE Arucas", "CAE Gáldar"],
  "Centros de salud": ["Centros de Salud", "Consultorios Locales"],
  "Salud mental": ["USM · Canalejas", "USM · Casa del Mar", "USM · Costa Ayala", "USM · La Feria"]
};

afterEach(() => {
  cleanup();
  useAppStore.setState({ query: "", autoBackupFailure: null });
});

describe("TopNav — entries", () => {
  it("shows Agenda and Buscas as direct links, three dropdown triggers, and the three actions", () => {
    renderNav();

    const direct = within(nav()).getAllByRole("link").map((link) => link.textContent);
    expect(direct).toEqual(["Agenda", "Buscas", "Nuevo registro", "Gestión Buscas", "Configuración"]);
    expect(within(nav()).getAllByRole("button").map((button) => button.textContent)).toEqual(Object.keys(GROUPS));
  });

  it.each(Object.entries(GROUPS))("%s opens a panel with exactly its members, in order", (name, members) => {
    renderNav();
    expect(panelOf(name)).toBeNull();

    open(name);

    expect(within(panelOf(name)!).getAllByRole("link").map((link) => link.textContent)).toEqual(members);
  });

  it("links every member to its section", () => {
    renderNav();
    open("Salud mental");

    expect(within(panelOf("Salud mental")!).getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([
      "/centers/usm-canalejas", "/centers/usm-casa-del-mar", "/centers/usm-costa-ayala", "/centers/usm-la-feria"
    ]);
  });

  it("lists every section except Directorio in exactly one dropdown group", () => {
    renderNav();
    const hrefs: string[] = [];
    for (const name of Object.keys(GROUPS)) {
      open(name);
      hrefs.push(...within(panelOf(name)!).getAllByRole("link").map((link) => link.getAttribute("href")!));
      open(name);
    }

    const expected = DIRECTORY_CENTER_DESTINATIONS.filter((destination) => destination.id !== "hugcdn").map((destination) => `/centers/${destination.id}`);
    expect([...hrefs].sort()).toEqual([...expected].sort());
    expect(new Set(hrefs).size).toBe(hrefs.length);
  });

  it("keeps the Alt+N hints and shortcuts on the links that carry them", () => {
    renderNav();

    expect(screen.getByRole("link", { name: "Agenda" })).toHaveAttribute("title", "Agenda — Alt+1");
    expect(screen.getByRole("link", { name: "Agenda" })).toHaveAttribute("aria-keyshortcuts", "Alt+1");
    expect(screen.getByRole("link", { name: "Nuevo registro" })).toHaveAttribute("aria-keyshortcuts", "Alt+2");
    expect(screen.getByRole("link", { name: "Configuración" })).toHaveAttribute("aria-keyshortcuts", "Alt+3");
    expect(screen.getByRole("link", { name: "Buscas" })).toHaveAttribute("aria-keyshortcuts", "Alt+4");
    expect(screen.getByRole("link", { name: "Gestión Buscas" })).not.toHaveAttribute("aria-keyshortcuts");
  });

  it("clears the directory query when entering Agenda, Buscas or a center", () => {
    renderNav();
    for (const name of ["Buscas", "Agenda"]) {
      useAppStore.setState({ query: "filtro anterior" });
      fireEvent.click(screen.getByRole("link", { name }));
      expect(useAppStore.getState().query, name).toBe("");
    }
    useAppStore.setState({ query: "filtro anterior" });
    open("Otros centros");
    fireEvent.click(screen.getByRole("link", { name: "San Roque Guía" }));
    expect(useAppStore.getState().query).toBe("");
  });

  it("closes the list with the three actions as one right-aligned group set apart by a divider", () => {
    renderNav();

    const group = screen.getByRole("link", { name: "Nuevo registro" }).closest("ul")!;
    expect(group.parentElement).toHaveClass("ml-auto");
    expect(group.querySelector("[aria-hidden=true].w-px")).toBeInTheDocument();
    expect(within(group).getAllByRole("link").map((link) => link.textContent)).toEqual(["Nuevo registro", "Gestión Buscas", "Configuración"]);
  });
});

describe("TopNav — dropdown behaviour", () => {
  it("exposes aria-expanded and aria-controls on each trigger", () => {
    renderNav();

    for (const name of Object.keys(GROUPS)) {
      expect(trigger(name)).toHaveAttribute("aria-expanded", "false");
      open(name);
      expect(trigger(name)).toHaveAttribute("aria-expanded", "true");
      expect(panelOf(name)).toBeInTheDocument();
      open(name);
      expect(trigger(name)).toHaveAttribute("aria-expanded", "false");
    }
  });

  it("opens one group at a time", () => {
    renderNav();

    open("Otros centros");
    open("Salud mental");

    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "false");
    expect(trigger("Salud mental")).toHaveAttribute("aria-expanded", "true");
  });

  it("closes on Escape and returns focus to the trigger", () => {
    renderNav();
    open("Otros centros");

    fireEvent.keyDown(within(panelOf("Otros centros")!).getByRole("link", { name: "CAE Arucas" }), { key: "Escape" });

    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "false");
    expect(trigger("Otros centros")).toHaveFocus();
  });

  it("returns focus to the trigger when the current page is chosen again, instead of dropping it on the body", () => {
    renderNav(["/centers/hsrg"]);
    open("Otros centros");
    const current = within(panelOf("Otros centros")!).getByRole("link", { name: "San Roque Guía" });
    current.focus();

    fireEvent.click(current);

    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "false");
    expect(trigger("Otros centros")).toHaveFocus();
  });

  it("keeps focus inside the group when the panel's padding is clicked, and Escape still closes it", () => {
    renderNav();
    open("Otros centros");
    const panel = panelOf("Otros centros")!;

    expect(panel).toHaveAttribute("tabindex", "-1");
    fireEvent.keyDown(panel, { key: "Escape" });

    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "false");
    expect(trigger("Otros centros")).toHaveFocus();
  });

  it("does not animate the chevron or the entries for people who prefer reduced motion", () => {
    renderNav();

    expect(trigger("Otros centros")).toHaveClass("motion-reduce:transition-none");
    expect(trigger("Otros centros").querySelector("svg")).toHaveClass("motion-reduce:transition-none");
    expect(screen.getByRole("link", { name: "Agenda" })).toHaveClass("motion-reduce:transition-none");
  });

  it("closes on a click outside", () => {
    renderNav();
    open("Otros centros");

    fireEvent.mouseDown(screen.getByRole("button", { name: "Outside" }));

    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "false");
  });

  it("closes when a member is chosen", () => {
    renderNav();
    open("Centros de salud");

    fireEvent.click(within(panelOf("Centros de salud")!).getByRole("link", { name: "Consultorios Locales" }));

    expect(trigger("Centros de salud")).toHaveAttribute("aria-expanded", "false");
  });

  it("closes when focus moves from its last member to another entry", () => {
    renderNav();
    open("Otros centros");

    fireEvent.blur(within(panelOf("Otros centros")!).getByRole("link", { name: "CAE Gáldar" }), { relatedTarget: screen.getByRole("link", { name: "Nuevo registro" }) });

    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "false");
  });

  it("stays open while focus moves inside the group, and when blur has no related target", () => {
    renderNav();
    open("Otros centros");
    const first = within(panelOf("Otros centros")!).getByRole("link", { name: "Polivalente" });

    fireEvent.blur(trigger("Otros centros"), { relatedTarget: first });
    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "true");

    fireEvent.blur(first, { relatedTarget: null });
    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "true");
  });

  it("opens with ArrowDown on the trigger and focuses the first member", () => {
    renderNav();

    fireEvent.keyDown(trigger("Salud mental"), { key: "ArrowDown" });

    expect(trigger("Salud mental")).toHaveAttribute("aria-expanded", "true");
    expect(within(panelOf("Salud mental")!).getByRole("link", { name: "USM · Canalejas" })).toHaveFocus();
  });

  it("shifts the panel left so it stays inside the viewport", () => {
    renderNav();
    const button = trigger("Salud mental");
    button.getBoundingClientRect = () => ({ left: window.innerWidth - 40, right: window.innerWidth, top: 0, bottom: 28, width: 40, height: 28, x: 0, y: 0, toJSON: () => ({}) });

    open("Salud mental");

    // 224px wide, kept 8px from the right edge.
    expect(parseFloat(panelOf("Salud mental")!.style.left)).toBe(window.innerWidth - 8 - 224 - (window.innerWidth - 40));
  });

  it("never lets the panel's left edge go below the viewport margin", () => {
    renderNav();
    const button = trigger("Otros centros");
    button.getBoundingClientRect = () => ({ left: -30, right: 20, top: 0, bottom: 28, width: 50, height: 28, x: 0, y: 0, toJSON: () => ({}) });

    open("Otros centros");

    expect(parseFloat(panelOf("Otros centros")!.style.left)).toBe(8 - -30);
  });

  it("closes an open group when navigation becomes disabled and does not reopen it when re-enabled", () => {
    const { rerender } = render(
      <MemoryRouter initialEntries={["/"]} future={future}>
        <TopNav />
      </MemoryRouter>
    );
    open("Otros centros");
    expect(panelOf("Otros centros")).toBeInTheDocument();

    for (const disabled of [true, false]) {
      rerender(
        <MemoryRouter initialEntries={["/"]} future={future}>
          <TopNav disabled={disabled} />
        </MemoryRouter>
      );
      expect(panelOf("Otros centros")).toBeNull();
    }
    expect(trigger("Otros centros")).toHaveAttribute("aria-expanded", "false");
  });

  it("removes its outside-click listener once closed", () => {
    renderNav();
    open("Otros centros");
    const removed: string[] = [];
    const original = document.removeEventListener.bind(document);
    document.removeEventListener = ((type: string, ...rest: unknown[]) => {
      removed.push(type);
      return (original as (...args: unknown[]) => void)(type, ...rest);
    }) as typeof document.removeEventListener;

    open("Otros centros");
    document.removeEventListener = original;

    expect(removed).toContain("mousedown");
  });
});

describe("TopNav — active entry", () => {
  it("marks the current direct link with aria-current and a non-colour style", () => {
    renderNav(["/"]);

    const agenda = screen.getByRole("link", { name: "Agenda" });
    expect(agenda).toHaveAttribute("aria-current", "page");
    expect(agenda).toHaveClass("underline", "decoration-scs-blue", "decoration-2");
    expect(agenda).not.toHaveClass("bg-scs-blue", "text-white");
    expect(screen.getByRole("link", { name: "Configuración" })).not.toHaveAttribute("aria-current");
  });

  it("marks a group's trigger active, with the same style, when the current route is one of its members", () => {
    renderNav(["/centers/hsrg"]);

    expect(trigger("Otros centros")).toHaveAttribute("aria-current", "true");
    expect(trigger("Otros centros")).toHaveClass("underline", "decoration-scs-blue", "decoration-2");
    expect(trigger("Otros centros")).not.toHaveClass("bg-scs-blue");
    expect(trigger("Salud mental")).not.toHaveAttribute("aria-current");
    open("Otros centros");
    expect(screen.getByRole("link", { name: "San Roque Guía" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "CAE Arucas" })).not.toHaveAttribute("aria-current");
  });

  it("highlights only Gestión Buscas at /beeper/new, not Buscas", () => {
    renderNav(["/beeper/new"]);

    expect(screen.getByRole("link", { name: "Gestión Buscas" })).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("link", { name: "Buscas" })).not.toHaveAttribute("aria-current");
  });
});

describe("TopNav — active actions", () => {
  it("underlines the current action without a fill, like the other entries", () => {
    renderNav(["/settings"]);

    const link = screen.getByRole("link", { name: "Configuración" });
    expect(link).toHaveAttribute("aria-current", "page");
    expect(link).toHaveClass("underline", "decoration-scs-blue", "decoration-2");
    expect(link).not.toHaveClass("bg-scs-blue");
  });
});

describe("TopNav — disabled", () => {
  it("removes every entry from the tab order, blocks navigation and never opens a panel", () => {
    renderNav(["/"], true);

    for (const link of within(nav()).getAllByRole("link")) {
      expect(link).toHaveAttribute("aria-disabled", "true");
      expect(link).toHaveAttribute("tabindex", "-1");
    }
    for (const name of Object.keys(GROUPS)) {
      expect(trigger(name)).toHaveAttribute("aria-disabled", "true");
      expect(trigger(name)).toHaveAttribute("tabindex", "-1");
      expect(trigger(name)).toHaveAttribute("aria-label", `${name} no disponible durante la migración`);
      expect(trigger(name)).toHaveAttribute("title", `${name} — No disponible durante la migración`);
      open(name);
      expect(panelOf(name)).toBeNull();
    }
    expect(screen.getByRole("link", { name: "Agenda no disponible durante la migración" })).toBeInTheDocument();
  });

  it("keeps the current page's active style while navigation is disabled", () => {
    renderNav(["/"], true);

    expect(screen.getByRole("link", { name: "Agenda no disponible durante la migración" })).toHaveClass("underline", "decoration-scs-blue", "decoration-2");
    expect(screen.getByRole("link", { name: "Buscas no disponible durante la migración" })).toHaveClass("cursor-not-allowed");
  });
});

describe("TopNav — automatic backup alert", () => {
  const failure = { message: "", failedAt: "2026-12-01T10:00:00.000Z" };

  it("marks Configuración with a text mark and an accessible name while a backup failure is pending", () => {
    useAppStore.setState({ autoBackupFailure: failure });

    renderNav();

    const link = screen.getByRole("link", { name: "Configuración, aviso de copia" });
    expect(link).toHaveTextContent("Configuración");
    expect(link.querySelector("[data-backup-alert]")).toHaveTextContent("!");
    expect(link.querySelector("[data-backup-alert]")).toHaveAttribute("aria-hidden", "true");
    expect(screen.getByText("Configuración")).toHaveClass("whitespace-nowrap");
    expect(link).toHaveAttribute("title", "Configuración — Alt+3 — aviso de copia");
  });

  it("shows no mark once the failure is cleared, and marks no other entry", () => {
    useAppStore.setState({ autoBackupFailure: failure });
    renderNav();
    expect(document.querySelectorAll("[data-backup-alert]")).toHaveLength(1);

    act(() => useAppStore.getState().clearAutoBackupFailure());

    expect(document.querySelector("[data-backup-alert]")).not.toBeInTheDocument();
  });
});
