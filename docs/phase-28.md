# Phase 28 — Robustheit der iPhone-App

- **Ziel:** Kein Prompt geht unbemerkt verloren oder läuft doppelt, kein Verlauf fällt zurück, jeder Fehler ist für den Nutzer sichtbar und im Gesamtablauf geprüft.
- **Kürzel:** E412–E423 setzen den Plan fort, R155–R157 die Risiken.
- **Herkunft:** Auftrag des Eigentümers vom 2026-12-17 („Alles umsetzen“) nach der Analyse von Codex und Claude (Befunde B1–B12 der Sitzung); baut auf Phase 27 auf.

## Entscheidungen

- **E412 Unklar ist nicht abgelehnt (B1).** Läuft das Warten auf den Agenten ab, quittieren Server und Mac mit `Receipt::unclear` bzw. `Answered::unclear`; ältere iPhones lesen weiter die Ablehnung. Das iPhone zeigt „unklar“ an der Zeile, behält den Prompt im Ausgang und sendet ihn nur unter seiner Kennung erneut; erst nach einer echten Ablehnung oder nach Ablauf entsteht ein neuer Befehl.
- **E413 Ausgang absturzsicher (B2).** Der Ausgang wird über eine Zwischendatei ersetzt, eine unlesbare Datei wird beiseitegelegt statt als leer zu gelten. Bilder eines Prompts liegen bei den App-Daten, nicht im temporären Ordner. Ein Prompt, der abläuft oder dessen Bild fehlt, wird nicht verworfen, sondern als „nicht gesendet“ an der Zeile gezeigt und lässt sich in das Eingabefeld zurückholen. Ein Prompt gilt erst als unterwegs, wenn er im Ausgang steht. Eigene Fotos bleiben: Kommt ein Prompt an, behält das iPhone von jedem seiner Bilder eine verkleinerte Kopie (lange Seite etwa 512 px) unter der Befehlskennung bei den App-Daten, höchstens 100 MB und 30 Tage, die ältesten zuerst; die Nutzerzeile mit dieser Kennung zeigt die Bilder statt des Hinweises „📷 n Bilder“, Zeilen ohne gespeicherte Kopie behalten den Hinweis.
- **E414 Zustellung nach Vordergrund und Netzwechsel (B3).** Ein Zusteller sendet wartende Prompts beim Wechsel in den Vordergrund, bei wiederhergestellter Verbindung (Netzpfad, Server wieder erreichbar) und mit begrenztem Abstand erneut, je Thread in Reihenfolge; Ablehnungen beim Nachsenden erscheinen an der sichtbaren Zeile.
- **E415 Zuordnung nur gegen Bekanntes (B4).** Ein Prompt aus dem Ausgang merkt sich die Nutzerzeilen, die bei seinem Absenden schon da waren; ist das unbekannt, wird er nur über seine Befehlskennung oder eine Quittung als angekommen erkannt, nie über den Text.
- **E416 Einmal-Ausführung über Neustarts (B5).** Der Server hält die Kennungen und Ergebnisse angenommener Befehle für ihre Lebensdauer in einer Datei; ein Befehl, der bei einem Neustart lief, gilt danach als „unklar“ statt erneut ausgeführt zu werden.
- **E417 Keine veralteten Antworten (B6).** Jedes Lesen eines Threads trägt Sitzung und Generation; Antworten älterer Generationen werden verworfen, ein Neubinden setzt die Kopie zurück. Ein Thread folgt einem Nachfolger nur bei eindeutiger Kennung (Thread-ID), ein Platzhalter für einen neuen Thread hängt am erzeugenden Befehl.
- **E418 Alle Bilder oder keiner (B7).** Server und Mac führen einen Prompt erst aus, wenn jedes angekündigte Bild da ist; ein vorübergehender Fehler wird wiederholt, ein dauerhafter lehnt den Prompt mit Grund ab, und der Entwurf bleibt auf dem iPhone.
- **E419 Verlauf fällt nicht zurück (B8).** Direkter Weg und iCloud vergleichen die Revision des Threads; ein älterer Stand ersetzt nie einen neueren. Die Ansicht unterscheidet leer, veraltet, nicht erreichbar und nicht lesbar und behält den letzten geprüften Stand.
- **E420 Gespeichertes Modell auch bei späten Agenten (B9).** Bietet ein Agent Modell oder Denktiefe erst nach dem Start an, setzt der Server die gespeicherte Wahl, sobald sie angeboten wird, und wartet beim Start begrenzt darauf. Das iPhone zeigt eine laufende Umstellung, den Standard und eine Ablehnung unterscheidbar; eine vorläufige Wahl hält höchstens 30 s.
- **E421 Begrenzte Last (B10).** Wiederhergestellte Prompts gehen mit begrenzter Parallelität und je Thread in Reihenfolge; der Ausgang wird von einem Schreiber außerhalb des Hauptthreads geschrieben und ist nach Größe begrenzt. Jede Rückmeldung endet, auch wenn kein Arbeitsthread startet.
- **E422 Fehler mit Ursache (B11).** iCloud-Fehler behalten ihre Art (Drosselung mit Wartezeit, Speicher voll, Konto fehlt oder gewechselt), das iPhone nennt sie. Das iPhone misst die Abweichung seiner Uhr zum Server bzw. zur iCloud und rechnet sie in Sendezeit und Ablauf ein. Ein Kontowechsel stellt wartende Befehle zurück. Ein Diagnoseprotokoll je Befehlskennung (ohne Inhalte) lässt sich in den Einstellungen teilen.
- **E423 Gesamttest (B12).** Ein deterministischer Test treibt die Zustellung des iPhones gegen den echten Server mit nachgebildeter iCloud, steuerbarem Netz, virtueller Uhr und aufzeichnendem Agenten, mit Neustarts von App und Server; er prüft eine Ausführung je Befehl, keinen stillen Verlust, keinen Rückfall des Verlaufs und eine sichtbare Rückmeldung je Eingabe. Dafür wandert die Zustell- und Zuordnungslogik des iPhones in das geteilte `ide-companion`.

