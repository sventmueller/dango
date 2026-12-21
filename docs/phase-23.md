# Dango — Phase 23: Lücken aus dem Abgleich mit RSCode

**Auftrag des Eigentümers am 2026-12-15, ganze Phase freigegeben.** Grundlage ist der Abgleich mit RSCode, einem Nachbau von VS Code in Rust, vom selben Tag. Er fand elf Bausteine (B1–B11), die Dango fehlen oder schwächer hat. Codex hat den Plan gegen den Code geprüft (C1–C13); B11, der Leck-Test aus B10 und die Links mit Zeile und Spalte aus B5 gab es schon, sie schrumpfen auf ihre echten Lücken.

- **Kürzel:** E342–E352 setzen den Plan fort.
- **Nachbau ohne Übernahme (Entscheidung des Eigentümers):** Aus RSCode wird kein Code übernommen, übersetzt oder nachgeschrieben. Grundlage jeder Umsetzung ist allein die Beschreibung unten, Dangos eigener Code und öffentliche Dokumentation; wer umsetzt, liest RSCode nicht. Abhängigkeiten über Cargo (`similar`, `encoding_rs`) sind erlaubt, ihre Lizenzen nimmt `xtask/src/licenses.rs` auf.
- **Annahmen:** B6 ohne `tasks.json`, nur über Terminalblöcke (A1). VS Code wird nur gemessen, wenn es installiert ist (A2). Referenzbilder für sechs Szenarien (A3). Git-Konflikte dreispaltig zunächst nur in lokalen Arbeitsbereichen (A4).

## Stufe 1 — Prüfen und Messen

- **E342 Doku-Zitate geprüft (B9).** `make lint` prüft, dass CLAUDE.md, `docs/*.md` (ohne Glossar) und `xtask/*.md` nur auf Dateien und Symbole verweisen, die es gibt. Geprüft werden relative Markdown-Links und Pfade in Backticks, die mit `crates/`, `src/`, `xtask/`, `docs/`, `resources/` oder `tests/` beginnen; bei `pfad::symbol` muss das Symbol in der Datei stehen. Globs, Platzhalter in spitzen Klammern und Pfade unter `target/` zählen nicht. Was heute schon nicht stimmt, steht mit Datei und Zitat in einer Liste; ein neuer Fehler scheitert, ein behobener muss aus der Liste.
- **E343 gestrichen (Eigentümer, 2026-12-15).** Ein laufender Vergleich mit Zed und VS Code bei Leerlauf, Speicher und Beenden bringt keinen Nutzen; `cargo xtask compare` bleibt, wie es vor der Phase war.

## Stufe 2 — Diffs und Konflikte

- **E344 Änderungen innerhalb der Zeile und verschobene Zeilen (B1).** In Git-Diff, Review, Agenten-Karten und dem Diff des Konfliktbalkens hebt Dango in einer geänderten Zeile die geänderten Wörter hervor. Ein Block ab drei nicht leeren Zeilen, der ohne Einrückung gleich an anderer Stelle wieder auftaucht, gilt als verschoben und ist als solcher gekennzeichnet, statt als Löschen und Einfügen. Ein Zeitbudget gilt je Diff; ist es aufgebraucht, bleibt der Rest ohne Hervorhebung. Zeilen über 10 000 Zeichen bleiben ohne Hervorhebung (E235).
- **E345 Git-Konflikte dreispaltig lösen (B3).** Eine Datei mit Git-Konflikt zeigt im Diff-Tab den Knopf „Konflikte lösen“. Im Editor bietet ein Balken je Konfliktstelle „Unsere“, „Ihre“, „Beide“ und „Basis zeigen“; bei einem Löschkonflikt „Datei behalten“ oder „Datei löschen“. Jede Wahl ist ein Undo-Schritt, ein Undo macht die Stelle wieder offen. Fehlt ein Stand (bei beidseitig neu angelegten Dateien die Basis), fehlt die zugehörige Wahl. „Als gelöst markieren“ sichert, prüft, dass keine Konfliktmarken mehr im Text stehen, und merkt die Datei vor. Nur in vertrauten Ordnern (E22); in entfernten Arbeitsbereichen bleibt der heutige Hinweis.

## Stufe 3 — Dateien

