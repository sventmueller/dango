## Terminal
- Das Ändern der Fenstergröße, während ein Terminal in seinem Verlauf zurückgescrollt ist, bringt Dango nicht mehr zum Absturz.
- Schickt ein Programm mehr als 64 KB an die Zwischenablage, bleibt dort kein abgeschnittener Teil mehr zurück; Dango ignoriert die ganze Anfrage.
- Ein seltener Fall, in dem ein Terminal nach dem Scrollen oder Ändern der Größe kurz einen älteren Bildschirm zeigte, ist behoben.

## AI-Tab
- Die Anmeldung bei Codex oder über Codex bei einem MCP-Server meldet jetzt, ob sie geklappt hat, und ein offener Dialog zeigt den neuen Stand.

## Git
- Dango liest die `.git`-Datei eines Repositorys genau wie Git, höchstens 1 MiB davon und nie über einen Link, sodass ein präpariertes Repository Dango weder Gigabytes noch eine verlinkte Datei lesen lassen kann.
