## Editor
- Prettier ändert deinen Text nur noch, wenn es die ganze Datei gelesen und vollständig geantwortet hat; sonst bleibt der Text, wie er war, und Dango sagt dir, warum. Die Formatierung wird im Hintergrund berechnet und als ein Rückgängig-Schritt übernommen, und was du zwischendurch tippst, wird nie überschrieben.
- Das Formatieren einer großen Datei und das Rückgängigmachen einer Umbenennung über mehrere Dateien belegen deutlich weniger Speicher: Eine 6-MB-Datei braucht beim Formatieren in der Spitze etwa ein Drittel weniger.
- Diagnosen, semantische Farben und die Gliederung halten mit dem Tippen am Anfang einer großen Datei Schritt, ohne jede Markierung einzeln zu verschieben.
- Im Projekt ersetzen und dateiübergreifende Änderungen von Sprachservern suchen ihre Dateien abseits des Hauptthreads und prüfen vor dem Anwenden erneut, dass jede Datei unverändert und ihr Ordner noch vertraut ist; du kannst dabei weiter tippen, und ungesicherte Änderungen bleiben erhalten.

## Agenten und Terminals
- Während ein Agent streamt, ein Terminal ausgibt und Diagnosen eintreffen, haben deine Eingaben Vorrang; die Aktualisierungen im Hintergrund warten höchstens ein paar Frames und kommen weiter voran.
- Geschlossene Editoren, AI-Tabs und Terminals geben ihren Speicher sofort frei, und Agenten-Verläufe und der Kopiermodus des Terminals halten keine zweite Kopie ihres Inhalts mehr.

## Docker, Git und Prettier
- Eine abgeschnittene oder zu große Ausgabe gilt als Fehler statt als Teilerfolg, und ein Programm, das seine Ausgabe offen hält, wird nach seiner Frist beendet.

## Einstellungen
- Eine geänderte Einstellung gilt, sobald sie gesichert ist; schlägt das Sichern fehl, bleibt überall der bisherige Wert.

## Dango Server
- Nachrichten zwischen Dango und dem Server sowie Terminalausgaben sind nicht nur nach Anzahl, sondern auch nach Größe begrenzt, sodass eine langsame Verbindung den Speicher nicht füllen kann, und das Beenden einer Sitzung kommt immer durch.
- Für jede Art von Anfrage ist ausdrücklich festgelegt, ob sie über das Netzwerk kommen darf.

## iPhone
- Berechtigungsanfragen von Claude-Sitzungen lassen sich auf dem iPhone mit jeder Option der Karte beantworten, etwa einen Befehl für die ganze Sitzung zu erlauben, auch bevor der Agent seine Sitzung benannt hat.
