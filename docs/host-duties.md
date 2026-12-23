# Pflichten der Host-App

Was eine App, die Dangos gemeinsame Crates nutzt (Dango selbst und Tapa), selbst aufrufen muss, damit die Crates wirken (G13 in [phase-15.md](phase-15.md)). Fehlt ein Aufruf, baut die App trotzdem; das Verhalten fehlt still. Jede Zeile nennt einen Pfad, den der Code der App enthalten muss, und wofür. Tapas `cargo xtask structure` liest die Zeilen der Form ``- `pfad::zum::aufruf` — …`` und schlägt fehl, wenn `../tapa/src` einen Pfad nicht enthält.

## Beenden

- `ide_ui_editor::quit` — beim Beenden die Absturzkopien der Editoren abschließen (E307), bevor die App endet.
- `ide_core::settings::all_written` — beim Beenden warten, bis die Einstellungen und der Zustand der gemeinsamen Crates auf der Platte sind; seit E312 schreibt der Speicher sie nach der Änderung auf der Lane `UPKEEP`.

## Diagnose

- `ide_health::app_log::append` — der Diagnose-Hook (`ide_core::diag::install`) schreibt jede Meldung auch nach `app.log` (E300).
- `ide_claude::record::prune` — beim Start die Aufzeichnungen des Agenten-Verkehrs (`RecordAgentTraffic`) nach 7 Tagen löschen (E300).

## Speicher

- `ide_core::memory::pressure::watch` — dem Speicherdruck des Systems folgen (E315).
- `ide_ui_editor::memory::relieve` — unter Druck lange verborgene Editoren ihre Layout-Daten freigeben lassen (E315).
- `ide_ui_agent::memory::relieve` — ebenso die Karten lange verborgener Agenten-Tabs (E315).
- `ide_ui_browser::relieve` — ebenso die Webansichten lange verborgener Browser-Tabs (E315).
- `ide_core::memory::give_back_soon` — nach dem Schließen und nach einer Entlastung die freien Seiten an macOS zurückgeben.

## Programme

- `ide_process::complete::Run` — der Host von `ide_suggest::Programs` führt Programme damit und mit einer Grenze für die Ausgabe aus, damit eine zu lange Ausgabe nicht als Teilergebnis gilt (E319, E326).

## Eingabe zuerst

- `ide_ui_common::defer::Queue` — die `defer`-Methode der Hosts von `ide-ui-terminal` und `ide-ui-agent` stellt ihre Updates in eine Warteschlange, die der Eingabe des letzten Frames den Vortritt lässt (E331); ohne sie laufen sie sofort.
