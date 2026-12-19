import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { DIRECTORY_INDEX_ITEMS } from "../../services/directory-index";
import { useAppStore } from "../../store/useAppStore";
import { AgendaServiceRail } from "./AgendaServiceRail";

const future = { v7_startTransition: true, v7_relativeSplatPath: true } as const;

describe("Agenda service sub-navigation", () => {
  beforeEach(() => useAppStore.setState({ query: "mi busqueda" }));
  afterEach(cleanup);

  it("lists every option as a link to the servicio parameter", () => {
    render(<MemoryRouter future={future}><AgendaServiceRail /></MemoryRouter>);

    const links = within(screen.getByRole("navigation", { name: "Servicios de la agenda" })).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual(DIRECTORY_INDEX_ITEMS.map((item) => item.label));
    expect(links[0]).toHaveAttribute("href", `/?servicio=${DIRECTORY_INDEX_ITEMS[0]!.slug}`);
  });

  it("marks only the option whose modal is open with aria-current", () => {
    render(<MemoryRouter initialEntries={["/?servicio=sindicatos"]} future={future}><AgendaServiceRail /></MemoryRouter>);

    expect(screen.getByRole("link", { name: "Sindicatos" })).toHaveAttribute("aria-current", "true");
    expect(screen.getByRole("link", { name: "Almacenes" })).not.toHaveAttribute("aria-current");
  });

  it("does not clear the Agenda search when an option is chosen", () => {
    render(<MemoryRouter future={future}><AgendaServiceRail /></MemoryRouter>);

    fireEvent.click(screen.getByRole("link", { name: "Almacenes" }));

    expect(useAppStore.getState().query).toBe("mi busqueda");
  });

  it("is one Tab stop and moves with the arrow keys, Home and End", () => {
    render(<MemoryRouter future={future}><AgendaServiceRail /></MemoryRouter>);
    const links = within(screen.getByRole("navigation", { name: "Servicios de la agenda" })).getAllByRole("link");

    expect(links.filter((link) => link.tabIndex === 0)).toHaveLength(1);
    links[0]!.focus();
    fireEvent.keyDown(links[0]!, { key: "ArrowDown" });
    expect(links[1]).toHaveFocus();
    expect(links[1]!.tabIndex).toBe(0);
    expect(links[0]!.tabIndex).toBe(-1);
    fireEvent.keyDown(links[1]!, { key: "End" });
    expect(links[links.length - 1]).toHaveFocus();
    fireEvent.keyDown(links[links.length - 1]!, { key: "Home" });
    expect(links[0]).toHaveFocus();
    fireEvent.keyDown(links[0]!, { key: "ArrowUp" });
    expect(links[links.length - 1]).toHaveFocus();
  });

  it("blocks navigation while the rail is disabled", () => {
    render(<MemoryRouter future={future}><AgendaServiceRail disabled /></MemoryRouter>);

    const link = screen.getByRole("link", { name: "Almacenes" });
    expect(link).toHaveAttribute("aria-disabled", "true");
    expect(link).toHaveAttribute("tabindex", "-1");
  });

  it("keeps the focus ring room and scrolls on its own", () => {
    render(<MemoryRouter future={future}><AgendaServiceRail /></MemoryRouter>);

    const rail = document.querySelector("[data-service-rail]")!;
    expect(rail).toHaveClass("sm:overflow-y-auto", "sm:sticky");
    expect(screen.getByRole("list")).toHaveClass("-m-1", "p-1");
  });

  it("is a sticky left rail from sm up and the same list stacked in two columns below it", () => {
    render(<MemoryRouter future={future}><AgendaServiceRail /></MemoryRouter>);

    expect(document.querySelector("[data-service-rail]")).not.toHaveClass("hidden");
    expect(document.querySelector("[data-service-rail]")).toHaveClass("sm:sticky", "sm:w-[208px]");
    expect(screen.getByRole("list")).toHaveClass("grid-cols-2", "sm:flex", "sm:flex-col");
  });
});
