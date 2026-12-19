/**
 * Hand-written parity inputs that the Electron test suites do not produce:
 * workbooks with typed (numeric, boolean, date) cells, and edge-case inputs for
 * the pure normalization helpers. All values are synthetic.
 */

type Cell = string | number | boolean | Date | null | { t: string; v: unknown; z?: string };

export type CellWorkbook = {
  /** File stem; also what a generic "Sheet1"/"Hoja1" tab takes its slug from. */
  name: string;
  sheets: Array<{ name: string; data: Cell[][] }>;
};

const AGENDA_HEADER = [
  "Nombre",
  "Categoría",
  "Servicio",
  "Número 1",
  "Número 2",
  "Número 3",
  "Número 4",
  "Número 5",
  "Número 6",
  "Número 7",
  "Horario",
  "Confidencial",
  "Edificio",
  "Planta",
  "Sector",
  "Sección",
  "Comentarios"
];

const agendaRow = (cells: Partial<Record<(typeof AGENDA_HEADER)[number], Cell>>): Cell[] =>
  AGENDA_HEADER.map((header) => cells[header] ?? null);

export const CELL_WORKBOOKS: CellWorkbook[] = [
  {
    name: "numeric-service",
    sheets: [
      {
        name: "Urgencias",
        data: [
          ["SERVICIO", "NUMERO", "NUMERO 2", "COMENTARIOS"],
          ["Triaje"],
          ["Control de enfermería", 71001, 71002, "No dar a la calle"],
          [null, 71003],
          ["Sala de espera", "71004 / 05", null, "Turno de mañana"],
          ["Boxes", "71010-12", 71013.0],
          ["Observación"],
          ["Mostrador", 600000001, true, "Despacho médico"],
          ["Celadores", 0, 71020],
          ["Admisión", 71021.5, 12, "nota"]
        ]
      }
    ]
  },
  {
    name: "numeric-agenda",
    sheets: [
      {
        name: "Agenda",
        data: [
          AGENDA_HEADER,
          ["Letra A"],
          agendaRow({ Nombre: "Ana Prueba", "Categoría": "Enfermero/a", Servicio: "Alergia", "Número 1": 1000, "Número 2": 101, Confidencial: "Sí", Planta: "Planta 4" }),
          agendaRow({ Servicio: "Almacén", "Número 1": 600000002, "Número 3": 34600000003, "Número 4": 346000000045, Horario: "8:00-15:00" }),
          agendaRow({ Nombre: "Facultativo/a", Servicio: "Análisis", "Número 1": 1001.25, "Número 2": 12, Comentarios: "NO PASAR LLAMADAS EXTERNAS" }),
          agendaRow({ Nombre: "Facultativo/a", Servicio: "Análisis", "Número 1": 1002, Confidencial: true }),
          agendaRow({ Servicio: "Archivo", "Número 1": "1003 / 04", "Número 7": 1005, Edificio: 2, Planta: 3, Sector: "B", "Sección": 7 }),
          agendaRow({ "Categoría": "Jefe/a", "Número 1": 1006 }),
          agendaRow({ Nombre: 12345, Servicio: 678, "Número 1": 1007 })
        ]
      },
      {
        name: "Sindicatos",
        data: [
          ["Nombre", "Categoría", "Servicio", "Número 2", "Fax", "Corporativo 1", "Busca 1", "Horario", "Confidencial", "Edificio", "Planta", "Sector", "Sección", "Comentarios"],
          ["Delegado Ejemplo", "Administrativo/a", "Sindicato Uno", 2001, 2002, 600000004, 7001, null, "si", "Anexo", "Planta Baja", null, null, null],
          [null, null, "Sindicato Dos", 2003, null, null, 70025, "L-V", "no", null, null, null, null, "Despacho médico"]
        ]
      }
    ]
  },
  {
    name: "centers-multiline",
    sheets: [
      {
        name: "centros-de-salud",
        data: [
          ["CENTROS DE SALUD", "SERVICIO", "NUMERO LARGO", "NUMERO CORTO"],
          ["C.L. EJEMPLO NORTE\nC/ Inventada, 12", "INF.", 600000010, 81001],
          [null, "ADM.", "600000011 / 12", "81002 / 03"],
          [null, "URG.", 600000013, null],
          ["EJEMPLO SURAvda. Ficticia 3", "FAX", 600000014, 81004],
          [null, "Pediatría", 600000015.0, 81005],
          [null, "Matrona", "600000016 / 17 / 18", "81006 / 07 / 08"]
        ]
      }
    ]
  },
  {
    name: "detection-boundaries",
    sheets: [
      {
        // Two label-and-phone rows are one short of a contact list.
        name: "Dos filas",
        data: [
          ["Conserjería de ejemplo", 76001],
          ["Cafetería de ejemplo", 76002]
        ]
      },
      {
        name: "Tres filas",
        data: [
          ["Mantenimiento de ejemplo", 76003],
          ["Seguridad de ejemplo", 76004],
          ["Limpieza de ejemplo", 76005]
        ]
      },
      {
        name: "Comunicación",
        data: [
          ["Gabinete de prensa", 76006],
          ["Fotografía clínica", 76007],
          ["Atención a medios", 76008],
          ["Instagram"],
          ["ejemplo"],
          ["Instagram"],
          ["ejemplos"],
          ["Instagram"],
          ["ejemplo7"],
          ["Instagram"],
          ["Ejemplosa"]
        ]
      }
    ]
  },
  {
    name: "typed-buscas",
    sheets: [
      {
        name: "Buscas Todos",
        data: [
          ["Nombre", "Categoría", "Servicio", "Busca 1", "Busca 2", "Número 1", "Corporativo"],
          ["Persona Uno", "Doctora/or", "ANESTESIA", 7101, 7102, 3001, 600000020],
          [null, null, "Cardiología", 71033, "7 104", null, null],
          [null, null, "Sin busca", "pendiente", null, 3002, null],
          ["Persona Dos", null, null, 7105, null, null, null],
          [null, "Supervisor/a", "anestesia", 7101, null, null, null]
        ]
      },
      {
        name: "Buscas_Facultativos",
        data: [
          ["BUSCAS FACULTATIVOS"],
          ["SERVICIO", "PRINCIPAL", "PRINCIPAL / RESIDENTE", "ADJUNTO 1", "COMENTARIOS"],
          ["CIRUGÍA GENERAL", 7201, "7202-A", 7203.0, "Guardia"],
          ["DIGESTIVO", null, 7204, null, 7999],
          [null, 7205, null, null, null],
          ["SOLO COMENTARIO", null, null, null, "sin busca"]
        ]
      }
    ]
  },
  {
    name: "offset-range",
    sheets: [
      {
        name: "Rayos",
        data: [
          [],
          [],
          [null, "SERVICIO", "NUMERO"],
          [null, "Radiología general"],
          [null, "TAC sala 1", 72001],
          [null, null, 72002],
          [null, "Ecografía", 72003],
          [],
          [null, "   ", " "],
          [null, "Resonancia", 72004, null, "RX portátil"]
        ]
      }
    ]
  },
  {
    name: "urgencias",
    sheets: [
      {
        name: "Sheet1",
        data: [
          ["SERVICIO", "NUMERO"],
          ["Críticos"],
          ["Box vital", 73001],
          [null, 73002],
          ["Sala de yesos", 73003]
        ]
      },
      {
        name: "Hoja2",
        data: [
          ["Banco de pruebas", 74001],
          ["Farmacia de ejemplo", 74002],
          ["Lavandería ficticia", 74003, "8:00-22:00"]
        ]
      }
    ]
  },
  {
    name: "general-format-numbers",
    sheets: [
      {
        name: "Telefonos_varios",
        data: [
          ["Centralita demo", 75001, 0.5, -75002],
          ["Extensión larga", 123456789012, 1234567.891],
          ["Extensión decimal", 75003.75, 1e-7, 2147483648],
          ["Extensión enorme", 1.5e21, 99999999999, 12345678901],
          ["Extensión texto", "075004", "75 005", "75.006"],
          ["Con salto\nde línea", "75007\n75008", false]
        ]
      }
    ]
  }
];

