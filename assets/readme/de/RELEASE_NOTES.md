## Editor
- Shift-Tab nimmt den berührten Zeilen eine Ebene, hält eine Auswahl über ganze Zeilen und ist ein einziger Rückgängig-Schritt, wie Tab; Leerzeilen in einer Auswahl bleiben stehen, sodass Shift-Tab Tab umkehrt.
- Enter rückt nach den Wörtern ein, die einen Block öffnen, und die schließenden springen auf die Tiefe seines Anfangs zurück; in Python geht die Zeile nach `return`, `pass`, `raise`, `break` oder `continue` eine Ebene heraus.
- CSS, SCSS und Less sind vollständig gefärbt: Selektoren, Eigenschaften, Werte, Einheiten und At-Regeln wie `@font-face`. Lua übernimmt seine Farben vom Sprachserver, wo kein Lexer färbt.
- Formatieren mit einem Sprachserver oder dem Prettier des Projekts lässt Cursor und Auswahl an den Zeichen, die es nicht ändert, und behält den Zeilenumbruch am Dateiende; „Dokument formatieren“ und „Umbenennen“ stehen nur bereit, wo ein Server oder Prettier sie kann.
- Eine Datei öffnet mit dem Cursor am Anfang; eine Latin-1-Datei sagt, warum sie schreibgeschützt öffnet; die Leiste einer außerhalb von Dango geänderten oder gelöschten Datei hält ihre Knöpfe am rechten Rand.
- Tippen an mehreren Cursorn nimmt Rückgängig zurück wie Tippen an einem, eine doppelte Leertaste wird im Code nicht mehr zum Punkt, und ⌥⇧F formatiert das Dokument, statt „Ï“ zu tippen.
- Blame am Zeilenende erscheint, sobald der Cursor dort steht, nicht erst nach einer Änderung der Zeile, und im eingeschränkten Modus sind die Syntaxfarben sofort da.
- Die Markdown-Vorschau zeigt nach „Gehe zu Definition“ das ganze Dokument, nicht nur seine Überschrift.

## Sprachserver
- Hover-Texte zeigen Code, Überschriften, Hervorhebungen und HTML-Zeichen als solche, ohne Backticks, Sternchen oder `&lt;`; ein Klick auf das Wort unter einem offenen Hover setzt den Cursor, und ein Hover verschwindet, wenn Rückgängig seinen Text ändert.
- Die Fehlermeldung erscheint, wenn der Zeiger auf dem Problem ruht, nicht erst beim Springen dorthin.
- Die Signaturhilfe öffnet sich, wenn ein Vorschlag den Cursor in einem Aufruf lässt, folgt dem Cursor, wenn ein Inlay-Hinweis davor seine Breite ändert, zeigt ihre Dokumentation formatiert, kommt mit, wenn du schneller tippst, als der Server antwortet, und funktioniert in Java.
- Vorschlagslisten schließen sich, wenn der Cursor woanders hinwandert, und eine Datei mit zwei Servern, etwa CSS mit Emmet, listet die Einträge des zweiten, wenn der erste keine hat. Lua-Vorschläge fügen Klammer und Platzhalter ein, und Lua zeigt Inlay-Hinweise.
- Schnellkorrekturen lassen die Refactorings weg, die der Server abschaltet; die Korrekturen des CSS-Servers werden angewandt; Umbenennen mit gopls und clangd erreicht Dateien, die kein Editor offen hat, auch beim zweiten Mal.
- „Schnell öffnen“ findet Symbole mit `#`, während der Server eines Editors läuft, springt zu `Datei:Zeile`, findet die Dateien, die Git verfolgt, obwohl eine Ignorier-Regel sie abdeckt, und öffnet ein gewähltes Symbol mit markiertem Namen; „Zurück“ nach „Gehe zu Definition“ in eine dafür geöffnete Datei braucht einen Schritt.
- Die Statusleiste bietet für HTML und CSS den fehlenden Hauptserver zur Installation an statt eines zweiten.

## Ausführen, Testen, Debuggen
- Die Ausgabe von go test und nextest steht als Text da, und „Ausgabe des Testlaufs“ öffnet am Anfang; ein Test, den der Nutzer stoppt, zählt nicht mehr als fehlgeschlagen.
- „Tests suchen“ mit nextest listet die Tests; ein Ordner ohne Testwerkzeug oder mit einem, das nicht auflisten kann (Python ohne pytest), sagt warum, statt ein leeres Panel zu zeigen; nach dem bloßen Auflisten steht „Noch keine Tests ausgeführt“ da.
- „Test debuggen“ baut bei Rust das Testprogramm des Pakets, in dem der Test steht, und hält bei einem fehlschlagenden Python-Test einmal an, nicht noch einmal im Ende von pytest.
- Der Debugger hält bei einem Rust-Panic mit aktuellen Toolchains an, zeigt die Ausgabe von Go-Programmen, hält Meldungen des Adapters von der Programmausgabe getrennt und bleibt bei 200 000 Ausgabezeilen bedienbar.
- Zwei gleichnamige Variablen stehen je in ihrer eigenen Zeile; ein fehlender Debug-Adapter nennt die Sprache; eine geänderte `launch.json` steht sofort im Menü, und die gewählte Konfiguration ist in ihrem Menü zu sehen.
- Das Testsymbol am Rand ist nicht mehr abgeschnitten, und ein Klick darauf startet den Test, statt einen Haltepunkt zu setzen.

