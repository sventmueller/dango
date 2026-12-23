# Dango — Phase 17: Software Factory für Menschen

**Auftrag des Eigentümers am 2026-12-04, am selben Tag freigegeben; Stufe 1 beginnt sofort, die übrigen auf eigenen Auftrag.** Phase 13 hat die Software Factory sicher, protokolliert und wiederanlauffähig gebaut. Wer sie bedient, merkt davon wenig: Die Eingabe ist ein kleines Sheet, der Ablauf erklärt sich nicht, die Konfiguration ist an drei Orten verteilt, und größere Spezifikationen passen weder in die Eingabe noch in einen einzelnen Auftrag. Diese Phase ändert Eingabe, Sicht, Abnahme und Einrichtung und ergänzt die Zerlegung großer Aufträge. Orchestrator, Sandbox, Protokoll und Gates aus Phase 13 bleiben, wie sie sind.

- **Kürzel:** E219–E228, R96–R100, A29–A31 und O8–O9 setzen den Plan fort. Die Befunde U1–U6 und K1–K6 stammen aus der Durchsicht vom 2026-12-04.
- **Ändert:** E175 (Panel und Tabs), E185 (Sheet „Neuer Auftrag“), die Stufenwahl aus B40 und B46 (Planer und Prüfer je nach bereiten Agenten), die Darstellung des Nachweises aus B41a und E183 (Einstellungen). E164 (keine Übernahme ohne G2) und E166 (nur der Orchestrator setzt Zustände) bleiben unverändert.

## Ausgangslage (2026-12-04)

Grundlage sind die Fensterbilder der Selbsttests `leitstand`, `leitstand-order` und `leitstand-gaps` sowie der Code in `crates/ide-ui-factory` und `crates/ide-factory`.

**Oberfläche:**
- **U1 Zu viele eigene Begriffe:** Station, Gate, Nachweis, Abnahme, Planer, Builder, Prüfer, Späher, Pfadbereich, Risikoklasse und Fingerabdruck erscheinen ohne Erklärung. In der Oberfläche heißt die Funktion „Software Factory“, in Plan, Code und Protokolltexten „Leitstand“.
- **U2 Die leere Übersicht erklärt nichts:** Drei Zeilen Kennzahlen mit Nullen („Wartezeit im Median: keine“, „Worktrees: 0 MB“), sieben Stationen mit je 0 und eine leere Tabelle mit sechs Spalten. Wie ein Auftrag abläuft, zeigt sie nicht. Panel und Tab wiederholen denselben Satz.
- **U3 Der Auftrag-Tab ist ein Protokoll, kein Bericht:** sechs gleichrangige Knöpfe, „Abnehmen“ ist nicht hervorgehoben. Der Nachweis zeigt Commit, Fingerabdruck und Gates in Festbreitenschrift. „Kontingent unbekannt“ und „Verbrauch ohne verlässliche Zahl“ stehen als Warnung da, obwohl sie fast immer zutreffen, und üben so das Wegklicken von Warnungen ein (R70).
- **U4 Was gerade passiert, ist unsichtbar:** Während des Baus zeigt der Tab nur „Bau · läuft“. Welche Datei der Builder bearbeitet, welcher Befehl läuft und wie viele Züge schon verbraucht sind, sieht nur, wer die Sitzung öffnet.
- **U5 Das Sheet ist zu klein und zu technisch:** zwei Textfelder mit fester Höhe, keine Anhänge, kein Ziehen von Dateien, kein Diktat, kein Verweis auf Dateien des Projekts. Unter „Optionen“ stehen eine Risikoklasse, ein Pfadbereich als Glob-Muster und ein Budget in Dollar, die ein Einsteiger nicht sinnvoll füllen kann. Wer eine größere Spezifikation hat, muss sie erst als Datei anlegen und dann abschreiben oder hineinkopieren.
- **U6 Konfiguration an drei Orten mit Vererbung:** Einstellungen ▸ Software Factory, Dialog „Software Factory für <Ordner>“ und `.dango/factory.toml`. Der Dialog braucht einen Satz, um sich selbst zu erklären („Ein leeres Feld übernimmt deine Vorgabe, die grau darin steht; fett ist, was das Projekt selbst setzt“). Rollen lassen sich einstellen, ohne dass man erfährt, wann sie überhaupt laufen.