/** Inputs for the pure text helpers; the fixture corpus adds its own cells. */
export const HELPER_TEXT_INPUTS: string[] = [
  "",
  " ",
  "  doble   espacio  ",
  "no break space",
  "tab\tand\nnewline\r\nmix",
  "﻿BOM al inicio",
  "zero​width",
  "ideographic　space",
  "Admisión Central",
  "ADMISIÓN CENTRAL",
  "admisión_central-urgencias",
  "Índice_Agenda_Telefónica",
  "INDICE AGENDA",
  "Indice Agenda Hospitalaria",
  "Secretarías Médicas",
  "Hospitales de Día",
  "Centros de salud",
  "CENTROS DE SALUD",
  "Servicio",
  "SERVICIO",
  "Número 1",
  "numero largo",
  "NÚMERO CORTO",
  "Sala",
  "Salas",
  "SALAS",
  "Sala 3",
  "BANCO DE SANGRE (ADMINISTRATIVO)",
  "UCI 2 CAMA 4 BOX 7",
  "A",
  "AB",
  "A1",
  "Ñandú",
  "ÑU",
  "über straße",
  "ǅemal ﬁn ﬂor",
  "ΑΣ Σίσυφος",
  "İstanbul ı",
  "Ｆｕｌｌｗｉｄｔｈ １２３４",
  "x²+½ ①",
  "a·b l·l ˆ¨`´",
  "é combinada",
  "Sheet1",
  "sheet",
  "Hoja1",
  "hoja 12",
  "Plan3",
  "---",
  "__a__b--c__",
  "o'neil d'or 3ª planta",
  "planta 4",
  "Planta Baja",
  "PLANTA  -1",
  "Plantación",
  "planta",
  "Sí",
  "si",
  " SÍ ",
  "S I",
  "no",
  "sí.",
  "TAC y RX de la UMI - Secretaría",
  "tac",
  "Despacho médico",
  "DESPACHO MEDICO",
  "no dar a la calle",
  "No pasar despacho médico",
  "NO DAR EL NÚMERO LARGO A LA CALLE",
  "no pasar llamadas externas",
  "No hacen cambios de citas",
  "internal use only",
  "1234",
  "123",
  "12",
  "0",
  "0000",
  "1234 / 5678",
  "1234/5678/90",
  "1234 / 56 / 7",
  "928101-15",
  "928101-99",
  "928101-00",
  "101-15",
  "1015-1015",
  "15-928101",
  "9999-10020",
  "1234-",
  "-1234",
  "12-34-56",
  "1000-1030",
  "1000-1020",
  "1000-1021",
  "600 00 00 01",
  "+34 600 000 001",
  "(600) 000-001",
  "600.000.001",
  "ext. 1234",
  "1234 (mañanas)",
  "12 / 34",
  "12 / 3456",
  "3456 / 12 / 7",
  "a / b",
  "/",
  " / 1234 / ",
  "99999999999999999999-01",
  "12345678901234567890123-5",
  "１２３４",
  "٤٥٦٧",
  "01/02/2024",
  "1-2-24",
  "2024.01.02",
  "12/345/6",
  "1/2",
  "01/02/2024 10:00",
  "8:00-22:00",
  "L-V 8-15",
  "1ª planta",
  "3D",
  "abc|def|ghi",
  "|1234|Sección B",
  "SERVICIO|Unidad real|1234",
  "|||",
  "URGENCIAS|urgencias pediátricas",
  "Hospitalización planta 3",
  "Quirófanos",
  "UCI",
  "Citas previas",
  "Atención al usuario",
  "Almacenes",
  "Telecomunicaciones",
  "CC.EE.",
  "Consulta externa",
  "Especialidades",
  "Rayos",
  "Otros",
  "Facultativo/a",
  "  FACULTATIVO/A  ",
  "José  María   Ñíguez",
  "JOSE MARIA NIGUEZ"
];

