//! Renders data subject and school exports from already-loaded data into ZIP
//! files in a private staging directory, and streams them to the client.
use crate::{
    archive::safe_filename,
    db::{
        backup::private_directory,
        data_exports::{Cell, PupilExport, SchoolItem},
    },
    pdf,
};
use axum::body::Body;
use futures_util::StreamExt;
use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tokio::sync::mpsc;
use tokio_util::io::ReaderStream;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const PREFIX: &str = "tamara-export-";
/// Leftovers of an interrupted process; finished downloads never stay on disk.
const STALE: Duration = Duration::from_secs(3600);

/// A private (0700) directory for one export. It is removed when dropped.
pub(crate) struct Staging(PathBuf);

impl Staging {
    /// `dedicated` marks a base directory owned by Tamara (beside the database),
    /// where stale directories of interrupted exports are cleaned up.
    pub(crate) fn create(base: &Path, dedicated: bool) -> io::Result<Self> {
        if dedicated {
            private_directory(base)?;
            prune_stale(base);
        }
        let directory = base.join(format!("{PREFIX}{}", crate::util::id()));
        let builder = &mut fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        // Never reuse an existing directory, even in a shared temp directory.
        builder.create(&directory)?;
        Ok(Self(directory))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn archive(&self) -> PathBuf {
        self.0.join("export.zip")
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0)
            && error.kind() != io::ErrorKind::NotFound
        {
            tracing::warn!(%error, "Could not remove temporary export files");
        }
    }
}

fn prune_stale(base: &Path) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| SystemTime::now().duration_since(m).ok())
            .is_some_and(|age| age > STALE);
        if old && entry.file_name().to_string_lossy().starts_with(PREFIX) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Streams the finished archive. On Unix the staging directory is removed
/// before the first byte is sent: the open handle keeps the data readable, so
/// nothing remains on disk even if the client disconnects. Elsewhere it is
/// removed when the response body is dropped.
pub(crate) async fn stream(staging: Staging) -> io::Result<(Body, u64)> {
    let file = tokio::fs::File::open(staging.archive()).await?;
    let size = file.metadata().await?.len();
    let mut keep = Some(staging);
    #[cfg(unix)]
    drop(keep.take());
    let body = ReaderStream::new(file).map(move |chunk| {
        let _keep = &keep;
        chunk
    });
    Ok((Body::from_stream(body), size))
}

fn deflated() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true)
}

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}

/// Writes the pupil's archive: a human-readable HTML summary, `data.json`, one
/// assessment PDF per period and the parent conference documents.
pub(crate) fn pupil_archive(export: PupilExport, path: &Path) -> Result<()> {
    let PupilExport {
        name,
        school_year,
        mut data,
        periods,
        mut marks,
        documents,
        ..
    } = export;
    let mut archive = ZipWriter::new(BufWriter::new(File::create(path)?));
    let mut files: HashMap<String, String> = HashMap::new();
    for (index, (id, period)) in periods.iter().enumerate() {
        let file = format!(
            "Lernentwicklung/{:02}-Mathematik-{}.pdf",
            index + 1,
            safe_filename(period, "Zeitraum")
        );
        let bytes = pdf::render(
            &name,
            &school_year,
            period,
            &marks.remove(id).unwrap_or_default(),
        )?;
        archive.start_file(&file, stored())?;
        archive.write_all(&bytes)?;
        files.insert(id.clone(), file);
    }
    if let Some(list) = data["assessment_periods"].as_array_mut() {
        for period in list {
            let file = period["id"].as_str().and_then(|id| files.get(id)).cloned();
            period["pdf_file"] = file.map_or(Value::Null, Value::String);
        }
    }
    let mut contents: HashMap<String, Vec<u8>> =
        documents.into_iter().map(|d| (d.id, d.content)).collect();
    if let Some(list) = data["parent_conferences"].as_array_mut() {
        for (index, conference) in list.iter_mut().enumerate() {
            let folder = format!(
                "Elterngespraeche/{:02}-{}",
                index + 1,
                safe_filename(conference["date"].as_str().unwrap_or(""), "Gespraech")
            );
            let Some(documents) = conference["documents"].as_array_mut() else {
                continue;
            };
            for (number, document) in documents.iter_mut().enumerate() {
                let Some(bytes) = document["id"].as_str().and_then(|id| contents.remove(id)) else {
                    continue;
                };
                // Numbering keeps identical document names distinct.
                let file = format!(
                    "{folder}/{:02}-{}",
                    number + 1,
                    safe_filename(document["name"].as_str().unwrap_or(""), "Dokument")
                );
                archive.start_file(&file, stored())?;
                archive.write_all(&bytes)?;
                document["file"] = Value::String(file);
            }
        }
    }
    archive.start_file("data.json", deflated())?;
    serde_json::to_writer_pretty(&mut archive, &data)?;
    archive.start_file("Zusammenfassung.html", deflated())?;
    archive.write_all(summary(&data).as_bytes())?;
    archive
        .finish()?
        .into_inner()
        .map_err(|e| e.into_error())?
        .sync_all()?;
    Ok(())
}

