import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation, useNavigate, useNavigationType } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DirectoryPage } from "./DirectoryPage";
import { AgendaServiceRail } from "../components/layout/AgendaServiceRail";
import { useAppStore, resetBootstrapInFlight } from "../store/useAppStore";
import { defaultContacts as sourceDefaultContacts } from "../../shared/fixtures/defaultContacts";

const defaultContacts = structuredClone(sourceDefaultContacts);
for (const record of defaultContacts.records) {
  if (!record.location?.center) {
    record.source.sheetSlug = "urgencias";
  }
}

const resetStore = () => {
  resetBootstrapInFlight();
  useAppStore.setState({
    contacts: null,
    settings: null,
    recovery: null,
    selectedRecordId: null,
    query: "",
    selectedType: "all",
    selectedArea: "all",
    selectedTags: [],
    showInactive: false,
    isLoading: true,
    bootstrapStatus: "idle",
    bootstrapError: "",
    bootstrapHelp: ""
  });
};

describe("DirectoryPage", () => {
  beforeEach(() => {
    resetStore();
    Object.defineProperty(window, "hospitalDirectory", {
      configurable: true,
      value: {
        getBootstrapData: vi.fn(),
        saveSettings: vi.fn(),
        createBackup: vi.fn(),
        createRecord: vi.fn(),
        updateRecord: vi.fn()
      }
    });
  });

  afterEach(() => {
    cleanup();
  });

  const renderPage = () =>
    render(
      <MemoryRouter
        future={{
          v7_startTransition: true,
          v7_relativeSplatPath: true
        }}
      >
        <DirectoryPage />
      </MemoryRouter>
    );

  const renderPageAt = (path: string) =>
    render(
      <MemoryRouter initialEntries={[path]} future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <Routes>
          <Route path="/" element={<DirectoryPage />} />
          <Route path="/centers/:centerId" element={<DirectoryPage />} />
        </Routes>
      </MemoryRouter>
    );

  const CenterRouteHarness = () => {
    const navigate = useNavigate();

    return (
      <>
        <button type="button" onClick={() => navigate("/centers/hjci")}>Cambiar a HJCI</button>
        <Routes>
          <Route path="/centers/:centerId" element={<DirectoryPage />} />
        </Routes>
      </>
    );
  };

  it("shows a loading state while bootstrap is in progress", async () => {
    let resolveBootstrap: ((value: Awaited<ReturnType<typeof window.hospitalDirectory.getBootstrapData>>) => void) | null = null;
    window.hospitalDirectory.getBootstrapData = vi.fn().mockImplementation(
      () => new Promise((resolve) => { resolveBootstrap = resolve; })
    );

    renderPage();

    expect(screen.getByRole("status")).toHaveTextContent("Cargando datos locales");

    resolveBootstrap?.({ contacts: defaultContacts, settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } } });
    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
  });

  describe("search focus", () => {
    const bootstrapData = () => ({
      contacts: defaultContacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } }
    });

    it("focuses the search field once the data has loaded", async () => {
      window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue(bootstrapData());

      renderPage();

      await waitFor(() => expect(screen.getByLabelText("Buscar")).toHaveFocus());
    });

    it("does not pull focus back to the search when the data refreshes in the background", async () => {
      window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue(bootstrapData());
      renderPage();
      await waitFor(() => expect(screen.getByLabelText("Buscar")).toHaveFocus());
      const resultButton = within(screen.getByRole("list", { name: "Resultados de la agenda" })).getAllByRole("button")[0]!;
      resultButton.focus();

      act(() => useAppStore.getState().setContacts({ ...defaultContacts }));

      expect(resultButton).toHaveFocus();
    });

    it("names the search field after the view it searches", async () => {
      window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue(bootstrapData());
      renderPageAt("/centers/hsrg");

      expect(await screen.findByRole("searchbox", { name: "Buscar en Hospital San Roque de Guía" })).toBeInTheDocument();
    });

    it("names the Agenda search field after Agenda", async () => {
      window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue(bootstrapData());
      renderPageAt("/");

      expect(await screen.findByRole("searchbox", { name: "Buscar en Agenda" })).toBeInTheDocument();
    });

    it("focuses the search field again when switching to another center", async () => {
      window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue(bootstrapData());
      render(
        <MemoryRouter initialEntries={["/centers/hsrg"]} future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
          <CenterRouteHarness />
        </MemoryRouter>
      );
      await waitFor(() => expect(screen.getByLabelText("Buscar")).toHaveFocus());
      screen.getByRole("button", { name: "Cambiar a HJCI" }).focus();

      fireEvent.click(screen.getByRole("button", { name: "Cambiar a HJCI" }));

      await waitFor(() => expect(screen.getByLabelText("Buscar")).toHaveFocus());
    });

  });

  it("loads records after a successful bootstrap request", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    await waitFor(() => {
      expect(screen.getByRole("heading", { name: "Agenda" })).toBeInTheDocument();
      expect(screen.getByLabelText("Buscar")).toBeInTheDocument();
    });
    expect(screen.getByRole("status")).toHaveTextContent("2 resultados");
  });

  it("keeps non-Negrín centers out of Agenda", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[1]!.location = { center: "HSRG" };
    useAppStore.setState({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: null,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPageAt("/");

    expect((await screen.findAllByText("Admisión General")).length).toBeGreaterThan(0);
    expect(screen.queryByText("Centro de Salud Demo - Información")).not.toBeInTheDocument();
  });

  it("shows only HSRG records on its center route", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.location = { center: "HUGCDN" };
    contacts.records[1]!.location = { center: "HSRG" };
    useAppStore.setState({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: null,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPageAt("/centers/hsrg");

    expect((await screen.findAllByText("Centro de Salud Demo - Información")).length).toBeGreaterThan(0);
    expect(screen.queryByText("Admisión General")).not.toBeInTheDocument();
  });

  it("filters the aggregated health-center route by center", async () => {
    const makeHealthCenterRecord = (id: string, center: string) => ({
      ...structuredClone(defaultContacts.records[1]!),
      id,
      externalId: id,
      displayName: `${center} - Información`,
      location: { center },
      source: { externalId: id, sheetSlug: `centros-de-salud-${center.toLocaleLowerCase("es")}-info`, sheetRow: "1" }
    });
    const contacts = structuredClone(defaultContacts);
    contacts.records = [
      makeHealthCenterRecord("agaete-info", "Agaete"),
      makeHealthCenterRecord("agaete-urgent", "Agaete"),
      makeHealthCenterRecord("galdar-info", "Gáldar")
    ];
    useAppStore.setState({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: null,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPageAt("/centers/health-centers");

    const centerFilter = await screen.findByLabelText("Centro de salud");
    expect(Array.from((centerFilter as HTMLSelectElement).options).map((option) => option.textContent)).toEqual([
      "Todos los centros",
      "Agaete",
      "Gáldar"
    ]);
    expect(screen.getByRole("status")).toHaveTextContent("3 resultados");

    fireEvent.change(centerFilter, { target: { value: "Agaete" } });
    expect(screen.getByRole("status")).toHaveTextContent("2 resultados");
    expect(screen.getAllByText("Agaete - Información").length).toBeGreaterThan(0);

    fireEvent.change(centerFilter, { target: { value: "Gáldar" } });
    expect(screen.getByRole("status")).toHaveTextContent("1 resultados");
    expect(screen.getAllByText("Gáldar - Información").length).toBeGreaterThan(0);
  });

  it("shows Consultorios Locales separately with equal-height search and center controls", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records = [
      { ...structuredClone(defaultContacts.records[1]!), id: "local-clinic", externalId: "local-clinic", displayName: "Mogán Playa, C.L. - Administración", location: { center: "Mogán Playa, C.L." }, source: { externalId: "local-clinic", sheetSlug: "centros-de-salud-mogan-playa", sheetRow: "1" } },
      { ...structuredClone(defaultContacts.records[1]!), id: "health-center", externalId: "health-center", displayName: "Agaete - Información", location: { center: "Agaete" }, source: { externalId: "health-center", sheetSlug: "centros-de-salud-agaete", sheetRow: "1" } }
    ];
    useAppStore.setState({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: null,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPageAt("/centers/local-clinics");

    expect(screen.queryByText("C.L. significa Consultorio Local.")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Buscar")).toHaveClass("h-12");
    expect(screen.getByLabelText("Consultorio local")).toHaveClass("h-12");
    expect(screen.queryByLabelText("Centro de salud")).not.toBeInTheDocument();
    const clinicFilter = await screen.findByLabelText("Consultorio local");
    expect(clinicFilter).toHaveTextContent("Todos los consultorios");
    expect(clinicFilter).toHaveTextContent("Mogán Playa, C.L.");
    expect(await screen.findAllByText("Mogán Playa, C.L. - Administración")).not.toHaveLength(0);
    expect(screen.queryByText("Agaete - Información")).not.toBeInTheDocument();
  });

  it("does not repeat the service in a composed local-clinic title", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records = [{
      ...structuredClone(defaultContacts.records[1]!),
      id: "local-clinic-admin",
      externalId: "local-clinic-admin",
      displayName: "Mogán Playa, C.L. - Administración",
      organization: { service: "Administración" },
      location: { center: "Mogán Playa, C.L." },
      source: { externalId: "local-clinic-admin", sheetSlug: "centros-de-salud-mogan-playa", sheetRow: "1" }
    }];
    useAppStore.setState({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: null,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPageAt("/centers/local-clinics");

    const result = await screen.findByRole("button", { name: /Mogán Playa, C\.L\. - Administración/ });
    expect(within(result).getByRole("heading", { name: "Mogán Playa, C.L. - Administración" })).toBeInTheDocument();
    expect(within(result).queryByRole("heading", { name: /Administración - Mogán Playa/ })).not.toBeInTheDocument();
  });

  it("shows one visible title for the selected center and keeps the search label accessible", async () => {
    useAppStore.setState({
      contacts: defaultContacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: null,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPageAt("/centers/hsrg");

    const heading = await screen.findByRole("heading", { name: "Hospital San Roque de Guía" });
    const search = screen.getByLabelText("Buscar");

    expect(heading).not.toHaveClass("sr-only");
    expect(search.closest("div")?.querySelector("label")).not.toHaveClass("sr-only");
    expect(search).toHaveAttribute("placeholder", "Buscar contacto o servicio");
  });

  it("resets pagination when changing center", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records = Array.from({ length: 11 }, (_, index) => ({
      ...structuredClone(defaultContacts.records[0]),
      id: `hsrg-${index}`,
      displayName: `HSRG ${index + 1}`,
      location: { center: "HSRG" }
    }));
    contacts.records.push(
      ...Array.from({ length: 11 }, (_, index) => ({
        ...structuredClone(defaultContacts.records[1]),
        id: `hjci-${index}`,
        displayName: `HJCI ${index + 1}`,
        location: { center: "HJCI" }
      }))
    );
    useAppStore.setState({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: null,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    render(
      <MemoryRouter initialEntries={["/centers/hsrg"]} future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
        <CenterRouteHarness />
      </MemoryRouter>
    );

    fireEvent.click(await screen.findByRole("button", { name: "Página siguiente" }));
    expect((await screen.findAllByText("HSRG 11")).length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("button", { name: "Cambiar a HJCI" }));

    expect((await screen.findAllByText("HJCI 1")).length).toBeGreaterThan(0);
    expect(screen.queryByText("HJCI 11")).not.toBeInTheDocument();
  });

  it("shows phone numbers as text without a call link", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByText("928000000")).toBeInTheDocument();
    expect(document.querySelector('a[href^="tel:"]')).not.toBeInTheDocument();
    expect(screen.queryByText(/Llamar /)).not.toBeInTheDocument();
  });

  it("keeps pager-only records out of the phone directory", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records.push({
      ...structuredClone(defaultContacts.records[0]),
      id: "pager-only",
      displayName: "Busca sin teléfono",
      contactMethods: { phones: [], emails: [], socials: [] },
      beepers: [{ number: "7157" }]
    });
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();
    fireEvent.change(await screen.findByLabelText("Buscar"), {
      target: { value: "Busca sin teléfono" }
    });

    expect(await screen.findByText("Sin resultados")).toBeInTheDocument();
  });

  it("does not show the source filename as a phone label", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[1]!.contactMethods.phones[0]!.label = "telefonos.json";
    useAppStore.setState({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      selectedRecordId: contacts.records[1]!.id,
      isLoading: false,
      bootstrapStatus: "success"
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getByText("928000000")).toBeInTheDocument();
    expect(within(detail).getByText("Teléfono")).toBeInTheDocument();
    expect(within(detail).queryByText("telefonos.json")).not.toBeInTheDocument();
  });

  it("shows social details as text without an external link", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.socials = [{
      id: "soc_review",
      platform: "web",
      handle: "Hospital website",
      url: "https://example.org",
      isPrimary: false
    }];
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByText("Hospital website")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Hospital website" })).not.toBeInTheDocument();
  });

  it("announces result counts as a polite atomic status update", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records.push({
      ...structuredClone(defaultContacts.records[0]),
      id: "control-record",
      displayName: "Control de planta",
      type: "control",
      status: "active"
    });

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();

    const resultCount = screen.getByRole("status");
    expect(resultCount).toHaveAttribute("aria-live", "polite");
    expect(resultCount).toHaveAttribute("aria-atomic", "true");
    expect(resultCount).toHaveTextContent("3 resultados");

    fireEvent.change(screen.getByLabelText("Buscar"), {
      target: { value: "Control de planta" }
    });

    expect(screen.getByRole("status")).toHaveTextContent("1 resultados");
  });

  it("calls ensureBootstrapLoaded on mount (direct route entry)", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(window.hospitalDirectory.getBootstrapData).toHaveBeenCalledTimes(1);
  });

  it("does not reload bootstrap when navigating back to the page (already loaded)", async () => {
    // Pre-load bootstrap in the store so bootstrapStatus is "success"
    useAppStore.setState({
      contacts: defaultContacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    // Page renders immediately from store — no IPC call
    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(window.hospitalDirectory.getBootstrapData).not.toHaveBeenCalled();
  });

  it("keeps the generic CCEE appointments line visible without adding it to search results", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });
    renderPage();

    const highlight = await screen.findByRole("complementary", { name: "Contacto destacado de citas" });
    expect(within(highlight).getByText("Citas CCEE")).toBeInTheDocument();
    expect(within(highlight).getByText("CAE Gáldar y CAE Arucas")).toBeInTheDocument();
    expect(within(highlight).getByText("79178")).toBeInTheDocument();
    expect(within(highlight).getByText("L–V 08:00–21:00")).toBeInTheDocument();
    expect(highlight).toHaveTextContent("No gestiona");
    expect(highlight).toHaveTextContent("Rehabilitación, Tórax, RXVI, Dermatología, RX y Banco de Sangre.");

    const resultsList = screen.getByRole("list", { name: "Resultados de la agenda" });
    expect(highlight.parentElement).toBe(resultsList.parentElement);
    expect(highlight.nextElementSibling).toBe(resultsList);

    fireEvent.change(screen.getByLabelText("Buscar"), {
      target: { value: "consulta inexistente 79178" }
    });

    expect(screen.getByText("0 resultados")).toBeInTheDocument();
    expect(within(highlight).getByText("79178")).toBeInTheDocument();
    expect(within(resultsList).queryByText("79178")).not.toBeInTheDocument();
  });

  it("shows the CCEE appointments card only in Agenda and the two CAE routes", async () => {
    const allowedRoutes = ["/", "/centers/cae-arucas", "/centers/cae-galdar"];
    const otherRoutes = ["/centers/hsrg", "/centers/hjci", "/centers/health-centers", "/centers/local-clinics"];

    for (const path of [...allowedRoutes, ...otherRoutes]) {
      useAppStore.setState({
        contacts: defaultContacts,
        settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
        selectedRecordId: null,
        isLoading: false,
        bootstrapStatus: "success",
        bootstrapError: "",
        bootstrapHelp: ""
      });
      const page = renderPageAt(path);
      await screen.findByLabelText("Buscar");
      const expected = allowedRoutes.includes(path);
      if (expected) {
        expect(screen.getByRole("complementary", { name: "Contacto destacado de citas" })).toBeInTheDocument();
      } else {
        expect(screen.queryByRole("complementary", { name: "Contacto destacado de citas" })).not.toBeInTheDocument();
      }
      page.unmount();
    }
  });

  it("shows inactive records without any way to hide them (filters removed)", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records.push({
      ...structuredClone(defaultContacts.records[0]),
      id: "inactive-record",
      displayName: "Control de Noche",
      type: "control",
      status: "inactive"
    });

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    // This record inherits organization.service ("Información") from
    // the spread fixture record, so the title is composed with that prefix.
    expect((await screen.findAllByText(/control de noche/i)).length).toBeGreaterThan(0);
    expect(screen.getByText("Inactivo")).toBeInTheDocument();
  });

  it("does not render any type/area/tag/inactive filter controls", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.queryByLabelText("Tipo")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("Área")).not.toBeInTheDocument();
    expect(screen.queryByLabelText("Etiqueta")).not.toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: /mostrar inactivos/i })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Limpiar" })).not.toBeInTheDocument();
  });

  it("shows organization.role in the list card subtitle when present", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.organization.role = "Jefe/a de Servicio";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = await screen.findByRole("list", { name: "Resultados de la agenda" });
    // The subtitle now combines the name and role/category with " · " —
    // record[0]'s displayName ("Admisión General") is not a duplicate of its
    // service ("Información"), so both segments render.
    expect(within(list).getByText("Admisión General · Jefe/a de Servicio")).toBeInTheDocument();
  });

  it("shows a confidential primary phone number on the directory card with its badge", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones[0]!.confidential = true;
    contacts.records[0]!.contactMethods.phones[0]!.noPatientSharing = false;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    const row = within(list).getByRole("button", { name: /admisión general/i });
    expect(within(row).getByText("70005")).toBeInTheDocument();
    expect(within(row).getByText("Confidencial")).toBeInTheDocument();
  });

  it("shows the confidential primary phone on the card when a public secondary number exists", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones = [
      { id: "ph-confidential", label: "Número 1", number: "70005", kind: "internal", isPrimary: true, confidential: true, noPatientSharing: false },
      { id: "ph-public", label: "Número 2", number: "70006", kind: "internal", isPrimary: false, confidential: false, noPatientSharing: false }
    ];
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    const list = await screen.findByRole("list", { name: "Resultados de la agenda" });
    const row = within(list).getByRole("button", { name: /admisión general/i });
    expect(await within(row).findByText("70005")).toBeInTheDocument();
    expect(within(row).queryByText("70006")).not.toBeInTheDocument();
    expect(within(row).getByText("Confidencial")).toBeInTheDocument();
  });

  it("marks only the confidential phone in the detail panel when a record has two phones", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones = [
      { id: "ph-public", label: "Número 1", number: "70006", kind: "internal", isPrimary: true, confidential: false, noPatientSharing: false },
      { id: "ph-confidential", label: "Número 2", number: "70005", kind: "internal", isPrimary: false, confidential: true, noPatientSharing: false }
    ];
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(within(detail).getByTestId("contact-phone-ph-confidential")).getByText("Confidencial")).toBeInTheDocument();
    expect(within(within(detail).getByTestId("contact-phone-ph-public")).queryByText("Confidencial")).not.toBeInTheDocument();
    expect(within(detail).getAllByText("Confidencial")).toHaveLength(1);
  });

  it("gives the scroll area room so the first, last and selected cards are not clipped", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    const list = await screen.findByRole("list", { name: "Resultados de la agenda" });
    expect(list).toHaveClass("overflow-y-auto", "p-2", "-m-2");
    // Scroll-into-view (keyboard navigation, focus) must leave the same room.
    for (const button of within(list).getAllByRole("button")) {
      expect(button).toHaveClass("scroll-my-2");
    }
  });

  it("shows a non-confidential primary phone number on the directory card", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones[0]!.confidential = false;
    contacts.records[0]!.contactMethods.phones[0]!.noPatientSharing = false;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    const row = within(list).getByRole("button", { name: /admisión general/i });
    expect(within(row).getByText("70005")).toBeInTheDocument();
    expect(within(row).queryByText("Confidencial")).not.toBeInTheDocument();
  });

  it("does not render a role line in the list card when organization.role is absent", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    // The title is composed as "{service} - {displayName}" when the
    // service adds context, so match with a regex instead of the exact name.
    // Scoped to the heading role since the subtitle now also shows the raw
    // name ("Admisión General") on its own line.
    const heading = within(list).getByRole("heading", { name: /admisión general/i });
    const card = heading.closest("div.min-w-0");
    // The scan row now includes contextual grouping and an empty-safe subtitle,
    // but still must not invent a missing role/category value.
    expect(within(card as HTMLElement).queryByText(/Jefe\/a de Servicio/)).not.toBeInTheDocument();
  });

  it("renders no subtitle element when both the name and role lines are suppressed", async () => {
    const contacts = structuredClone(defaultContacts);
    // displayName duplicates organization.service, so the name line is
    // suppressed, and organization.role is absent, so the category line is
    // also empty — the subtitle string is "". No empty <p> may render: its
    // top margin would leave a blank gap between the title and the number row.
    contacts.records[0]!.displayName = contacts.records[0]!.organization.service;
    contacts.records[0]!.organization.role = undefined;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    const heading = within(list).getByRole("heading", { name: contacts.records[0]!.displayName });
    const card = heading.closest("button");
    expect(card?.querySelector("p.mt-2.truncate.text-sm.text-slate-600")).not.toBeInTheDocument();
    expect(card?.querySelectorAll("p:empty")).toHaveLength(0);
  });

  it("does not render the Tipo/Unidad subtitle line in list cards", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    expect(within(list).queryByText(/Sin unidad/)).not.toBeInTheDocument();
    // Old "Tipo · Unidad" line for record[0] (type "service", department "Admisión").
    expect(within(list).queryByText("Servicio · Admisión")).not.toBeInTheDocument();
  });

  it("does not render the service line in a list card when it duplicates the displayName", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.displayName = "Helipuerto (Secretaría)";
    contacts.records[0]!.organization.service = "Helipuerto (Secretaría)";
    contacts.records[0]!.organization.area = undefined;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    // The name renders once (the title) — the duplicate service line is skipped.
    expect(within(list).getAllByText("Helipuerto (Secretaría)")).toHaveLength(1);
  });

  it("shows the name in the list card subtitle when it genuinely differs from organization.service", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.type = "person";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    // defaultContacts.records[0].organization.service === "Información", distinct
    // from displayName "Admisión General" — the subtitle shows the name itself
    // (not the raw service value, which the list card no longer renders on its
    // own line). The title itself is composed as "Información - Admisión
    // General" for this same reason, so match with a regex, scoped to the
    // heading role since the subtitle also shows the raw name.
    const heading = within(list).getByRole("heading", { name: /admisión general/i });
    const card = heading.closest("button");
    expect(within(card as HTMLElement).getByText("Admisión General")).toBeInTheDocument();
  });

  it("does not repeat a department display name in the list card subtitle", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.type = "department";
    contacts.records[0]!.displayName = "Taller Comunicaciones";
    contacts.records[0]!.organization.service = "Mantenimiento";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    const heading = within(list).getByRole("heading", { name: /taller comunicaciones/i });
    const card = heading.closest("button");

    expect(heading).toHaveTextContent("Mantenimiento - Taller Comunicaciones");
    expect(card?.querySelector("p.mt-2.truncate.text-sm.text-slate-600")).not.toBeInTheDocument();
  });

  it("shows organization.role in the detail view when present", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.organization.role = "Enfermero/a";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getByText("Enfermero/a")).toBeInTheDocument();
  });

  it("names both advisory phone flags in the detail header", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones[0]!.confidential = true;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.getAllByText("Confidencial").length).toBeGreaterThan(0);
    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getAllByText("No facilitar a pacientes").length).toBeGreaterThan(0);
    expect(screen.queryByText("No pacientes")).not.toBeInTheDocument();
    expect(screen.queryByText("Trata este registro como información de uso interno y confirma el contexto antes de compartirlo.")).not.toBeInTheDocument();
    expect(screen.queryByText("Ubicación disponible")).not.toBeInTheDocument();
  });

  it("shows patient-sharing advice without labeling the phone confidential", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();
    const list = await screen.findByRole("list", { name: "Resultados de la agenda" });
    const row = within(list).getByRole("button", { name: /admisión general/i });
    expect(within(row).getByText("No facilitar a pacientes")).toBeInTheDocument();
    expect(within(row).queryByText("Confidencial")).not.toBeInTheDocument();

    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getAllByText("No facilitar a pacientes").length).toBeGreaterThan(0);
    expect(within(detail).queryByText("Confidencial")).not.toBeInTheDocument();
  });

  it("does not render the type pill in the detail view header", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    // records[0].type is "service" -> label "Servicio" — the pill must be gone.
    expect(within(detail).queryByText("Servicio")).not.toBeInTheDocument();
  });

  it("shows the Confidencial marker once in the detail panel, on the phone it describes", async () => {
    const contacts = structuredClone(defaultContacts);
    const phone = contacts.records[0]!.contactMethods.phones[0]!;
    phone.confidential = true;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    const markers = within(detail).getAllByText("Confidencial");
    expect(markers).toHaveLength(1);
    expect(markers[0]!.closest(`[data-testid="contact-phone-${phone.id}"]`)).not.toBeNull();
    expect(within(detail).queryByText("Servicio")).not.toBeInTheDocument();
  });

  it("composes the title as '{service} - {displayName}' in the list card and detail view when the service adds context", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.displayName = "Nereida";
    contacts.records[0]!.organization.service = "Alergia";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    expect(within(list).getByText("Alergia - Nereida")).toBeInTheDocument();

    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getByText("Alergia - Nereida")).toBeInTheDocument();
    // The raw displayName ("Nereida") is otherwise hidden inside the
    // composed title, so it's always surfaced as its own labeled card in the detail view.
    expect(within(detail).getByText("Nombre y Apellidos")).toBeInTheDocument();
    expect(within(detail).getByText("Nereida")).toBeInTheDocument();
  });

  it("collapses the composed title to just the service when it already contains the displayName as a substring", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.displayName = "Francisco Artíles";
    contacts.records[0]!.organization.service = "Cocina Francisco Artíles";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    // Service already contains the full name — must NOT render as
    // "Cocina Francisco Artíles - Francisco Artíles". The title (h3) itself
    // must be exactly "Cocina Francisco Artíles" with no appended name — the
    // subtitle's name line (not an exact duplicate of the service, only a
    // substring match) may still separately show "Francisco Artíles".
    expect(
      within(list).queryByText(/Cocina Francisco Artíles - Francisco Artíles/)
    ).not.toBeInTheDocument();
    const matches = within(list).getAllByText("Cocina Francisco Artíles");
    expect(matches.some((el) => el.tagName === "H3")).toBe(true);

    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(
      within(detail).queryByText(/Cocina Francisco Artíles - Francisco Artíles/)
    ).not.toBeInTheDocument();
    expect(within(detail).getByText("Cocina Francisco Artíles")).toBeInTheDocument();
    // Service merely CONTAINS the full name as a substring (a
    // data-entry convention for this row), it does not EXACTLY equal it —
    // "Francisco Artíles" is still a genuine, distinct name and must be shown
    // in its own card, not hidden behind the empty-state placeholder. Only an
    // exact displayName/service match (see the Sindicato Médico test below)
    // represents the "blank Nombre column fell back to service" case.
    expect(within(detail).getByText("Nombre y Apellidos")).toBeInTheDocument();
    expect(within(detail).getByText("Francisco Artíles")).toBeInTheDocument();
    expect(within(detail).queryByText("Sin nombre y apellidos registrado")).not.toBeInTheDocument();
  });

  it("keeps the title unchanged when the service duplicates the displayName, in both list card and detail view", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.displayName = "Helipuerto (Secretaría)";
    contacts.records[0]!.organization.service = "Helipuerto (Secretaría)";
    contacts.records[0]!.organization.area = undefined;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    expect(within(list).queryByText(/Helipuerto \(Secretaría\) - Helipuerto \(Secretaría\)/)).not.toBeInTheDocument();
    expect(within(list).getAllByText("Helipuerto (Secretaría)")).toHaveLength(1);

    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).queryByText(/Helipuerto \(Secretaría\) - Helipuerto \(Secretaría\)/)).not.toBeInTheDocument();
    // displayName exactly duplicates the service — "Helipuerto
    // (Secretaría)" must appear only ONCE in the detail view. With no real
    // name value, the entire Nombre y Apellidos section stays hidden.
    expect(within(detail).getAllByText("Helipuerto (Secretaría)").length).toBe(1);
    expect(within(detail).queryByText("Nombre y Apellidos")).not.toBeInTheDocument();
    expect(within(detail).queryByText("Sin nombre y apellidos registrado")).not.toBeInTheDocument();
  });

  it("uses location in the title when imported data has no distinct name", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.displayName = "Lencería";
    contacts.records[0]!.organization.service = "Lencería";
    contacts.records[0]!.location = { building: "San Roque de Guía", text: "San Roque de Guía" };

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    expect(within(list).getByRole("heading", { name: "Lencería - San Roque de Guía" })).toBeInTheDocument();

    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getByRole("heading", { name: "Lencería - San Roque de Guía" })).toBeInTheDocument();
  });

  it("omits Nombre y Apellidos when displayName is just the service label repeated, e.g. blank ODS 'Nombre' column", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.displayName = "Sindicato Médico";
    contacts.records[0]!.organization.service = "Sindicato Médico";
    contacts.records[0]!.organization.area = undefined;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    // The title correctly shows just "Sindicato Médico" (exact-match, no
    // composition) exactly once.
    expect(within(detail).getAllByText("Sindicato Médico").length).toBe(1);
    // The Nombre y Apellidos card must not render without a real name.
    expect(within(detail).queryByText("Nombre y Apellidos")).not.toBeInTheDocument();
    expect(within(detail).queryByText("Sin nombre y apellidos registrado")).not.toBeInTheDocument();
  });

  it("leaves the title unchanged when organization.service is absent", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.displayName = "Recepción Central";
    contacts.records[0]!.organization.service = undefined;

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const list = screen.getByRole("list", { name: "Resultados de la agenda" });
    // "Recepción Central" now appears twice in the list card too — once as
    // the (uncomposed, no-service) title, and once as the subtitle's name
    // line (organization.service is absent, so it isn't treated as a
    // duplicate and the name still renders).
    expect(within(list).getAllByText("Recepción Central").length).toBe(2);

    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    // "Recepción Central" now appears twice in the detail view — once as
    // the (uncomposed) title, and once in the always-visible "Nombre y Apellidos"
    // card — so assert on both occurrences instead of a single unique match.
    expect(within(detail).getAllByText("Recepción Central").length).toBe(2);
    expect(within(detail).getByText("Nombre y Apellidos")).toBeInTheDocument();
  });

  it("no longer renders the Unidad/Servicio/Área card in the contact detail view", async () => {
    const contacts = structuredClone(defaultContacts);

    useAppStore.setState({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      },
      selectedRecordId: contacts.records[1]!.id,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });

    expect(within(detail).queryByText("Unidad")).not.toBeInTheDocument();
    expect(within(detail).queryByText("Servicio")).not.toBeInTheDocument();
    expect(within(detail).queryByText("Área")).not.toBeInTheDocument();
  });

  it("shows the Ubicación card with location data when present", async () => {
    const contacts = structuredClone(defaultContacts);

    useAppStore.setState({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      },
      selectedRecordId: contacts.records[1]!.id,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });

    expect(within(detail).getByText("Ubicación")).toBeInTheDocument();
    expect(within(detail).getByText("Avenida de ejemplo, 10")).toBeInTheDocument();
  });

  it("shows the imported schedule when present", async () => {
    const contacts = structuredClone(defaultContacts);
    const target = contacts.records[1]!;
    target.organization.schedule = "L-V 08:00-15:00";

    useAppStore.setState({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      },
      selectedRecordId: target.id,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });

    expect(within(detail).getByText("Horario")).toBeInTheDocument();
    expect(within(detail).getByText("L-V 08:00-15:00")).toBeInTheDocument();
  });

  it("omits the schedule card when no schedule is present", async () => {
    const contacts = structuredClone(defaultContacts);
    const target = contacts.records[1]!;
    target.organization.schedule = "";

    useAppStore.setState({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      },
      selectedRecordId: target.id,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });

    expect(within(detail).queryByText("Horario")).not.toBeInTheDocument();
  });

  it("shows custom fields on the selected contact detail", async () => {
    const contacts = structuredClone(defaultContacts);
    const target = contacts.records[1]!;
    target.customFields = [{ id: "cf-test", key: "Horario especial", value: "L-V 08:00-15:00" }];

    useAppStore.setState({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      },
      selectedRecordId: target.id,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });

    expect(within(detail).getByText("Campos personalizados")).toBeInTheDocument();
    expect(within(detail).getByText("Horario especial")).toBeInTheDocument();
    expect(within(detail).getByText("L-V 08:00-15:00")).toBeInTheDocument();
  });

  it("omits the Ubicación card when no location data is present", async () => {
    const contacts = structuredClone(defaultContacts);

    useAppStore.setState({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      },
      selectedRecordId: contacts.records[0]!.id,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });

    expect(within(detail).queryByText("Ubicación")).not.toBeInTheDocument();
    expect(within(detail).queryByText("Sin ubicación detallada")).not.toBeInTheDocument();
  });

  // ODS parsing intentionally stores the bare floor/room value (e.g.
  // "6"), relying on display-time reconstruction of the "Planta "/"Hab "
  // prefixes (see stripPlantaPrefix in spreadsheet-parsers.ts and
  // formatLocationFloor/formatLocationRoom in shared/utils/contacts.ts). The
  // Ubicación card used to raw-join location.floor/location.room, rendering a
  // bare "6" instead of "Planta 6".
  it("prefixes floor and room with 'Planta'/'Hab' in the Ubicación card, matching locationSummary's format", async () => {
    const contacts = structuredClone(defaultContacts);
    const target = contacts.records[1]!;
    target.location = {
      ...target.location,
      center: "HUGCDN",
      floor: "6",
      room: "301"
    };

    useAppStore.setState({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      },
      selectedRecordId: target.id,
      isLoading: false,
      bootstrapStatus: "success",
      bootstrapError: "",
      bootstrapHelp: ""
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });

    const locationText = within(detail).getByText(/Planta 6/);
    expect(locationText).toBeInTheDocument();
    expect(locationText.textContent).toContain("Planta 6");
    expect(locationText.textContent).toContain("HUGCDN");
    expect(locationText.textContent).toContain("Hab 301");
    expect(locationText.textContent).not.toMatch(/·\s*6\s*·/);
  });

  it("limits result-card risk text to the visible phone while keeping detail warnings", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones = [
      {
        id: "primary-safe",
        label: "Principal",
        number: "70005",
        kind: "internal",
        isPrimary: true,
        confidential: false,
        noPatientSharing: false
      },
      {
        id: "secondary-sensitive",
        label: "Interno",
        number: "70006",
        kind: "internal",
        isPrimary: false,
        confidential: true,
        noPatientSharing: true
      }
    ];

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.queryByText("Número interno confidencial.")).not.toBeInTheDocument();
    expect(screen.queryByText("No compartir con pacientes.")).not.toBeInTheDocument();
    expect(screen.queryByText("No compartas este contacto con pacientes ni acompañantes.")).not.toBeInTheDocument();
  });

  it("hides the entire Teléfonos section (heading, counter, empty-state copy) when a record has no phones", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones = [];

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.queryByText("Teléfonos")).not.toBeInTheDocument();
    expect(screen.queryByText("0 disponibles")).not.toBeInTheDocument();
    expect(screen.queryByText("No hay teléfonos registrados.")).not.toBeInTheDocument();
  });

  it("exposes selected result state programmatically", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();

    const selectedButton = screen.getByRole("button", { name: /admisión general/i });
    expect(selectedButton).toHaveAttribute("aria-pressed", "true");
  });

  it("renders record actions without visual ordinal or type markers and keeps flagged numbers in detail", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.location = { building: "Hospital General" };
    contacts.records[0]!.contactMethods.phones[0]!.confidential = true;
    contacts.records[0]!.contactMethods.phones[0]!.extension = "55102";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } }
    });

    renderPage();

    const list = await screen.findByRole("list", { name: "Resultados de la agenda" });
    const row = within(list).getByRole("button", { name: /admisión general/i });
    expect(within(row).queryByLabelText("Resultado 1")).not.toBeInTheDocument();
    expect(within(row).queryByLabelText("Servicio")).not.toBeInTheDocument();
    expect(within(row).getByText("Admisión · Hospital General")).toBeInTheDocument();
    expect(within(row).getByText("Ver teléfono en detalle")).toBeInTheDocument();
    expect(within(row).getByText("Confidencial")).toBeInTheDocument();
    expect(within(row).getByText("No facilitar a pacientes")).toBeInTheDocument();
    expect(within(row).queryByText(contacts.records[0]!.contactMethods.phones[0]!.number)).not.toBeInTheDocument();

    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).queryByText("Extensión 55102")).not.toBeInTheDocument();
    expect(contacts.records[0]!.contactMethods.phones[0]!.extension).toBe("55102");
    expect(within(detail).queryByRole("button", { name: /Copiar contacto principal/ })).not.toBeInTheDocument();
    expect(within(detail).getByRole("link", { name: `Editar: ${contacts.records[0]!.displayName}` })).toBeInTheDocument();
  });

  it("shows a short number on the result and selected-record detail", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones[0]!.extension = "55102";
    contacts.records[0]!.contactMethods.phones[0]!.noPatientSharing = false;
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } }
    });

    renderPage();

    const list = await screen.findByRole("list", { name: "Resultados de la agenda" });
    const row = within(list).getByRole("button", { name: /admisión general/i });
    expect(within(row).getByText("55102")).toBeInTheDocument();
    const detail = screen.getByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getByText("55102")).toBeInTheDocument();
    expect(screen.queryByText(/Corto/i)).not.toBeInTheDocument();
  });

  it("does not repeat in the detail panel an extension that is already listed as its own number", async () => {
    const contacts = structuredClone(defaultContacts);
    const [first] = contacts.records[0]!.contactMethods.phones;
    first!.extension = "55102";
    contacts.records[0]!.contactMethods.phones.push({
      id: "ph-short", label: "Número 2", number: "55102", kind: "internal", isPrimary: false, confidential: false, noPatientSharing: false
    });
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } }
    });

    renderPage();

    const detail = await screen.findByRole("region", { name: "Detalle del registro seleccionado" });
    expect(within(detail).getAllByText("55102")).toHaveLength(1);
  });

  it("caps visible results to ten per page and exposes pagination", async () => {
    const contacts = structuredClone(defaultContacts);

    for (let index = 0; index < 9; index += 1) {
      contacts.records.push({
        ...structuredClone(defaultContacts.records[0]),
        id: `extra-record-${index}`,
        displayName: `Registro extra ${index + 1}`
      });
    }

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ir a la página 2" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Página anterior" })).toHaveClass("focus-ring");
    expect(screen.queryByText("Registro extra 9")).not.toBeInTheDocument();
  });

  // Layout/scroll polish — filter bar stays visible while scrolling
  // (sticky), and the results list / detail panel are bounded to the viewport
  // (overflow-y-auto) instead of growing the page indefinitely.
  it("keeps the filter bar sticky and bounds the results list/detail panel height", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();

    const searchInput = screen.getByLabelText("Buscar");
    const filterBar = searchInput.closest("div.lg\\:sticky");
    expect(filterBar).toHaveClass("lg:sticky");

    const resultsList = screen.getByRole("list", { name: "Resultados de la agenda" });
    expect(resultsList).toHaveClass("overflow-y-auto");

    const detailPanel = screen.getByRole("heading", { name: "Detalle del registro" }).closest("div.overflow-y-auto");
    expect(detailPanel).not.toBeNull();
  });

  it("announces the empty result state as a status update", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Buscar"), {
      target: { value: "sin-coincidencias" }
    });

    expect(await screen.findByText("No se han encontrado resultados para esta búsqueda.")).toBeInTheDocument();

    // The result count stays a polite live region even at zero results so
    // "0 resultados" is announced alongside the empty-state panel (StatePanel
    // drives its own announcement via a separate sr-only status region — see
    // StatePanel.tsx).
    const statusRegions = screen.getAllByRole("status");
    expect(statusRegions).toHaveLength(2);
    const countRegion = statusRegions.find((region) => region.textContent?.includes("0 resultados"));
    expect(countRegion).toBeDefined();
    expect(countRegion).toHaveAttribute("aria-live", "polite");
    expect(countRegion).toHaveAttribute("aria-atomic", "true");

    // StatePanel's own sr-only status region announces the empty-state title
    // and message together, shortly after mount.
    const announcementRegion = statusRegions.find((region) => region !== countRegion);
    expect(announcementRegion).toBeDefined();
    await waitFor(() => {
      expect(announcementRegion).toHaveTextContent(
        "Sin resultados. No se han encontrado resultados para esta búsqueda."
      );
    });
  });

  it("moves selection to the new page when pagination changes", async () => {
    const contacts = structuredClone(defaultContacts);

    for (let index = 0; index < 9; index += 1) {
      contacts.records.push({
        ...structuredClone(defaultContacts.records[0]),
        id: `paged-record-${index}`,
        displayName: `Paginado ${index + 1}`
      });
    }

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Ir a la página 2" }));

    // With RESULTS_PER_PAGE=10 and 11 total records (2 defaultContacts + 9 extras),
    // page 2 contains only "Paginado 9" which is auto-selected as the first record.
    const selectedOption = screen.getByRole("button", { name: /paginado 9/i });
    expect(selectedOption).toHaveAttribute("aria-pressed", "true");
  });

  it("Arrow Down moves selection to the next record in the list", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    // First record should be selected by default
    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    expect(firstButton).toHaveAttribute("aria-pressed", "true");

    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "ArrowDown" });

    const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });
    expect(secondButton).toHaveAttribute("aria-pressed", "true");
    expect(firstButton).toHaveAttribute("aria-pressed", "false");
  });

  it("Arrow Up moves selection to the previous record in the list", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    // Move to second record first
    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "ArrowDown" });
    const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });
    expect(secondButton).toHaveAttribute("aria-pressed", "true");

    // Now move back up
    secondButton.focus();
    fireEvent.keyDown(secondButton, { key: "ArrowUp" });
    expect(firstButton).toHaveAttribute("aria-pressed", "true");
    expect(secondButton).toHaveAttribute("aria-pressed", "false");
  });

  it("Arrow Down wraps from last to first record", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    // Move to last record (index 1 of 2)
    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "ArrowDown" });
    // Wrap back to first
    const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });
    secondButton.focus();
    fireEvent.keyDown(secondButton, { key: "ArrowDown" });

    expect(firstButton).toHaveAttribute("aria-pressed", "true");
  });

  it("Arrow Up wraps from first to last record", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    // First record is selected; Arrow Up should wrap to last
    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "ArrowUp" });

    const lastButton = screen.getByRole("button", { name: /centro de salud demo/i });
    expect(lastButton).toHaveAttribute("aria-pressed", "true");
  });

  it("Home key jumps selection to the first record in the list", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    // Move to the last record first
    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "ArrowDown" });
    const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });
    expect(secondButton).toHaveAttribute("aria-pressed", "true");

    // Home jumps back to the first record
    secondButton.focus();
    fireEvent.keyDown(secondButton, { key: "Home" });
    expect(firstButton).toHaveAttribute("aria-pressed", "true");
    expect(secondButton).toHaveAttribute("aria-pressed", "false");
  });

  it("End key jumps selection to the last record in the list", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    // First record is selected by default; End jumps to the last record
    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "End" });

    const lastButton = screen.getByRole("button", { name: /centro de salud demo/i });
    expect(lastButton).toHaveAttribute("aria-pressed", "true");
    expect(firstButton).toHaveAttribute("aria-pressed", "false");
  });

  // The arrow/Home/End tests above only assert aria-pressed
  // (selection state) — they never assert that DOM focus actually followed.
  // focusRecordButton() moves focus via requestAnimationFrame, which is the
  // genuinely risky part of the roving-tabindex extraction (wiring the
  // hook's abstract index arithmetic to real DOM focus); useRovingTabIndex's
  // own unit tests only cover the arithmetic. These regression tests assert
  // that DOM focus AND aria-pressed selection move together for real keydown
  // events, using waitFor to await the deferred rAF focus call.
  describe("keyboard navigation moves DOM focus together with selection", () => {
    const bootstrap = () => {
      window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
        contacts: defaultContacts,
        settings: {
          editorName: "",
          dataFilePath: "/tmp/data/contacts.json",
          backupDirectoryPath: "/tmp/backups",
          ui: { showInactiveByDefault: false }
        }
      });
    };

    it("ArrowDown moves both DOM focus and selection to the next record", async () => {
      bootstrap();
      renderPage();
      await screen.findByRole("list", { name: "Resultados de la agenda" });

      const firstButton = screen.getByRole("button", { name: /admisión general/i });
      const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });

      firstButton.focus();
      fireEvent.keyDown(firstButton, { key: "ArrowDown" });

      await waitFor(() => expect(secondButton).toHaveFocus());
      expect(secondButton).toHaveAttribute("aria-pressed", "true");
      expect(firstButton).toHaveAttribute("aria-pressed", "false");
    });

    it("ArrowUp moves both DOM focus and selection to the previous record", async () => {
      bootstrap();
      renderPage();
      await screen.findByRole("list", { name: "Resultados de la agenda" });

      const firstButton = screen.getByRole("button", { name: /admisión general/i });
      const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });

      firstButton.focus();
      fireEvent.keyDown(firstButton, { key: "ArrowDown" });
      await waitFor(() => expect(secondButton).toHaveFocus());

      fireEvent.keyDown(secondButton, { key: "ArrowUp" });

      await waitFor(() => expect(firstButton).toHaveFocus());
      expect(firstButton).toHaveAttribute("aria-pressed", "true");
      expect(secondButton).toHaveAttribute("aria-pressed", "false");
    });

    it("Home moves both DOM focus and selection to the first record", async () => {
      bootstrap();
      renderPage();
      await screen.findByRole("list", { name: "Resultados de la agenda" });

      const firstButton = screen.getByRole("button", { name: /admisión general/i });
      const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });

      firstButton.focus();
      fireEvent.keyDown(firstButton, { key: "ArrowDown" });
      await waitFor(() => expect(secondButton).toHaveFocus());

      fireEvent.keyDown(secondButton, { key: "Home" });

      await waitFor(() => expect(firstButton).toHaveFocus());
      expect(firstButton).toHaveAttribute("aria-pressed", "true");
      expect(secondButton).toHaveAttribute("aria-pressed", "false");
    });

    it("End moves both DOM focus and selection to the last record", async () => {
      bootstrap();
      renderPage();
      await screen.findByRole("list", { name: "Resultados de la agenda" });

      const firstButton = screen.getByRole("button", { name: /admisión general/i });
      const lastButton = screen.getByRole("button", { name: /centro de salud demo/i });

      firstButton.focus();
      fireEvent.keyDown(firstButton, { key: "End" });

      await waitFor(() => expect(lastButton).toHaveFocus());
      expect(lastButton).toHaveAttribute("aria-pressed", "true");
      expect(firstButton).toHaveAttribute("aria-pressed", "false");
    });
  });

  it("Enter key does not change selection but does not throw", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    expect(firstButton).toHaveAttribute("aria-pressed", "true");

    // Enter should confirm/keep selection without changing it
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "Enter" });

    expect(firstButton).toHaveAttribute("aria-pressed", "true");
  });

  it("keyboard nav updates selectedRecordId in the store correctly", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    const initialId = useAppStore.getState().selectedRecordId;
    expect(initialId).toBe(defaultContacts.records[0]!.id);

    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "ArrowDown" });

    await waitFor(() => {
      expect(useAppStore.getState().selectedRecordId).toBe(defaultContacts.records[1]!.id);
    });
  });

  it("mouse click still selects a record and overrides keyboard selection", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    await screen.findByRole("list", { name: "Resultados de la agenda" });

    // Move to second via keyboard
    const firstButton = screen.getByRole("button", { name: /admisión general/i });
    firstButton.focus();
    fireEvent.keyDown(firstButton, { key: "ArrowDown" });
    const secondButton = screen.getByRole("button", { name: /centro de salud demo/i });
    expect(secondButton).toHaveAttribute("aria-pressed", "true");

    // Click first via mouse
    fireEvent.click(firstButton);
    expect(firstButton).toHaveAttribute("aria-pressed", "true");
    expect(secondButton).toHaveAttribute("aria-pressed", "false");
  });

  it("detail panel is wrapped in a region landmark with accessible label", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Detalle del registro seleccionado" })).toBeInTheDocument();
  });

  it("edit action exposes a contextual aria-label with the selected contact's name", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();

    const firstRecord = defaultContacts.records[0]!;
    const editLink = screen.getByRole("link", { name: `Editar: ${firstRecord.displayName}` });
    expect(editLink).toHaveAttribute("href", `/contacts/${firstRecord.id}/edit`);
    expect(editLink.querySelector("svg")).toBeInTheDocument();
    expect(editLink).toHaveTextContent("");
    expect(editLink.previousElementSibling).toHaveRole("heading", { level: 3 });
  });

  it("centres the edit action on the detail header label instead of dropping it below", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    const editLink = await screen.findByRole("link", { name: `Editar: ${defaultContacts.records[0]!.displayName}` });
    const headerRow = editLink.parentElement!;
    expect(headerRow).toHaveClass("items-center");
    expect(headerRow).not.toHaveClass("items-start");
  });

  it("keeps the search bar sticky only on the two-column layout and the pinned card in normal flow", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    const searchBar = (await screen.findByLabelText("Buscar")).closest(".lg\\:sticky");
    expect(searchBar).not.toBeNull();
    expect(searchBar).not.toHaveClass("sticky");
    const pinned = screen.getByRole("complementary", { name: "Contacto destacado de citas" });
    expect(pinned.className).not.toMatch(/\b(sticky|absolute|fixed)\b/);
  });

  it("empty detail state icon is hidden from assistive technology", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();

    // A query with no matches clears the selection, revealing the empty detail state.
    fireEvent.change(screen.getByLabelText("Buscar"), {
      target: { value: "sin-coincidencias" }
    });

    const emptyDetail = (await screen.findByText("Selecciona un registro")).closest("div");
    const icon = emptyDetail?.querySelector("svg");
    expect(icon).not.toBeNull();
    expect(icon).toHaveAttribute("aria-hidden", "true");
  });

  it("selected record name is rendered as an h4 heading", async () => {
    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts: defaultContacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: { showInactiveByDefault: false }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    const heading = screen.getByRole("heading", { name: /admisión general/i, level: 4 });
    expect(heading).toBeInTheDocument();
    expect(heading.tagName.toLowerCase()).toBe("h4");
  });

  it("renders email details and wraps long notes safely", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.emails = [
      {
        id: "email-primary",
        address: "registro.largo@hospital-canarias.local",
        label: "Laboral",
        isPrimary: true
      }
    ];
    contacts.records[0]!.notes = "nota-super-larga-sin-espacios-que-debe-romperse-correctamente-en-la-caja-del-detalle";

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.getByText("Correos electrónicos")).toBeInTheDocument();
    expect(screen.getByText("registro.largo@hospital-canarias.local")).toBeInTheDocument();
    expect(screen.getByText("Laboral")).toBeInTheDocument();
    expect(screen.getAllByText("Principal").length).toBeGreaterThan(0);
    expect(screen.getByText(/nota-super-larga/)).toHaveClass("break-words");
  });

  it("hides the entire Correos electrónicos section (heading, counter, empty-state copy) when a record has no emails", async () => {
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.emails = [];

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.queryByText("Correos electrónicos")).not.toBeInTheDocument();
    expect(screen.queryByText("0 disponibles")).not.toBeInTheDocument();
    expect(screen.queryByText("No hay correos registrados.")).not.toBeInTheDocument();
  });

  it("shows the confidential list-card flag immediately after marking a non-preferred phone confidential", async () => {
    // Regression test: the badge previously only checked the single "preferred"
    // (non-sensitive) phone returned by getPreferredResultPhone, so a record
    // whose ONLY confidential phone is a secondary/non-preferred one never
    // showed the badge — it looked stale even though the underlying record was
    // already fully up to date (mirroring the real edit-and-save flow, where
    // useContactForm calls setContacts(result.contacts) with a freshly built
    // dataset, no remount or reload involved).
    const contacts = structuredClone(defaultContacts);
    contacts.records[0]!.contactMethods.phones = [
      {
        id: "primary-safe",
        label: "Principal",
        number: "70005",
        kind: "internal",
        isPrimary: true,
        confidential: false,
        noPatientSharing: false
      },
      {
        id: "secondary-not-yet-confidential",
        label: "Interno",
        number: "70006",
        kind: "internal",
        isPrimary: false,
        confidential: false,
        noPatientSharing: false
      }
    ];

    window.hospitalDirectory.getBootstrapData = vi.fn().mockResolvedValue({
      contacts,
      settings: {
        editorName: "",
        dataFilePath: "/tmp/data/contacts.json",
        backupDirectoryPath: "/tmp/backups",
        ui: {
          showInactiveByDefault: false
        }
      }
    });

    renderPage();

    expect(await screen.findByLabelText("Buscar")).toBeInTheDocument();
    expect(screen.queryByText("Confidencial")).not.toBeInTheDocument();

    // Simulate the save flow's store update (useContactForm's submit handler
    // calls setContacts(result.contacts) with the freshly saved dataset — no
    // page reload, no remount). The edited phone is the SECONDARY (non-preferred)
    // one, which getPreferredResultPhone would never surface as the displayed
    // number — the badge must still reflect it.
    const savedContacts = structuredClone(contacts);
    savedContacts.records[0]!.contactMethods.phones[1]!.confidential = true;
    useAppStore.getState().setContacts(savedContacts);

    await waitFor(() => {
      const list = screen.getByRole("list", { name: "Resultados de la agenda" });
      const row = within(list).getByRole("button", { name: /admisión general/i });
      expect(within(row).getByText("Confidencial")).toBeInTheDocument();
    });

    // The displayed number stays the safe/preferred one — only the aggregate
    // warning badge should reflect the newly-confidential secondary phone.
    expect(screen.getAllByText("70005").length).toBeGreaterThan(0);
  });

  describe("service modal from the Agenda service rail", () => {
    const LocationProbe = () => {
      const location = useLocation();
      const navigationType = useNavigationType();
      return <p data-testid="location" data-type={navigationType} data-key={location.key}>{`${location.pathname}${location.search}`}</p>;
    };

    const renderWithRail = (path: string) =>
      render(
        <MemoryRouter initialEntries={[path]} future={{ v7_startTransition: true, v7_relativeSplatPath: true }}>
          <LocationProbe />
          <AgendaServiceRail />
          <Routes>
            <Route path="/" element={<DirectoryPage />} />
            <Route path="/centers/:centerId" element={<DirectoryPage />} />
          </Routes>
        </MemoryRouter>
      );

    const pageSearch = () => screen.getByLabelText("Buscar", { selector: "#directory-search" });
    const location = () => screen.getByTestId("location");

    beforeEach(() => {
      useAppStore.setState({
        contacts: defaultContacts,
        settings: { editorName: "", dataFilePath: "/tmp/data/contacts.json", backupDirectoryPath: "/tmp/backups", ui: { showInactiveByDefault: false } },
        selectedRecordId: null,
        isLoading: false,
        bootstrapStatus: "success",
        bootstrapError: "",
        bootstrapHelp: "",
        query: "mi busqueda"
      });
    });

    it("opens the modal from a deep link and Cerrar removes the parameter without leaving the page", async () => {
      renderWithRail("/?servicio=sindicatos");

      expect(await screen.findByRole("dialog", { name: "Sindicatos" })).toBeInTheDocument();
      expect(screen.getByRole("link", { name: "Sindicatos" })).toHaveAttribute("aria-current", "true");
      expect(pageSearch()).toHaveValue("mi busqueda");

      fireEvent.click(screen.getByRole("button", { name: "Cerrar" }));

      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(location()).toHaveTextContent(/^\/$/);
      expect(location()).toHaveAttribute("data-type", "REPLACE");
      expect(pageSearch()).toHaveValue("mi busqueda");
    });

    it("steps back to the entry before the rail click, leaving no duplicate Agenda entry, and refocuses that link", async () => {
      renderWithRail("/");
      const initialKey = (await screen.findByTestId("location")).getAttribute("data-key");

      fireEvent.click(screen.getByRole("link", { name: "Almacenes" }));
      fireEvent.click(await screen.findByRole("button", { name: "Cerrar" }));

      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(location()).toHaveAttribute("data-type", "POP");
      expect(location().getAttribute("data-key")).toBe(initialKey);
      expect(location()).toHaveTextContent(/^\/$/);
      await waitFor(() => expect(screen.getByRole("link", { name: "Almacenes" })).toHaveFocus());
    });

    it("opens nothing for an unknown service", async () => {
      renderWithRail("/?servicio=no-existe");

      await screen.findByLabelText("Buscar", { selector: "#directory-search" });

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    it("ignores the parameter on a secondary center", async () => {
      renderWithRail("/centers/hsrg?servicio=almacenes");

      await screen.findByLabelText("Buscar", { selector: "#directory-search" });

      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
  });
});
