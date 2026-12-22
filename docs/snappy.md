# Dango — Snappy: jede Nutzeraktion im selben Frame (E197)

**Freigegeben am 2026-11-22.** Die Kurzfassung steht als E197 unter E25 in [plan.md](plan.md); die Einzelheiten hier sind ebenso verbindlich. Die Punkte tragen das Präfix `SN-`, damit sie nicht mit B…, A… oder T… aus den Reviews und Phasen zusammenfallen. Die Fundstellen (Datei:Zeile) sind der Stand vom 2026-11-22 und wurden in einer zweiten, unabhängigen Prüfung gegen den Code bestätigt.

## Ausgangslage

E25 legt Budgets fest, die Performance-Review 2026-11 verschärfte sie (Tastendruck 5 ms Median, Zuschläge 2 ms). `make perf` hat 12 Prüfungen, die Selbsttests `snappy-*` begrenzen jeden Main-Thread-Schritt auf 50 ms, `agent-perf` misst das Streaming; es gibt einen Hänger-Detektor ab 50 ms und fünf Signposts. B40–B62 der Review vom 2026-11-17 sind behoben.

Offen sind drei Lücken: Es gibt keine Messhistorie und damit keine Sperre gegen schleichende Rückschritte, und niemand misst, ob eine Eingabe im selben Frame ankommt. Beim Scrollen arbeiten mehrere Beobachter je Frame einzeln, beim Tippen wachsen einzelne Schritte mit der Dateigröße. Einige Main-Thread-Schritte warten noch oder lesen und schreiben synchron.

Ziel: Jede Eingabe wird im selben Frame an den Compositor übergeben, kein Main-Thread-Schritt dauert länger als ein Frame, und Messung und Sperren halten das dauerhaft.

## Budgets

Die Budgets sind unabhängig von der Bildrate formuliert. Ereignis bis Bildschirm ist auf AppKit physikalisch nicht unter rund 4 ms möglich (VSync und Compositor), deshalb gelten als Gate die Main-Thread-Zeit je Aktion (Signpost-Intervall, Release-Build) und verpasste Ticks (die Wirkung einer Eingabe liegt nicht im nächsten CA-Commit). Die echte Zeit bis zum Bild ist eine Stichprobe in Instruments, kein Gate.

| Aktion | Budget (Main-Thread, p50 / p95) |
|---|---|
| Tastendruck im Editor (10k Zeilen, LSP aktiv) | 3 ms / 6 ms, 0 verpasste Ticks |
| Tastendruck im Terminal | Echo im nächsten Frame nach dem PTY-Echo |
| Scrollschritt, Resize-Frame, Splitter-Frame (Editor, Zeitleiste, Baum) | ≤ 6 ms je Frame, 0 verpasste Ticks im Szenario |
| Klick, Tab- oder Panel-Wechsel | Rückmeldung im selben Frame, fertiger Inhalt ≤ 50 ms |
| Datei öffnen ≤ 1 MB / 10 MB | erstes Bild ≤ 30 ms / ≤ 150 ms |
| Quick Open, Suche: erster Treffer | ≤ 30 ms / ≤ 100 ms |
| Agent-Streaming | Update im nächsten Frame nach Eingang, p95 ≤ 8 ms bei 10k Karten |
| Kaltstart bis bedienbares Fenster | ≤ 300 ms; Wiederherstellung von 30 Tabs ≤ 500 ms |
| Jeder Main-Thread-Schritt | ≤ 16 ms im Release-Selbsttest, im Produkt Bericht ab 50 ms |

## Vorarbeit: E98

- **SN-V1** `crates/ide-ui-agent/src/timeline.rs` (1000 Zeilen), `src/editor/view.rs` (899) und `src/editor/mod.rs` (888) werden vor den Phasen geteilt, ohne Verhaltensänderung; sonst sprengt die erste Änderung die Grenze.

## Phase 0: Messen