pub(crate) struct SchoolSummary {
    pub(crate) tables: usize,
    pub(crate) rows: u64,
    pub(crate) files: u64,
}

struct OpenTable {
    name: String,
    columns: Vec<String>,
    rows: u64,
    path: PathBuf,
    writer: BufWriter<File>,
}

/// Consumes the streamed tables and writes `tables/<name>.json`, blobs under
/// `files/`, `manifest.json` and `README.txt`. Each table's JSON is buffered in
/// a staging file, so at most one row is held in memory.
pub(crate) fn school_archive(
    path: &Path,
    work: &Path,
    mut items: mpsc::Receiver<SchoolItem>,
) -> Result<SchoolSummary> {
    let mut archive = ZipWriter::new(BufWriter::new(File::create(path)?));
    let mut table: Option<OpenTable> = None;
    let mut manifest = Vec::new();
    let (mut rows, mut files) = (0, 0);
    while let Some(item) = items.blocking_recv() {
        match item {
            SchoolItem::Table { name, columns } => {
                let path = work.join("table.json");
                let mut writer = BufWriter::new(File::create(&path)?);
                writer.write_all(b"[")?;
                table = Some(OpenTable {
                    name,
                    columns,
                    rows: 0,
                    path,
                    writer,
                });
            }
            SchoolItem::Row(cells) => {
                let current = table.as_mut().ok_or("row outside of a table")?;
                current.rows += 1;
                let label = cells.iter().find_map(|(column, cell)| match cell {
                    Cell::Json(Value::String(name)) if column == "name" => Some(name.clone()),
                    _ => None,
                });
                let mut record = Map::new();
                for (column, cell) in cells {
                    let value = match cell {
                        Cell::Json(value) => value,
                        Cell::Blob(bytes) => {
                            let suffix = label
                                .as_deref()
                                .map(|l| format!("-{}", safe_filename(l, "datei")))
                                .unwrap_or_default();
                            let file = format!(
                                "files/{}/{:06}-{}{suffix}",
                                safe_filename(&current.name, "tabelle"),
                                current.rows,
                                safe_filename(&column, "inhalt")
                            );
                            archive.start_file(&file, stored())?;
                            archive.write_all(&bytes)?;
                            files += 1;
                            json!({"file": file, "size": bytes.len()})
                        }
                    };
                    record.insert(column, value);
                }
                if current.rows > 1 {
                    current.writer.write_all(b",")?;
                }
                current.writer.write_all(b"\n")?;
                serde_json::to_writer(&mut current.writer, &record)?;
            }
            SchoolItem::EndTable => {
                let OpenTable {
                    name,
                    columns,
                    rows: count,
                    path,
                    mut writer,
                } = table.take().ok_or("table end without a table")?;
                writer.write_all(b"\n]\n")?;
                writer.flush()?;
                drop(writer);
                let file = format!("tables/{}.json", safe_filename(&name, "tabelle"));
                archive.start_file(&file, deflated())?;
                io::copy(&mut File::open(&path)?, &mut archive)?;
                fs::remove_file(&path)?;
                rows += count;
                manifest
                    .push(json!({"table": name, "file": file, "columns": columns, "rows": count}));
            }
        }
    }
    if table.is_some() {
        return Err("school export ended inside a table".into());
    }
    let tables = manifest.len();
    archive.start_file("manifest.json", deflated())?;
    serde_json::to_writer_pretty(
        &mut archive,
        &json!({
            "format": "tamara-school-export",
            "version": 1,
            "generated_at": crate::util::now(),
            "tables": manifest,
            "excluded": {
                "tables": "Anmeldesitzungen (sessions), Passwort-Links (password_resets) und andere Zugangsdaten",
                "columns": "Passwort-, Token- und andere Geheimnis-Hashes; teachers.last_active_day (nur Nutzungsstatistik)",
            },
        }),
    )?;
    archive.start_file("README.txt", deflated())?;
    archive.write_all(SCHOOL_README.as_bytes())?;
    archive
        .finish()?
        .into_inner()
        .map_err(|e| e.into_error())?
        .sync_all()?;
    Ok(SchoolSummary {
        tables,
        rows,
        files,
    })
}