/** Numeric cell values for the "General" number-format port. */
export const GENERAL_FORMAT_NUMBERS: number[] = [
  0,
  1,
  -1,
  12,
  1000,
  71021.5,
  0.5,
  -0.5,
  0.1,
  0.2,
  0.30000000000000004,
  1 / 3,
  2 / 3,
  -1 / 3,
  1.005,
  2.5,
  1234.5,
  1234567.891,
  600000001,
  2147483647,
  2147483648,
  -2147483648,
  -2147483649,
  4294967296,
  9999999999,
  9999999999.5,
  12345678901,
  12345678901.5,
  99999999999,
  99999999999.9,
  123456789012,
  123456789012.5,
  1234567890123,
  999999999999999,
  1e15,
  1e16,
  1.5e21,
  1e21,
  1e22,
  1.7976931348623157e308,
  0.01,
  0.001,
  0.0001,
  0.00012345,
  0.000123456789012,
  0.00001,
  0.000012345678,
  1e-7,
  1.5e-9,
  1e-9,
  1e-10,
  1.2345e-10,
  1e-11,
  5e-324,
  1.23456789012345,
  12.3456789012345,
  123456.789012345,
  1234567890.12345,
  1234567890.5,
  12345678901.234,
  0.999999999999,
  0.9999999999999,
  9.9999999999,
  99999.99999999,
  1.00000000001,
  1.000000000001,
  1 / 8192,
  3 / 8192,
  0.0001220703125,
  1.5,
  -1234.5678,
  -0.000012345,
  -123456789012,
  45123,
  45123.75,
  0.3333333333333333,
  100000.00000000001,
  7.1e9,
  7.1e10,
  7.1e11,
  1.25e10,
  3.14159265358979,
  2.718281828459045e-5
];

