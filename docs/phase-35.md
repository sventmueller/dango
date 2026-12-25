# Phase 35 — Entwurf statt Zähler

- **Ziel:** Die Fehler aus dem Review vom 2026-12-23 sind behoben, ungültige Zustände lassen sich nicht mehr darstellen, und große Bausteine sind nach Verantwortung geteilt. Für den Nutzer ändert sich nur, was unter „Verhalten“ steht.
- **Kürzel:** E516–E523 setzen den Plan fort, R185–R188 die Risiken.
- **Herkunft:** Auftrag des Eigentümers vom 2026-12-23 („alles umsetzen“) nach dem zweiten Review vom selben Tag. Ergänzt E98, E508, E509, E510, E512, E513 und E514.

## Entscheidungen

- **E516 Optionen haben eine Grammatik.** Die Befehlsprüfung kennt je Wrapper und je git-Unterbefehl, welche Optionen einen Wert nehmen, auch gebündelt (`-nu root`, `-enode_modules`). Eine unbekannte Option eines Wrappers macht den Befehl unverstanden, er fragt also nach, außer in einer Claude-Sitzung im Modus „Umgehen“: Dort fragen nur zerstörerische Git-Befehle (Vorgabe des Eigentümers). Umleitungen auf Geräte gelten wie das Schreiben mit `dd`. Eine Freigabeanfrage ohne lesbaren Befehl bietet nie eine dauerhafte Erlaubnis.
- **E517 Zustand und Thread in einem Schritt.** Die Sitzungen aller Agenten ändern ihren Zustand und den Thread unter einer Sperre. ACP und der eigene Agent führen ihren Zug wie Codex und OpenCode als `Turn` (E512); ein Panic oder ein Prozessende schließt immer den Zug und alle offenen Werkzeugkarten. `Reply` und die offenen Fragen liegen einmal in `ide-agent-core`.
- **E518 Speichern verliert kein fremdes Schreiben.** Der Stempel gehört zur geschriebenen Datei, nicht zu dem, was danach unter dem Pfad liegt, und das Ziel wird unmittelbar vor dem Austausch noch einmal geprüft. Fremde Änderungen gleicht ein Arbeitsthread ab, der Hauptthread übernimmt nur das Ergebnis.
- **E519 Aufträge ohne ungültige Zustände.** Die Phase eines Auftrags gehört zu seiner Station. Ein Protokoll einer neueren Version wird nie gekürzt, der Auftrag ist dann nur lesbar. Beschädigte Beidateien werden beiseitegelegt und lösen nichts aus. Fehler stehen als Art und Einzelheit im Protokoll und werden erst bei der Anzeige übersetzt. Jedes Repository hat seine eigene git-Spur.
- **E520 Ein Weg zur Software Factory.** Oberfläche und App sprechen mit einer Schnittstelle, die es einmal für den Server und einmal lokal gibt; ein Fenster-Selbsttest läuft über den Server.
- **E521 `ide-server` ohne Knoten.** Aufrufe sind nach Thema getypt, sodass der Compiler jede nicht behandelte Stelle nennt; das Format auf der Leitung bleibt Byte für Byte gleich. Eine Sitzung ist ein Datensatz mit einem Zustand. Vertrauen, Namen und Sitzungsabfragen liegen neben der iPhone-Brücke, nicht in ihr; die Brücke erreicht den Server über einen schmalen Trait. Aufrufe im selben Prozess gehen nicht durch JSON.
- **E522 Logik ohne Fenster.** Schlüsselübergabe, Sitzungsplan und Navigationsverlauf ziehen aus `src/`, Thread- und Sprachlogik des iPhones aus den iOS-Modulen in Module, die der Mac baut und testet. Ein `#[test]` in einem Modul nur für iOS ist ein Fehler.
- **E523 Verantwortung statt Methodenzahl.** `GitPanel`, `Driver` und `AgentTab` geben zusammengehörige Felder samt Regeln an eigene Typen ab. Die Prüfung der Struktur misst Abhängigkeitskreise zwischen Modulen; die Obergrenzen für Methoden und Felder bleiben als Notbremse.

## Risiken

- **R185 Mehr Rückfragen** bei seltenen Optionen: Bewusst, siehe R181.
- **R186 Gemischte Versionen:** Referenzdateien und `cargo xtask compat` halten das Format fest; alte Auftragsprotokolle bleiben lesbar.
- **R187 Geteilte Crates:** Tapa baut nach jeder Welle (E204).
- **R188 Breite des Umbaus:** Drei Wellen mit getrennten Zuständigkeiten, Tests der berührten Crates nach jeder Welle.

## Verhalten

- **Agenten:** Seltene Optionen und nicht verstandene Befehle fragen nach, Umleitungen auf Laufwerke lehnt der eigene Agent ab wie `dd`. Eine nicht vollständig lesbare Anfrage sagt das und bietet keine dauerhafte Erlaubnis. Ein gescheiterter Agent heißt „Fehlgeschlagen“, ein abgestürzter lässt keinen Tab beschäftigt zurück.
- **Software Factory:** Ein Fehler gilt nicht mehr als leeres Ergebnis, der Auftrag hält mit dem Grund an. Kurze git-Störungen werden wiederholt, Pushes und das Anlegen von Pull Requests nicht, weil sie beim ersten Versuch schon angekommen sein können. Ältere Clients zeigen die Einzelheit eines Fehlers englisch.
- **Git ohne Vertrauen:** Eingebundene git-Konfiguration wird mitgeprüft; ein Pfad mit `%(prefix)/` gilt als nicht auflösbar und wird abgelehnt.
- **Entwürfe:** Läuft die Software Factory im Server, gilt eine eigene Änderung an einem Entwurf sofort; eine Antwort von vorher schließt seinen Tab nicht mehr und ersetzt seinen Text nicht.
- **Editor:** Fremde Änderungen gehen beim Speichern nicht verloren und werden im Hintergrund abgeglichen.
- **Terminal:** Das Warten auf die Grafik liegt außerhalb des Render-Threads, eine blockierte Ansicht hält die anderen nicht auf. Von der Taste bis zum Bild vergehen im Median höchstens 1,0 ms, p99 1,3 ms (Tapa, `latency:200`, drei Läufe; Ziel unter 2 ms).

## Abweichungen

- **E523:** `AgentTab` bleibt bei 82 Methoden, weil er schon aus rund 14 Teilen besteht und die übrigen Methoden nur weiterreichen.
- **E523:** Die größeren Abhängigkeitskreise in `src/`, `ide-ui-agent`, `ide-ui-editor`, `ide-ui-lsp`, `ide-leitstand` und dem `thread_model` des iPhones bestehen weiter. `CYCLIC_MODULES` in `xtask/src/cycles.rs` hält ihre Zahl fest und lässt nur weniger zu; `ide-server` ist frei davon.
- **E518:** Ausschnitte behalten ihre eigene Kopie des Texts, weil das Widerrufen über einen gemeinsamen Text falsche Stellen entfernte.
- **Abhängigkeiten:** Alle sind auf dem Stand vom 2026-12-23 bis auf `ureq` 3.5.2, das `../lowspeak` auf 3.5 festlegt. ACP 5.10 hat den Tokenbericht aus der Antwort auf `session/prompt` entfernt; `ide-acp` liest ihn selbst weiter (docs/acp.md).
