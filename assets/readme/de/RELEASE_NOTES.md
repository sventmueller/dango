## Dango Server
- Terminals, Agent-Sitzungen, die Software Factory und die iPhone-Verbindung laufen jetzt in Dango Server, einer Hintergrund-App mit eigenem Symbol in der Menüleiste. Das Schließen von Dango beendet sie nicht mehr: Öffnest du Dango wieder, laufen dieselben Terminals und Threads weiter. Beendet wird der Server über sein Symbol in der Menüleiste, und er fragt vorher nach, solange Agenten, Terminals mit Agenten oder Aufträge laufen.
- Die neue Einstellungsseite „Server“ zeigt, seit wann der Server läuft, seine Version und die verbundenen Macs und iPhones, und bietet Start beim Anmelden, Neustart, Beenden und das Protokoll.
- Andere Geräte verbinden sich direkt über das Netzwerk, etwa über Tailscale oder einen ssh-Tunnel, nachdem du sie einmal mit einem sechsstelligen Code gekoppelt hast; jede Verbindung ist verschlüsselt, und jedes gekoppelte Gerät lässt sich entfernen.
- Terminal-Programme laufen jetzt unter „Dango Server“, deshalb fragt macOS Berechtigungen, die du Dango erteilt hast, noch einmal ab.

## Entfernte Arbeitsbereiche
- Auf einem Host mit installiertem Dango-Server laufen Terminals und Agenten auf dem Host selbst: Sie laufen weiter, wenn die Verbindung abreißt, und sind wieder da, wenn du dich neu verbindest. Dango verbindet sich direkt über das Netzwerk, wenn es geht, und sonst über ssh.
- Ein Linux-Server erscheint über iCloud auf dem iPhone, auch während dein Mac aus ist; der Mac koppelt ihn von selbst, wenn er sich das nächste Mal verbindet.
- Auf einem Linux-Host ohne Server bietet Dango an, ihn mit einem Klick zu installieren: Es bringt den Server für x86_64 und arm64 mit, startet ihn per systemd beim Anmelden und hält ihn auf Dangos Version. „Dango Server …“ im Menü des Arbeitsbereichs installiert oder entfernt ihn.

## iPhone
- Agenten und Terminals bleiben sichtbar und beantwortbar, während Dango auf dem Mac geschlossen ist, und „Neuer AI-Thread“ startet die Sitzung im Server.
- Direkt erreichbare Server richtest du jetzt in den Einstellungen der App ein statt über einen eigenen Knopf in der Liste.

## Mac
- Das Einstellungsfenster wächst und schrumpft mit der Textgröße der Oberfläche, und seine Zeile heißt jetzt „Oberfläche“.
- Updates laden nur, was sich seit einer der letzten drei Versionen geändert hat, und das Disk-Image ist kleiner.
- Das Wechseln von Arbeitsbereichen im Vollbild lässt das Fenster nicht mehr hinter einem Standbild einfrieren.
- Das Konten-Symbol in der Symbolleiste zeigt eine Person statt der Fünf-Stunden-Anzeige.
- Der Log-Ordner bewahrt jeden Diagnosebericht in app.log auf.