- **SN-M1 Signposts je Aktion und Folgeschritt** über `ide_process::signpost` (`crates/ide-process/src/signpost.rs`): key, scroll, resize, click, tab, open, stream, term-key, quick-open; dazu je Folgeschritt in `changed_all` (`src/editor/view/sync.rs:119-148`, 14 Schritte), in den Selektions-Hooks (`src/editor/view.rs:135-145`) und beim Öffnen (Lesen, `setString`, `recolor_all`, `ide_ui_lsp::opened`, `src/editor/mod.rs:509-540`). Optimiert wird, was die Messung zeigt.
- **SN-M2 Verpasste Ticks:** ein Zähler auf dem `CADisplayLink`, wie ihn `crates/ide-ui-agent/src/timeline/follow.rs` schon nutzt; Zustand je Fenster beim Fenster-Controller bzw. hinter dem `Host` (E97). Vorab prüfen, ob der Display-Link in der inaktiven Selbsttest-App ([development.md](development.md), Selbsttests) verlässlich tickt; sonst misst er nur im Instruments-Lauf.
- **SN-M3 Schwellen:** Der Detektor (`crates/ide-ui-common/src/util/stall.rs:12`) meldet in Release-Selbsttests ab 16 ms, im Produkt, in Debug- und Coverage-Läufen weiter ab 50 ms. `BUDGET` in `src/selftest/snappy.rs` sinkt phasenweise von 50 auf 16 ms; vorher prüfen, ob `snappy-*` im Coverage-Lauf von `/ci` mitlaufen.
- **SN-M4 Messhistorie:** `make perf` und die perf-Selbsttests schreiben nach `target/perf/` und vergleichen mit dem eingecheckten `xtask/perf/baseline.json`; schriebe der Lauf eine eingecheckte Datei, siegelte `/ci` nichts (Fingerprint vor und nach dem Lauf, `xtask/src/ci.rs`). Die Sperre greift nur nach oben: Median über mehrere Wiederholungen, mehr als Basis + 20 % ist ein Fehler. `cargo xtask perf-accept` übernimmt Werte wie `selftest-accept`. Die Basis gilt für den Referenz-Mac; auf anderen Geräten meldet der Vergleich nur.
- **SN-M5 Blockaden aufdecken:** ein Wächter ohne Zustand meldet `recv`, `sleep` und Dateizugriffe, wenn `pthread_main_np()` wahr ist (in den `lane`-Helfern und `FileContent::read`, nur Debug und Selbsttest); dazu eine fallende Sperre in `xtask/src/rules.rs` für direkte `std::fs::`- und `.recv()`-Aufrufe in `src/` und `crates/ide-ui-*`.
- **SN-M6** `agent-perf` wird Teil von `make perf`.

## Phase 1: Blockaden des Main-Threads

- **SN-B2 Fenster schließen ohne Warteschleife:** `wait_for_writes` (`src/session.rs:128-133`, gerufen aus `src/window/mod.rs:699`) schläft bis 5 s in 2-ms-Schritten. Das Fenster schließt sofort, die Schreibspur läuft zu Ende; beim Beenden antwortet `applicationShouldTerminate` mit `NSTerminateLater` und bestätigt nach dem letzten Schreibvorgang.
- **SN-B3 Zustand im Hintergrund schreiben:** `State::load_user().set`, `note_recent`, Einstellungsschalter und `activity_bar::store_hidden` schreiben mit `fsync` auf dem Main-Thread; künftig auf eine zusammenfassende Schreibspur mit Zustand im `AppContext`. `Store::load` gibt einen gemeinsamen Schnappschuss ohne `stat` und ohne Kopie der JSON-Tabelle (125 Aufrufe); Änderungen von außen meldet der Watcher.
- **SN-B5 Agent-Menü aus dem Zwischenspeicher:** `agent_choices::now()` (`src/window/agent_choices.rs:60-68`) liest bei leerem Cache synchron, auch in der Menüvalidierung; ein leerer Cache zeigt „wird geladen“, der Thread füllt nach.
- **SN-B7 B79 abschließen:** Schlüsselbund je Endpunkt beim „+“-Menü, `open` spielt lange Threads auf dem Main-Thread ab, die Unterhaltung wird je Werkzeugschritt zweimal gespeichert, `TextDiff` ohne Frist.
- **SN-B4 Datei öffnen, nach Befund aus SN-M1:** vermutlich tragen `to_string()` + `setString` (`src/editor/mod.rs:536-540`), `recolor_all` und `ide_ui_lsp::opened` (`:509-511`) den Aufwand, nicht das Lesen. Zuerst die LSP-Meldung nach dem ersten Bild und den Text ohne `String`-Kopie in den Storage; asynchrones Lesen nur, wenn das Lesen dominiert, ohne doppelte Puffer (E24) und mit Rückruf für Aufrufer, die sofort selektieren.
- **SN-B1** `wait_for` (`src/editor/saving.rs:115-121`) wartet nur beim Schließen und bei „Sichern unter“ während eines laufenden Schreibvorgangs, ⌘S ist schon asynchron; nach SN-B2 mit demselben Muster.