export type HandmadeWorkbook = {
  /** File name, extension included. */
  fileName: string;
  /** Archive entries in order: path and UTF-8 content. */
  entries: Array<[path: string, content: string]>;
};

const XML_HEADER = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>`;

const ODS_NAMESPACES = [
  `xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"`,
  `xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"`,
  `xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"`,
  `xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"`,
  `xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0"`,
  `xmlns:dc="http://purl.org/dc/elements/1.1/"`,
  `xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0"`
].join(" ");

const odsText = (value: string) =>
  `<table:table-cell office:value-type="string" calcext:value-type="string"><text:p>${value}</text:p></table:table-cell>`;
const odsNumber = (value: number, shown = String(value)) =>
  `<table:table-cell office:value-type="float" office:value="${value}" calcext:value-type="float"><text:p>${shown}</text:p></table:table-cell>`;
const odsBlank = (repeat = 1) =>
  repeat === 1 ? `<table:table-cell/>` : `<table:table-cell table:number-columns-repeated="${repeat}"/>`;
const odsRow = (...cells: string[]) => `<table:table-row table:style-name="ro1">${cells.join("")}</table:table-row>`;
// LibreOffice pads every sheet to its full grid with one repeated empty row.
const ODS_FILLER_ROW = `<table:table-row table:style-name="ro1" table:number-rows-repeated="1048000"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>`;