- **E346 Andere Kodierungen ausdrücklich wählen (B4).** Eine Datei, die weder UTF-8 noch UTF-16 mit BOM ist, und eine, die als binär gilt, bieten „Mit Kodierung öffnen…“: Windows-1252, ISO-8859-1, ISO-8859-15, MacRoman, Shift-JIS, EUC-JP, GBK, Big5, EUC-KR, KOI8-R, UTF-16 LE und UTF-16 BE ohne BOM. Danach ist die Datei beschreibbar, sofern kein anderer Grund sie schützt, und wird in derselben Kodierung gesichert. Ein Zeichen, das die Kodierung nicht darstellen kann, verhindert das Sichern mit Hinweis, statt ersetzt zu werden. Die Wahl gilt je Datei und bleibt erhalten; „In UTF-8 umwandeln“ ist eine eigene Aktion. Dango rät nie.
- **E347 Lokaler Verlauf (B2).** Nach jedem Sichern und bevor eine Änderung von außen einen sauberen offenen Puffer ersetzt, legt Dango eine Fassung der Datei ab, mit Kodierung, BOM und Zeilenenden. Je Datei bleiben höchstens 50 Fassungen und 30 Tage, insgesamt 200 MB; Dateien über 1 MB und Dateien entfernter Arbeitsbereiche haben keinen Verlauf. „Lokaler Verlauf…“ im Kontextmenü des Editors und im Menü Ablage zeigt die Fassungen mit ihrem Diff zum aktuellen Text; „Wiederherstellen“ ist ein Undo-Schritt. Fassungen werden in der Reihenfolge ihrer Entstehung geschrieben, eine ältere überholt nie eine neuere.

## Stufe 4 — Terminal

- **E348 Links nach Blockordner und Vorschläge nach Fehlern (B5).** ⌘-Klick erkennt zusätzlich Dateiangaben der Form `datei(zeile,spalte)` und `datei … line N`. Relative Pfade gelten im Ordner des Befehls, der sie ausgab, nicht im aktuellen Ordner der Shell. Nach einem gescheiterten Befehl schlägt Dango in vier Fällen den passenden Befehl vor: Push ohne Upstream, Gits Hinweis auf den ähnlichsten Befehl, ein belegter Port (mit dem Prozess, der ihn hält) und ein „did you mean“ von npm oder cargo. Der Vorschlag landet nur in der Eingabe und wird nie ausgeführt; Steuerzeichen und Zeilenumbrüche darin werden abgewiesen.
- **E349 Fehler aus Terminalausgabe im Editor (B6).** Scheitert ein Befehl, liest Dango die letzten 5 000 Zeilen seiner Ausgabe nach Fehlermeldungen von rustc/cargo, tsc, go build/vet, ESLint, gcc/clang, Python-Tracebacks und der Form `datei:zeile:spalte:`. Die Treffer erscheinen als Marken im Editor mit Zeile und Spalte und der Quelle „Terminal“. Ein neuer Lauf desselben Befehls im selben Ordner ersetzt sie, ein erfolgreicher löscht sie, ebenso das Schließen des Terminals.

## Stufe 5 — Editor

- **E350 Testabdeckung (B7).** Das Testpanel bietet „Mit Abdeckung ausführen“ für cargo (mit `cargo-llvm-cov`; fehlt es, ist die Aktion ausgegraut und sagt, was fehlt), Go, pytest (mit `pytest-cov`), Vitest und Jest. Der Editor zeigt im Rand gedeckte und ungedeckte Zeilen, das Testpanel je Datei den Anteil. Ändert sich eine Datei nach dem Lauf, wird ihre Anzeige grau. Die Anzeige lässt sich abschalten. Es gelten Projektvertrauen (E22) und der Weg entfernter Tests.
- **E351 Klammerfarben nach Tiefe (B8).** Klammern wechseln je Verschachtelungstiefe zwischen drei Systemfarben mit mindestens 3:1 Kontrast (E66), 4,5:1 bei „Kontrast erhöhen“. Rot wird eine Klammer nur, wenn feststeht, dass sie keinen Partner hat; ist das nicht entschieden, etwa in sehr großen Dateien (E235), bleibt sie ungefärbt. Ab Werk an, abschaltbar in den Einstellungen.

## Stufe 6 — Referenzbilder

- **E352 Referenzbilder für weitere Szenarien (B11).** Der vorhandene Bildvergleich der Selbsttests bekommt Referenzbilder in hell und dunkel für Einstellungen, Seitenleiste, Git-Panel, Editor, Terminal und AI-Tab. `docs/development.md` sagt, wann Referenzbilder erneuert werden.

## Stand