**Konzept:**
- **K1 Der Ablauf wechselt unsichtbar:** Ob Planer und Prüfer laufen, entscheidet die Stufe, und die hängt davon ab, ob gerade ein Builder und ein Prüfer zweier Hersteller bereit sind. Derselbe Klick führt je nach installierten und angemeldeten Agenten zu zwei Abläufen, einmal mit Pflicht-Kriterien vom Nutzer, einmal mit Kriterien vom Planer.
- **K2 Die Eingabe passt nicht zur Planung:** Das Sheet verlangt fertige Kriterien, eine je Zeile. Der Kern von Stufe 2 ist, dass der Planer aus einer Beschreibung prüfbare Kriterien macht und der Nutzer sie bei G1 freigibt.
- **K3 Rückfragen ohne Frage:** Die Karte einer Anfrage trägt nur die Id der Anfrage, nicht ihren Text (`model/detail.rs`, `WaitReason::Question { request }`). Der Nutzer soll erlauben, ablehnen oder antworten, ohne die Frage zu sehen.
- **K4 Keine Zerlegung:** Ein Auftrag ist ein Worktree, ein Builder und höchstens 20 Züge je Station. Eine größere Spezifikation sprengt das. Parallelität, Pfadbereiche und Merge-Queue aus Stufe 3 sind gebaut, aber nichts erzeugt die Teilaufträge, die sie bräuchten.
- **K5 Die Abnahme ist ausgelagert:** G2 ist die wichtigste Entscheidung des Menschen. Trotzdem öffnet „Diff öffnen“ das Git-Panel, weil der Diff-Tab keinen Abnahme-Modus hat; die Abschnitte wählt man mit Häkchen in einer Liste ab.
- **K6 Keine Einrichtung:** Projekt vertrauen, Prüfbefehl bestätigen, Mitkopieren, Pfad-Abhängigkeiten und Sandbox-Stufe erfährt der Nutzer erst durch Blockaden. Ob der Prüfbefehl auf dem Basis-Branch überhaupt grün ist, prüft niemand vorab; ist er rot, scheitert jeder Auftrag nach dem ersten Bau.

## Entscheidungen

- **E219 Der Auftrag beginnt als Tab** (ändert E185 und E175).
  - „Neuer Auftrag“ (Panel, Menü, ⌘-Kürzel, „Als Auftrag übernehmen“ im CI-Panel) öffnet einen Auftrag-Tab im Zustand **Entwurf** statt des Sheets. Der Tab ist derselbe, der den Auftrag später durch alle Stationen zeigt.
  - **Beschreibung:** Ein großes Eingabefeld füllt den Tab. Es ist der Composer des AI-Tabs (Anhänge, Ziehen, Einfügen von Bildern, Verweise auf Projektdateien, Diktat), als eigenständiger Baustein ohne Agent herausgelöst, ohne die schwebende Karte und ohne Höhengrenze. Markdown wird beim Tippen eingefärbt.
  - **Anhänge:** Dateien aus dem Projekt bleiben Verweise und werden beim Start mit Hash eingefroren. Dateien von außerhalb (Spezifikationen, Bilder, PDFs) werden in den Auftragsordner im Datenordner kopiert. Agenten lesen sie dort, außerhalb des Bereichs, in den sie schreiben dürfen; der Prompt nennt den Pfad, statt den Inhalt einzufügen. Textanhänge laufen vor dem Start durch die Secrets-Prüfung mit den eingefrorenen Regeln (E163); was sie nicht lesen kann, nennt der Entwurf.
  - **Kriterien** stehen in einer eigenen, wachsenden Liste unter der Beschreibung, mit „+“ je Kriterium. Pflicht sind sie nur im Ablauf „Direkt“ (E220).
  - **Optionen** stehen in einer Seitenspalte und sind in Alltagssprache benannt (E226). Risikoklasse steht auf „Automatisch“, erlaubte Pfade sind leer, das Budget ist die Vorgabe; nichts davon muss man anfassen.
  - **Entwürfe** liegen im Datenordner im Ordner des Projekts unter `leitstand/<Projekt>/drafts/` und kommen nach einem Neustart wieder (E64). Sie stehen in Panel und Übersicht unter „Entwürfe“, haben noch kein Protokoll (E167) und keinen Worktree; „Verwerfen“ hinterlässt nichts.
  - **Starten** übergibt den Entwurf an den Orchestrator. Ab da gilt Phase 13 unverändert; Beschreibung und Anhänge sind eingefroren.
