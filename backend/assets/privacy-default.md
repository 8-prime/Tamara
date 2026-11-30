# Datenschutzhinweise für Tamara

> **Muster – vor dem Einsatz anpassen.** Diese Vorlage ist in Tamara eingebaut. Alle Angaben in **[eckigen Klammern]** muss die Schule bzw. der Betreiber ergänzen. Hinterlegen Sie den fertigen Text als Markdown-Datei über `TAMARA_PRIVACY_FILE`.

Stand: **[Datum]**

Tamara ist ein Werkzeug für Lehrkräfte, mit dem Klassen organisiert und die Lernentwicklung von Schülerinnen und Schülern begleitet werden. Diese Hinweise informieren nach Art. 12–14 DSGVO darüber, welche personenbezogenen Daten dabei verarbeitet werden.

## 1. Verantwortliche Stelle

Verantwortlich für die Verarbeitung (Art. 4 Nr. 7 DSGVO) ist die Schule:

**[Name der Schule]**
**[Anschrift]**
**[Telefon, E-Mail-Adresse]**
Vertreten durch: **[Schulleitung]**

## 2. Betrieb und Auftragsverarbeitung

Tamara wird betrieben von **[Name und Anschrift des Betreibers, z. B. Schulträger oder IT-Dienstleister]**. Soweit der Betreiber nicht selbst verantwortlich ist, verarbeitet er die Daten im Auftrag der Schule auf Grundlage eines Vertrags nach Art. 28 DSGVO. Die Server stehen in **[Standort/Rechenzentrum]**.

## 3. Datenschutzbeauftragte Person

**[Name bzw. Funktion]**
**[Kontaktadresse, E-Mail-Adresse]**

## 4. Zwecke und Rechtsgrundlagen

Tamara dient der pädagogischen Arbeit der Lehrkräfte: Unterrichtsplanung, Dokumentation von Anwesenheit, Leistungen und Lernentwicklung, Hausaufgaben sowie Vorbereitung und Dokumentation von Elterngesprächen. Rechtsgrundlage ist Art. 6 Abs. 1 lit. e DSGVO in Verbindung mit **[landesrechtliche Vorschriften, z. B. Schulgesetz und Schuldatenschutzverordnung des Landes]**. Für die Konten der Lehrkräfte gilt zusätzlich **[Rechtsgrundlage für Beschäftigtendaten, z. B. § 26 BDSG bzw. Landesdatenschutzgesetz]**.

## 5. Welche Daten gespeichert werden

**Konten der Lehrkräfte:** Name, dienstliche E-Mail-Adresse, Passwort (nur als Argon2id-Hash), Rolle (Lehrkraft/Administration), Registrierungsdatum, Tag der letzten Nutzung, bestätigte Fassung dieser Datenschutzhinweise, der für die Registrierung verwendete Registrierungscode sowie Hinweise auf Änderungen durch die Administration (z. B. erstellter Link zum Zurücksetzen des Passworts). Bei aktivierter Zwei-Faktor-Anmeldung wird das Geheimnis der Authenticator-App verschlüsselt gespeichert, Wiederherstellungscodes nur als Hash. Sitzungen, Registrierungscodes und Links zum Zurücksetzen werden nur als Hash gespeichert.

**Klassen:** Name der Klasse, Schuljahr, Fächer und die Lehrkräfte, mit denen eine Klasse geteilt ist.

**Schülerinnen und Schüler:** Name und Klassenzugehörigkeit.

**Pädagogische Aufzeichnungen:**

- Kompetenzeinschätzungen der Lernentwicklung mit Beurteilungszeitraum und Datum
- Anwesenheit (anwesend/abwesend je Tag)
- Notizen zu einzelnen Kindern
- Unterrichtsstunden (Datum, Zeit, Raum, Thema, Lernziele) sowie Leistungsbewertungen (1–4) mit optionaler Beobachtung
- Hausaufgaben mit Arbeitsblättern, Abgabe, Qualität und Notizen
- Klassenaufgaben und deren Erledigung
- Elterngespräche mit Datum, Teilnehmenden, Gesprächsnotiz, hochgeladenen Dokumenten und optionaler Momentaufnahme der Lernentwicklung
- Konferenznotizen

Freitextfelder sollen nur enthalten, was für den Unterricht erforderlich ist. Gesundheitsdaten und andere besondere Kategorien (Art. 9 DSGVO) werden nur erfasst, wenn dies ausnahmsweise erforderlich und rechtlich zulässig ist.

**Sicherheitsprotokoll:** Anmeldungen, Abmeldungen, abgewiesene Anfragen, Änderungen und lesende Zugriffe auf schülerbezogene Daten werden mit Zeitpunkt, interner Konto-ID, Klassen-ID und aufgerufener Funktion protokolliert. Das Protokoll enthält keine Namen, E-Mail-Adressen, Passwörter oder Inhalte. Es dient der Sicherheit des Systems (Art. 32 DSGVO) und wird nach **[Frist, z. B. 90 Tagen]** gelöscht.