const LIBREOFFICE_CONTENT = `${XML_HEADER}
<office:document-content ${ODS_NAMESPACES} office:version="1.3"><office:automatic-styles><style:style style:name="ro1" style:family="table-row"/><style:style style:name="ce1" style:family="table-cell" style:parent-style-name="Default"/></office:automatic-styles><office:body><office:spreadsheet><table:table table:name="Agenda"><table:table-column table:number-columns-repeated="17"/>${odsRow(
  ...AGENDA_HEADER.map(odsText)
)}${odsRow(odsText("Letra A"), odsBlank(16))}${odsRow(
  odsText("Ana<text:s/>Prueba<text:s text:c=\"3\"/>García"),
  odsText("Enfermero/a"),
  odsText("Alergia"),
  odsNumber(1000),
  odsNumber(101),
  odsBlank(5),
  odsText("8:00-15:00"),
  odsText("Sí"),
  odsText("Anexo"),
  odsText("Planta 4"),
  odsBlank(2),
  `<table:table-cell office:value-type="string" calcext:value-type="string"><office:annotation><dc:date>2024-01-01T00:00:00</dc:date><text:p>nota interna 9999</text:p></office:annotation><text:p>Primera línea</text:p><text:p>No dar a la <text:span text:style-name="T1">calle</text:span></text:p></table:table-cell>`
)}${odsRow(
  odsBlank(2),
  odsText("Almac&amp;én &lt;central&gt;"),
  `<table:table-cell table:number-columns-repeated="2" office:value-type="float" office:value="2000" calcext:value-type="float"><text:p>2000</text:p></table:table-cell>`,
  odsNumber(600000002),
  odsNumber(346000000045, "3,46E+11"),
  odsNumber(1001.25, "1001,25"),
  odsBlank(2),
  odsBlank(7)
)}<table:table-row table:style-name="ro1" table:number-rows-repeated="2">${odsBlank(2)}${odsText("Archivo")}${odsNumber(3000)}${odsBlank(13)}</table:table-row><table:table-row table:style-name="ro1" table:number-rows-repeated="3"><table:table-cell table:number-columns-repeated="17"/></table:table-row>${odsRow(
  odsText("Facultativo/a"),
  odsBlank(),
  odsText("Análisis"),
  odsNumber(1002),
  `<table:table-cell table:style-name="ce1"/>`,
  odsBlank(5),
  odsBlank(),
  `<table:table-cell office:value-type="boolean" office:boolean-value="true" calcext:value-type="boolean"><text:p>VERDADERO</text:p></table:table-cell>`,
  odsBlank(5)
)}${odsRow(
  odsText("Unidad combinada"),
  `<table:table-cell office:value-type="string" calcext:value-type="string" table:number-columns-spanned="2" table:number-rows-spanned="1"><text:p>Jefe/a</text:p></table:table-cell>`,
  `<table:covered-table-cell/>`,
  odsNumber(1003),
  odsBlank(13)
)}${ODS_FILLER_ROW}</table:table><table:table table:name="Buscas Todos"><table:table-column table:number-columns-repeated="5"/>${odsRow(
  ...["Nombre", "Categoría", "Servicio", "Busca 1", "Busca 2"].map(odsText)
)}${odsRow(odsText("Persona Uno"), odsText("Doctora/or"), odsText("ANESTESIA"), odsNumber(7101), odsNumber(7102))}${odsRow(
  odsBlank(2),
  odsText("Cardiología"),
  odsText("7 104"),
  odsBlank()
)}${ODS_FILLER_ROW}</table:table><table:table table:name="Hoja vacía"><table:table-column/><table:table-row><table:table-cell/></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>`;