- **E220 Der Ablauf ist eine sichtbare Wahl** (ändert die Stufenwahl aus B40 und B46).
  - Je Auftrag: **„Mit Planung“** (Planer schreibt Spezifikation und Kriterien, G1, Builder, Prüfungen, Prüfer, G2) oder **„Direkt“** (Kriterien vom Nutzer, Builder, Prüfungen, Prüfer wenn bereit, G2).
  - Vorgabe ist „Mit Planung“, sobald Planer, Builder und Prüfer besetzbar sind. Sonst steht „Mit Planung“ ausgegraut mit dem Grund da, etwa „Für den Prüfer fehlt ein zweiter Hersteller: Codex ist nicht angemeldet“.
  - Vor dem Start zeigt der Entwurf die Kette, die laufen wird: „Planer Claude Opus → Builder Claude Sonnet → Prüfer Codex“. Ändert sich die Bereitschaft bis zum Start, ändert sich die Kette sichtbar.
  - Die Stufe aus Phase 13 bleibt intern bestehen und wird aus der Wahl abgeleitet, nicht mehr aus der Bereitschaft.
- **E221 Fragen zeigen ihren Text** (behebt K3).
  - Jede Anfrage, die einen Auftrag warten lässt, trägt im Modell den Text der Frage oder den Befehl der Freigabe, die Optionen des Agenten und die Rolle. Die Karte im Auftrag-Tab zeigt sie; geantwortet wird direkt dort.
  - **Klärung vor der Spezifikation:** Im Ablauf „Mit Planung“ darf der Planer vor der Spezifikation Rückfragen stellen. Sie erscheinen im Tab als Fragen mit Antwortfeld, gesammelt bis zu fünf je Runde; die Antworten gehen als Text an den Planer und stehen im Protokoll. Ohne Antwort wartet der Auftrag mit rotem Punkt (E189).
- **E222 Große Aufträge werden zerlegt** (neu, behebt K4).
  - Im Ablauf „Mit Planung“ darf der Planer statt einer Spezifikation eine **Zerlegung** vorschlagen: Teilaufträge mit Titel, Kriterien, erlaubten Pfaden und Abhängigkeiten untereinander, als strukturierte Antwort wie das Urteil des Prüfers (A19, A29).
  - G1 gibt die Zerlegung als Ganzes frei; einzelne Teilaufträge lassen sich dort umbenennen, zusammenlegen, streichen oder kommentieren.
  - Jeder Teilauftrag ist ein gewöhnlicher Auftrag nach Phase 13 mit eigenem Worktree, eigenen Prüfungen und eigenem G2 (E164 unverändert). Er beginnt, wenn seine Vorgänger übernommen sind, auf der dann aktuellen Basis; unabhängige Teilaufträge laufen parallel nach E168 und E174.
  - Der übergeordnete Auftrag hat keinen Worktree. Sein Tab zeigt die Teilaufträge mit Zustand, Abhängigkeiten und Gesamtverbrauch; er ist erledigt, wenn alle erledigt oder gestrichen sind. Ein gescheiterter Teilauftrag hält seine Nachfolger an, nicht die unabhängigen.
  - Grenzen: höchstens 8 Teilaufträge, keine weitere Zerlegung darunter. Das Budget des übergeordneten Auftrags gilt für alle zusammen.
- **E223 Der Auftrag-Tab zeigt, was jetzt geschieht** (behebt U3, U4).
  - **Kopf:** Titel, eine Zeile Zustand in Alltagssprache („Der Builder arbeitet · Zug 3 von 20 · 12 min · 0,84 $“) und genau eine hervorgehobene Hauptaktion je Zustand (Freigeben, Antworten, Abnehmen, Fortsetzen). Die übrigen Befehle stehen in einem Menü „…“.
  - **Jetzt:** die letzten Schritte der laufenden Sitzung als kurze Zeilen, etwa „bearbeitet `src/export.rs`“ oder „führt `cargo test` aus“, lesend aus dem Schnappschuss des Treibers (E165). „Sitzung öffnen“ zeigt alles.
  - **Stationen** als waagrechte Leiste mit Zustand je Station statt der heutigen Liste mit „0 s · vor 0 s“.
- **E224 Abnahme im Auftrag-Tab** (behebt K5, ändert C55 in der Darstellung).
  - G2 zeigt den Diff des Auftrags im Tab, nach Dateien gegliedert, mit Annehmen und Verwerfen je Abschnitt. Der Diff-Baustein des Diff-Tabs bekommt dafür einen Abnahme-Modus; das Git-Panel bleibt außen vor.
  - Neben jedem Abschnitt stehen die Befunde des Prüfers zu diesen Zeilen.
  - Die Regeln aus E164 und C55 gelten unverändert: Verwerfen erzeugt einen neuen Stand, der erneut geprüft wird; bei hoher Risikoklasse geht „Abnehmen“ erst nach dem Durchsehen aller Dateien.