## Phase 2: Scrollen, Resize, Zeichnen

Vor dem Tippen, weil es jeden Frame trifft.

- **SN-S0 Ein Viewport-Durchlauf je Frame:** mindestens sechs Beobachter reagieren einzeln auf jeden Scrollschritt (`src/editor/ruler.rs:345`, `sticky.rs:195`, `whitespace.rs:112`, `minimap.rs:216`, `blame_column.rs:87`, `src/editor/mod.rs:875`), `ruler::rows` zählt dabei mit `EnsuresLayout` (`ruler.rs:476`). Künftig erzeugt `textViewportLayoutControllerDidLayout` eine geteilte Aufzählung der sichtbaren Fragmente, aus der alle lesen.
- **SN-S1 Rand** (`ruler.rs:359-378`): nur das dirty rect, Ziffernbreiten je Schrift zwischengespeichert, `removeAllToolTips` nur bei Änderung.
- **SN-S2** `draw_again_soon` (`src/editor/overlay.rs:182`) gleicht aus, dass TextKit 2 Positionen frisch eingescrollter Zeilen erst nach dem Zeichnen kennt; ersetzt durch das Zeichnen aus dem SN-S0-Rückruf, abgesichert mit einem Bildvergleich, nicht ersatzlos gestrichen.
- **SN-S3 Live-Resize des Editors:** während des Ziehens nur der sichtbare Bereich neu umbrochen, Rand und Minimap einmal je Frame; Mechanismus aus `crates/ide-ui-common/src/util/live.rs`.
- **SN-S4 Vorschau** (`crates/ide-ui-preview/src/page.rs`, `text_view`, TextKit 1): `allowsNonContiguousLayout`; TextKit 2 erst, wenn das nicht reicht. E7 gilt dem Editor.
- **SN-S6 Zeitleiste:** Zellen über `makeViewWithIdentifier` wiederverwenden; Höhen sind schon je Breite gecacht.
- **SN-S7 Dateibaum:** `forget_rows` inkrementell statt über den ganzen Baum.

Abnahme: neues Szenario `snappy-scroll` durch Editor (10k Zeilen, LSP-Tokens, Faltungen), Zeitleiste (10k Karten) und Baum (5 000 Einträge); `snappy-resize` misst die verpassten Ticks aus SN-M2.

## Phase 3: Tippen unabhängig von der Dateigröße

Reihenfolge nach dem Anteil, den SN-M1 misst.

