import { describe, expect, it } from "vitest";
import {
  searchRecords,
  _getFuseCacheEntry,
  _getRecordSearchTextCacheEntry,
  getPreferredResultPhone,
  normalizeTag
} from "./search.service";
import { defaultContacts } from "../../shared/fixtures/defaultContacts";
import type { ContactRecord } from "../../shared/types/contact";
import type { DirectoryFilters } from "./search.service";

const records = defaultContacts.records as ContactRecord[];

const defaultFilters: DirectoryFilters = {
  selectedType: "all",
  selectedArea: "all",
  selectedTags: [],
  showInactive: true
};

const buildLargeSearchFixture = (count: number): ContactRecord[] =>
  Array.from({ length: count }, (_, index) => ({
    ...structuredClone(records[index % records.length]!),
    id: `benchmark-${index}`,
    displayName: `Equipo ${index}`,
    organization: {
      ...structuredClone(records[index % records.length]!.organization),
      department: index % 2 === 0 ? "Norte" : "Sur"
    },
    aliases: [],
    tags: [],
    notes: ""
  }));

describe("searchRecords", () => {
  it("returns all records when the query is empty", () => {
    const result = searchRecords(records, "", defaultFilters);
    expect(result).toHaveLength(records.length);
  });

  it("returns all records when the query is whitespace only", () => {
    const result = searchRecords(records, "   ", defaultFilters);
    expect(result).toHaveLength(records.length);
  });

  it("finds a record by display name", () => {
    const result = searchRecords(records, "Admisión General", defaultFilters);
    expect(result.length).toBeGreaterThan(0);
    expect(result[0]?.displayName).toBe("Admisión General");
  });

  it("finds a record by alias", () => {
    const result = searchRecords(records, "mostrador admisión", defaultFilters);
    expect(result.length).toBeGreaterThan(0);
    expect(result[0]?.displayName).toBe("Admisión General");
  });

  it("finds a record by phone number", () => {
    const result = searchRecords(records, "928000000", defaultFilters);
    expect(result.length).toBeGreaterThan(0);
    expect(result[0]?.displayName).toBe("Centro de Salud Demo - Información");
  });

  it("finds a record by center", () => {
    const withCenter = structuredClone(records);
    withCenter[0]!.location = { ...withCenter[0]!.location, center: "Hospital Central" };
    expect(searchRecords(withCenter, "Hospital Central", defaultFilters)[0]?.id).toBe(withCenter[0]!.id);
  });

  it("filters inactive records when showInactive is false", () => {
    const recordsWithInactive = structuredClone(records);
    recordsWithInactive[1]!.status = "inactive";

    const result = searchRecords(recordsWithInactive, "", { ...defaultFilters, showInactive: false });
    expect(result).toHaveLength(1);
    expect(result[0]?.status).toBe("active");
  });

  it("filters by record type", () => {
    const result = searchRecords(records, "", { ...defaultFilters, selectedType: "service" });
    expect(result.every((r) => r.type === "service")).toBe(true);
  });

  it("filters by area", () => {
    const result = searchRecords(records, "", { ...defaultFilters, selectedArea: "gestion-administracion" });
    expect(result.every((r) => r.organization.area === "gestion-administracion")).toBe(true);
  });

  it("filters by selected tags", () => {
    const result = searchRecords(records, "", { ...defaultFilters, selectedTags: ["admisión"] });
    expect(result).toHaveLength(1);
    expect(result[0]?.displayName).toBe("Admisión General");
  });

  it("matches any selected tag across multi-tag filtering", () => {
    const taggedRecords = structuredClone(records) as ContactRecord[];
    taggedRecords[1]!.tags = ["urgencias"];

    const result = searchRecords(taggedRecords, "", { ...defaultFilters, selectedTags: ["admisión", "urgencias"] });
    expect(result).toHaveLength(2);
  });

  it("matches tags deterministically with Spanish normalization", () => {
    expect(normalizeTag(" Admisión ")).toBe("admisión");
  });

  it("reuses the Fuse instance for the same records array reference", () => {
    searchRecords(records, "Ana", defaultFilters);
    const fuseInstanceAfterFirst = _getFuseCacheEntry(records);

    searchRecords(records, "Mostrador", defaultFilters);
    const fuseInstanceAfterSecond = _getFuseCacheEntry(records);

    expect(fuseInstanceAfterFirst).toBeDefined();
    expect(fuseInstanceAfterSecond).toBeDefined();
    expect(fuseInstanceAfterFirst).toBe(fuseInstanceAfterSecond);
    expect(fuseInstanceAfterSecond?.options.includeMatches).toBe(false);
  });

  it("creates a new Fuse instance for a different records array reference", () => {
    const recordsCopy = structuredClone(records) as ContactRecord[];

    searchRecords(records, "Admisión", defaultFilters);
    searchRecords(recordsCopy, "Admisión", defaultFilters);

    const fuseForOriginal = _getFuseCacheEntry(records);
    const fuseForCopy = _getFuseCacheEntry(recordsCopy);

    expect(fuseForOriginal).toBeDefined();
    expect(fuseForCopy).toBeDefined();
    expect(fuseForOriginal).not.toBe(fuseForCopy);
  });

  it("caches normalized fallback text without retaining replaced record arrays", () => {
    const fallbackRecords = buildLargeSearchFixture(4);

    expect(_getRecordSearchTextCacheEntry(fallbackRecords[0]!)).toBeUndefined();
    searchRecords(fallbackRecords, "equipo norte", defaultFilters);
    const cachedText = _getRecordSearchTextCacheEntry(fallbackRecords[0]!);
    searchRecords(fallbackRecords, "equipo sur", defaultFilters);

    expect(cachedText).toContain("equipo 0");
    expect(_getRecordSearchTextCacheEntry(fallbackRecords[0]!)).toBe(cachedText);
  });

  it("prioritizes display name matches over lower-weight service matches", () => {
    const rankingRecords: ContactRecord[] = [
      {
        ...structuredClone(records[0]),
        id: "display-name-match",
        displayName: "Urgencias",
        organization: {
          ...structuredClone(records[0]!.organization),
          department: "Admisión",
          service: "Información general"
        },
        aliases: [],
        tags: []
      },
      {
        ...structuredClone(records[1]),
        id: "service-match",
        displayName: "Mostrador principal",
        organization: {
          ...structuredClone(records[1]!.organization),
          department: "Atención",
          service: "Urgencias"
        },
        aliases: [],
        tags: []
      }
    ];

    const result = searchRecords(rankingRecords, "Urgencias", defaultFilters);

    expect(result[0]?.id).toBe("display-name-match");
  });

  it("prioritizes extension matches over service-only matches", () => {
    const rankingRecords: ContactRecord[] = [
      {
        ...structuredClone(records[0]),
        id: "extension-match",
        displayName: "Control interno",
        contactMethods: {
          ...structuredClone(records[0]!.contactMethods),
          phones: [
            {
              id: "phone-extension",
              label: "Interno",
              number: "70005",
              extension: "4455",
              kind: "internal",
              isPrimary: true
            }
          ]
        },
        organization: {
          ...structuredClone(records[0]!.organization),
          service: "Admisión"
        }
      },
      {
        ...structuredClone(records[1]),
        id: "service-only",
        displayName: "Central telefónica",
        organization: {
          ...structuredClone(records[1]!.organization),
          service: "4455"
        },
        contactMethods: {
          ...structuredClone(records[1]!.contactMethods),
          phones: [
            {
              id: "phone-main",
              label: "Principal",
              number: "928000001",
              kind: "external",
              isPrimary: true
            }
          ]
        }
      }
    ];

    const result = searchRecords(rankingRecords, "4455", defaultFilters);

    expect(result[0]?.id).toBe("extension-match");
  });

  it("matches short text queries at token boundaries instead of inside unrelated words", () => {
    const shortQueryRecords: ContactRecord[] = [
      {
        ...structuredClone(records[0]),
        id: "umi-record",
        displayName: "UMI Norte",
        aliases: [],
        tags: [],
        notes: ""
      },
      {
        ...structuredClone(records[1]),
        id: "supplies-record",
        displayName: "Suministros – Enfermería",
        aliases: [],
        tags: [],
        notes: ""
      },
      {
        ...structuredClone(records[1]),
        id: "umi-tag-record",
        displayName: "Coordinación nocturna",
        aliases: [],
        tags: ["UMI"],
        notes: ""
      }
    ];

    const result = searchRecords(shortQueryRecords, "UMI", defaultFilters);

    expect(result.map((record) => record.id).sort()).toEqual(["umi-record", "umi-tag-record"]);
  });

  it("keeps accent-insensitive matching", () => {
    const result = searchRecords(records, "admision", defaultFilters);

    expect(result[0]?.displayName).toBe("Admisión General");
  });

  it("ignores punctuation and accents in equivalent queries", () => {
    const flexibleRecords: ContactRecord[] = [{
      ...structuredClone(records[0]),
      id: "oncology-roberto",
      displayName: "Roberto",
      organization: {
        ...structuredClone(records[0]!.organization),
        service: "Oncología"
      }
    }];

    expect(searchRecords(flexibleRecords, "oncologia-roberto", defaultFilters).map((record) => record.id))
      .toEqual(["oncology-roberto"]);
  });

  it("keeps fuzzy matching for longer text queries", () => {
    const result = searchRecords(records, "Admsion General", defaultFilters);

    expect(result[0]?.displayName).toBe("Admisión General");
  });

  it("uses exact multi-token matches without building a fuzzy index", () => {
    const exactRecords = buildLargeSearchFixture(8).map((record, index) => ({
      ...record,
      displayName: index < 3 ? `Equipo Central ${index}` : `Equipo Norte ${index}`
    }));

    expect(searchRecords(exactRecords, "equipo central", defaultFilters).map((record) => record.id))
      .toEqual(exactRecords.slice(0, 3).map((record) => record.id));
    expect(_getFuseCacheEntry(exactRecords)).toBeUndefined();
  });

  it("keeps partial numeric lookup for short queries", () => {
    const result = searchRecords(records, "0000", defaultFilters);

    expect(result.map((record) => record.displayName)).toContain("Centro de Salud Demo - Información");
  });

  it("finds records by location text and notes", () => {
    const rankingRecords: ContactRecord[] = [
      {
        ...structuredClone(records[0]),
        id: "location-match",
        displayName: "Consulta externa",
        location: {
          building: "Edificio sur",
          floor: "2",
          room: "205",
          text: "Pasillo azul"
        },
        notes: "Acceso por ascensor lateral"
      },
      {
        ...structuredClone(records[1]),
        id: "notes-match",
        displayName: "Archivo",
        location: undefined,
        notes: "Pasillo azul junto al archivo clínico"
      }
    ];

    const locationResult = searchRecords(rankingRecords, "Pasillo azul", defaultFilters);
    const notesResult = searchRecords(rankingRecords, "ascensor lateral", defaultFilters);

    expect(locationResult.map((record) => record.id)).toContain("location-match");
    expect(notesResult[0]?.id).toBe("location-match");
  });
});