- **E225 Der Prüfbericht in zwei Ebenen** (ändert die Darstellung des Nachweispakets aus B41a, nicht seinen Inhalt).
  - **Oben:** je Kriterium erfüllt, nicht erfüllt oder unklar mit einem Satz des Prüfers; Prüfungen bestanden x von y; geänderte Dateien; Verbrauch.
  - **Abweichungen** sind nur noch, was das Urteil betrifft: Secrets nicht geprüft, geänderte Tests oder Prüfkonfiguration, Prüfung ohne Herstellerwechsel, Eingriffe, Wechsel von Agent oder Modell. Dass ein Weg keine verlässliche Verbrauchszahl liefert oder das Kontingent unbekannt ist, steht beim Verbrauch, ohne Warnzeichen.
  - **Details**, eingeklappt: Commit, Fingerabdruck, Herkunft je Zug, Logs der Prüfungen.
- **E226 Eine Sprache für die Factory** (behebt U1).
  - In Oberfläche, Plan und Mitteilungen heißt die Funktion „Software Factory“. „Leitstand“ bleibt nur in Bezeichnern des Codes und in Phase 13 als historischer Name. So entschieden in O8.
  - Vorschlag für die Begriffe der Oberfläche: Gate → **Prüfschritt** (die Station „Prüfung“ behält ihren Namen; die Befehle heißen weiter Prüfbefehle), Nachweis → **Prüfbericht**, Abnahme bleibt, Pfadbereich → **erlaubte Pfade**, Späher → **Helfer**, Risikoklasse bleibt mit einem Satz Erklärung. Fingerabdruck und Commit stehen nur noch unter „Details“.
  - Jeder Begriff hat beim ersten Auftreten im Tab eine Erklärung als Tooltip und für VoiceOver. Die Begriffe kommen zuerst ins Glossar und dann in alle 34 Sprachen (E15).
- **E227 Einrichtung und eine Konfiguration** (behebt K6, U6, ändert E183).
  - **Einrichtung:** Der erste Auftrag in einem Projekt ohne bestätigten Prüfbefehl beginnt mit einer Einrichtung im Tab: erkannter Prüfbefehl (E110) mit **Probelauf auf dem Basis-Branch** in der Gate-Sandbox, Vorschläge zum Mitkopieren (erkannte `node_modules`, Pfad-Abhängigkeiten `../x`, lokale Konfiguration), Sandbox-Stufe und die bereiten Agenten je Rolle. Bestätigen schreibt `.dango/factory.toml` und bestätigt den Gate-Satz (E190). Ein roter Probelauf hält die Einrichtung an und nennt den Grund.
  - **Projektdialog:** Jeder Wert zeigt den wirksamen Wert. Setzt das Projekt ihn, trägt er die Marke „Projekt“ und „Zurücksetzen“; sonst steht nichts dabei. Die Erklärung über grau und fett entfällt.
  - **Rollen** zeigen, wann sie laufen: Planer „bei Ablauf ‚Mit Planung‘“, Prüfer „wenn ein zweiter Hersteller bereit ist“, Helfer „für Regelvorschläge“. Rollen, die nach den Einstellungen nie laufen, sind eingeklappt.
  - Was nur das Projekt betrifft (Prüfbefehle, Mitkopieren, Risikomuster) steht nur im Projektdialog; die Einstellungen der App wiederholen es nicht.
- **E228 Die Übersicht erklärt den Ablauf** (behebt U2).
  - Ohne Aufträge zeigt der Tab den Ablauf in vier Schritten (Beschreiben → Planen → Bauen und Prüfen → Abnehmen) mit einem Satz je Schritt und „Neuer Auftrag …“ als Hauptaktion; Flottenzeile, Stationsleiste und Tabelle erscheinen erst mit dem ersten Auftrag. Das Panel behält seinen kurzen Leerzustand mit „Ersten Auftrag anlegen …“.
  - Kennzahlen und Verbrauchszeile erscheinen erst, wenn es etwas zu zeigen gibt; die Kennzahlen aus E180 ab 5 Aufträgen, auf denen sie beruhen.
  - Die Tabelle bleibt sortierbar (E175) und zeigt nach „Wartet seit“ zuerst, was auf dich wartet; eine Gruppierung entfällt, weil sie die Sortierung je Spalte aufhöbe. Die Stationsleiste bleibt als Filter.

## Stufen

Jede Stufe endet wie in Phase 13: `make check` grün, die betroffenen Selbsttests mit neuen Szenarien und Fensterbildern hell, dunkel und von rechts nach links, VoiceOver, neue Texte in `en.lproj` und den übrigen 33 Sprachen nach dem Glossar, HIG-Abnahme.