- **SN-T1 Markdown-Färbung** (`crates/ide-document/src/syntax/markdown.rs:181-185`) kopiert je Farbschritt das Rope und vergleicht den ganzen Text vor dem inkrementellen Parsen; künftig kommt der Bereich aus dem `Change` von `Document::apply`.
- **SN-T2 Sticky Scroll und Faltung** (`folding.rs:73-89`, `src/editor/sticky.rs`) laufen je Revision über alle Zeilen; Einrückungsfaltung ab der geänderten Zeile pflegen, Sticky Scroll fragt nur den sichtbaren Bereich.
- **SN-T3 LSP-Verschiebung** (`crates/ide-ui-lsp/src/decorate.rs:152-169`) über alle Diagnosen und Tokens je Taste; Versatz je Revision speichern und beim Zeichnen anwenden; `complete::typed` klont die Fähigkeiten nicht mehr.
- **SN-T6 Selektions-Hooks:** `setSelectedRanges` ruft sechs Hooks je Cursorbewegung (`view.rs:135-145`), darunter `navigation::moved` mit `setEnabled` in jedem Fenster (`navigation.rs:320-335`); einmal je Frame, Toolbar nur im vorderen Fenster und nur bei Änderung.
- **SN-T7 Lange Zeilen ohne Umbruch** (`view.rs:825`, Container 1e7 breit): ab einer Schwelle bricht der Editor um.
- **SN-T8 Git-Marken** (`src/editor/changes.rs:117-120`) kopieren nach jeder Pause das ganze Dokument; ein Rope-Schnappschuss ohne Kopie geht auf `WORK`.
- **SN-T9 Vim** `sync_copy` (`src/editor/vim.rs:329`) über den Rope statt `to_string()`.

Abnahme: `KEYSTROKE` (`src/selftest/insets.rs`) von 5 auf 3 ms, langsamstes Zeichen in `make perf` von 16 auf 8 ms; neue `make perf`-Fälle mit 10k Zeilen Markdown, aktivem Sticky Scroll und 5 000 semantischen Tokens.

## Phase 4: Agent-Streaming

- **SN-A1** `Feeds::take` (`crates/ide-session/src/feed.rs:182-189`) klont den ganzen `Thread` je Stapel; künftig `Arc<Thread>`, kopiert nur bei Änderung.
- **SN-A2** `CardText::update_markdown` ist O(Nachricht) je Teil (`markdown == doc.text()` in `crates/ide-ui-agent-kit/src/markdown/stream.rs:59`, `js::wanted`, `ensureLayoutForTextContainer` in `text.rs:214`); nur anhängen, Layout nur für den neuen Abschnitt.
- **SN-A3** `COALESCE = 30ms` (`src/leitstand/sessions.rs:32`) wird an den Bildtakt gebunden: mittlere Wartezeit vom Token bis zum Bild von rund 15 auf rund 4 ms.
- **SN-A4** `catch_up` nach einer Breitenänderung lädt nur die sichtbaren Zeilen neu.

## Phase 5: Terminal, nach Befund

- **SN-K2** Bildtakt über den Display-Link statt fester 8-ms-Timer (`crates/ide-ui-terminal/src/model.rs`, `FRAME`), gezeichnet aus dessen Rückruf; ein Echo im Leerlauf zeichnet schon sofort (`model.rs:134-136`). `waitUntilScheduled` beim Resize bleibt (vorgeschrieben zu `presentsWithTransaction`), die Drawable-Einstellungen bleiben auf den Standardwerten. *Geändert durch E199:* Seit E199 zeichnet Tapas `term-render`, auf einem eigenen Render-Thread mit einem `CADisplayLink` je Ansicht.
- **SN-K3** Zuerst die Sperrzeiten von Lese-Thread und `snapshot` im Selbsttest `terminal` messen; dessen 250 ms sind eine Schranke, kein Messwert. Optimiert wird nur bei Befund, danach sinkt die Schranke auf Messwert plus Reserve.

## Phase 6: Start und Seitenleiste

- **SN-G2 Start:** `updates::start` (lädt Sparkle vor `app.run`, `src/updates.rs:21-39`) läuft nach dem ersten Fenster; `preview::start` (`src/main.rs:96`) nur bei Befund aus SN-M1. Die PARTS aus `folder_attached` starten nach dem ersten Bild schrittweise, Git zuerst, Debug zuletzt.
- **SN-G3** neues Szenario `snappy-launch` (Kaltstart bis zum ersten Bild und zum ersten möglichen Tastendruck); `snappy-restore` bekommt die Budgets oben.
- **SN-G1, SN-B6, SN-S5 nur bei Befund:** `reload_outline` mit `reloadData` im Git-Panel (`load` läuft schon im Hintergrund; entlastet würde die Spur für Blame und Diff), `Tree::new` in `Project::open`, `fold::relayout` beim Falten.