**Datensicherungen:** Die gesamte Datenbank wird nächtlich gesichert. Die Sicherungen werden verschlüsselt; den Schlüssel zum Entschlüsseln hat nur **[Betreiber/zuständige Person]**, nicht der Server selbst. Automatische Sicherungen werden nach **[7]** Tagen gelöscht, manuelle Sicherungen der Administration nach **[30]** Tagen.

**Nutzungsstatistik:** Tamara zählt je Tag, wie oft bestimmte Aktionen ausgeführt wurden (z. B. „Notiz angelegt“). Gespeichert werden nur Tagessummen ohne Bezug zu Lehrkräften, Klassen oder Kindern.

## 6. Cookies, Tracking und externe Dienste

Tamara setzt ausschließlich ein technisch notwendiges Sitzungscookie (`tamara_session`), das nach sieben Tagen oder beim Abmelden ungültig wird. Es gibt kein Tracking, keine Analyse- oder Werbedienste und keine Einbindung externer Inhalte wie Schriftarten, Skripte oder Karten von Drittanbietern. Alle Inhalte werden vom Tamara-Server selbst ausgeliefert. Notizentwürfe werden nicht im Browser gespeichert.

## 7. Wer Zugriff hat

Lehrkräfte sehen nur ihre eigenen Klassen und Klassen, die ausdrücklich mit ihnen geteilt wurden. Elterngespräche und Konferenznotizen sind nur für die erstellende Lehrkraft sichtbar. Die Administration verwaltet Konten und Registrierungscodes. Sie sieht Namen, E-Mail-Adressen und Rollen der Lehrkräfte, die Aufbewahrungsübersicht der Klassen (Klassenname, Schuljahr, Schülerzahl) sowie vor dem Löschen eines Kontos dessen Klassennamen und Schülerzahlen. In der normalen Oberfläche hat sie keinen Einblick in die pädagogischen Aufzeichnungen anderer Lehrkräfte. Für Auskunftsersuchen und die Rückgabe der Daten an die Schule kann sie nach erneuter Passworteingabe einen Gesamtexport aller Daten erstellen; dieser Vorgang wird protokolliert. Ändert die Administration das Konto einer Lehrkraft (z. B. Passwort-Link, E-Mail-Adresse, Rolle), wird die Lehrkraft bei der nächsten Anmeldung darauf hingewiesen. Technischen Zugriff auf Server und Sicherungen hat **[Betreiber/zuständige Personen]**. Eine Übermittlung in Drittländer findet **[nicht]** statt.

## 8. Speicherdauer

Klassen werden mit allen zugehörigen Aufzeichnungen automatisch **[12]** Monate nach Ende ihres Schuljahres (31. Juli) gelöscht. Lehrkräfte werden 60 Tage vorher in der Anwendung darauf hingewiesen. **[Ggf. abweichende Löschfristen nach Landesrecht ergänzen; Konten von Lehrkräften werden nach Ausscheiden aus dem Dienst durch die Administration gelöscht.]** Wird ein Eintrag, ein Kind oder eine Klasse gelöscht, werden die zugehörigen Aufzeichnungen sofort entfernt und in der Datenbank überschrieben; in verschlüsselten Datensicherungen bleiben sie bis zu deren Löschung erhalten, höchstens **[30]** Tage. Abgelaufene Sitzungen und Links werden automatisch gelöscht.

## 9. Ihre Rechte

Betroffene Personen haben das Recht auf Auskunft (Art. 15), Berichtigung (Art. 16), Löschung (Art. 17), Einschränkung der Verarbeitung (Art. 18) und Widerspruch (Art. 21 DSGVO). Bei Schülerinnen und Schülern werden diese Rechte in der Regel durch die Erziehungsberechtigten wahrgenommen. Wenden Sie sich dazu an die Schule (Abschnitt 1) oder die datenschutzbeauftragte Person (Abschnitt 3). Für Auskunftsersuchen kann die Schule alle zu einem Kind gespeicherten Daten als Datei exportieren; Lehrkräfte können ihre eigenen Kontodaten unter „Mein Konto“ exportieren.

Sie haben außerdem das Recht, sich bei einer Datenschutz-Aufsichtsbehörde zu beschweren: **[zuständige Aufsichtsbehörde mit Anschrift]**.

## 10. Nutzungsbedingungen für Lehrkräfte

- Tamara ist nur für dienstliche Zwecke zu verwenden.
- Zugangsdaten und Registrierungscodes dürfen nicht weitergegeben werden; nach der Nutzung an gemeinsam verwendeten Geräten bitte abmelden.
- Die Zwei-Faktor-Anmeldung wird empfohlen **[bzw.: ist verpflichtend]**; Wiederherstellungscodes sind sicher aufzubewahren.
- Es werden nur Daten erfasst, die für den Unterricht erforderlich sind.
- Exportierte Dateien und heruntergeladene Dokumente sind wie andere Schülerunterlagen zu schützen.
- **[weitere Regelungen der Schule]**
