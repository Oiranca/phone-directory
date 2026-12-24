import { describe, expect, it } from "vitest";
import { ZodError } from "zod";
import {
  auditLogEntrySchema,
  appSettingsSchema,
  contactRecordSchema,
  customFieldSchema,
  directoryDatasetSchema,
  editableContactRecordSchema,
  phoneContactSchema,
  emailContactSchema,
} from "./contact";
import type {
  AuditAction,
  AuditLogEntry,
  AuditLogQueryParams,
  AppSettings,
  AutoBackupSettings,
  AutoBackupTrigger,
  ContactRecord,
  CustomField,
  DirectoryDataset,
  EditableAppSettings,
  EmailContact,
  PhoneContact,
} from "./contact";
import { defaultContacts } from "../fixtures/defaultContacts";

describe("directoryDatasetSchema", () => {
  it("parses the default dataset fixture", () => {
    const result = directoryDatasetSchema.parse(defaultContacts);
    expect(result.records).toHaveLength(2);
    expect(result.records[0]?.displayName).toBe("Admisión General");
  });

  it("rejects invalid timestamp fields", () => {
    const invalidDataset = structuredClone(defaultContacts);
    invalidDataset.exportedAt = "not-a-date";

    expect(() => directoryDatasetSchema.parse(invalidDataset)).toThrow();
  });

  it("rejects records with invalid audit timestamps", () => {
    const invalidDataset = structuredClone(defaultContacts);
    invalidDataset.records[0]!.audit.createdAt = "not-a-date";

    expect(() => directoryDatasetSchema.parse(invalidDataset)).toThrow();
  });

  it("rejects dataset with invalid typeCounts key", () => {
    const invalidDataset = structuredClone(defaultContacts) as unknown as {
      metadata: { typeCounts: Record<string, number> };
    };
    invalidDataset.metadata.typeCounts = { "invalid-type": 1 };

    expect(() => directoryDatasetSchema.parse(invalidDataset)).toThrow(ZodError);
  });

  it("rejects dataset with invalid areaCounts key", () => {
    const invalidDataset = structuredClone(defaultContacts) as unknown as {
      metadata: { areaCounts: Record<string, number> };
    };
    invalidDataset.metadata.areaCounts = { "invalid-area": 1 };

    expect(() => directoryDatasetSchema.parse(invalidDataset)).toThrow(ZodError);
  });

  it("rejects datasets above the 10,000-record limit", () => {
    const oversizedDataset = {
      ...defaultContacts,
      records: Array.from({ length: 10_001 }, () => defaultContacts.records[0]!)
    };

    expect(() => directoryDatasetSchema.parse(oversizedDataset)).toThrow(ZodError);
  });
});

// ---------------------------------------------------------------------------
// Serialization parity — derived types must round-trip identically
// through their Zod schema (parse → JSON.stringify → JSON.parse → parse).
// ---------------------------------------------------------------------------