## Phase 7: Build

- **SN-L1** einmaliger Vergleich thin LTO (`release`) gegen fat LTO (`dist`) über die Messhistorie; Umstellung der Messläufe nur bei mehr als 5 % Gewinn, weil `release` bewusst gewählt ist (`Cargo.toml`, `[profile.release]`).
- Entfallen: mimalloc (kein Befund) und PGO (das Universal Binary aus E16 bräuchte ein Profil je Architektur).

## Phase 8: Wahrgenommene Geschwindigkeit

- **SN-W1** Tab, Panel und Fenster erscheinen im selben Frame mit Gerüst und Titel, der Inhalt folgt.
- **SN-W2** Vorwärmen: Überfahren in Quick Open und Dateibaum liest die Datei auf `DISK` vor.
- **SN-W3** Animationen höchstens 150 ms, jede neue Eingabe beendet sie.

## Reihenfolge und Arbeitsteilung

SN-V1 → Phase 0 (SN-M1, M4, M5, M6; M2 nach der Prüfung des Display-Links) → 1 → 2 → 3 → 4 → 5 und 6 → 7 → 8.

Subagenten setzen Phasen in getrennten Crates und Worktrees um; sie messen nicht und ändern weder `xtask/perf/baseline.json` noch die Konstanten in `xtask/src/rules.rs`, das macht die Hauptsitzung beim Zusammenführen.

## Verifikation

Es gelten die Teststufen aus CLAUDE.md: beim Arbeiten höchstens `cargo test -p` der berührten Crates, am Ende jeder Änderung `make check` einmal, bei UI-Änderungen dazu `cargo xtask selftest probe` und genau ein Szenario des Bereichs. Budgets sinken und die Basis wird übernommen nur nach einem gesammelten `/ci`-Lauf je Phase, den der Eigentümer anstößt; `cargo xtask perf-accept` und die neuen Konstanten kommen in denselben Commit. Gesamtabnahme: `/ci` grün auf dem ruhigen Referenz-Mac mit den Budgets oben, dazu eine Stichprobe in Instruments über die neuen Signposts.

## Abgelehnt nach Prüfung gegen den Code

- Neuer Lauf der Lexer-Grenze: `relex` kehrt bei gleichem Startzustand schon zurück (`crates/ide-document/src/syntax/mod.rs:273-277`), `advance` läuft in Schritten mit Frist.
- Block-Hash für die Dirty-Prüfung: `differs` vergleicht nur den Bereich zwischen gleichem Anfang und Ende (`crates/ide-document/src/document.rs:842-852`).
- `maximumDrawableCount` und `allowsNextDrawableTimeout` setzen: das sind die Standardwerte von `CAMetalLayer`.
- Messhistorie im Repo schreiben: bräche das Seal von `/ci` (SN-M4).

## Stand der Umsetzung (2026-11-22)

Alle Punkte SN-… sind umgesetzt; `make check`, `selftest probe`, `editor-scroll`, alle `snappy-*`-Szenarien und `agent-perf` sind grün (Bildschirm teils gesperrt, die Prüfung mit Fensterbildern kommt mit `/ci`). Die Lookup-Sperre APP_LOOKUPS sank von 403 auf 397, `RECV_CALLS` von 2 auf 1, `FS_CALLS` von 91 auf 90. splat bekam nach Freigabe des Eigentümers die ergänzende Funktion `incremental::reparse_edit_and_color` (nicht committet in `../splat`).

Gemessen im Release-Selbsttest (M3, MacBook des Eigentümers):

