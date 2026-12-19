import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import type { ContactRecord } from "../../../shared/types/contact";
import { DirectoryResultCard } from "./DirectoryResultCard";

const record: ContactRecord = {
  id: "r1",
  externalId: "r1",
  type: "service",
  displayName: "Una persona con un nombre muy largo",
  organization: { department: "Almacenes", service: "Un servicio con un nombre larguísimo" },
  contactMethods: { phones: [], emails: [], socials: [] },
  beepers: [],
  aliases: [],
  tags: [],
  status: "active",
  source: { externalId: "r1", sheetSlug: "test", sheetRow: "1" },
  audit: { createdAt: "2026-01-01T00:00:00Z", updatedAt: "2026-01-01T00:00:00Z", createdBy: "test", updatedBy: "test" }
};

describe("DirectoryResultCard", () => {
  afterEach(cleanup);

  it("truncates the title when it is a selectable list row", () => {
    render(<ul><DirectoryResultCard record={record} onSelect={() => undefined} /></ul>);

    expect(screen.getByRole("heading", { level: 3 })).toHaveClass("truncate");
  });

  it("wraps the title instead of truncating it in the read-only variant", () => {
    render(<ul><DirectoryResultCard record={record} /></ul>);

    const title = screen.getByRole("heading", { level: 3 });
    expect(title).toHaveClass("break-words");
    expect(title).not.toHaveClass("truncate");
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("shows every phone and no privacy text for a stored phone that still carries the removed flags", () => {
    const hidden: ContactRecord = {
      ...record,
      contactMethods: {
        ...record.contactMethods,
        phones: [{ id: "p1", label: "General", number: "928111111", extension: "1234", kind: "internal", isPrimary: true, confidential: true, noPatientSharing: true }]
      }
    };
    render(<ul><DirectoryResultCard record={hidden} /></ul>);

    expect(screen.getByText("928111111")).toBeInTheDocument();
    expect(screen.getByText("1234")).toBeInTheDocument();
    expect(screen.queryByText(/Corto/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Confidencial|No facilitar|Ver teléfono/)).not.toBeInTheDocument();
  });

  it("shows the preferred number on the list card whatever flags the stored phone carries", () => {
    const flagged: ContactRecord = {
      ...record,
      contactMethods: {
        ...record.contactMethods,
        phones: [
          { id: "p1", label: "General", number: "928111111", kind: "internal", isPrimary: false },
          { id: "p2", label: "General", number: "928222222", kind: "internal", isPrimary: true, confidential: true, noPatientSharing: true }
        ]
      }
    };
    render(<ul><DirectoryResultCard record={flagged} onSelect={() => undefined} /></ul>);

    expect(screen.getByText("928222222")).toBeInTheDocument();
    expect(screen.queryByText(/Confidencial|No facilitar|Ver teléfono/)).not.toBeInTheDocument();
  });

  it("shows a number once when it is also the extension of a longer phone", () => {
    const duplicated: ContactRecord = {
      ...record,
      contactMethods: {
        ...record.contactMethods,
        phones: [
          { id: "p1", label: "General", number: "928111111", extension: "1234", kind: "internal", isPrimary: true },
          { id: "p2", label: "Corto", number: "1234", kind: "internal", isPrimary: false }
        ]
      }
    };
    render(<ul><DirectoryResultCard record={duplicated} /></ul>);

    expect(screen.getAllByText("1234")).toHaveLength(1);
    expect(screen.getByText("928111111")).toBeInTheDocument();
  });

  it("shows a distinct extension of the list-card phone as a plain number without a label", () => {
    const withExtension: ContactRecord = {
      ...record,
      contactMethods: {
        ...record.contactMethods,
        phones: [{ id: "p1", label: "General", number: "928111111", extension: "1234", kind: "internal", isPrimary: true }]
      }
    };
    render(<ul><DirectoryResultCard record={withExtension} onSelect={() => undefined} /></ul>);

    expect(screen.getByText("1234")).toBeInTheDocument();
    expect(screen.queryByText(/Corto/)).not.toBeInTheDocument();
  });

  it("does not repeat the card number when the extension equals it", () => {
    const sameValue: ContactRecord = {
      ...record,
      contactMethods: {
        ...record.contactMethods,
        phones: [{ id: "p1", label: "General", number: "1234", extension: "1234", kind: "internal", isPrimary: true }]
      }
    };
    render(<ul><DirectoryResultCard record={sameValue} onSelect={() => undefined} /></ul>);

    expect(screen.getAllByText("1234")).toHaveLength(1);
  });

  it("keeps both extensions of one number on the card", () => {
    const twoExtensions: ContactRecord = {
      ...record,
      contactMethods: {
        ...record.contactMethods,
        phones: [
          { id: "p1", label: "General", number: "928000000", extension: "101", kind: "internal", isPrimary: true },
          { id: "p2", label: "General", number: "928000000", extension: "102", kind: "internal", isPrimary: false }
        ]
      }
    };
    render(<ul><DirectoryResultCard record={twoExtensions} /></ul>);

    expect(screen.getAllByText("928000000")).toHaveLength(1);
    expect(screen.getByText("101")).toBeInTheDocument();
    expect(screen.getByText("102")).toBeInTheDocument();
  });
});