// Cells whose text depends on a number style: SheetJS renders the style, so
// these are the cells where a reader that ignores styles can differ.
const ODS_FORMATS_CONTENT = `${XML_HEADER}
<office:document-content ${ODS_NAMESPACES} office:version="1.3"><office:automatic-styles><number:date-style style:name="N36"><number:day number:style="long"/><number:text>/</number:text><number:month number:style="long"/><number:text>/</number:text><number:year number:style="long"/></number:date-style><number:number-style style:name="N2"><number:number number:decimal-places="2" number:min-decimal-places="2" number:min-integer-digits="1"/></number:number-style><number:percentage-style style:name="N10"><number:number number:decimal-places="0" number:min-integer-digits="1"/><number:text>%</number:text></number:percentage-style><number:time-style style:name="N41"><number:hours number:style="long"/><number:text>:</number:text><number:minutes number:style="long"/><number:text>:</number:text><number:seconds number:style="long"/></number:time-style><style:style style:name="ro1" style:family="table-row"/><style:style style:name="ceDate" style:family="table-cell" style:parent-style-name="Default" style:data-style-name="N36"/><style:style style:name="ceFixed" style:family="table-cell" style:parent-style-name="Default" style:data-style-name="N2"/><style:style style:name="cePercent" style:family="table-cell" style:parent-style-name="Default" style:data-style-name="N10"/><style:style style:name="ceTime" style:family="table-cell" style:parent-style-name="Default" style:data-style-name="N41"/></office:automatic-styles><office:body><office:spreadsheet><table:table table:name="Telefonos_varios">${odsRow(
  odsText("Centralita con fecha"),
  odsNumber(75001),
  `<table:table-cell table:style-name="ceDate" office:value-type="date" office:date-value="2024-01-15" calcext:value-type="date"><text:p>15/01/2024</text:p></table:table-cell>`
)}${odsRow(
  odsText("Centralita con hora"),
  odsNumber(75002),
  `<table:table-cell table:style-name="ceTime" office:value-type="time" office:time-value="PT08H30M00S" calcext:value-type="time"><text:p>08:30:00</text:p></table:table-cell>`
)}${odsRow(
  odsText("Centralita con decimales"),
  `<table:table-cell table:style-name="ceFixed" office:value-type="float" office:value="75003" calcext:value-type="float"><text:p>75003,00</text:p></table:table-cell>`,
  `<table:table-cell table:style-name="cePercent" office:value-type="percentage" office:value="0.5" calcext:value-type="percentage"><text:p>50%</text:p></table:table-cell>`
)}${odsRow(
  odsText("Centralita con moneda"),
  odsNumber(75004),
  `<table:table-cell office:value-type="currency" office:currency="EUR" office:value="12.5" calcext:value-type="currency"><text:p>12,50 €</text:p></table:table-cell>`
)}</table:table></office:spreadsheet></office:body></office:document-content>`;

const ODS_MANIFEST = `${XML_HEADER}
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="styles.xml" manifest:media-type="text/xml"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>`;

const ODS_STYLES = `${XML_HEADER}
<office:document-styles ${ODS_NAMESPACES} office:version="1.3"><office:styles><style:style style:name="Default" style:family="table-cell"/></office:styles></office:document-styles>`;

const XLSX_CONTENT_TYPES = `${XML_HEADER}
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/></Types>`;

const XLSX_ROOT_RELS = `${XML_HEADER}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>`;

const XLSX_WORKBOOK = `${XML_HEADER}
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Urgencias" sheetId="1" r:id="rId1"/><sheet name="Hoja oculta" sheetId="2" state="hidden" r:id="rId2"/></sheets></workbook>`;

const XLSX_WORKBOOK_RELS = `${XML_HEADER}
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/></Relationships>`;

// Cell formats: 0 General, 1 date (m/d/yy), 2 two decimals, 3 text, 4 bordered blank.
const XLSX_STYLES = `${XML_HEADER}
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="0.00"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="5"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyBorder="1"/></cellXfs></styleSheet>`;

const XLSX_SHARED_STRINGS = `${XML_HEADER}
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="9" uniqueCount="9"><si><t>SERVICIO</t></si><si><t>NUMERO</t></si><si><t>COMENTARIOS</t></si><si><t>Triaje</t></si><si><r><rPr><b/></rPr><t xml:space="preserve">Control de </t></r><r><t>enfermería</t></r></si><si><t xml:space="preserve">  Sala de   espera </t></si><si><t>No dar a la calle</t></si><si><t>Mostrador &amp; caja</t></si><si><t>Línea uno&#10;Línea dos</t></si></sst>`;

