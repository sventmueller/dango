## Software Factory
- „Neuer Auftrag …“ öffnet einen Entwurf als Tab statt eines kleinen Sheets. Du beschreibst das Ziel im selben Eingabefeld wie im AI-Tab, mit Markdown, und kannst Dateien, Bilder und Text hineinziehen oder einfügen; die App legt Kopien davon beim Auftrag ab und prüft Textanhänge vor dem Start auf Geheimnisse.
- Den Ablauf wählst du selbst: Bei „Mit Planung“ schreibt zuerst ein Planer die Spezifikation, „Direkt“ fängt sofort mit dem Bauen an.
- Mit Planung kann der Planer dir Fragen stellen, die du im Tab beantwortest, oder ein großes Ziel in zwei bis acht Teilaufträge aufteilen. Du kannst sie zusammenlegen, streichen oder kommentieren, bevor sie angelegt werden; ein Teilauftrag, der von einem anderen abhängt, wartet, bis dieser übernommen ist, und setzt dann auf dem neuen Stand auf.
- Der Auftrags-Tab zeigt, was gerade passiert: den Zug, die Zeit, die Kosten und die letzten Werkzeugaufrufe. Fragen des Builders erscheinen mit ihrem Text und einem Antwortfeld, Freigabeanfragen mit dem Befehl und „Erlauben“ und „Ablehnen“.
- Den Diff prüfst du direkt im Tab: jeden Abschnitt annehmen oder verwerfen, Dateien als durchgesehen markieren und die Befunde des Prüfers neben ihrem Abschnitt sehen.
- Der Prüfbericht hat zwei Ebenen: zuerst die Kriterien, die bestandenen Prüfschritte und die Kosten, alles Weitere unter „Details“.
- Ein Projekt ohne bestätigte Prüfbefehle beginnt mit einer Einrichtung, die sie erkennt, dich wählen lässt, was mitkopiert wird, und einen Probelauf in einem eigenen Worktree macht; erst ein grüner Probelauf bestätigt die Einrichtung.
- Klarere Namen: „Prüfbericht“, „Prüfschritte“, „Erlaubte Pfade“ und „Helfer“. Die leere Übersicht erklärt die vier Schritte eines Auftrags.

## AI-Tab
- In Claude-Tabs wandert ein Subagent oder Shell-Befehl, der länger als 10 Sekunden läuft, in den Hintergrund, und das Gespräch geht weiter, während er arbeitet.
- Der Verweis auf die Arbeit im Hintergrund erscheint nur noch in Claude-Tabs, den einzigen, in denen er etwas bewirkt.
- Ein Codex-Befehl, den die Sandbox ablehnt, erscheint jetzt als eigene Befehlskarte, auch wenn Codex ihn aus einem Skript heraus ausgeführt hat.
- Mit einem Claude-Abo zeigt ein geleertes Gespräch keine Kosten in Dollar mehr.

## Arbeitsbereiche
- Der Willkommen-Tab eines Arbeitsbereichs ist die Startseite des Projekts: Name, Pfad, Branch, geänderte Dateien und CI-Status, „Loslegen“ mit neuem AI-Thread, Terminal, Schnell öffnen und Auftrag sowie „Weitermachen“ mit den letzten Agent-Sitzungen des Ordners.
- Das Fenster erscheint beim Start nach einer halben Sekunde, auch mit vielen Arbeitsbereichen; die Arbeitsbereiche außerhalb des Bildschirms kommen gleich danach.
- Die Auswahl in der Arbeitsbereichsliste bleibt grau, wenn die Liste den Tastaturfokus hat.

## Editor
- Inlay-Hinweise von rust-analyzer erscheinen, sobald er das Projekt geladen hat, ohne dass du vorher scrollen oder tippen musst.
