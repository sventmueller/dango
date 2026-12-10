## Einstellungen
- Das Einstellungsfenster ist aufgebaut wie das von macOS: die Seiten in einer Seitenleiste mit ihren Symbolen, der Name der Seite als Fenstertitel und jede Seite in Abschnitten aus abgerundeten Boxen, links der Titel einer Zeile, rechts ihr Schalter oder Steuerelement und darunter in Grau ihre Erklärung. Die Seite „Allgemein“ ist gegliedert in Fenster, Schriftgrößen, Editor, Browser und Abgleich.

## Arbeitsbereiche und Git
- Git hat ein eigenes Symbol in der Aktivitätsleiste, zwei Branches, die zusammenfließen, mit der Zahl der Änderungen in seiner Ecke.
- Die Liste der Arbeitsbereiche ist ruhiger: Jede Zeile zeigt den Namen über dem Ordner, den du gewählt hast, und dem, was wartet, ohne Ordnersymbol.

## Agenten
- Freigaben von Codex bleiben bei dir: Codex 0.175 überlässt die Freigaben mancher OpenAI-Sitzungen seinem eigenen Prüfagenten, wenn man ihm nichts anderes sagt; Dango verlangt deshalb jetzt immer, dass sie zu dir kommen.
- Ein Claude-Thread lässt sich mit Claude Code 2.1.341 wieder unter einem anderen Konto fortsetzen; diese Version weigert sich sonst, eine Sitzung fortzusetzen, die ein anderes Konto begonnen hat.
- Das Kontomenü zeigt seine erste Überschrift wieder, und die Konten kommen ohne den Sparkle des Agenten aus; die Überschriften gruppieren sie.

## Behoben
- Beim Wechsel des Arbeitsbereichs konnte das Fenster aufhören zu zeichnen und jede Meldung verweigern, auch die Rückfrage beim Beenden, wenn AppKit beim Neugruppieren der Tabs einen Fehler auslöste. Der Wechsel wird jetzt immer abgeschlossen, und das Fenster kann wieder Tabs bilden.
- Alle Abhängigkeiten sind auf ihre neueste Version aktualisiert.
