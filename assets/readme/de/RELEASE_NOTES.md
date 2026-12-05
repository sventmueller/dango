## Editor
- Die Befehlspalette (⇧⌘P) listet jeden Befehl der Menüleiste mit seinem Kurzbefehl und Menüpfad auf und führt ihn so aus wie das Menü.
- „Auswahl erweitern“ (⌃⇧⌘→) und „Auswahl verkleinern“ (⌃⇧⌘←) erweitern die Auswahl Schritt für Schritt auf den umgebenden Code und verkleinern sie wieder. Faltung, Gliederung, Breadcrumbs und Sticky Scroll funktionieren für Rust, Go, TypeScript, JavaScript, Python und JSON jetzt auch ohne Sprachserver.
- Mit mehreren Cursorn kommt ein Akzent, der mit einer Tottaste getippt oder aus dem Menü einer gehaltenen Taste gewählt wird, an jedem Cursor an, und ein darüber oder darunter hinzugefügter Cursor landet dort, wo die Pfeiltaste hinführen würde, auch neben Emoji und in umbrochenen Zeilen.
- Dateien ab 20 MB und Dateien mit einer Zeile von mehr als 10.000 Zeichen, etwa minifizierte Bundles, öffnen schreibgeschützt ohne Farben, Faltung und Sprachserver, mit einem Hinweis über dem Text.
- Tippen in sehr großen Dateien geht schneller: In einer Datei von 10 MB erscheint jede Taste innerhalb von etwa 11 ms.
- TypeScript und JavaScript zeigen Inlay-Hinweise für Parameternamen und Typen.
- Go-Build-Tags, die als `goBuildTags` in der `.dango/settings.json` des Projekts stehen, erreichen gopls, sodass Dateien mit Build-Bedingungen ihre Fehler und Vervollständigungen bekommen.

## Änderungen von außen
- Ein Git-Checkout oder ein Agent, der viele Dateien auf einmal ändert, hält die App nicht mehr auf.
- Offene Dateien in Ordnern, die die Dateiliste nie aufgeklappt hat, folgen einer Änderung auf der Platte sofort, nicht erst, wenn Dango nach vorn kommt.
- Ein Editor ohne ungesicherte Änderungen behält seinen Cursor, die oberste Zeile auf dem Bildschirm und sein Widerrufen, wenn ein Agent seine Datei neu schreibt.
- Eine Umbenennung über mehrere Dateien lässt sich in allen mit einem ⌘Z widerrufen, auch in Dateien, die kein Editor zeigt, solange sich keine davon seither geändert hat.

## Toolbar
- Die Branch-Schaltfläche hat eine feste Breite, sodass ein Branch-Wechsel die Toolbar nicht mehr ruckeln lässt; lange Branch-Namen werden gekürzt.