const SCHOOL_README: &str = "Tamara – Gesamtexport der Schuldaten
=====================================

Dieses Archiv enthält alle Daten dieser Tamara-Installation zur Rückgabe an die
Schule (z. B. bei Vertragsende, Art. 28 Abs. 3 lit. g DSGVO). Alle Tabellen
wurden in einer einzigen Lesetransaktion gelesen und sind daher untereinander
konsistent.

Aufbau
------
manifest.json      Formatversion, Erstellungszeit und je Tabelle: Datei,
                   Spalten und Zeilenzahl.
tables/<name>.json Eine Datei je Datenbanktabelle: ein JSON-Array mit einem
                   Objekt je Zeile. Schlüssel sind die Spaltennamen.
files/<tabelle>/   Binärinhalte (Arbeitsblätter, Dokumente zu
                   Elterngesprächen). In der Tabellenzeile steht statt des
                   Inhalts {\"file\": \"files/…\", \"size\": <Bytes>}.

Datentypen
----------
Zeitpunkte mit der Endung _at sind Unix-Zeitstempel (Sekunden seit
1970-01-01 UTC). Datumsangaben sind Zeichenketten im Format JJJJ-MM-TT,
Uhrzeiten HH:MM. Wahrheitswerte sind 0/1. Beziehungen zwischen Tabellen
bestehen über die Spalten id bzw. <tabelle>_id (z. B. students.classroom_id →
classrooms.id). attendees und review_snapshot in parent_conferences sind
JSON-Text.

Nicht enthalten
---------------
Passwort-Hashes, Sitzungs-, Einladungs- und Passwort-Link-Hashes sowie andere
Zugangsgeheimnisse; außerdem teachers.last_active_day, das nur der anonymen
Nutzungsstatistik dient. Zugangsdaten werden nicht zurückgegeben: Lehrkräfte
melden sich in einem anderen System neu an.

Dieses Archiv enthält personenbezogene Daten von Kindern und Lehrkräften.
Bitte nur verschlüsselt speichern und übertragen und nach der Übernahme
löschen.
";

/// Formats a Unix timestamp as a UTC date and time.
pub(crate) fn timestamp(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let secs = seconds.rem_euclid(86_400);
    // Civil-from-days (Howard Hinnant), proleptic Gregorian calendar.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        secs / 3600,
        secs % 3600 / 60
    )
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn label(key: &str, value: &str) -> Option<&'static str> {
    Some(match (key, value) {
        ("status", "present") => "anwesend",
        ("status", "absent") => "abwesend",
        ("value", "yes") => "Erreicht",
        ("value", "no") => "Noch nicht",
        ("quality", "all_correct") => "alles richtig",
        ("quality", "partially_correct") => "teilweise korrekt",
        ("quality", "missing") => "fehlt",
        ("quality", "all_incorrect") => "alles falsch",
        ("homework_status", "open") => "offen",
        ("homework_status", "auto_closed") => "abgeschlossen",
        ("homework_status", "manually_closed") => "manuell abgeschlossen",
        _ => return None,
    })
}

