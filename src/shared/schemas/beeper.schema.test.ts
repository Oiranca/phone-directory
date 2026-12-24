import { describe, expect, it } from "vitest";
import { beeperRecordSchema, beepersDatasetSchema, editableBeeperRecordSchema, editableImportedBeeperRecordSchema, iMessageBeeperExportSchema, importedBeeperRecordSchema } from "./beeper.schema";

const validRecord = {
  id: "bsc_abc12345",
  deviceNumber: "B-001",
  assignedTo: "Ana García",
  department: "Urgencias",
  role: "Enfermera",
  shift: "mañana" as const,
  group: "Equipo A"
};

const validEditable = {
  deviceNumber: "B-002",
  assignedTo: "Luis Pérez",
  department: "UCI",
  role: "Médico",
  shift: "tarde" as const
};

describe("beeperRecordSchema", () => {
  it("parses a valid record", () => {
    const result = beeperRecordSchema.parse(validRecord);
    expect(result.deviceNumber).toBe("B-001");
    expect(result.shift).toBe("mañana");
    expect(result.group).toBe("Equipo A");
  });

  it("uppercases manual roles without removing qualifiers", () => {
    const result = beeperRecordSchema.parse({ ...validRecord, department: " urgencias ", role: "Buscas-guardia" });

    expect(result.department).toBe("URGENCIAS");
    expect(result.role).toBe("BUSCAS-GUARDIA");
  });

  it("rejects uppercase transformations that exceed the field limit", () => {
    const result = beeperRecordSchema.safeParse({ ...validRecord, role: "ß".repeat(128) });

    expect(result.success).toBe(false);
  });

  it("accepts an optional group field", () => {
    const result = beeperRecordSchema.parse({ ...validRecord, group: undefined });
    expect(result.group).toBeUndefined();
  });

  it("rejects an invalid shift value", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, shift: "mediodía" })
    ).toThrow();
  });

  it("rejects missing required fields", () => {
    expect(() =>
      beeperRecordSchema.parse({ id: "bsc_abc12345", deviceNumber: "" })
    ).toThrow();
  });

  it("rejects IDs that do not match the bsc_ + 8 hex chars format", () => {
    expect(() => beeperRecordSchema.parse({ ...validRecord, id: "bsc_abc123" })).toThrow();
    expect(() => beeperRecordSchema.parse({ ...validRecord, id: "bsc_abc123456" })).toThrow();
    expect(() => beeperRecordSchema.parse({ ...validRecord, id: "cnt_abc12345" })).toThrow();
    expect(() => beeperRecordSchema.parse({ ...validRecord, id: "bsc_GGGGGGGG" })).toThrow();
  });

  it("accepts a valid bsc_ + 8 hex chars ID", () => {
    const result = beeperRecordSchema.parse({ ...validRecord, id: "bsc_deadbeef" });
    expect(result.id).toBe("bsc_deadbeef");
  });

  it("rejects empty deviceNumber", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, deviceNumber: "" })
    ).toThrow();
  });

  it("rejects empty assignedTo", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, assignedTo: "" })
    ).toThrow();
  });

  it("rejects empty department", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, department: "" })
    ).toThrow();
  });

  it("rejects empty role", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, role: "" })
    ).toThrow();
  });

  it("rejects deviceNumber longer than 255 characters", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, deviceNumber: "B".repeat(256) })
    ).toThrow();
  });

  it("rejects assignedTo longer than 255 characters", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, assignedTo: "A".repeat(256) })
    ).toThrow();
  });

  it("rejects department longer than 255 characters", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, department: "D".repeat(256) })
    ).toThrow();
  });

  it("rejects role longer than 255 characters", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, role: "R".repeat(256) })
    ).toThrow();
  });

  it("rejects group longer than 255 characters", () => {
    expect(() =>
      beeperRecordSchema.parse({ ...validRecord, group: "G".repeat(256) })
    ).toThrow();
  });

  it("accepts fields at exactly 255 characters", () => {
    const at255 = "X".repeat(255);
    const result = beeperRecordSchema.parse({
      ...validRecord,
      deviceNumber: at255,
      assignedTo: at255,
      department: at255,
      role: at255,
      group: at255
    });
    expect(result.deviceNumber).toHaveLength(255);
  });
});