| Stufe | Inhalt | Größe | Warum an dieser Stelle |
|---|---|---|---|
| 1 Klarheit | E221 (Fragetext, ohne Klärungsrunde), E225, E226, E228, Hauptaktion aus E223 | M | Behebt die gröbsten Befunde ohne neuen Ablauf; ändert nichts an Orchestrator und Protokoll |
| 2 Auftrag als Tab | E219, E220 | L | Braucht den herausgelösten Composer; danach ist die Eingabe für große Spezifikationen da |
| 3 Sicht und Abnahme | E223 (Jetzt, Stationsleiste), E224 | L | Setzt den Tab aus Stufe 2 voraus |
| 4 Einrichtung | E227 | M | Unabhängig von 2 und 3; nach ihnen, weil die Einrichtung im Tab beginnt |
| 5 Zerlegung | E221 (Klärungsrunde), E222 | XL | Braucht Planung als sichtbare Wahl (E220), die Abnahme im Tab (E224) und die Parallelität aus Phase 13 Stufe 3 |

**Abnahme je Stufe:**
- **Stufe 1:** Der Selbsttest `leitstand-gaps` zeigt eine Rückfrage des Builders mit Text und Antwortfeld und beantwortet sie aus dem Tab, dann eine Freigabe-Anfrage mit Befehl, „Erlauben“ und „Ablehnen“ und lehnt sie aus dem Tab ab; `leitstand-order` prüft den Prüfbericht (gültig, Prüfschritte gezählt, keine Abweichung für fehlende Verbrauchszahlen, Commit unter „Details“); `leitstand` zeigt die vier Schritte der leeren Übersicht.
- **Stufe 2:** Ein Selbsttest legt einen Entwurf mit einer gezogenen Markdown-Datei und einem Bild an, beendet die App, findet den Entwurf nach dem Neustart wieder und startet ihn; der Prompt der Skript-Sitzung nennt den Pfad des Anhangs. Ein Test belegt, dass ein Anhang mit einem Geheimnis den Start sperrt. Der AI-Tab besteht seine Selbsttests unverändert, und Tapa baut (E204).
- **Stufe 3:** Ein Selbsttest nimmt einen Auftrag im Tab ab und verwirft dabei einen Abschnitt; der neue Stand wird erneut geprüft (C55). Die Zeile „Jetzt“ folgt einer Skript-Sitzung mit mindestens drei Werkzeugaufrufen.
- **Stufe 4:** Ein Selbsttest richtet ein Projekt mit grünem und eines mit rotem Probelauf ein; `factory.toml` entsteht nur im ersten Fall.
- **Stufe 5:** Eine Skript-Sitzung schlägt drei Teilaufträge vor, zwei davon abhängig; nach G1 läuft der unabhängige parallel zum ersten, der abhängige beginnt nach dessen Übernahme auf der neuen Basis. Ein gescheiterter Teilauftrag hält nur seinen Nachfolger an. Die bezahlte Gruppe `factory` bekommt einen echten zerlegten Auftrag mit Claude und Codex.