// Column A holds only bordered blank cells, so the declared range starts
// one column before the first value, as Excel writes it.
const XLSX_SHEET = `${XML_HEADER}
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:E9"/><sheetData><row r="1"><c r="A1" s="4"/><c r="B1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c><c r="D1" t="s"><v>2</v></c></row><row r="2"><c r="A2" s="4"/><c r="B2" t="s"><v>3</v></c></row><row r="3"><c r="A3" s="4"/><c r="B3" t="s"><v>4</v></c><c r="C3"><v>71001</v></c><c r="D3" t="s"><v>6</v></c></row><row r="4"><c r="C4" s="2"><v>71002</v></c><c r="D4" s="1"><v>45306</v></c></row><row r="5"><c r="B5" t="s"><v>5</v></c><c r="C5" t="str"><f>C3+3</f><v>71004</v></c><c r="D5" t="b"><v>1</v></c></row><row r="6"><c r="B6" t="s"><v>7</v></c><c r="C6" s="3" t="inlineStr"><is><t>071005</t></is></c><c r="D6" t="e"><v>#N/A</v></c></row><row r="7"><c r="B7" t="inlineStr"><is><t>Celadores</t></is></c><c r="C7"><f>71000+6</f><v>71006</v></c><c r="D7" t="s"><v>8</v></c><c r="E7"><v>123456789012</v></c></row><row r="9"><c r="B9" t="inlineStr"><is><t>Admisión</t></is></c><c r="C9"><v>71007.5</v></c></row></sheetData></worksheet>`;

const XLSX_HIDDEN_SHEET = `${XML_HEADER}
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="3"><c r="C3" t="inlineStr"><is><t>Banco de pruebas</t></is></c><c r="D3"><v>74001</v></c></row><row r="4"><c r="C4" t="inlineStr"><is><t>Farmacia de ejemplo</t></is></c><c r="D4"><v>74002</v></c></row><row r="5"><c r="C5" t="inlineStr"><is><t>Lavandería ficticia</t></is></c><c r="D5"><v>74003</v></c></row></sheetData></worksheet>`;

/**
 * Workbooks written as raw XML, with the constructs LibreOffice and Excel
 * produce and SheetJS never writes: repeated and covered ODS cells, a full-grid
 * filler row, shared and rich strings, styled blank cells, cached formulas.
 */
export const HANDMADE_WORKBOOKS: HandmadeWorkbook[] = [
  {
    fileName: "libreoffice-style.ods",
    entries: [
      ["mimetype", "application/vnd.oasis.opendocument.spreadsheet"],
      ["META-INF/manifest.xml", ODS_MANIFEST],
      ["styles.xml", ODS_STYLES],
      ["content.xml", LIBREOFFICE_CONTENT]
    ]
  },
  {
    fileName: "libreoffice-formats.ods",
    entries: [
      ["mimetype", "application/vnd.oasis.opendocument.spreadsheet"],
      ["META-INF/manifest.xml", ODS_MANIFEST],
      ["styles.xml", ODS_STYLES],
      ["content.xml", ODS_FORMATS_CONTENT]
    ]
  },
  {
    fileName: "excel-style.xlsx",
    entries: [
      ["[Content_Types].xml", XLSX_CONTENT_TYPES],
      ["_rels/.rels", XLSX_ROOT_RELS],
      ["xl/workbook.xml", XLSX_WORKBOOK],
      ["xl/_rels/workbook.xml.rels", XLSX_WORKBOOK_RELS],
      ["xl/styles.xml", XLSX_STYLES],
      ["xl/sharedStrings.xml", XLSX_SHARED_STRINGS],
      ["xl/worksheets/sheet1.xml", XLSX_SHEET],
      ["xl/worksheets/sheet2.xml", XLSX_HIDDEN_SHEET]
    ]
  }
];
