## Arbeitsbereiche auf Servern
- Jeder Arbeitsbereich liegt jetzt auf genau einem Server, dem deines Macs oder einem Linux-Host, und jeder Client zeigt die Liste dieses Servers: Verbinde die Mac-App oder die iPhone-App mit einem Server, und seine Arbeitsbereiche sind da, ohne dass du sie erneut hinzufügst.
- Die Mac-App und die iPhone-App legen beide Arbeitsbereiche auf einem Server an und entfernen sie. Das Entfernen löscht nie den Ordner; laufen darin noch Terminals oder Agenten, nennt Dango sie und fragt, bevor es sie stoppt.
- Einen Server hinzufügen und einen Arbeitsbereich anlegen sind jetzt getrennte Schritte, sodass ein Server auch leer beginnen kann. Auf dem iPhone wählt ein neuer Arbeitsbereich einen Ordner im Benutzerordner des Servers, kann einen neuen anlegen und fragt nach Face ID oder deinem Code, bevor er ihm vertraut.
- Unter Linux erledigt `ide-server workspace list|add|remove|rename|trust` dasselbe von der Kommandozeile.
- Bestehende Arbeitsbereiche, vertraute Ordner und Fensteranordnungen werden beim ersten Start übernommen.
- In der Seitenleiste zeigt ein entfernter Arbeitsbereich statt des Verbindungsschalters seine Adresse als `ssh://account:folder`, orange, solange er getrennt ist, und rot, wenn die Verbindung fehlschlug; Neu verbinden, Trennen und Verbindung bearbeiten stehen in seinem Kontextmenü.

## iPhone
- PDFs, Bilder, Office-Dokumente und andere Dateien, die das iPhone in der Vorschau zeigt, öffnen sich wieder für Arbeitsbereiche auf einem Server, den das iPhone direkt erreicht; bisher kamen sie nur über iCloud, das ein Linux-Server nicht nutzt.

## Agenten
- Nach jedem Zug von Dangos eigenem Agenten zeigt der AI-Tab „N Dateien geändert · Prüfen“: Behalte oder verwirf jede Änderung, mache ein Verwerfen rückgängig und bearbeite einen Teil per Doppelklick direkt an Ort und Stelle.
- Dangos Agent kann nicht mehr in `.git` schreiben oder gespeicherte Zugangsdaten lesen, auch nicht mit allen Freigaben, und er verweigert Befehle, die deinen Benutzerordner, das Projekt oder die Platte löschen würden.
- Ein Shell-Befehl von Dangos Agent kann für diesen einen Befehl Netzwerkzugriff oder zusätzliche beschreibbare Ordner anfordern; du erlaubst es einmal, für den Thread oder gar nicht.
- Dangos Agent bearbeitet zuverlässiger: mehrere Ersetzungen in einem Schritt, tolerantes Abgleichen der Einrückung und ein klarer Fehler, wenn sich die Datei seit dem Lesen geändert hat. Außerdem findet er Definitionen und Referenzen, benennt Symbole um und wendet Code-Aktionen über die Sprachserver an.
- Geprüft mit Claude Code 2.1.348 und Codex 0.178.0.

## Editor
- Die Leiste neben den Zeilennummern zeigt vorgemerkte und nicht vorgemerkte Änderungen in zwei Tönen, und ihr Popover merkt eine Änderung vor, nimmt sie zurück oder stellt sie wieder her.
- Ein neues Panel „Probleme“ sammelt die Diagnosen der Sprachserver und die in der Terminalausgabe gefundenen Fehler, pro Datei, filterbar nach Schweregrad und Quelle.
- Vorkommen des Symbols unter dem Cursor werden hervorgehoben, Lese- und Schreibzugriffe in zwei Tönen, und über Definitionen erscheinen Code Lenses.
- Das Umbenennen einer Datei im Dateibaum aktualisiert die Imports, die auf sie verweisen, wo der Sprachserver das unterstützt.
- Kopiere einen Link zur aktuellen Zeile oder zu einem Commit für GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps und sourcehut.
- Der Vim-Modus kennt Funktionen, Klassen, Kommentare und Einrückung als Textobjekte.
- Eigene Tasks mit Variablen aus `tasks.json` im Projekt oder für alle Projekte, mit „Task ausführen …“ und „Letzten Task wiederholen“; `.vscode/tasks.json` lässt sich importieren.
- Der Debugger ändert Variablen, während das Programm angehalten ist, und vervollständigt Eingaben in seiner Konsole, wo der Adapter das unterstützt.

## Git
- Push, Pull und Fetch fragen in einem Sheet nach einem Passwort oder einer Passphrase, wenn Git eines braucht, und können ein HTTPS-Passwort im Schlüsselbund behalten.
- Wenn sich weniger als 500 Dateien geändert haben, liest Git nur den Status dieser Dateien, was große Repositorys reaktionsschnell hält.

## Projekte
- In vertrauten Ordnern lädt Dango die Umgebung von `direnv` (`.envrc`) und `mise` (`mise.toml`) für Terminals, Tasks und Sprachserver.
- Ist kein passendes Node installiert, bietet Dango an, eine geprüfte LTS-Version für die Sprachserver von JavaScript und TypeScript und für den Debugger herunterzuladen.

## Zuverlässigkeit
- Dango bemerkt, wenn es hängt oder unerwartet beendet wurde, hält das in seinem Log fest und bietet beim nächsten Start einen Bericht an; alles bleibt auf deinem Mac.
- Das Beenden wartet nicht mehr hinter einer Fehlermeldung zu einem Arbeitsbereich, die erscheint, während Dango beendet wird.
- Wird eine Umbenennung über mehrere Dateien gleich danach widerrufen, werden auch die nicht geöffneten Dateien zurückgesetzt.
- Das Terminal hört nicht mehr auf zu zeichnen, wenn mehrere Fenster im selben Moment nach ihrer Schrift fragen.
- Umbenannte Befehle in deinen eigenen Tastenbelegungen werden automatisch übernommen.
- Nachdem ein Doppelklick im Dateibaum eine Datei geöffnet hat, geht der nächste Klick nicht mehr verloren: Tabs von PDFs, Word-Dokumenten und Archiven schließen wieder beim ersten Klick auf ihr Schließfeld.