describe("iMessageBeeperExportSchema", () => {
  const exportData = {
    datos: {
      usuarios: [{ id: "user-1", displayId: "7001", department: "Rayos", textEnabled: true }],
      equipos: [{ id: "team-1", displayId: "9001", name: "Rayos" }]
    }
  };

  it("accepts optional explicit team memberships and defaults them to an empty list", () => {
    expect(iMessageBeeperExportSchema.parse(exportData).datos.teamMemberships).toEqual([]);
    expect(iMessageBeeperExportSchema.parse({
      datos: {
        ...exportData.datos,
        teamMemberships: [{ teamId: "team-1", userId: "user-1" }]
      }
    }).datos.teamMemberships).toEqual([{ teamId: "team-1", userId: "user-1" }]);
  });

  it("rejects malformed explicit team memberships", () => {
    expect(() => iMessageBeeperExportSchema.parse({
      datos: { ...exportData.datos, teamMemberships: [{ teamId: "team-1" }] }
    })).toThrow();
  });
});

describe("editableBeeperRecordSchema", () => {
  it("parses a valid editable record", () => {
    const result = editableBeeperRecordSchema.parse(validEditable);
    expect(result.deviceNumber).toBe("B-002");
    expect(result.shift).toBe("tarde");
    expect(result.group).toBeUndefined();
  });

  it("trims whitespace from string fields", () => {
    const result = editableBeeperRecordSchema.parse({
      ...validEditable,
      deviceNumber: "  B-003  ",
      assignedTo: "  Juan  "
    });
    expect(result.deviceNumber).toBe("B-003");
    expect(result.assignedTo).toBe("Juan");
  });

  it("normalizes singular Busca and uppercase department values", () => {
    const result = editableBeeperRecordSchema.parse({ ...validEditable, department: " uci ", role: "Busca" });

    expect(result.department).toBe("UCI");
    expect(result.role).toBe("BUSCA");
  });

  it("keeps plural Buscas distinct from singular Busca", () => {
    const result = editableBeeperRecordSchema.parse({ ...validEditable, role: "Buscas" });

    expect(result.role).toBe("BUSCAS");
  });

  it("transforms empty group string to undefined", () => {
    const result = editableBeeperRecordSchema.parse({ ...validEditable, group: "" });
    expect(result.group).toBeUndefined();
  });

  it("preserves non-empty group", () => {
    const result = editableBeeperRecordSchema.parse({ ...validEditable, group: "Equipo B" });
    expect(result.group).toBe("Equipo B");
  });

  it("rejects invalid shift enum", () => {
    expect(() =>
      editableBeeperRecordSchema.parse({ ...validEditable, shift: "madrugada" })
    ).toThrow();
  });

  it("accepts all valid shift values", () => {
    for (const shift of ["mañana", "tarde", "noche"] as const) {
      const result = editableBeeperRecordSchema.parse({ ...validEditable, shift });
      expect(result.shift).toBe(shift);
    }
  });
});

describe("importedBeeperRecordSchema", () => {
  it("uppercases imported roles without removing qualifiers", () => {
    const result = importedBeeperRecordSchema.parse({
      id: "ibsc_deadbeef",
      deviceNumber: "7001",
      department: " radiología ",
      category: "buscas-guardia",
      sourceSheet: "iMessage",
      sourceRow: 1
    });

    expect(result.department).toBe("RADIOLOGÍA");
    expect(result.category).toBe("BUSCAS-GUARDIA");
  });

  it("normalizes imported edits without collapsing unrelated roles", () => {
    const result = editableImportedBeeperRecordSchema.parse({
      deviceNumber: "7001",
      department: " radiología ",
      role: "Médico/a"
    });

    expect(result.department).toBe("RADIOLOGÍA");
    expect(result.role).toBe("MÉDICO/A");
  });
});

