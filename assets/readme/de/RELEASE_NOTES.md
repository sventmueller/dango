## Linux-Server
- Ein Linux-Server bietet dem iPhone jetzt alles, was ein Mac bietet, auch während dein Mac aus ist: Git-Stand, Diffs, Commit und Push, Dateien durchsuchen, ansehen, anlegen und speichern, CI-Läufe mit ihren Protokollen, Neustart und Beheben, jeden auf dem Host installierten Agenten statt dreier fester, und die Software Factory.
- Das iPhone meldet dir, wenn ein Agent auf einem Linux-Server fertig ist, ein Auftrag auf dich wartet oder eine Pipeline fehlgeschlagen ist, und fragt dich dort nach den Berechtigungen eines Agenten.
- Git, CI und die Software Factory auf einem Linux-Server nutzen die Zugangsdaten des Hosts selbst (gh, glab oder Umgebungsvariablen); von deinem Mac wird nichts übernommen.
- Die Software Factory auf einem Linux-Server führt ihre Prüfungen und die Befehle der Agenten in einer bubblewrap-Sandbox aus. Ohne funktionierendes bubblewrap bleibt sie aus, und das iPhone sagt, warum.
- Ab Linux 6.12 sperrt die Sandbox außerdem Verbindungen zu abstrakten Sockets und Signale an Prozesse außerhalb und hält Zugangsdateien verborgen, die erst nach dem Start entstehen.

## iPhone
- Arbeitsbereiche eines Linux-Servers erscheinen nicht mehr doppelt, während dein Mac sie geöffnet hat.