| Aktion | p50 | p95 | Budget |
|---|---|---|---|
| Editor, 10 000 Zeilen mit Faltungen, flüssig scrollen | 2,7 ms | 3,2 ms | 6 ms |
| Zeitleiste, 10 000 Karten, flüssig scrollen | 2,4 ms | 5,6 ms | 6 ms |
| Dateibaum, 5 000 Einträge, flüssig scrollen | 1,6 ms | 2,8 ms | 6 ms |
| Zeitleiste, seitenweise | 6,6 ms | 26,4 ms | 50 ms |
| Kaltstart bis erstes Bild / erste Taste | 294–311 ms / 301–321 ms | | 300 ms (nur gemeldet) |

Abweichungen und Befunde:
- **Messung:** `snappy-scroll` sprang je Schritt eine Seite; es misst nun flüssiges Scrollen (ein Zwölftel Bildschirm je Frame, Budget 6 ms) und seitenweises Scrollen (Budget 50 ms für fertigen Inhalt) getrennt.
- **SN-S6 erweitert:** die Zeitleiste baut nach jedem Frame die nächste Karte ober- oder unterhalb vor (nicht beim Folgen des Streamings, nicht Karten über zwei Bildschirmhöhen); das senkte p95 beim Scrollen von 7,1 auf 5,6 ms und seitenweise p50 von 26,5 auf 6,6 ms.
- **AppKit-gebunden, Grenze bleibt 50 ms:** Tabwechsel (p95 26–36 ms, der Großteil in `NSWindowTabGroup setSelectedWindow`, weil jeder Tab ein natives Fenster ist), Ziehen der Splitter (p95 16 ms, längster Schritt 24 ms) und Tippen oben in 10 000 Zeilen Markdown (ein Tastendruck 55 ms, davon der Großteil in TextKit 2, das jeden zwischengespeicherten Absatz nach der Änderung verschiebt). Unter 16 ms kommen sie nur mit einer anderen Architektur (eigene Tableiste statt nativer Fenster-Tabs; weniger zwischengespeicherte Absätze in TextKit 2); die Messhistorie hält ihre Werte. Nachprüfung im Code: Von den eigenen Schritten eines Tastendrucks (`changed_all` in `crates/ide-ui-editor/src/view/sync.rs`, Markdown-Neuparsen, Faltung, Sticky Scroll, Rand) wächst keiner merklich mit dem Text hinter der Änderung; einzig das Verschieben der LSP-Tokens und -Marken (`crates/ide-ui-lsp/src/decorate.rs`, `shift`) läuft über alle folgenden Einträge, eine Addition je Eintrag im Mikrosekundenbereich. Der Befund TextKit 2 bleibt. Beim Tabwechsel setzt `list_front_tabs` `excludedFromWindowsMenu` nur noch bei Änderung; beim Ziehen setzt `keep_sidebar_below_toolbar` die Einschränkung nur bei neuem Wert, und `follow_frames` ruft je Lauf der Run Loop einmal statt je beobachteter Ansicht. Neu gemessen ist das noch nicht.
- **SN-S4 fehlte:** anders als oben vermerkt war die Vorschau noch ohne `allowsNonContiguousLayout`; nachgezogen in `crates/ide-ui-preview/src/page.rs`.
- **Kaltstart:** liegt um 300 ms; der Profiler bremst den Start selbst aus, deshalb ohne Ursachenbefund; nur gemeldet, die Messhistorie hält den Wert.
- **Messbasis:** `xtask/perf/baseline.json` hält 33 Werte von `make perf` (Mac15,13); die `snappy-*`-Werte entstehen nur in einem Release-Selbsttest ohne Coverage, also nicht in `/ci`.
- **SN-K3:** die Schranke des Terminals sank von 250 auf 50 ms (gemessen 12 ms); die Sperrzeiten des Terminals lassen sich nur bei entsperrtem Bildschirm messen.
- **SN-L1:** `dist` (fat LTO, eine Codegen-Einheit) war in je drei Läufen der Tipp-, Lese- und Vim-Messungen nicht schneller als `release` (Abweichungen ±2 %, teils zugunsten von `release`); die Messläufe bleiben bei `release`.
- Self-Test-Bundles tragen `get-task-allow`, damit sich ein Profiler anhängen kann.