fn cell(key: &str, value: &Value) -> String {
    match value {
        Value::Null => "–".into(),
        Value::Number(n) if key.ends_with("_at") => {
            n.as_i64().map_or_else(|| n.to_string(), timestamp)
        }
        Value::String(s) => label(key, s).map_or_else(|| escape(s), Into::into),
        Value::Array(items) => escape(
            &items
                .iter()
                .map(|v| v.as_str().map_or_else(|| v.to_string(), Into::into))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        other => escape(&other.to_string()),
    }
}

fn table(out: &mut String, rows: &Value, columns: &[(&str, &str)]) {
    let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    if rows.is_empty() {
        out.push_str("<p class=\"empty\">Keine Einträge.</p>\n");
        return;
    }
    out.push_str("<table><thead><tr>");
    for (_, header) in columns {
        out.push_str(&format!("<th>{}</th>", escape(header)));
    }
    out.push_str("</tr></thead><tbody>\n");
    for row in rows {
        out.push_str("<tr>");
        for (key, _) in columns {
            out.push_str(&format!("<td>{}</td>", cell(key, &row[*key])));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table>\n");
}

fn section(out: &mut String, title: &str, rows: &Value) {
    let count = rows.as_array().map_or(0, Vec::len);
    out.push_str(&format!(
        "<h2>{} <small>({count})</small></h2>\n",
        escape(title)
    ));
}

/// A self-contained, script-free HTML page; every value is escaped.
pub(crate) fn summary(data: &Value) -> String {
    let pupil = data["pupil"]["name"].as_str().unwrap_or("");
    let mut out = String::new();
    out.push_str(&format!(
        "<!doctype html>\n<html lang=\"de\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>Datenauskunft – {name}</title><style>{STYLE}</style></head><body>\n\
         <h1>Datenauskunft: {name}</h1>\n<dl><dt>Klasse</dt><dd>{class}</dd>\
         <dt>Schuljahr</dt><dd>{year}</dd><dt>Erstellt</dt><dd>{created}</dd></dl>\n",
        name = escape(pupil),
        class = escape(data["classroom"]["name"].as_str().unwrap_or("")),
        year = escape(data["classroom"]["school_year"].as_str().unwrap_or("")),
        created = cell("generated_at", &data["generated_at"]),
    ));
    out.push_str(
        "<p>Diese Übersicht enthält alle in Tamara zu diesem Kind gespeicherten Daten \
         (Auskunft nach Art. 15 DSGVO). Die vollständigen, maschinenlesbaren Daten \
         stehen in <code>data.json</code> (Art. 20 DSGVO). Zeitangaben sind in UTC.</p>\n",
    );
    if data["parent_conference_scope"] == "requester_only" {
        out.push_str(
            "<p class=\"note\"><strong>Hinweis:</strong> Dieser Export wurde von einer \
             freigegebenen Lehrkraft erstellt und enthält nur deren eigene \
             Elterngespräche. Eine vollständige Auskunft mit den Elterngesprächen \
             aller Lehrkräfte kann die Klassenleitung erstellen.</p>\n",
        );
    }
    out.push_str(
        "<h2>Inhalt des Archivs</h2><ul><li><code>Zusammenfassung.html</code> – diese Übersicht</li>\
         <li><code>data.json</code> – alle Datensätze in maschinenlesbarer Form</li>\
         <li><code>Lernentwicklung/</code> – Entwicklungsübersicht Mathematik je Beurteilungszeitraum (PDF)</li>\
         <li><code>Elterngespraeche/</code> – hochgeladene Dokumente zu Elterngesprächen</li></ul>\n",
    );

    section(
        &mut out,
        "Lernentwicklung Mathematik",
        &data["competency_assessments"],
    );
    let periods = data["assessment_periods"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if periods.is_empty() {
        out.push_str("<p class=\"empty\">Keine Beurteilungszeiträume.</p>\n");
    }
    for period in periods {
        let id = &period["id"];
        let rows: Vec<Value> = data["competency_assessments"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|r| &r["period_id"] == id)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        out.push_str(&format!(
            "<h3>{}</h3>\n",
            escape(period["name"].as_str().unwrap_or(""))
        ));
        if let Some(file) = period["pdf_file"].as_str() {
            out.push_str(&format!(
                "<p>PDF: <a href=\"{0}\">{0}</a></p>\n",
                escape(file)
            ));
        }
        table(
            &mut out,
            &Value::Array(rows),
            &[
                ("section", "Bereich"),
                ("level", "Stufe"),
                ("label", "Kompetenz"),
                ("value", "Status"),
                ("achieved_on", "Erreicht am"),
            ],
        );
    }

    section(&mut out, "Anwesenheit", &data["attendance"]);
    table(
        &mut out,
        &data["attendance"],
        &[("date", "Datum"), ("status", "Status")],
    );

    section(
        &mut out,
        "Unterrichtsleistungen",
        &data["lesson_performances"],
    );
    table(
        &mut out,
        &data["lesson_performances"],
        &[
            ("date", "Datum"),
            ("starts_at", "Beginn"),
            ("subject", "Fach"),
            ("topic", "Thema"),
            ("rating", "Bewertung (1–4)"),
            ("observation", "Beobachtung"),
        ],
    );

    section(&mut out, "Hausaufgaben", &data["homework_submissions"]);
    table(
        &mut out,
        &data["homework_submissions"],
        &[
            ("due_date", "Fällig"),
            ("subject", "Fach"),
            ("title", "Titel"),
            ("handed_in_at", "Abgegeben"),
            ("quality", "Qualität"),
            ("note", "Notiz"),
        ],
    );

    section(&mut out, "Klassenaufgaben", &data["class_task_completions"]);
    table(
        &mut out,
        &data["class_task_completions"],
        &[
            ("title", "Aufgabe"),
            ("due_date", "Fällig"),
            ("completed_at", "Erledigt"),
        ],
    );

    section(&mut out, "Notizen", &data["notes"]);
    table(
        &mut out,
        &data["notes"],
        &[
            ("created_at", "Erstellt"),
            ("updated_at", "Geändert"),
            ("content", "Notiz"),
        ],
    );

    section(&mut out, "Elterngespräche", &data["parent_conferences"]);
    let conferences = data["parent_conferences"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if conferences.is_empty() {
        out.push_str("<p class=\"empty\">Keine Einträge.</p>\n");
    }
    for conference in conferences {
        out.push_str(&format!(
            "<h3>{} – {}</h3>\n<dl><dt>Anwesend</dt><dd>{}</dd></dl>\n<div class=\"text\">{}</div>\n",
            cell("date", &conference["date"]),
            cell("teacher_name", &conference["teacher_name"]),
            cell("attendees", &conference["attendees"]),
            cell("content", &conference["content"]),
        ));
        let documents = conference["documents"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if !documents.is_empty() {
            out.push_str("<p>Dokumente:</p><ul>");
            for document in documents {
                let file = document["file"].as_str().unwrap_or("");
                out.push_str(&format!(
                    "<li><a href=\"{}\">{}</a></li>",
                    escape(file),
                    escape(document["name"].as_str().unwrap_or(""))
                ));
            }
            out.push_str("</ul>\n");
        }
        let snapshot = &conference["review_snapshot"];
        if snapshot.is_object() {
            let assessments = snapshot["assessments"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default();
            let reached = assessments.iter().filter(|a| a["value"] == "yes").count();
            let not_yet = assessments.iter().filter(|a| a["value"] == "no").count();
            out.push_str(&format!(
                "<p>Festgehaltener Stand der Lernentwicklung: {} ({}), {reached} erreicht, \
                 {not_yet} noch nicht. Details in <code>data.json</code>.</p>\n",
                cell("period_name", &snapshot["period_name"]),
                cell("school_year", &snapshot["school_year"]),
            ));
        }
    }
    out.push_str("</body></html>\n");
    out
}

const STYLE: &str = "body{font-family:system-ui,sans-serif;max-width:60rem;margin:2rem auto;padding:0 1rem;\
color:#1c2430;line-height:1.45}h1{font-size:1.6rem}h2{margin-top:2rem;border-bottom:1px solid #ccd;\
padding-bottom:.2rem}small{color:#667;font-weight:normal}table{border-collapse:collapse;width:100%;\
margin:.5rem 0 1rem}th,td{border:1px solid #ccd;padding:.3rem .5rem;text-align:left;vertical-align:top;\
white-space:pre-wrap}th{background:#f1f3f7}dl{display:grid;grid-template-columns:max-content 1fr;\
gap:.2rem 1rem}dt{font-weight:600}dd{margin:0}.text{white-space:pre-wrap;border-left:3px solid #ccd;\
padding-left:.8rem}.note{background:#fff6df;padding:.6rem .8rem}.empty{color:#667}\
@media print{body{margin:0}}";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_are_utc_calendar_dates() {
        assert_eq!(timestamp(0), "1970-01-01 00:00 UTC");
        assert_eq!(timestamp(951_782_400), "2000-02-29 00:00 UTC");
        assert_eq!(timestamp(1_790_000_000), "2026-09-21 14:13 UTC");
    }

    #[test]
    fn summary_escapes_all_values() {
        let html = summary(&json!({
            "pupil": {"name": "<script>alert(1)</script>"},
            "classroom": {"name": "4\"b", "school_year": "2026/27"},
            "notes": [{"created_at": 0, "updated_at": 0, "content": "a & <b>"}],
        }));
        assert!(!html.contains("<script>"));
        assert!(html.contains("&lt;script&gt;"));
        assert!(html.contains("a &amp; &lt;b&gt;"));
        assert!(html.contains("4&quot;b"));
    }

    #[test]
    fn staging_directories_are_private_and_removed() {
        let base = std::env::temp_dir().join(format!("tamara-staging-test-{}", crate::util::id()));
        let staging = Staging::create(&base, true).unwrap();
        let path = staging.path().to_owned();
        assert!(path.starts_with(&base));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for directory in [&base, &path] {
                assert_eq!(
                    fs::metadata(directory).unwrap().permissions().mode() & 0o777,
                    0o700
                );
            }
        }
        drop(staging);
        assert!(!path.exists());
        fs::remove_dir_all(base).unwrap();
    }
}