## Agenten
- Das Agenten-Panel sagt „Noch keine Sitzung“ und bietet einen Start an, solange ein Ordner keine hat.
- Nach dem Zurückspulen heißt eine einzelne Datei „Eine Datei wiederhergestellt“, eine Unterhaltung steht einmal unter „Weitermachen“, ein OpenCode-Fehler erscheint einmal, und ein zurückgespulter Codex- oder OpenCode-Tab kommt nach einem Neustart mit seinem eigenen Agenten wieder.
- Eine fortgesetzte Claude-Sitzung behält die Zeit jedes Eintrags; eine umbenannte Claude-Sitzung und ein archivierter, aber offener AI-Tab kommen nach Neustarts wieder; ein gescheiterter Start von Claude zeigt seinen Fehler einmal.
- Das AI-Eingabefeld übernimmt nach einem Tabwechsel die aktuelle Auswahl des Editors, und ein OpenCode-Fehler bietet keine Anmeldung bei Claude mehr an.
- In einem Claude-Tab öffnet /mcp die MCP-Übersicht und ein bloßes /config die Einstellungen; lange Namen in den Übersichten der Agenten brechen um, statt abgeschnitten zu werden.

## Software Factory
- Die Stationsleiste eines Auftrags ist so breit wie ihre Stationen, zählt „Abnahme“ als erreicht, sobald abgenommen ist, und ihr „vor 9 min“ zählt weiter, auch wenn kein Auftrag läuft.
- Das Formular „Neuer Auftrag“ passt ins Fenster, ohne es zu verbreitern, zeigt grau, was noch fehlt, bis du etwas einträgst, und sein leeres Feld „Prüfbefehl“ behält, was du tippst.
- Die Knöpfe der Rangliste sind nur aktiv, wo sie etwas bewirken, und der Bestätigen-Knopf der Einrichtung erscheint erst als Hauptaktion, wenn er etwas bewirkt.

## Dateien, Tabs und Fenster
- Das Dateien-Panel sagt „Ordner nicht gefunden“, wenn der offene Ordner umbenannt oder gelöscht wird, und listet ihn wieder, sobald er zurück ist; ein Ordner ohne Leserechte sagt das; ein Doppelklick behält eine Datei in ihrem eigenen Tab.
- Klicks auf die Tab-Leiste treffen den Tab unter dem Zeiger, auch nach einem Start mit wiederhergestellten Arbeitsbereichen oder wenn eine Datei in einen Arbeitsbereich im Hintergrund geöffnet wird, und Tabs behalten ihre Symbole; ein Tab im Hintergrund zeigt ungesicherte Änderungen.
- Ein neuer Tab über „+“ öffnet dort, wo das Fenster jetzt steht; „Alle Fenster zusammenführen“ führt jedes Fenster mit seinem Inhalt zusammen; ⌘W schließt die Einstellungen und das Fenster des ACP-Registers.
- Beim Start wiederhergestellte Arbeitsbereiche behalten die Reihenfolge ihrer Tabs und bringen Bild-, PDF- und Zeichnungs-Tabs zurück; die Vertrauensfrage eines Arbeitsbereichs im Hintergrund wartet, bis er nach vorn kommt.
- Ersetzen im Projekt erreicht Dateien, deren wiederhergestellter Tab noch nicht gezeigt wurde, und die Befehlspalette öffnet im aktuellen Tab vor Seitenleiste und Inspektor.

## Terminal und Git
- „⋯ 3 Zeilen ausgeblendet“ eines eingeklappten Blocks klappt per Klick auf, und die Leiste eines Befehlsblocks verdeckt den Befehl nicht mehr.
- Nach einem abgelehnten Branch-Wechsel zeigt das Git-Panel den aktuellen Branch; „Widerrufen“ einer von der KI geschriebenen Commit-Nachricht nimmt auch ihren Hinweis weg.

## Einstellungen
- Preise und Budgets stehen mit dem Dezimalkomma da, wo das Gebietsschema eines schreibt; das offene Einstellungsfenster zeigt Änderungen von einem anderen Mac, aus den Menüs oder der Seitenleiste sofort.
- „Gespeicherte Regeln von Claude“ zeigt die Spalte „Gilt für“ vollständig.

## App
- Wer Dango gleich nach dem Beenden wieder öffnet, startet es, statt ein Fenster zu sehen, das sofort verschwindet; das Beenden meldet nicht mehr das Ende der Verbindung eines entfernten Arbeitsbereichs, und die Frage nach ungesicherten Änderungen nennt eine einzelne Datei beim Namen und sagt „Sichern“.
- Nachdem du einem Ordner vertraut hast, sagt die Statusleiste nicht mehr, dass Vorschläge nur in vertrauten Ordnern laufen.
- Der Verbindungsdialog für entfernte Rechner sagt, dass Git, Tests, Container und Debugger auf dem Server laufen, sobald du es erlaubst, und das Container-Panel hält das Alter eines Containers aktuell.
- Englische Texte schreiben „…“ ohne Leerzeichen davor, wie macOS, und in Sprachen von rechts nach links zeigen die Pfeile des Dateibaums und der Suche in die richtige Richtung.
- JSON wird mit serde_json 1.0.157 gelesen, das zwei veröffentlichte Sicherheitslücken beim Lesen nicht vertrauenswürdiger Eingaben schließt.