**Stand der Umsetzung:**
- **Stufe 1 umgesetzt (2026-12-04):** Die Wartebedingung trägt den Text der Rückfrage oder Werkzeug und Befehl der Freigabe (`Asked`, im Protokoll mit `serde(default)`, ältere Protokolle zeigen „Anfrage des Agenten“); der Tab zeigt Rückfragen mit Antwortfeld und Freigaben mit „Erlauben“ und „Ablehnen“; der Prüfbericht steht in zwei Ebenen mit Kriterien, gezählten Prüfschritten, Kosten, nur urteilsrelevanten Abweichungen und dem Rest unter „Details“; die Begriffe aus E226 sind in allen 35 Sprachen umbenannt; die leere Übersicht zeigt die vier Schritte und „Neuer Auftrag …“, Kennzahlen erst ab fünf Aufträgen; die Hauptaktion ist hervorgehoben. `leitstand-gaps` und `probe` laufen grün; `leitstand` und `leitstand-order` mit ihren geänderten Prüfungen laufen erst in `/ci`.
- **Stufe 2 umgesetzt (2026-12-04):** „Neuer Auftrag“ öffnet einen Entwurf-Tab; das Sheet ist entfernt. Die Beschreibung ist der aus dem AI-Tab herausgelöste Composer (`ide_ui_agent::ComposeField`, der AI-Tab läuft selbst darüber) mit Markdown-Färbung, Ziehen und Einfügen; Projektdateien bleiben Verweise, Dateien von außen, Bilder und eingefügte Texte werden in `leitstand/<Projekt>/drafts/<Entwurf>/` kopiert. Beim Start friert die App die Anhänge mit SHA-256 ein, kopiert sie nach `leitstand/<Projekt>/attachments/<Auftrag>/`, prüft Textanhänge mit gitleaks und den eingefrorenen Regeln und gibt den Ordner den Sitzungen als lesbaren Bereich; der Prompt nennt die Pfade. `Flow` (Mit Planung, Direkt) steht im Protokoll mit `serde(default)`, die Stufe folgt der Wahl. Nachgezogen: Ein PDF geht nur mit, wenn jeder Agent der Kette es lesen kann (A31; nur Claude kann es), sonst nennt der Entwurf den Agenten und startet nicht; lässt sich ein Textanhang nicht prüfen, weil gitleaks fehlt oder scheitert, startet der Auftrag nicht; Bilder und PDFs nennt der Entwurf als nicht auf Geheimnisse prüfbar (R98).
- **Stufe 3 umgesetzt (2026-12-04):** Der Kopf zeigt „Der Builder arbeitet · Zug 3 von 20 · 12 min · 0,84 $“, „Jetzt“ die letzten fünf Werkzeugaufrufe der laufenden Sitzung, die Stationen stehen als waagrechte Leiste. G2 zeigt den Diff im Tab über den Abnahme-Modus des Diff-Bausteins (`ide_ui_git::review`, mit Tapa geteilt) mit „Annehmen“ je Abschnitt, „Durchgesehen“ je Datei und den Befunden der letzten Prüferrunde neben ihrem Abschnitt; bei hoher Risikoklasse zählt das Durchsehen aller Dateien als geöffneter Diff. Neue Selbsttests `leitstand-review` und die „Jetzt“-Prüfung in `leitstand-draft`.
- **Stufe 4 umgesetzt (2026-12-04):** Ohne bestätigten Prüfbefehl beginnt der Entwurf mit der Einrichtung: erkannte oder getippte Prüfbefehle, Mitkopieren (`node_modules`, `.env*`), Pfad-Abhängigkeiten, Sandbox-Stufe, Agentenkette, Probelauf in einem eigenen Worktree des Basis-Branches unter der Gate-Sandbox; nur ein grüner Probelauf derselben Wahl erlaubt „Einrichtung bestätigen“, das `.dango/factory.toml` schreibt und den Prüfschritt-Satz bestätigt. Der Projektdialog zeigt den wirksamen Wert, „Projekt“ und „Zurücksetzen“ nur bei Werten des Projekts; die Rollen sagen, wann sie laufen, der Helfer ist ohne Regelvorschläge eingeklappt. Die App-Einstellungen enthielten schon keine Prüfbefehle, kein Mitkopieren und keine Risikomuster. Neuer Selbsttest `leitstand-trial`.
- **Stufe 5 umgesetzt (2026-12-04):** Im Ablauf „Mit Planung“ antwortet der Planer mit der Spezifikation, mit Rückfragen (`{"questions": […]}`, höchstens fünf je Runde, höchstens zwei Runden vor der ersten Spezifikation) oder mit einer Zerlegung (`{"split": […]}`, zwei bis acht Teilaufträge mit Titel, Ziel, Kriterien, erlaubten Pfaden, Abhängigkeiten und Risikoklasse); eine ungültige Zerlegung geht mit dem Grund an den Planer zurück. Der Tab zeigt Rückfragen mit einem Antwortfeld je Frage, die Zerlegung bei G1 mit Titel, Zusammenlegen, Streichen und Kommentar je Teilauftrag; „Teilaufträge anlegen“ legt sie als eigene Aufträge `<Auftrag>-<n>` im Ablauf „Direkt“ an, deren Spezifikation ihr Teil ist. Ein abhängiger Teilauftrag wartet in der Annahme, bis jeder Vorgänger übernommen ist, und beginnt auf dem neuen Stand des Basis-Branches; ein gescheiterter, abgebrochener oder nur als Branch behaltener Vorgänger hält nur seine direkten Nachfolger an, „Weiter“ löst die Abhängigkeit. Teilaufträge teilen das Budget des übergeordneten Auftrags; der übergeordnete Tab listet sie mit Zustand und Abhängigkeit, zeigt den gemeinsamen Verbrauch und öffnet die nächste Abnahme (O9); er ist fertig, sobald jeder Teilauftrag fertig ist, und abgebrochen, wenn keiner übernommen wurde. Nebenbei behoben: Ist das Budget erreicht und der andere Prüfer nur wegen gleichen Herstellers ausgeschlossen, pausiert der Auftrag jetzt wegen des Budgets statt auf einen Prüfer zu warten; ein Entwurf-Tab, den das Layout vor dem Lesen der Entwürfe wiederherstellt, öffnet sich nun, sobald sie gelesen sind; verwirft G2 jeden Abschnitt einer neuen Datei, entfernt die App sie aus dem Worktree, statt den Auftrag scheitern zu lassen; „Jetzt“ nennt einen Werkzeugaufruf ohne eigene Ansicht nach Art und Pfad. Für die Strukturgrenzen (E98, E197) bündelt `Order::family()` Rückfragen und Zerlegung, `Families` die Beziehungen zwischen Aufträgen, und die Plattenarbeit für Entwürfe, Anhänge und die Einrichtung liegt in `ide_factory::order_files`. Selbsttest `leitstand-split`. A29 geprüft mit der bezahlten Gruppe `factory`, die dafür einen Fall „Planer zerlegt“ bekam: Mit der ersten Vorlage las die Factory die Zerlegung von Claude (haiku) in 4 von 5 Läufen, von Codex (gpt-6-luna) in 1 von 4, weil Codex dem Satz „Write the specification“ am Anfang folgte. Die Vorlage des Planers nennt die Wahl jetzt vor dem Format der Spezifikation; damit lieferten Claude 3 von 3 und Codex 3 von 3 Läufen eine lesbare Zerlegung. Weitere Läufe am selben Tag zeigten Codex nur in 5 von 7 Fällen zerlegend: einmal schrieb er die Spezifikation, einmal lehnte er die Planung im leeren Repository ab. Die Wahl sagt jetzt, dass bei einer Zerlegung die ganze Antwort das JSON ist und keine Spezifikation folgt, und der Testauftrag nennt das leere Repository; damit zerlegten Codex 5 von 5 und Claude 3 von 3 Läufen. Die Karten für Rückfragen und Zerlegung folgen dem Formular-Raster der Projekteinstellungen (HIG: Beschriftungen rechtsbündig, Hauptaktion am hinteren Rand); der Selbsttest `leitstand-split-rtl` prüft sie von rechts nach links, beide Szenarien zeigen sie auch dunkel. Der Weg über einen Vorschlag im Text ist damit nicht nötig.