describe("serialization parity — derived types round-trip identically", () => {
  const phoneFixture = defaultContacts.records[0]!.contactMethods.phones[0]!;
  const recordFixture = defaultContacts.records[0]!;

  it("PhoneContact round-trips through phoneContactSchema", () => {
    const parsed: PhoneContact = phoneContactSchema.parse(phoneFixture);
    const serialized = JSON.parse(JSON.stringify(parsed)) as PhoneContact;
    const reparsed: PhoneContact = phoneContactSchema.parse(serialized);
    expect(reparsed).toEqual(parsed);
  });

  it("normalizes display separators in imported phone data", () => {
    const parsed = phoneContactSchema.parse({
      ...phoneFixture,
      number: "+34 (928) 700-000"
    });

    expect(parsed.number).toBe("+34928700000");
  });

  it("EmailContact shape matches emailContactSchema output", () => {
    const emailFixture = { id: "em_001", address: "test@example.com", isPrimary: true };
    const parsed: EmailContact = emailContactSchema.parse(emailFixture);
    expect(parsed).toMatchObject(emailFixture);
  });

  it("ContactRecord round-trips through contactRecordSchema", () => {
    const parsed: ContactRecord = contactRecordSchema.parse(recordFixture);
    const serialized = JSON.parse(JSON.stringify(parsed)) as ContactRecord;
    const reparsed: ContactRecord = contactRecordSchema.parse(serialized);
    expect(reparsed).toEqual(parsed);
  });

  it("DirectoryDataset round-trips through directoryDatasetSchema", () => {
    const parsed: DirectoryDataset = directoryDatasetSchema.parse(defaultContacts);
    const serialized = JSON.parse(JSON.stringify(parsed)) as DirectoryDataset;
    const reparsed: DirectoryDataset = directoryDatasetSchema.parse(serialized);
    expect(reparsed).toEqual(parsed);
  });

  it("AppSettings round-trips through appSettingsSchema", () => {
    const fixture: AppSettings = {
      editorName: "Test Editor",
      dataFilePath: "/data/contacts.json",
      backupDirectoryPath: "/data/backups",
      ui: {
        showInactiveByDefault: false,
        autoBackup: {
          enabled: true,
          trigger: "launch" as AutoBackupTrigger,
          intervalHours: 2,
          editCountThreshold: 10,
          retentionCount: 5,
        } satisfies AutoBackupSettings,
      },
    };
    const parsed: AppSettings = appSettingsSchema.parse(fixture);
    const serialized = JSON.parse(JSON.stringify(parsed)) as AppSettings;
    const reparsed: AppSettings = appSettingsSchema.parse(serialized);
    expect(reparsed).toEqual(parsed);
  });

  it("EditableAppSettings is structurally identical to AppSettings (no managedPaths)", () => {
    const fixture: EditableAppSettings = {
      editorName: "Test",
      dataFilePath: "/data/contacts.json",
      backupDirectoryPath: "/data/backups",
      ui: {
        showInactiveByDefault: true,
        autoBackup: {
          enabled: false,
          trigger: "editCount" as AutoBackupTrigger,
          intervalHours: 4,
          editCountThreshold: 20,
          retentionCount: 3,
        },
      },
    };
    // Must parse through appSettingsSchema (EditableAppSettings is a Pick of AppSettings)
    const parsed: AppSettings = appSettingsSchema.parse(fixture);
    expect(parsed.editorName).toBe("Test");
    expect(parsed.ui.autoBackup.trigger).toBe("editCount");
  });

  it("caps legacy backup retention settings at five without rejecting the settings file", () => {
    const fixture: AppSettings = {
      editorName: "Test",
      dataFilePath: "/data/contacts.json",
      backupDirectoryPath: "/data/backups",
      ui: {
        showInactiveByDefault: false,
        autoBackup: { enabled: true, trigger: "launch", intervalHours: 2, editCountThreshold: 10, retentionCount: 50 }
      }
    };

    expect(appSettingsSchema.parse(fixture).ui.autoBackup.retentionCount).toBe(5);
  });

  it("auditLogEntrySchema accepts the bulk-merge action", () => {
    const entry = { timestamp: "2026-04-13T00:00:00Z", editor: "System", action: "bulk-merge", changes: null, reason: null };

    expect(auditLogEntrySchema.parse(entry).action).toBe("bulk-merge");
  });

  it("AuditLogEntry round-trips through auditLogEntrySchema", () => {
    const fixture: AuditLogEntry = {
      timestamp: "2026-04-13T00:00:00Z",
      editor: "System",
      action: "create" as AuditAction,
      recordId: "cnt_0001",
      recordName: "Admisión General",
      changes: null,
      reason: null,
    };
    const parsed: AuditLogEntry = auditLogEntrySchema.parse(fixture);
    const serialized = JSON.parse(JSON.stringify(parsed)) as AuditLogEntry;
    const reparsed: AuditLogEntry = auditLogEntrySchema.parse(serialized);
    expect(reparsed).toEqual(parsed);
  });

  it("AuditLogQueryParams type is structurally all-optional", () => {
    // Compile-time proof: an empty object is assignable to AuditLogQueryParams
    const params: AuditLogQueryParams = {};
    expect(params).toBeDefined();
  });
});

// ---------------------------------------------------------------------------
// Custom key-value fields — schema validation.
// ---------------------------------------------------------------------------

describe("customFieldSchema", () => {
  it("accepts a valid custom field", () => {
    const fixture: CustomField = { id: "cf_001", key: "Número extranjero", value: "+34 600 000 000" };
    expect(customFieldSchema.parse(fixture)).toEqual(fixture);
  });

  it("rejects a custom field missing required properties", () => {
    expect(() => customFieldSchema.parse({ id: "cf_001", key: "Número extranjero" })).toThrow(ZodError);
  });
});

