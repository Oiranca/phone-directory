//! CSV files in the normalized HospiAgenda template: header checks, limits,
//! and the hand-off of their rows to the shared row import.

use crate::{
    csv_reader::{CsvError, CsvText},
    import_rows::{build_rows_preview, ImportRow, ParsedRows},
    spreadsheet_import,
};

pub(crate) const MAX_CSV_FILE_SIZE_BYTES: usize = 5 * 1024 * 1024;
const MAX_CSV_IMPORT_ROWS: usize = 5000;
const REQUIRED_COLUMNS: [&str; 2] = ["type", "displayName"];
const TEMPLATE_COLUMNS: [&str; 54] = [
    "externalId", "type", "displayName", "firstName", "lastName", "area", "department", "service", "specialty",
    "role", "schedule", "building", "floor", "room", "locationCenter", "locationText", "sector", "section",
    "phone1Label", "phone1Number", "phone1Extension", "phone1Kind", "phone1IsPrimary", "phone1Confidential", "phone1NoPatientSharing", "phone1Notes",
    "phone2Label", "phone2Number", "phone2Extension", "phone2Kind", "phone2IsPrimary", "phone2Confidential", "phone2NoPatientSharing", "phone2Notes",
    "email1", "email1Label", "email1IsPrimary", "email2", "email2Label", "email2IsPrimary",
    "social1Platform", "social1Handle", "social1Url", "social1Label", "social1IsPrimary",
    "social2Platform", "social2Handle", "social2Url", "social2Label", "social2IsPrimary",
    "tags", "aliases", "notes", "status",
];

pub(crate) fn too_large() -> String {
    format!("El CSV supera el tamaño máximo permitido de {} MB. Divide el archivo antes de importarlo.", MAX_CSV_FILE_SIZE_BYTES / (1024 * 1024))
}

/// A header is the template when it names every required column and has no
/// blank column. Anything else is a spreadsheet saved as CSV.
fn is_normalized_template(header: &[String]) -> bool {
    !header.is_empty() && header.iter().all(|column| !column.is_empty()) && REQUIRED_COLUMNS.iter().all(|required| header.iter().any(|column| column == required))
}

fn validate_header(header: &[String], reading_error: Option<CsvError>) -> Result<(), String> {
    if let Some(error) = reading_error {
        return Err(format!("No se pudo leer la cabecera del CSV: {error}."));
    }
    let mut repeated: Vec<&str> = Vec::new();
    for (index, column) in header.iter().enumerate() {
        if header[..index].contains(column) && !repeated.contains(&column.as_str()) {
            repeated.push(column);
        }
    }
    if !repeated.is_empty() {
        return Err(format!("La cabecera del CSV repite columnas: {}. Corrige la plantilla antes de importarla.", repeated.join(", ")));
    }
    let unsupported: Vec<&str> = header.iter().map(String::as_str).filter(|column| !TEMPLATE_COLUMNS.contains(column)).collect();
    if !unsupported.is_empty() {
        return Err(format!(
            "La cabecera del CSV contiene columnas que no pertenecen a la plantilla oficial: {}. Corrige el archivo antes de importarlo.",
            unsupported.join(", ")
        ));
    }
    Ok(())
}