## Risiken

- **R155 Ältere Gegenstellen.** Ein älterer Mac oder Server kennt `unclear` nicht und meldet Ablehnung; das iPhone verhält sich dann wie bisher.
- **R156 Uhrenkorrektur.** Eine falsch gemessene Abweichung könnte gültige Befehle als abgelaufen erscheinen lassen; die Korrektur ist begrenzt und nur aus Antworten des Servers bzw. der iCloud abgeleitet.
- **R157 Geteiltes Crate.** Die nach `ide-companion` verlagerte Logik wird auch von Tapa gebaut; sie bleibt produktneutral.

## Stufen

1. **Modell (`ide-companion`):** `Receipt::unclear`, `Answered::unclear`. Erledigt.
2. **Server (`ide-server`):** E412, E416, E418, E419 (Revision im direkten Weg), E420.
3. **Mac (`ide-ui-companion`):** E412, E418.
4. **iPhone, Ausgang (`ide-companion-ios`):** E412, E413, E414, E415, E421.
5. **iPhone, Lesen (`ide-companion-ios`, `ide-companion`):** E417, E419, E422.
6. **Gesamttest:** E423.

## Umsetzung

- **E423 Gesamttest.** Ausgang (`ide_companion::outbox`), Zusteller (`deliver`), Zuordnung der Prompts (`prompts`), Nachfolger (`follow`) und Lesen (`reading`) liegen im geteilten `ide-companion`; das iPhone behält nur Pfade, Schreiber, Zeitgeber und UIKit. Der Test in `crates/ide-server/src/cloud/e2e/` spielt das iPhone mit diesem Code gegen den echten Server samt Brücke, über eine nachgebildete iCloud, ein abschaltbares Netz mit verlorenen Antworten, eine virtuelle Uhr (`Deterministic`) und einen `claude`-Stellvertreter, mit Neustarts von App und Server. Acht Szenarien prüfen am Ende, dass jede Eingabe zugestellt und genau einmal ausgeführt wurde oder an ihrer Zeile zeigt, warum nicht, dass die Sitzungen so viele Prompts angenommen haben wie zugestellt wurden und dass der Verlauf nie zurückfällt.
- **Befund 1, behoben: liegengebliebene Befehle.** Sendete die App einen Befehl nach seiner Quittung erneut, etwa nach einem Neustart, blieb der Datensatz in iCloud liegen, bis der Befehl ablief, und wurde dann als „zu spät“ abgelehnt, was die Quittung „erledigt“ überschrieb. Die Brücke löscht einen solchen Datensatz jetzt, nur bei echten Befehlsdatensätzen, nicht bei den Hinweisen im Anwesenheitsdatensatz.
- **Befund 2, behoben: ein unklarer Prompt hielt seinen Thread auf.** Der Server merkt sich vor jedem Prompt die Nutzerzeilen der Sitzung und nennt an der ersten neuen Zeile mit seinem Text die Befehlskennung (E409, `cloud/prompt_lines.rs`). Kommt ein unklarer Prompt unter seiner Kennung wieder, gleicht der Server ihn mit dem Thread ab: Zeile vorhanden ergibt „erledigt“, laufender Zug oder wartender Prompt lässt ihn unklar, eine ruhende Sitzung ohne seine Zeile oder eine nicht mehr laufende führt ihn jetzt aus; das Ergebnis hält die Einmal-Datei. Das iPhone fragt einen unklaren Prompt höchstens dreimal von selbst nach (`UNCLEAR_TRIES`), danach gehen die Prompts dahinter; seine Zeile bietet „Erneut senden“ unter derselben Kennung und „Trotzdem neu senden“ als neuen Befehl nach einer Warnung, dass er zweimal laufen kann.
- **Nach einem Neustart** kennt der Server die Zeilen vor einem Prompt nicht mehr, aber die Einmal-Datei hält mit dem Befehl, wie viele Nutzerzeilen beim Absenden schon seinen Text hatten. Als angekommen gilt er dann nur, wenn genau eine solche Zeile dazukam; sind es mehr oder ist die Zahl unbekannt, bleibt er unklar, und die Zeile bietet „Trotzdem neu senden“. So gilt nichts als angekommen, was es vielleicht nicht ist.