describe("beepersDatasetSchema", () => {
  it("parses a valid dataset", () => {
    const dataset = { version: "1.0.0", records: [validRecord] };
    const result = beepersDatasetSchema.parse(dataset);
    expect(result.records).toHaveLength(1);
    expect(result.version).toBe("1.0.0");
  });

  it("accepts an empty records array", () => {
    const result = beepersDatasetSchema.parse({ version: "1.0.0", records: [] });
    expect(result.records).toHaveLength(0);
  });

  it("rejects records with invalid data", () => {
    expect(() =>
      beepersDatasetSchema.parse({
        version: "1.0.0",
        records: [{ ...validRecord, shift: "bad-shift" }]
      })
    ).toThrow();
  });

  it("rejects a version string other than 1.0.0", () => {
    expect(() =>
      beepersDatasetSchema.parse({ version: "2.0.0", records: [] })
    ).toThrow();
  });

  it("rejects a missing version field", () => {
    expect(() =>
      beepersDatasetSchema.parse({ records: [] })
    ).toThrow();
  });

  it("BUG-3: coerces explicit null importedRecords to [] (prevents parse crash on stored null)", () => {
    const result = beepersDatasetSchema.parse({
      version: "1.0.0",
      records: [],
      importedRecords: null
    });
    expect(result.importedRecords).toEqual([]);
  });

  it("BUG-3: coerces missing importedRecords to [] (undefined → default)", () => {
    const result = beepersDatasetSchema.parse({ version: "1.0.0", records: [] });
    expect(result.importedRecords).toEqual([]);
    expect(result.teams).toEqual([]);
    expect(result.teamMemberships).toEqual([]);
  });

  it("BUG-3: preserves existing importedRecords when present", () => {
    const importedRecord = {
      id: "ibsc_abcd1234",
      deviceNumber: "7321",
      department: "Anestesia",
      holderType: "Principal",
      sourceSheet: "Buscas_Facultativos",
      sourceRow: 0
    };
    const result = beepersDatasetSchema.parse({
      version: "1.0.0",
      records: [],
      importedRecords: [importedRecord]
    });
    expect(result.importedRecords).toHaveLength(1);
    expect(result.importedRecords[0]!.deviceNumber).toBe("7321");
  });

  it("rejects datasets above the 10,000-record limit", () => {
    expect(() => beepersDatasetSchema.parse({
      version: "1.0.0",
      records: Array.from({ length: 10_001 }, () => validRecord)
    })).toThrow();
  });

  it("accepts memberships for existing teams and beepers", () => {
    const result = beepersDatasetSchema.parse({
      version: "1.0.0",
      records: [validRecord],
      teams: [{ id: "team_uci", name: "UCI", displayId: "9001" }],
      teamMemberships: [{ teamId: "team_uci", beeperId: validRecord.id }]
    });
    expect(result.teamMemberships).toEqual([{ teamId: "team_uci", beeperId: validRecord.id }]);
  });

  it("rejects dangling or duplicate team memberships", () => {
    const dataset = {
      version: "1.0.0" as const,
      records: [validRecord],
      teams: [{ id: "team_uci", name: "UCI", displayId: "9001" }]
    };
    expect(() => beepersDatasetSchema.parse({
      ...dataset,
      teamMemberships: [{ teamId: "missing", beeperId: validRecord.id }]
    })).toThrow("Las pertenencias a equipos deben referirse a equipos y buscas existentes.");
    expect(() => beepersDatasetSchema.parse({
      ...dataset,
      teamMemberships: [
        { teamId: "team_uci", beeperId: validRecord.id },
        { teamId: "team_uci", beeperId: validRecord.id }
      ]
    })).toThrow("Las pertenencias a equipos no pueden repetirse.");
  });

  it("rejects duplicate team IDs and display IDs", () => {
    const dataset = { version: "1.0.0", records: [], importedRecords: [] };
    expect(() => beepersDatasetSchema.parse({
      ...dataset,
      teams: [{ id: "team_1", name: "UCI", displayId: "9001" }, { id: "team_1", name: "Guardia", displayId: "9002" }]
    })).toThrow("Team IDs must be unique.");
    expect(() => beepersDatasetSchema.parse({
      ...dataset,
      teams: [{ id: "team_1", name: "UCI", displayId: "9001" }, { id: "team_2", name: "Guardia", displayId: "9001" }]
    })).toThrow("Team display IDs must be unique.");

    expect(() => beepersDatasetSchema.parse({
      version: "1.0.0",
      records: [],
      teams: [{ id: "team_1", name: "UCI", displayId: "UCI-A" }, { id: "team_2", name: "Guardia", displayId: "uci-a" }]
    })).toThrow("Team display IDs must be unique.");
  });
});