/// Reads a template CSV into validated records and the file part of its preview.
/// Bytes that are not valid UTF-8 are replaced, as the Electron import did.
pub(crate) fn parse_csv(contents: &[u8], file_name: &str, editor: &str) -> Result<ParsedRows, String> {
    let source = String::from_utf8_lossy(contents);
    let csv = CsvText::new(&source);
    let (header, reading_error) = csv.header();
    if !is_normalized_template(&header) {
        let rows = csv.sheet_rows().map_err(|error| format!("No se pudo leer el CSV: {error}."))?;
        return spreadsheet_import::parse_sheet_csv(rows, file_name, editor);
    }
    validate_header(&header, reading_error)?;
    let records = csv.records().map_err(|error| format!("No se pudo leer el CSV: {error}."))?;
    if records.rows.len() > MAX_CSV_IMPORT_ROWS {
        return Err(format!("El CSV supera el límite máximo de {MAX_CSV_IMPORT_ROWS} filas. Divide el archivo e importa en lotes."));
    }
    let rows: Vec<ImportRow> = records.rows.into_iter().map(|cells| records.header.iter().cloned().zip(cells).collect()).collect();
    let mut parsed = build_rows_preview(&rows, file_name, editor);
    parsed.preview["detectedFormat"] = "plantilla normalizada".into();
    parsed.preview["detectionConfidence"] = "high".into();
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(source: &str) -> Result<ParsedRows, String> {
        parse_csv(source.as_bytes(), "agenda.csv", "Marta")
    }

    fn error(source: &str) -> String {
        parse(source).err().unwrap()
    }

    #[test]
    fn the_bundled_template_produces_its_two_records() {
        let parsed = parse(include_str!("../../csv/contacts-import-template.csv")).unwrap();

        assert_eq!(parsed.preview["totalRowCount"], 2);
        assert_eq!(parsed.preview["validRowCount"], 2);
        assert_eq!(parsed.preview["invalidRowCount"], 0);
        assert_eq!(parsed.preview["warningCount"], 0);
        assert_eq!(parsed.preview["detectedFormat"], "plantilla normalizada");
        assert_eq!(parsed.preview["detectionConfidence"], "high");
        assert_eq!(parsed.preview["typeCounts"], serde_json::json!({ "service": 1, "person": 1 }));
        assert_eq!(parsed.preview["areaCounts"], serde_json::json!({ "gestion-administracion": 1, "sanitaria-asistencial": 1 }));
        let admission = &parsed.records[0];
        assert_eq!(admission["externalId"], "row-001");
        assert_eq!(admission["displayName"], "Admisión de Urgencias");
        assert_eq!(admission["location"], serde_json::json!({ "building": "Hospital General", "floor": "Planta 0", "room": "Mostrador 2", "text": "Entrada principal de Urgencias" }));
        assert_eq!(admission["contactMethods"]["phones"][0]["extension"], "1234");
        assert!(admission["contactMethods"]["phones"][0].get("noPatientSharing").is_none());
        assert_eq!(admission["contactMethods"]["phones"][1]["kind"], "external");
        assert_eq!(admission["tags"], serde_json::json!(["urgencias", "admisión"]));
        let maria = &parsed.records[1];
        assert_eq!(maria["person"], serde_json::json!({ "firstName": "María", "lastName": "Pérez" }));
        assert_eq!(maria["status"], "inactive");
        assert_eq!(maria["contactMethods"]["phones"][1]["number"], "600000000");
        assert_eq!(maria["contactMethods"]["emails"][0]["address"], "maria.perez@hospital.local");
    }

    #[test]
    fn accepts_a_byte_order_mark_semicolons_and_windows_line_endings() {
        let parsed = parse("\u{feff}type;displayName;phone1Number\r\nperson;\"Pérez; Ana\";123 45\r\n").unwrap();

        assert_eq!(parsed.records[0]["displayName"], "Pérez; Ana");
        assert_eq!(parsed.records[0]["contactMethods"]["phones"][0]["number"], "12345");
    }

    #[test]
    fn replaces_bytes_that_are_not_utf8_instead_of_failing() {
        let parsed = parse_csv(b"type,displayName,phone1Number\nperson,Mar\xeda,1\n", "agenda.csv", "Marta").unwrap();

        assert_eq!(parsed.records[0]["displayName"], "Mar\u{fffd}a");
    }

    #[test]
    fn a_header_only_file_has_no_rows_and_no_errors() {
        let parsed = parse("type,displayName,phone1Number\n").unwrap();

        assert_eq!(parsed.preview["totalRowCount"], 0);
        assert!(parsed.records.is_empty());
    }

    const NO_SUPPORTED_SHEETS: &str =
        "No se encontraron hojas soportadas para importar. Usa Admisión Central, Urgencias, Rayos, Secretarías, Hospitales de día, UMI o Centros de salud.";

    #[test]
    fn reads_a_csv_that_is_not_the_template_as_a_sheet_of_contacts() {
        let parsed = parse_csv("Servicio;Número\nMantenimiento;76003\nSeguridad;76004 / 05;turno de noche\nLimpieza;76006\n".as_bytes(), "listado.csv", "Marta").unwrap();

        let names: Vec<&str> = parsed.records.iter().map(|record| record["displayName"].as_str().unwrap()).collect();
        assert_eq!(names, ["Mantenimiento", "Seguridad", "Limpieza"]);
        assert_eq!(parsed.records[1]["contactMethods"]["phones"].as_array().unwrap().len(), 2);
        assert_eq!(parsed.records[1]["notes"], "turno de noche");
        // An unnamed sheet takes its department from its first label.
        assert_eq!(parsed.records[0]["organization"]["department"], "Mantenimiento");
        assert_eq!(parsed.preview["detectedFormat"], "exportación cruda de hoja de servicios");
        assert_eq!(parsed.preview["detectionConfidence"], "low");
    }

    #[test]
    fn rejects_a_csv_that_is_neither_the_template_nor_a_sheet_of_contacts() {
        assert_eq!(error("displayName,phone1Number\nAna,1\n"), NO_SUPPORTED_SHEETS);
        assert_eq!(error("status,legacyDesk,name\nactive,desk-1,Mostrador\n"), NO_SUPPORTED_SHEETS);
        assert_eq!(error("type,displayName,\nperson,Ana,\n"), NO_SUPPORTED_SHEETS);
        assert_eq!(error("\ntype,displayName\nperson,Ana\n"), NO_SUPPORTED_SHEETS);
    }

    #[test]
    fn rejects_more_sheet_rows_than_the_row_limit() {
        let rows: String = (0..=5000).map(|index| format!("Servicio de prueba {index},7{index:04}\n")).collect();

        assert_eq!(error(&rows), "El archivo supera el límite máximo de 5000 filas. Divide el archivo e importa en lotes.");
    }

    #[test]
    fn rejects_repeated_and_unknown_template_columns_by_name() {
        assert_eq!(
            error("type,displayName,displayName,phone1Number,type\nperson,Ana,Ana,1,person\n"),
            "La cabecera del CSV repite columnas: displayName, type. Corrige la plantilla antes de importarla."
        );
        assert_eq!(
            error("type,displayName,phone1Number,legacyDesk,fax\nperson,Ana,1,Mostrador,2\n"),
            "La cabecera del CSV contiene columnas que no pertenecen a la plantilla oficial: legacyDesk, fax. Corrige el archivo antes de importarlo."
        );
    }

    #[test]
    fn reports_a_malformed_header_and_malformed_rows() {
        assert_eq!(error("type,displayName,\"notes\"x\nperson,Ana,1\n"), "No se pudo leer la cabecera del CSV: hay comillas mal colocadas dentro de un campo.");
        assert_eq!(error("type,displayName,phone1Number\nperson,Ana\n"), "No se pudo leer el CSV: una fila tiene 2 columnas y la cabecera tiene 3.");
        assert_eq!(error("type,displayName,notes\nperson,Ana,\"sin cerrar\n"), "No se pudo leer el CSV: hay un campo entre comillas sin cerrar.");
    }

    #[test]
    fn accepts_exactly_the_row_limit_and_rejects_one_more() {
        let file = |rows: usize| format!("type,displayName,phone1Number\n{}", "person,Ana,1\n".repeat(rows));

        assert_eq!(parse(&file(5000)).unwrap().preview["totalRowCount"], 5000);
        assert_eq!(error(&file(5001)), "El CSV supera el límite máximo de 5000 filas. Divide el archivo e importa en lotes.");
    }
}
