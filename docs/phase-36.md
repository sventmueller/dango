# Phase 36 — Zustände an ihren Rändern

- **Ziel:** Die neun Fehler aus dem dritten Review vom 2026-12-23 sind behoben, und die drei Muster dahinter sind ausgeschlossen: Antworten ohne Bezug zu ihrer Quelle, Wiederholungen ohne Prüfung des Ergebnisses und Objekte, die nur ein Name oder eine wiederverwendete ID unterscheidet. Für den Nutzer ändert sich nur, was unter „Verhalten“ steht.
- **Kürzel:** E524–E530 setzen den Plan fort, R189–R192 die Risiken.
- **Herkunft:** Auftrag des Eigentümers vom 2026-12-23 („alles umsetzen“) nach dem dritten Review vom selben Tag. Ergänzt E98, E192, E354, E508, E516, E517, E518, E522 und E523.

## Entscheidungen

- **E524 Eine Antwort gehört zu ihrer Quelle.** `ide_base::reading` (auch als `ide_core::reading` und `ide_ui_common::reading`) bindet jedes wiederholte Lesen im Hintergrund an seine Quelle, verwirft Antworten für eine verlassene Quelle und lässt nur einen Lesevorgang zugleich laufen. Container, Tests, Git und CI lesen darüber; Aktionen auf einer Zeile tragen die Quelle, aus der die Zeile stammt.
- **E525 Panel-Abläufe ohne Fenster.** Wann gelesen, beobachtet, wiederholt und angezeigt wird, entscheidet ein Zustandsautomat ohne AppKit, der Befehle zurückgibt; die Ansicht führt sie aus. Was ein Selbsttest nur an Logik prüft, prüft ein Unit-Test.
- **E526 Eine Wiederholung belegt ihr Ergebnis.** Nach einer verlorenen Antwort gilt eine Änderung nur als eigene, wenn der Inhalt dort das beweist; sonst meldet sie den Fehler.
- **E527 Dateien des Nutzers schreibt ein Weg.** Produktivcode ersetzt Dateien über die sicheren Schreibwege von `ide-core` und `ide-document`; `cargo xtask rules` lehnt direktes Schreiben ab, Ausnahmen stehen mit Grund dort.
- **E528 Zufällige Reihenfolgen.** Agentensitzungen, der Spiegel eines Remote-Workspaces, das Lesen der Panels und das Speichern werden mit erzeugten Folgen von Ereignissen, Abbrüchen und Wiederholungen geprüft, ohne Wartezeiten.
- **E529 Module ohne Kreise.** Kein Crate hat einen Abhängigkeitskreis zwischen seinen obersten Modulen; `cargo xtask structure` lehnt jeden ab, ohne Obergrenze und ohne Ausnahmen. Gemeinsame Typen liegen unter den Modulen, die sie nutzen, und die Verdrahtung liegt darüber.
- **E530 Verschluckte Fehler in jeder Form.** Die Ratsche aus E508 zählt auch `let Ok(…) = … else`, `if let Ok` ohne `else` und `is_ok_and` auf Ein- und Ausgabe. Kommentare nennen ihren Grund in Worten, auch wo bisher nur ein Kürzel stand.

## Risiken

- **R189 Breite des Umbaus:** Wellen mit getrennten Zuständigkeiten, Tests der berührten Crates am Ende.
- **R190 Geteilte Crates:** Tapa baut am Ende (E204).
- **R191 Hooks aus der git-Konfiguration** des Nutzers laufen in nicht vertrauten Ordnern und bei Aufträgen der Software Factory nicht mehr: Bewusst, wie schon bei `core.hooksPath`.
- **R192 Verschobene Module** ohne geändertes Verhalten: Reine Verschiebungen und Änderungen am Verhalten stehen in getrennten Schritten.

## Verhalten

- **Container:** Ein Wechsel des Docker-Kontexts leert das Panel, bis der neue Kontext gelesen ist, und die Rückfragen vor dem Entfernen nennen den Kontext. Eine Aktion trifft den Kontext, aus dem ihre Zeile stammt.
- **Git:** Hooks, die eine git-Konfiguration festlegt, laufen in nicht vertrauten Ordnern und bei Aufträgen der Software Factory nicht mehr (R191). `git -c alias.…` gilt als Befehl, der etwas zerstören kann, und fragt nach.
- **Remote-Workspaces:** Anlegen, Umbenennen und Löschen melden nach einer verlorenen Verbindung einen Fehler, wenn sich das Ergebnis dort nicht belegen lässt.
- **iPhone:** Einen Auftrag mit hohem Risiko, dessen Änderungen nur aus binären oder zurückgehaltenen Dateien bestehen, nimmt nur der Mac an.
- **Verknüpfte Dateien:** Einstellungen, Exporte und der Terminalbefehl schreiben in die Datei hinter einer Verknüpfung. Führt die Verknüpfung ins Leere, melden sie einen Fehler, statt sie zu ersetzen. Eine Neuinstallation des Terminalbefehls lässt seine Rechte stehen.
- **Tests-Panel:** Stopp beendet auch Läufe, die gerade erst starten. Eine unlesbare Testliste nennt ihren Grund und lässt die bisherige stehen.
- **Meldungen statt Schweigen:** Eine gescheiterte Abmeldung bei Copilot, unlesbare Entwürfe, eine kaputte `.mcp.json` und unlesbare Anhänge nennen sich dem Nutzer. Die Linux-Sandbox startet nicht, wenn sie einen Ordner nicht abschotten kann.
- **Neustart einer Agentensitzung:** Freigaben und Fragen der beendeten Sitzung gelten als zurückgezogen, auf dem Mac und auf dem iPhone. Vorher blieb ihre Karte stehen und nahm keine Antwort an.
- **Schnellkorrekturen:** Das Menü öffnet sich auch, wenn man es direkt nach einem Klick verlangt oder der Sprachserver noch Diagnosen nachliefert. Vorher brach das die Anfrage ab, und kein Menü erschien.
- **Server:** Mehr als 64 langsame Aufrufe zugleich auf einer Verbindung beantwortet er mit `busy`.

## Abweichungen

- **Grenze der Kreisprüfung (E529):** Sie sieht Importe, keine Methodenaufrufe, und nur den Produktivcode, nicht die Hooks der Selbsttests. Dateien, die Methoden an einen gemeinsamen Typ hängen, etwa an `AgentTab` oder `TerminalView`, bleiben über diesen Typ verbunden.
- **Neue Crate:** `ide-remote-testing` hält den nachgestellten Host der Tests für Remote-Workspaces, der vorher in `src/remote.rs` lag.
- **E525:** `leitstand-queue` und `leitstand-hunks` zeigten kein Fenster und sind jetzt Integrationstests von `ide-leitstand` (`crates/ide-leitstand/tests/queue.rs`, `crates/ide-leitstand/tests/hunks.rs`) mit einem Test-Host (`crates/ide-leitstand/tests/app/mod.rs`). Sie laufen ohne Test-Harness, weil die Laufzeit auf dem Haupt-Thread lebt. Aus den Fenster-Szenarien sind 107 reine Logikschritte entfallen.