## Nachtrag: Projekte mit Testdatenbank

Auftrag des Eigentümers vom 2026-12-21, nach dem Wunsch eines Nutzers mit Go-Backend, Postgres-Tests und Agenten zweier Hersteller.

- **E491 Netz nur für Prüfbefehle (ändert E173).** `gates.network` gilt für Prüfbefehle und Einrichtungsbefehl, nicht mehr für die Agenten. Bisher schloss jeder Eintrag Codex und den eigenen Agenten aus, weil beide keine Liste von Domains durchsetzen; damit fehlte der Prüfer des anderen Herstellers, und der Auftrag lief ohne Prüfung. Folge: Auch Claude lädt im Auftrag keine Pakete mehr nach; das erledigen Einrichtungs- und Prüfbefehl.
- **E492 Testdienste (ergänzt E187, E190).** `[[gates.service]]` nennt einen Container, den die App vor jedem Prüfbefehl startet und danach entfernt. Den Port auf dieser Maschine wählt Docker, der Prüfbefehl liest ihn aus `variable`; parallele Aufträge stören sich so nicht. `ready` läuft im Container, bis es gelingt.
  - **Nur ein Image, kein Befehl und kein eingehängter Ordner:** Der Dienst läuft neben der Sandbox. Ein frei gestartetes Postgres wäre ein Ausweg daraus, denn ein Superuser der Datenbank startet Programme.
  - **Sandbox:** Die strenge Stufe öffnet genau die Ports der Dienste. Unter Linux hat der Prüfbefehl ohne Netz eine eigene Loopback-Adresse und erreicht sie nicht; dort verlangt die App `gates.network` und sagt es.
  - **Bestätigung:** Die Dienste gehören zum Satz der Prüfbefehle, und die Einrichtung zeigt ihre Images.
  - **Scheitert ein Dienst**, hält der Auftrag mit dem Grund an; kein Zug des Builders und keine Prüfrunde gehen dafür drauf.
  - **Nach einem Absturz** entfernt die App liegengebliebene Container an ihren Labels, sobald sie wieder einen Ordner mit Testdiensten öffnet.