describe("getPreferredResultPhone", () => {
  const recordWithPhones = (phones: ContactRecord["contactMethods"]["phones"]) => {
    const record = structuredClone(records[0]) as ContactRecord;
    record.contactMethods.phones = phones;
    return record;
  };

  it("returns the primary phone", () => {
    const record = recordWithPhones([
      { id: "ph1", number: "11111", kind: "internal", isPrimary: false },
      { id: "ph2", number: "22222", kind: "internal", isPrimary: true }
    ]);

    expect(getPreferredResultPhone(record)?.number).toBe("22222");
  });

  it("ignores legacy restriction flags still present in stored data", () => {
    const record = recordWithPhones([
      { id: "ph1", number: "11111", kind: "internal", isPrimary: true, confidential: true, noPatientSharing: true },
      { id: "ph2", number: "22222", kind: "internal", isPrimary: false }
    ]);

    expect(getPreferredResultPhone(record)?.number).toBe("11111");
  });

  it("falls back to the first phone when none is primary", () => {
    const record = recordWithPhones([{ id: "ph1", number: "55555", kind: "internal", isPrimary: false }]);

    expect(getPreferredResultPhone(record)?.number).toBe("55555");
  });
});

describe("searching by phone number", () => {
  it("finds a record whose phone still carries legacy restriction flags", () => {
    const flagged: ContactRecord[] = [
      {
        ...structuredClone(records[0]),
        id: "flagged-record",
        displayName: "Servicio genérico",
        contactMethods: {
          emails: [],
          phones: [{ id: "ph-flagged", number: "99999", kind: "internal", isPrimary: true, confidential: true, noPatientSharing: true }],
          socials: []
        }
      }
    ];

    expect(searchRecords(flagged, "99999", defaultFilters)[0]?.id).toBe("flagged-record");
  });
});
