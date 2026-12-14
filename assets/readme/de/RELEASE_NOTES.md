## Editor
- Text, den du tippst, während eine Datei gesichert wird, geht nach einem Absturz nicht mehr verloren: Die Wiederherstellungskopie wird erst entfernt, wenn das Dokument wirklich gesichert ist, und ein älterer Kopierauftrag kann weder eine neuere Kopie löschen noch eine entfernte zurückbringen.
- Sichern kommt immer zu einem Ende: Ist die Platte ausgelastet oder nicht erreichbar, versucht Dango es eine begrenzte Zeit lang erneut, ohne einzufrieren, sagt dir dann, warum, und behält deine ungesicherten Änderungen im Editor, statt zu hängen oder Erfolg zu melden.
- Öffnen und Sichern von Dateien haben Vorrang vor Vorschauen und Pflegearbeiten im Hintergrund, sodass eine langsame Markdown-Vorschau oder ein ausgelasteter Ordner ⌘S nicht mehr aufhält; Einstellungen und Fensteranordnungen werden bei ausgelasteter Platte nicht mehr auf dem Hauptthread geschrieben.
- Gehe zu Definition, Verwendungen suchen und die Symbolliste bereiten ihre Ergebnisse abseits des Hauptthreads vor, schlagen jede Zeile direkt nach, statt die Datei neu zu lesen, und verwerfen Antworten, die eintreffen, nachdem du getippt oder den Tab gewechselt hast.
- Beim Annehmen eines Vorschlags der Vorhersage wird nur der geänderte Teil des Dokuments ersetzt, und die Secrets-Prüfung vor dem Senden an einen externen Anbieter gilt jetzt genau dem Text, der gesendet wird, auch wenn eine Datei mit anderem Inhalt neu geöffnet wird.

## Agenten
- Dateien an eine Nachricht anzuhängen liest sie nicht mehr auf dem Hauptthread; große Dateien und Zeilenausschnitte werden nur so weit gelesen wie nötig, und Anhänge behalten ihre Reihenfolge, wie lange jeder auch braucht.
- API-Schlüssel werden aus dem Schlüsselbund gelesen, wenn sie gebraucht werden, statt die ganze Sitzung über im Speicher zu bleiben, danach aus dem Speicher gelöscht und aus Diagnoseausgaben herausgehalten.
- Dango behält im Blick, wie viel Arbeitsspeicher seine Terminals, Editoren, Agenten-Verläufe und Bilder belegen, und gibt bei Speicherknappheit Daten von Tabs frei, die eine Weile nicht zu sehen waren, ohne Verlauf, Scrollback, Auswahl oder ungesicherten Text anzurühren.

## Sicherheit
- Das Vertrauen in ein Projekt folgt jetzt dem Ordner, auf den ein Link zeigt: Ein Link, der in einen anderen Ordner verschoben wird, wird erneut geprüft, und eine unlesbare Vertrauensdatei blockiert Änderungen, statt überschrieben zu werden.

## Dango Server
- Anfragen an Agenten bekommen immer eine Antwort: Ein fehlgeschlagener Start, ein Absturz in einer Anfrage oder eine verlorene Verbindung beendet die wartenden Anfragen mit einem klaren Grund, ein neuer Worker übernimmt, und kein Befehl läuft doppelt; die Warteschlange ist in der Größe begrenzt und hat immer Platz, um eine Sitzung zu stoppen.

## iPhone
- Ein Thread gilt als arbeitend, solange seine Agenten im Hintergrund laufen, auch nachdem seine eigene Antwort zu Ende ist.
- CI-Läufe und Jobs, die übersprungen, abgebrochen oder ohne Ergebnis beendet wurden, erscheinen als solche in Grau statt als erfolgreich, und ein übersprungener Job sagt, dass er kein Log hat, statt zu behaupten, das Repository existiere nicht.
- Entwürfe der Software Factory lassen sich auf dem iPhone anzeigen, bearbeiten, starten und verwerfen; ein offener Entwurfs-Tab übernimmt die Änderungen vom iPhone, und das iPhone verbindet sich mit einem neu gestarteten Server statt mit dem veralteten.