- **E493 Prüfung auf Wunsch des Builders (ergänzt E163, E173).** Der Builder startet während seines Zugs über ein Skript einzelne oder alle Prüfbefehle; die App führt sie in der Gate-Sandbox mit den Testdiensten aus. Anfrage und Ergebnis sind Dateien in zwei Ordnern, von denen er nur den einen beschreibt; das geht mit jedem Agenten und öffnet keine Sandbox. Es zählen nur Namen bestätigter Prüfbefehle. Nach dem Zug laufen alle Prüfschritte wie bisher. Belegt am 2026-12-21 mit echten Aufträgen: `leitstand-live-claude` und `leitstand-live-codex` (Gruppe `factory`) brauchen einen Wert, den nur die Testdatenbank kennt; beide Builder fordern die Prüfung von sich aus an, und der Auftrag kommt mit einem Bau bis zur Abnahme.

```toml
[[gates.service]]
name = "postgres"
image = "postgres:17"
port = 5432
variable = "ERP_DEV_DB_PORT"
env = { POSTGRES_PASSWORD = "test" }
ready = "pg_isready -h 127.0.0.1"
```

- **R174 Netz über den Testdienst:** Der Container hat Netz, auch wenn der Prüfbefehl keins hat. Code des Builders, der in der Datenbank Programme starten darf, käme darüber hinaus.

## Risiken

- **R96 Umbau am AI-Tab:** Den Composer herauszulösen trifft den meistgenutzten Teil der App, und `ide-ui-agent` ist mit Tapa geteilt (E204). Abgefangen durch einen eigenen Schritt am Anfang von Stufe 2 ohne neue Funktion, die Selbsttests des AI-Tabs und den Build von Tapa.
- **R97 Zerlegung vervielfacht Kosten und Abnahmen:** Acht Teilaufträge sind acht Builds, Prüfungen und G2 (R60, R70). Abgefangen durch das gemeinsame Budget des übergeordneten Auftrags, die Obergrenze von 8 und G1 über die ganze Zerlegung.
- **R98 Anhänge verlassen den Mac:** Was der Nutzer anhängt, liest ein Agent und schickt es an seinen Hersteller. Abgefangen durch die Secrets-Prüfung der Textanhänge vor dem Start; Bilder und PDFs kann sie nicht prüfen, der Entwurf sagt das bei jedem solchen Anhang.
- **R99 Anhänge als Einfallstor:** Eine fremde Spezifikation kann Anweisungen an den Agenten enthalten. Anhänge sind Eingaben des Nutzers, gehen aber wie Issue-Texte als Fremdtext gekennzeichnet in den Prompt (E176, R63); die Grenzen aus E173 gelten unverändert.
- **R100 Neue Begriffe in 34 Sprachen:** Umbenennen kostet Übersetzungen und bricht die Gewohnheit früher Nutzer. Abgefangen, indem die Begriffe einmal in Stufe 1 festgelegt werden und danach nicht mehr wechseln.

## Annahmen

- **A29** Planer liefern eine Zerlegung zuverlässig als strukturierte Antwort, so wie Prüfer ihr Urteil (A19). Zu prüfen zu Beginn von Stufe 5 mit Claude und Codex; scheitert es, bleibt die Zerlegung ein Vorschlag im Text, den der Nutzer bei G1 in Teilaufträge übernimmt. Bestätigt am 2026-12-04 für Claude und Codex, nachdem die Vorlage des Planers die Wahl vor das Format der Spezifikation stellt (Stufe 5).
- **A30** Claude, Codex und der eigene Agent können Anhänge aus dem Auftragsordner lesen, ohne dort schreiben zu dürfen: Claude über `--add-dir` mit Schreibregeln nur für den Worktree, Codex ohnehin (A21), der eigene Agent über sein Profil. Zu prüfen zu Beginn von Stufe 2.
- **A31** PDFs lesen nicht alle Wege. Stufe 2 nimmt Text, Markdown und Bilder an; PDFs nur, wenn jede Rolle der Kette sie lesen kann, sonst nennt der Entwurf den Weg, der es nicht kann. Umgesetzt: Nur Claude liest PDFs; Codex und der eigene Agent nicht (`Capabilities::reads_pdf`).

## Offene Entscheidungen des Owners

- **O8 Name:** entschieden (Eigentümer, 2026-12-04): „Software Factory“ in Oberfläche, Plan und Mitteilungen, „Leitstand“ nur noch in Bezeichnern des Codes.
- **O9 Abnahme zerlegter Aufträge** *(entschieden 2026-12-04)*: G2 je Teilauftrag, nacheinander aus dem übergeordneten Tab; E164 bleibt unverändert.
