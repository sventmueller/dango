# Phase 34 — Innere Qualität

- **Ziel:** Ein Fehler gilt nie als „nichts gefunden“ oder „erlaubt“, der App-Kern ist ohne Fenster testbar, und große Bausteine haben eine Verantwortung. Für den Nutzer ändert sich nur, was unten als Verhalten genannt ist.
- **Kürzel:** E508–E515 setzen den Plan fort, R181–R184 die Risiken.
- **Herkunft:** Auftrag des Eigentümers vom 2026-12-23 nach dem Review vom selben Tag. Ergänzt E27, E98, E143, E197, E207, E335 und E358.

## Entscheidungen

- **E508 Ein Fehler ist kein leeres Ergebnis.** Was eine Prüfung oder eine Anzeige nicht lesen konnte, ist ein eigener Zustand mit Grund. Prüfungen der Software Factory (Umfang, Review-Eingabe, Referenzen, Secrets-Scan) bestehen dann nicht; nur ein nicht installiertes gitleaks bleibt wie bisher eine vermerkte Abweichung. Ein verlorener Auftragsschritt meldet sich als gescheitert, statt den Auftrag stehen zu lassen. Eine unlesbare `keybindings.json` wird nie überschrieben, Docker-Fehler stehen im Panel, und eine nicht gespeicherte Einstellung sagt es dem Nutzer. `cargo xtask rules` zählt verschluckte Fehler als Ratsche.
- **E509 Shell-Befehle liest ein Parser.** `ide_thread::shell` baut aus einem Befehl einen Syntaxbaum mit Kommentaren, Here-Documents, Zeilenfortsetzungen, Substitutionen und den Optionen der aufgerufenen Shell. Was er nicht versteht, ist ausdrücklich unverstanden: keine gespeicherte Regel deckt es, und es fragt nach. Welche git-Befehle als zerstörerisch gelten, ändert sich nicht (E27).
- **E510 Die Sitzungen auf dem Server ohne Fenster.** Spiegel, Spuren, Lesen und Wiederanmelden liegen in der Crate `crates/ide-server-sessions` ohne AppKit und erreichen die App über den Trait `Host`. In `src/server_agents.rs` bleibt die Anbindung.
- **E511 Ein Protokoll für alle Clients.** Die Typen des Protokolls liegen in einer Crate ohne Betriebssystemabhängigkeit, die Server, Mac und iPhone bauen; der eigene Nachbau im iPhone entfällt. Das Format auf der Leitung bleibt Byte für Byte gleich.
- **E512 Ein Zug ist ein Zustand.** Codex und OpenCode halten den laufenden Zug als Aufzählung statt in einzelnen Feldern; zwei gleichzeitige Prompts starten nie zwei Züge. `ide-session` unterscheidet die Wege ohne Auffangzweige, damit der Compiler bei einem weiteren Agenten jede offene Stelle nennt.
- **E513 Der Hauptthread fragt keine Platte.** Die Ratsche aus E197 zählt auch `exists`, `is_dir`, `is_file`, `metadata`, `canonicalize` und Verwandte. Terminalsuche und das Zusammenführen fremder Änderungen laufen auf einer Spur.
- **E514 Große Typen nach Verantwortung.** `TerminalView`, `WindowController` und `AgentTab` geben zusammengehörige Felder samt ihren Regeln an eigene Typen ab. `ide-core` behält nur, was fast jede Crate braucht; Einstellungen-Abgleich, Pane-Bäume, Suchmaschinen und Absturzdiagnose ziehen aus.
- **E515 Kommentare stehen für sich.** Ein Kommentar nennt seinen Grund in Worten; das Kürzel ist nur Beleg. Ein Kommentar, der ohne Plan unverständlich ist, fällt weg oder bekommt den Grund.

## Risiken

- **R181 Mehr Rückfragen**, weil der Parser Unverstandenes nicht mehr durchwinkt: Bewusst; ein Vergleich gegen eine echte Shell hält die Zahl klein.
- **R182 Aufträge halten öfter an**, wenn git scheitert: Bewusst, der Grund steht im Auftrag und ein neuer Versuch geht weiter.
- **R183 Gemischte Versionen:** Referenzdateien und `cargo xtask compat` halten das Format fest (E511).
- **R184 Geteilte Crates:** Tapa baut nach jeder Stufe (E204).

## Umsetzung

- **Neue Crates:** `ide-server-sessions`, `ide-wire-types`, `ide-base` sowie, mit Tapa geteilt, `ide-health`, `ide-settings-sync`, `ide-git-files` und `ide-browser`; `ide-layout` ist jetzt ebenfalls geteilt. `ide-core` schrumpft von 13.409 auf 8.218 Zeilen.
- **Die Vertrauensfrage läuft auf einer eigenen Spur (E513, E22):** Der Hauptthread wartet auf `crate::trust` höchstens 250 ms, bei einem zuletzt langsamen Ordner 50 ms. Ohne Antwort gilt der Ordner als nicht vertraut; ein spätes Ja startet nach, was darauf wartet. Keine Antwort wird gemerkt, sonst ließe sie einen umgebogenen Link das Vertrauen des alten Ordners erben. Die Ratsche `DISK_ASKS` zählt auch `project::is_trusted`, `too_broad` und `trust`.
- **Vergangene Sitzungen, Layout, Einstellungen und Zustand** liest ein Worker vor: Dango beim Öffnen des Ordners, Tapa mit den gespeicherten Fenstern. Fehlt eine Sitzung dort, wartet der Hauptthread höchstens 250 ms auf sie. Die Dateiliste (`ide-ui-files`, in Tapa) öffnet ihren Ordner auf einer Spur und kommt nach 100 ms Wartezeit über `Host::list_ready` nach. Auf dem Hauptthread bleiben das erste Lesen der Einstellungen vor dem ersten Fenster, kurze Fragen über `ide_ui_common::disk` (höchstens 4 ms) und in Tapa einzelne Blicke auf Pfade wie den Startordner eines Terminals.
- **Klartext in iCloud bleibt** als beschlossener Übergang (E272).
- **Verhalten:** Unverstandene Befehle fragen in jedem Modus nach; Aufträge halten an, wenn git scheitert; Pfade wie `a/../b` spiegelt ein Remote-Workspace nicht; ein Neustart der App mitten in einer Prüfung kostet beim Weitermachen einen weiteren Agentenlauf.