describe("contactRecordSchema.customFields", () => {
  const recordFixture = defaultContacts.records[0]!;

  it("accepts a record with valid customFields", () => {
    const fixture = {
      ...recordFixture,
      customFields: [{ id: "cf_001", key: "Número extranjero", value: "+34 600 000 000" }],
    };
    const parsed: ContactRecord = contactRecordSchema.parse(fixture);
    expect(parsed.customFields).toEqual(fixture.customFields);
  });

  it("is absent (backward compatible) on records without customFields", () => {
    const parsed: ContactRecord = contactRecordSchema.parse(recordFixture);
    expect(parsed.customFields).toBeUndefined();
  });

  it("rejects a record with a malformed customFields entry (missing value)", () => {
    const fixture = {
      ...recordFixture,
      customFields: [{ id: "cf_001", key: "Número extranjero" }],
    };
    expect(() => contactRecordSchema.parse(fixture)).toThrow(ZodError);
  });
});

describe("editableContactRecordSchema.customFields", () => {
  const baseEditable = {
    type: "person" as const,
    displayName: "Test Contact",
    organization: {},
    contactMethods: { phones: [], emails: [] },
    status: "active" as const,
  };

  it("accepts a payload with a valid custom field", () => {
    const result = editableContactRecordSchema.safeParse({
      ...baseEditable,
      customFields: [{ id: "cf_001", key: "Número extranjero", value: "+34 600 000 000" }],
    });
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.data.customFields).toEqual([
        { id: "cf_001", key: "Número extranjero", value: "+34 600 000 000" },
      ]);
    }
  });

  it("rejects a custom field with an empty key", () => {
    const result = editableContactRecordSchema.safeParse({
      ...baseEditable,
      customFields: [{ id: "cf_001", key: "   ", value: "algo" }],
    });
    expect(result.success).toBe(false);
  });

  it("rejects a custom field with an empty value", () => {
    const result = editableContactRecordSchema.safeParse({
      ...baseEditable,
      customFields: [{ id: "cf_001", key: "Número extranjero", value: "   " }],
    });
    expect(result.success).toBe(false);
  });

  it("trims key and value", () => {
    const result = editableContactRecordSchema.safeParse({
      ...baseEditable,
      customFields: [{ id: "cf_001", key: "  Número extranjero  ", value: "  +34 600 000 000  " }],
    });
    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.data.customFields).toEqual([
        { id: "cf_001", key: "Número extranjero", value: "+34 600 000 000" },
      ]);
    }
  });

  it("omitting customFields entirely is valid", () => {
    const result = editableContactRecordSchema.safeParse(baseEditable);
    expect(result.success).toBe(true);
  });

  it("normalizes phone separators submitted from create or edit forms", () => {
    const result = editableContactRecordSchema.safeParse({
      ...baseEditable,
      contactMethods: {
        phones: [{
          id: "ph_001",
          number: "123 456-789",
          kind: "interno",
          isPrimary: true
        }],
        emails: []
      }
    });

    expect(result.success).toBe(true);
    if (result.success) {
      expect(result.data.contactMethods.phones[0]?.number).toBe("123456789");
    }
  });

  it("accepts a phone without the removed hidden-phone flags", () => {
    const result = editableContactRecordSchema.safeParse({
      ...baseEditable,
      contactMethods: {
        phones: [{ id: "ph_001", number: "123456789", kind: "interno", isPrimary: true }],
        emails: []
      }
    });

    expect(result.success).toBe(true);
  });

  it("rejects phone input that becomes empty after normalization", () => {
    const result = editableContactRecordSchema.safeParse({
      ...baseEditable,
      contactMethods: {
        phones: [{
          id: "ph_001",
          number: " - . () ",
          kind: "interno",
          isPrimary: true
        }],
        emails: []
      }
    });

    expect(result.success).toBe(false);
  });
});

describe("phoneContactSchema legacy hidden-phone flags", () => {
  const phone = { id: "ph_1", number: "70001", kind: "internal", isPrimary: true };

  it("loads a stored phone that has no flags", () => {
    expect(phoneContactSchema.safeParse(phone).success).toBe(true);
  });

  it("loads a stored phone that still carries the flags, on the phone and on its external numbers", () => {
    const result = phoneContactSchema.safeParse({
      ...phone,
      confidential: true,
      noPatientSharing: false,
      externalNumbers: [{ number: "928000000", confidential: false, noPatientSharing: true }, { number: "928000001" }]
    });

    expect(result.success).toBe(true);
  });
});
