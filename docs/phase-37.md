# Phase 37 — Themes, Erweiterungen und fertige Sprachen

- **Stand:** Freigegeben, ganze Phase einschließlich weiterer Sprachen (Eigentümer, 2026-12-24: „alles umsetzen“, nach den Bildern von 0a). Das Bedienkonzept ist mit dem Eigentümer abgestimmt (siehe „Entschieden“). Codex (K1–K24) und Fable (F1–F27) haben den ersten Entwurf geprüft; was daraus wurde, steht unter „Review“.
- **Ziel:** Dango und Tapa lassen sich mit Themes, Dateisymbolen und einstellbarer Transparenz gestalten. Dango lädt Snippets und weitere Sprachen als Zed-Erweiterungen, und die 18 eingebauten Sprachen funktionieren samt Prüfwerkzeug und Formatierer ohne Einrichtung.
- **Kürzel:** E532–E556 setzen den Plan fort, R193–R208 die Risiken. Eingetragen in [plan.md](plan.md) am 2026-12-24.
- **Ändert:** E3 und E66 (Systemmaterial und Systemfarben gelten, solange „Nativ“ gewählt ist), E7 und E233 (Farben auch aus Tree-sitter), E10, E132 und E375 (Installieren ohne Rückfrage, nur für die eingebauten Sprachen; js-debug und andere Nutzer von Node fragen weiter), E70 (Ordner können Symbole haben), E140 (ein Zweitserver darf formatieren), E531 (das Erscheinungsbild zieht von „Allgemein“ nach „Darstellung“). Hebt den Ausschluss eines Plugin-Systems aus Phase 18, die Annahme A3 aus Phase 24 und für einzelne Dateien die Herkunftsregel C1 aus Phase 24 auf.
- **Ergänzt:** E5, E26, E113, E133, E204, E213, E216, E268, E299.

## Entschieden (Eigentümer, 2026-12-24)

| Frage | Entscheidung |
|---|---|
| Installationsort | Zentrale Seite „Erweiterungen“, dazu Abkürzungen „Weitere laden …“ bei Themes, Symbolen und Sprachen |
| Hell und Dunkel | Ein festes Theme; ein Schalter „Mit macOS wechseln“ macht daraus ein Paar |
| Transparenz | Zwei stufenlose Regler (1-%-Schritte), einer für Seitenleisten und Leisten, einer für Code, Chat und Terminal; gelten für Nativ und Theme, in allen Fenstern (Eigentümer, 2026-12-24, vorher ein Regler mit Schalter) |
| Fremdcode | Der Code von Sprach-Erweiterungen läuft abgeschottet, nach Zustimmung und nur in vertrauten Ordnern |
| 18 Sprachen | Einrichtung beim ersten Öffnen, ohne Rückfrage, abschaltbar (Ausnahme PHP: E556) |
| Dango und Tapa | Installiertes geteilt, Auswahl je App |
| Bezugsquelle | Zeds Server ab dem ersten Release, ohne vorherige Anfrage |
| Laufzeiten | JDK für Java wird geladen; bei .NET, Ruby und Go ein Hinweis mit Befehl |

## Bedienung

### Seite „Darstellung“ (Dango neu, in Tapa die vorhandene Seite)

```
Aussehen:      (•) Nativ   ( ) Theme
  Nativ:       [Automatisch | Hell | Dunkel]
  Theme:       [Catppuccin Mocha ▾]         Weitere laden …
               [ ] Mit macOS wechseln       → zwei Auswahlen: Hell, Dunkel
Dateisymbole:  [Standard ▾]                 Weitere laden …
Transparenz:   Seitenleisten und Leisten  ○────●──────  25 %   höchstens 45 % bei diesem Theme
               Code, Chat und Terminal    ●───────────   0 %
Lesbarkeit:    [✓] Schwache Farben des Themes anheben
[Vorschau: Seitenleiste, Code, Terminal]
```

- Jede Änderung wirkt sofort in allen Fenstern, ohne Neustart. In der Theme-Auswahl zeigt schon der hervorgehobene Eintrag das Theme in der Vorschau, mit Maus wie mit Tastatur.
- Voreinstellung bleibt „Nativ“ und 0 % Transparenz: Wer nichts ändert, sieht Dango wie bisher.
- „Transparenz reduzieren“, „Kontrast erhöhen“ und Vollbild haben Vorrang; die Seite sagt dann, warum ein Regler nicht oder nur begrenzt wirkt.
- Installierte Themes stehen sofort zur Wahl, auch solange „Nativ“ gilt; wer eines wählt, schaltet damit auf „Theme“ um.
- Ist noch kein Theme installiert, steht statt der leeren Auswahl der Knopf „Themes laden …“.
- Tapa behält seine Farben je Profil; die Seite zeigt sie als „Terminalfarben im Profil haben Vorrang“ (E550).

### Seite „Erweiterungen“ (neu in beiden Apps)

```
[Entdecken | Installiert]                    [Suchen …]
[Alle | Themes | Dateisymbole | Snippets | Sprachen]
Catppuccin      Theme · 1,27 Mio. Downloads    [Installieren]
Kotlin          Sprache · führt Code aus       [Installieren]
Aus Ordner oder Git-Adresse installieren …
```

- Nach dem Installieren wird der Knopf bei Themes und Symbolen zu „Verwenden“ und öffnet „Darstellung“ mit den Varianten des Pakets, denn Catppuccin etwa bringt mehrere mit. Bei Snippets und Sprachen steht „Installiert“. Gemischte Pakete zeigen ihre Bestandteile einzeln.
- Ein Satz unter der Suche nennt die Quelle: „Die Liste kommt von Zeds Server (zed.dev).“ Jeder Eintrag nennt Autor und Lizenz, sonst „Lizenz unbekannt“, mit Link zum Projekt.
- „Installiert“ zeigt Version, Quelle, verfügbare Updates, erteilte Rechte mit „Widerrufen“ und je Zeile einen Schalter. Unter der Liste steht wie bei den anderen Listen der Einstellungen eine Leiste: „+“ installiert aus Ordner oder Git-Adresse, „−“ entfernt die gewählte Erweiterung. Was nur die andere App installiert hat, steht hier nicht; „Entdecken“ bietet es mit „Einschalten“ ohne neues Laden an. Updates geschehen nur auf Klick. Beim Entfernen nennt die Rückfrage, ob die andere App die Erweiterung gerade verwendet.
- Tapa zeigt Themes und Dateisymbole; Snippets und Sprachen erscheinen dort nicht, weil Tapa keine Sprachserver hat.
- Pakete mit mehreren Inhalten erscheinen in jeder passenden Rubrik. Inhalte, die Dango nicht nutzt (MCP-Server, Agenten, Slash-Befehle, Debugger), nennt die Detailansicht als „wird nicht verwendet“.

### Seite „Sprachen“ (ersetzt „Sprachserver“)

```
[✓] Fehlende Werkzeuge beim Öffnen automatisch laden
TypeScript   ✓ bereit
  Prüfen:       [Automatisch | ESLint | Oxlint | Aus]
  Formatieren:  [Automatisch | Prettier | Oxfmt | Sprachserver]
Python       ↓ wird eingerichtet … 60 %
Ruby         Ruby fehlt                        [Befehl kopieren]
Kotlin       Erweiterung                       [Entfernen]
                                               Weitere laden …
Eigene Sprachserver  (wie bisher)
```

- „Bereit“ steht erst da, wenn Server, Prüfer und Formatierer bereit sind; aufgeklappt zeigt die Zeile jeden einzeln, dazu Größe und „Entfernen“ für Geladenes. „Für dieses Projekt“ schaltet auf eine eigene Auswahl des offenen Projekts um, „Zurücksetzen“ nimmt sie zurück.
- Beim allerersten Laden nennt die Statusleiste einmal, was geschieht, mit Link zum Schalter; das ist ein Hinweis, keine Rückfrage. Nach einem Fehler versucht Dango es erst auf Klick erneut.
- Die Statusleiste im Editor zeigt denselben Stand. Ein Fehler nennt seine Ursache und bietet „Erneut versuchen“.
- Snippets brauchen keine eigene Seite: Nach dem Installieren stehen sie in der Vervollständigung. Eigene Snippets öffnet der Menübefehl „Snippets bearbeiten …“ als Datei je Sprache.

## Entscheidungen

### Fundament

- **E532 Crate `ide-extensions`.** Liest `extension.toml`, Themes, Dateisymbole, Snippets und Sprachordner, kennt die Galerie und verwaltet Installiertes. Ohne Fenster, mit Tests gegen aufgezeichnete Antworten, gemeinsam mit Tapa (E204). Die Oberfläche der Seite „Erweiterungen“ liegt in einer ebenfalls gemeinsamen Crate `ide-ui-extensions`. Der Teil für Snippets und Sprachen ist abtrennbar und wird in Tapa nicht mitgebaut: Tapa braucht keine Sprachen, bietet solche Pakete nicht an und zeigt von gemischten Paketen nur Themes und Dateisymbole.
- **E533 Galerie von Zeds Server.** Suche und Liste kommen von `api.zed.dev/extensions`, Pakete von dessen Download-Adresse, die auf einen Speicherdienst weiterleitet. Die Liste endet bei 1.000 Einträgen, deshalb fragt die Suche den Server und filtert nicht nur lokal. Gefragt wird erst, wenn der Nutzer „Entdecken“ öffnet oder nach Updates sucht; übertragen werden nur Suchwort, Rubrik und Kennung. Antworten bleiben je Suche und Rubrik mit Zeitstempel zwischengespeichert; ohne Netz zeigt die Seite sie als „Stand vom …“. „Installiert“ braucht den Server nie.
- **E534 Installieren ist unabhängig von der Galerie.** Dieselbe Prüfung nimmt auch einen Ordner, ein Archiv oder eine Git-Adresse an; bei Git wird die genaue Revision gemerkt. Für Themes, Symbole und Snippets ist das ein vollwertiger Ersatz. Sprachen brauchen fertig gebaute WASM-Dateien, die in den Projekten der Autoren fast nie liegen; die Seite nennt das als Ursache, Dango baut keine.
- **E535 Sicheres Auspacken.** Ein Paket landet erst nach vollständiger Prüfung an seinem Platz: keine Pfade nach außen, keine Verknüpfungen, Obergrenzen für Größe und Dateizahl. Die Galerie liefert keine Prüfsummen, deshalb merkt Dango die SHA-256 des Pakets beim Installieren und prüft den Bestand dagegen. Ein Update wird vollständig geladen und geprüft, bevor es gilt; scheitert es, bleibt die alte Version.
- **E536 Gemeinsamer Bestand, getrennte Aktivierung.** Dango und Tapa nutzen einen neutral benannten Ordner unter Application Support, in dem jede Version unverändert unter Kennung, Version und Prüfsumme liegt. Jede App hinterlegt dort, welche Version sie verwendet; gelöscht wird eine Version erst, wenn keine App sie mehr nennt. Eintragungen einer beendeten App und verwaiste Sperren erkennt die andere an der Prozess-ID. Verschwindet ein gewähltes Theme, fällt die App mit Hinweis auf „Nativ“ zurück, ohne die gespeicherte Auswahl zu überschreiben. Tapa erteilt nie Rechte zum Ausführen von Code: Die gibt nur Dango, je Mac (E551).
- **E537 Lizenzhinweis statt Weitergabe.** Dango liefert keine Pakete mit und lädt sie nur auf Wunsch des Nutzers, weil geprüfte Archive keine Lizenzdatei enthalten. Zed verlangt von Autoren seit Oktober 2025 eine Open-Source-Lizenz; ältere Pakete können ohne sein (R205).

### Themes und Transparenz

- **E538 Eine Farbtabelle für beide Apps.** `ide-ui-common` bekommt benannte Rollen (Flächen, Ränder, Text in drei Stufen, Akzent, Status, Auswahl, Git, Editor, Terminal). „Nativ“ löst jede Rolle in die heutige Systemfarbe auf, ein Theme in seinen Wert; fehlt ein Wert, folgt eine festgelegte Ersatzrolle. Die rund 770 direkten Farbzugriffe in 186 Dateien wandern auf die Tabelle, dazu die Ansichten, die heute gar keine Farbe setzen und deshalb Apples Vorgabe zeigen. `cargo xtask rules` zählt die Altzugriffe in einer sinkenden Ratsche. Das aktive Theme liegt im App-Zustand (E97); ein Wechsel leert alle Farb-, Symbol- und Terminal-Zwischenspeicher und lässt Ansichten mit Ebenenfarben neu zeichnen. Die Demo vom 2026-12-24, die Systemfarben zur Laufzeit austauscht, wird nicht übernommen.
- **E539 Umfang eines Themes.** Gefärbt werden Fenster, Titelleiste, Tabs, Seitenleiste, Panels, Listen, Editor, Diffs, Chat, Karten, Statusleiste, Terminal samt 16 ANSI-Farben und eigene Popover. Ein Theme ändert nur die Farben, nicht den Aufbau, und bleibt so nah wie möglich an „Nativ“ (Eigentümer, 2026-12-25): Fenster, Leisten und Seiten haben wie dort den Grund des Editors; die eigene Fensterfarbe des Themes gilt nur, wenn es keine für den Editor nennt. Titel- und Tableiste folgen auch der Transparenz des Inhalts darunter. Menüs, Dialoge, Datei-Auswahl und Systemregler bleiben Apple-Sache und folgen nur Hell oder Dunkel. Die Anbieterfarben der Tabs (E66) bleiben, an den Hintergrund des Themes angepasst.
- **E540 Volle Syntaxfarben.** Eine eigene Syntaxrolle vermittelt zwischen Lexer, Tree-sitter, Semantic Tokens und Theme; die Namen folgen den rund 40 dokumentierten der Themes, samt fett, kursiv und Hintergrund. Vorrang hat Semantic Token vor Tree-sitter vor Lexer. Unter „Nativ“ fallen neue Rollen auf die bisherige Farbe, dort bleibt alles, wie es ist. `../splat` bleibt unverändert; dessen Farbrollen werden in Dango abgebildet.
- **E541 Lesbarkeit.** Mit „Schwache Farben anheben“ (Voreinstellung an) verschiebt Dango Textfarben so weit, bis sie 4,5:1 zum Hintergrund halten, Symbole und Ränder 3:1; mit „Kontrast erhöhen“ gelten 7:1 und 4,5:1, unabhängig vom Schalter. Gerechnet wird gegen den zusammengesetzten Hintergrund, neu bei jedem Wechsel von Theme, Transparenz oder Systemeinstellung.
- **E542 Transparenz.** Dahinter liegt immer die Weichzeichnung von macOS, nie der nackte Schreibtisch; Text und Symbole bleiben deckend. Zwei Regler, einer für Seitenleisten und Leisten (auch Inspektor) und einer für Code, Chat und Terminal, laufen stufenlos ohne Rasterpunkte von 0 bis 80 % in Schritten von 1 %, per Maus, Pfeiltasten und Eingabe der Prozentzahl (Eigentümer, 2026-12-24), und das Fenster folgt schon beim Ziehen. Jeder Regler wird je Theme dort begrenzt, wo der Haupttext seines Bereichs auf hellem wie dunklem Hintergrund 4,5:1 nicht mehr hält: Gegen Schwarz und Weiß zugleich sind höchstens rund 4,6:1 möglich, volle Durchsicht und Lesbarkeit schließen sich also aus. Gespeichert wird der gewünschte Wert, angezeigt auch der wirksame. Die eigene Transparenz eines Themes setzt den Startwert nur, solange der Nutzer keinen Regler je bewegt hat. Programme im Terminal, die eine Hintergrundfarbe setzen, behalten sie deckend. Im Vollbild, mit „Transparenz reduzieren“ und mit „Kontrast erhöhen“ ist alles deckend. Prototyp 0a hat bestätigt: Je Fenster liegen die Weichzeichnung und genau eine Farbschicht ganz hinten, und alle Flächen darüber zeichnen keinen eigenen Grund. Die Seitenleiste bekommt dieselbe Weichzeichnung wie der Inhalt, weil ihr eigenes Material mehr durchlässt und den Regler sonst schon unter 40 % begrenzt (Catppuccin Latte).
- **E550 Terminalfarben haben eine Rangfolge.** Eigene Farben eines Tapa-Profils gehen vor, dann das App-Theme, dann die eingebaute Palette. Unter „Nativ“ gilt die bisherige Auswahl für Hell und Dunkel samt eigener Dateien im Ghostty-Format unverändert. Der Mindestkontrast des Terminals bleibt ein eigener Wert; wirksam ist der strengere von ihm und E541.

### Dateisymbole und Snippets

- **E543 Dateisymbole.** Ein Paket ersetzt die Symbole für Dateien und Ordner in Dateiliste, Tabs, Schnellöffner, Git- und Suchlisten. Die Zuordnung folgt dem Paket (ganzer Name, Endung, Ordnername, offen und geschlossen), mit Hell- und Dunkel-Variante. In der Dateiliste steht das Ordnersymbol neben dem Aufklapppfeil, nicht an seiner Stelle; mit „Standard“ bleibt es bei E70. Unbekannte Dateien behalten Dangos Symbol. Die SVG-Bilder zeichnet der vorhandene abgeschottete Decoder-Dienst (E44), erst beim ersten Zeigen und mit begrenztem Zwischenspeicher.
- **E544 Snippets.** Gelesen wird das gemeinsame Format von Zed und VS Code: ein oder mehrere Kürzel, Text, Beschreibung, Platzhalter, Auswahl und die gängigen Variablen wie Dateiname und Datum; Unbekanntes wird als Text eingesetzt. Eine Tabelle ordnet Zeds Dateinamen den Sprachen zu. Snippets sind eine eigene Quelle der Vervollständigung und funktionieren auch ohne Sprachserver, ohne Netz und in nicht vertrauten Ordnern. Sie stehen unter den Vorschlägen des Sprachservers, ein exakt getipptes Kürzel oben. Eigene Snippets schlagen installierte gleichen Namens. Die Platzhalter-Logik zieht aus `ide-lsp` in eine eigene Crate.

### Die 18 eingebauten Sprachen

- **E545 Einrichten beim Öffnen.** Öffnet der Nutzer in einem vertrauten Ordner eine Datei, lädt Dango fehlenden Server, Prüfer und Formatierer im Hintergrund. Nur das Öffnen löst das aus, nicht die Einstellungsseite und nicht die Symbolsuche. Je Werkzeug läuft höchstens eine Einrichtung, mehrere Fenster zeigen denselben Fortschritt. Die heutige Suchreihenfolge je Server bleibt; neue Werkzeuge nehmen zuerst das des Projekts, dann den PATH, dann den App-Ordner. Eigene Server und früheres „Nicht mehr fragen“ gelten weiter.
- **E555 Erst festschreiben, dann still laden.** Heute lädt Dango `gopls@latest` und npm-Pakete ohne feste Version. Ohne Rückfrage geladen wird ein Werkzeug erst, wenn Version, Herkunft, Prüfsumme und Abhängigkeiten festliegen: npm mit Lockfile und ohne Installationsskripte, Go mit fester Version, Archive mit SHA-256, gem und .NET mit festen Versionen. Wo ein Paket sein Skript braucht, steht das als begründete Ausnahme da. Geladen wird in einen temporären Ordner und erst nach der Prüfung aktiviert.
- **E556 PHP fragt einmal.** Intelephense ist proprietär, und seine Lizenz gilt mit der Installation als angenommen. Deshalb zeigt Dango vor dem ersten Laden die Lizenz und fragt. Umbenennen, Schnellkorrekturen, Faltung und Inlay-Hinweise brauchen einen gekauften Schlüssel; „Sprachen“ bekommt ein Feld dafür (Schlüsselbund) und die Wahl zwischen Intelephense und dem freien Phpactor, das ein installiertes PHP braucht.
- **E552 Farben für alle 18 Sprachen.** Heute haben nur sechs Sprachfamilien eine Grammatik; die übrigen bekämen mit einem Theme kaum mehr als vier Codefarben und sähen blasser aus als eine nachinstallierte Sprache. C/C++, Objective-C, C#, CSS, HTML, Java, Lua, Markdown, PHP, Ruby, Shell, Swift, TOML und YAML bekommen deshalb eine fest eingebaute Grammatik, samt eingebetteten Sprachen. Abfragen stammen nur aus frei lizenzierten Grammatik-Projekten, nie aus Zeds Repository. Jede Grammatik wird auf Lizenz und Größe geprüft und bekommt ein Fuzz-Ziel (E233). Vue erhält Farben erst über seine Erweiterung.
- **E546 Prüfen und Formatieren sind wählbar.** Je Sprache gibt es höchstens eine Auswahl „Prüfen“ und eine „Formatieren“, global und je Projekt. „Automatisch“ folgt der Konfiguration im Projekt. Ohne Konfiguration laufen nur Ruff und ShellCheck mit ihren Standardregeln, damit kein Projekt mit ungewollten Warnungen überzogen wird. Sind ESLint und Oxlint beide konfiguriert, laufen beide; sind es Prettier und Oxfmt, gewinnt Oxfmt nur, wenn der Nutzer es wählt. Es formatiert immer genau ein Werkzeug, in der bisherigen Reihenfolge Korrigieren, Formatieren, Sichern. Vorhandene `formatter`-Werte bleiben gültig.

| Sprache | Hauptserver | Woher | Prüfen | Formatieren |
|---|---|---|---|---|
| TypeScript/JavaScript | tsc oder vtsls | npm, vorhanden | ESLint (vorhanden), **Oxlint neu** | Prettier (vorhanden), **Oxfmt neu**, Server |
| Python | basedpyright | npm, vorhanden | **Ruff neu** | **Ruff neu** |
| Rust | rust-analyzer | Download, vorhanden; Prüfen und Formatieren brauchen Rust | **Clippy einschaltbar**, sonst `cargo check` | Server |
| Go | gopls | `go install`, vorhanden | **staticcheck in gopls**, golangci-lint bei Konfiguration | Server |
| C/C++, Objective-C | clangd | Command Line Tools | clang-tidy bei Konfiguration | Server |
| Swift | sourcekit-lsp | Command Line Tools | **SwiftLint neu**, bei Konfiguration | Server |
| Shell | bash-language-server | npm, vorhanden | **ShellCheck wird geladen** | **shfmt wird geladen** |
| YAML | yaml-language-server | npm, vorhanden | im Server | Server, Prettier, Oxfmt |
| JSON | JSON-Server | npm, vorhanden | im Server | Server, Prettier, Oxfmt |
| CSS/SCSS/Less | CSS-Server | npm, vorhanden | im Server, **Stylelint neu** bei Konfiguration | Server, Prettier, Oxfmt |
| HTML | HTML-Server | npm, vorhanden | im Server | Server, Prettier, Oxfmt |
| TOML | Taplo | **Download neu** | im Server | Server, Oxfmt |
| Markdown | Marksman | **Download neu** | **markdownlint neu**, bei Konfiguration | **Prettier wird geladen**, Oxfmt |
| Lua | lua-language-server | **Download neu** | im Server | Server |
| PHP | Intelephense oder Phpactor | npm, vorhanden, mit Zustimmung (E556) | **PHPStan neu**, bei Konfiguration | Server |
| Ruby | ruby-lsp | **`gem` in den App-Ordner neu**, je Ruby-Version; das alte Ruby von macOS genügt nicht | RuboCop bei Konfiguration | Server |
| C# | csharp-ls | **`dotnet tool` in den App-Ordner neu**, braucht .NET | im Server | Server |
| Java | jdtls | **Download samt JDK neu** | im Server | Server |

- **E547 Werkzeuge ohne eigenen Server.** Ruff, Oxlint und Oxfmt sprechen das Protokoll selbst und laufen als Zweitserver wie ESLint. ShellCheck und shfmt ruft der Shell-Server auf. SwiftLint, PHPStan, markdownlint, golangci-lint und Stylelint startet Dango nach dem Sichern über den Supervisor, wenn das Projekt sie konfiguriert, und nimmt das Programm aus dem Projekt oder vom PATH; geladen werden sie nicht, sonst steht ein Hinweis mit Befehl. Je Projekt und Werkzeug läuft höchstens eine Prüfung, spätere fassen sich zusammen, veraltete Ergebnisse verfallen, und das Sichern wartet nie. Funde stehen unterstrichen im Editor und in der Problemansicht; ein gescheitertes Werkzeug meldet sich als Fehler, nicht als „keine Funde“. Ruffs Hover-Hilfe bleibt aus, damit die von basedpyright gewinnt. Das JDK für jdtls dient nur dem Server und ändert weder PATH noch Projekt.
- **E553 Entfernte Arbeitsbereiche.** Auf der Kopie gilt eine ausdrückliche Liste statt der heutigen Ableitung aus „kommt von npm“. Der heutige Umfang bleibt; neu erlaubt sind nur Taplo, Marksman, ShellCheck und shfmt. Alles andere Neue ist dort aus: Zweitserver, Prüfungen aus E547, der Code von Erweiterungen. Eingerichtet wird auf der Kopie weiter nur nach Klick. Prettier läuft wie bisher auf dem Server. Farben gibt es überall.

### Weitere Sprachen

- **E548 Eigener Prozess für Erweiterungscode.** Ein abgeschotteter Dienst nach dem Muster des Decoders (E44) führt den WASM-Code über Wasmtime aus: App Sandbox, kein Netz, kein Dateizugriff außerhalb seines Containers, Zeit- und Speichergrenzen. Dango und Tapa selbst enthalten kein Wasmtime. Prototyp 0b (2026-12-24, M3): `allow-jit` genügt auf Apple Silicon nicht, der Dienst braucht `allow-unsigned-executable-memory`; Apple hat ein solches Bundle mit App Sandbox beglaubigt. Der Interpreter Pulley kommt ohne aus, verfehlt aber die Ziele aus E554. Die Haupt-App bekommt keine der Berechtigungen. Für Grammatiken lässt sich Wasmtimes Zeitlimit nicht nutzen, deshalb überwacht Dango den Dienst dort von außen und beendet ihn. Budget: Dienst höchstens 30 MB universell, kein Prozess ohne Arbeit, Ende nach 60 s Leerlauf, 150 MiB je Sprache und 400 MiB insgesamt, danach Neustart; Abbruch nach 2 s je Parse; Erweiterungen werden einmal beim Installieren übersetzt.
- **E554 Färben ohne Warten.** Die Grammatiken der Erweiterungen laufen im selben Dienst. Dango schickt nur Änderungen mit Dokument und Revision, zeichnet sofort mit den verschobenen letzten Farben weiter und verwirft veraltete Antworten; der sichtbare Bereich kommt zuerst. Ziel: Neufärben nach einer Taste unter 50 ms (p95), erste Farben unter 500 ms; der Prototyp hält beides bei fehlerfreiem Text, bei vielen Syntaxfehlern in 10.000 Zeilen brauchte eine Taste 54 bis 111 ms, was das Tippen nicht aufhält. Stürzt der Dienst ab oder braucht er zu lange, tippt der Nutzer ungestört weiter. Texte in anderen Sprachen, etwa Skript und Stil in einer Vue-Datei, findet der Dienst über die `injections.scm` der Erweiterung; gefärbt werden sie von Dangos eigenen Grammatiken. Eine Sprache ohne eigene Grammatik behält die Farben ihrer Umgebung.
- **E549 Umfang.** Unterstützt werden die Schnittstellen 0.1.0 bis 0.7.0. In den ersten 1.000 Einträgen der Galerie (2026-12-24) bringen 277 Pakete Sprachen mit: 88 ohne Code, 177 mit einer dieser Schnittstellen, 12 mit einer älteren. Das ist die Reichweite, kein Nachweis der Funktion; den liefert Stufe 5 je Paket. Zum Umfang gehören mehrere Server je Erweiterung, Einstellungen je Server und Zusatzeinstellungen für Dangos eigene Server, die Vue für TypeScript braucht. Die Beschreibung der Schnittstelle stammt aus dem Paket `zed_extension_api` (Apache-2.0); aus Zeds Editor (GPL) wird kein Code übernommen (Phase 24 gilt weiter). Eingebaute Sprachen haben Vorrang vor Erweiterungen, bis der Nutzer auf der Seite „Sprachen“ umstellt.
- **E551 Rechte beim ersten Gebrauch.** Pakete sagen vorab nicht, was sie brauchen: Kotlin 0.3.5 meldet keine Rechte und lädt trotzdem Server. Deshalb sagt die Installation nur „führt Code aus und lädt Programme nach“, und Dango fragt beim ersten Gebrauch: Laden von welchem Host, welches npm-Paket, welches Programm. Erweiterungen fragen nacheinander und geben meist bei der ersten Ablehnung auf (Prototyp 0b), deshalb hält Dango den Aufruf an, bis der Nutzer geantwortet hat; ein Dialog je Erweiterung sammelt die Anfragen und wächst mit. Umleitungen auf andere Hosts nennt er mit. Die Antwort gilt je Erweiterung und Mac; ein Update behält sie, Neues fragt neu, Widerruf beendet laufende Prozesse. Alles nicht Erlaubte schlägt mit lesbarer Meldung fehl.
  - *Umgebung:* Erweiterungen sehen nur eine Positivliste wie PATH, HOME und Sprache, nie die volle Umgebung der Login-Shell, in der Zugangstoken stehen können.
  - *Dateien:* nur im vertrauten Projektordner, ohne Geheimnisdateien wie `.env` und ohne Ignoriertes.
  - *Netz:* nur über Dango und nur zu erlaubten Hosts.
  - *Einstellungen:* nur der eigene Abschnitt.

## Einstellungen und Umstieg

| Wert | Abgleich zwischen Macs | Umstieg |
|---|---|---|
| Nativ oder Theme, Theme-Auswahl, Dateisymbole, „Schwache Farben anheben“ | ja | `appearance` bleibt der Schlüssel für Hell und Dunkel, nur die Seite wechselt |
| Terminalfarben, Tapa-Profile, eigene Theme-Dateien | wie bisher | unverändert (E550) |
| „Prüfen“ und „Formatieren“ je Sprache | ja | `formatter` bleibt gültig |
| Transparenz, automatisches Laden | nein, je Mac | neu |
| Rechte, Zustimmung zu PHP, Installationsstand | nie | neu |

Fehlt ein Paket auf einem anderen Mac, bietet Dango es dort an und zeigt bis dahin „Nativ“, ohne die Auswahl zu ändern. Ältere Versionen lassen unbekannte Werte stehen.

## Stufen

| Stufe | Inhalt | Umfang | Abnahme |
|---|---|---|---|
| 0a Prototyp Transparenz | Fenster, Seitenleiste, Editor, Randspalte, beide Zeichenwege des Terminals | L | Tippen und Scrollen im Budget aus E25 und E230 bei 0 %, mittel und maximal; Obergrenze je Helligkeit gemessen |
| 0b Prototyp Erweiterungscode | Dienst, Wasmtime, Kotlin als echtes Paket, Signierung | L | Notarisiertes Bundle auf Intel und Apple Silicon; JIT und Pulley gemessen; Budgets für Größe, Speicher und Leerlauf festgelegt |
| 1a Farbtabelle | Rollen, Zustand, Wechsel zur Laufzeit (E538) | L | Ein Prüf-Theme in Signalfarben zeigt keine ungefärbte eigene Fläche |
| 1b Umstellung | alle Farbzugriffe, Syntaxrollen (E538, E540) | XL | Bilder von „Nativ“ vorher und nachher gleich, in Dango und Tapa |
| 2a Bestand | E532, E534–E537 | L | Bösartige Archive abgelehnt; Abbruch, volle Platte und Absturz lassen die alte Version stehen; Entfernen bei Nutzung durch die andere App |
| 2b Galerie, Themes, Transparenz | E533, E539, E541, E542, E550, beide Seiten in beiden Apps | XL | Zehn verbreitete Themes mit gerechnetem Kontrast; vorhandene Tapa-Konfigurationen mit Profilen unverändert; Bedienung per Tastatur und VoiceOver |
| 3a Dateisymbole | E543 | L | Material und Catppuccin; Dateiliste scrollt im Budget |
| 3b Snippets | E544 | M | Drei Pakete, ohne Sprachserver, ohne Netz, mit Undo |
| 4a Verlässliches Laden | E545, E553, E555 | XL | Jedes Werkzeug festgeschrieben; Fallen aus Phase 16 für jede neue Werkzeugart leer |
| 4b Fertige Sprachen | E546, E547, E552, E556, Seite „Sprachen“ | XL, je Sprachgruppe geteilt | siehe unten |
| 5 Weitere Sprachen | E548, E549, E551, E554 | XL | Kotlin, Vue mit Dangos TypeScript-Server, Terraform, Dart und Elixir: Farben, Server, Fehleranzeige; verweigerte Rechte und Absturz des Dienstes |
| 6 Abschluss | Gesamtabnahme, Hilfe, Dokumentation | M | `make ci` in Dango, Tapa besteht seine Tests |

- **Reihenfolge:** 0a und 0b zuerst. 4a hängt von keiner anderen Stufe ab und kann parallel laufen. 4b zeigt Zeilen für Erweiterungen erst mit Stufe 5.
- **Je Stufe fertig:** Übersetzungen in alle Sprachen, Größenprüfung (E268) und Tapa-Build gehören zu jeder Stufe, damit Dango danach auslieferbar ist.
- **Stand 4a, gebaut am 2026-12-24.** Die festgeschriebenen Werkzeuge stehen in der neuen Crate `ide-tools` (Version, Herkunft, SHA-256 je Architektur, npm-Lockfiles, Go-Prüfsummen, Gems), eingerichtet werden sie von `crates/ide-lsp/src/install.rs`, je Werkzeug höchstens einmal zugleich (`crates/ide-lsp/src/installs.rs`). Der Schalter heißt `installToolsOnOpen` und gilt wie die erteilten Zustimmungen (`toolLicenses`) nur auf diesem Mac. Die Seite „Sprachen“ bekommt ihre Zeilen von `ide_ui_lsp::tools_overview`. `cargo xtask tools` meldet Veraltetes (R201). *Abweichungen:* (1) Der ESLint-Server erscheint nicht als fertiges Programm und wird deshalb aus dem festgeschriebenen Quellarchiv übersetzt. (2) Die Gems `prism` und `rbs` bauen native Erweiterungen, die begründete Ausnahme von E555. (3) `rust-src` hängt an der Toolchain des Nutzers und wird weiter gegen die von static.rust-lang.org veröffentlichte Prüfsumme geprüft. (4) PHP lässt sich erst einrichten, wenn die App den Lizenzdialog liefert (`Host::license_dialog`, Stufe 4b). (5) Ruff, Oxlint, Oxfmt und Prettier werden geladen, aber erst ab 4b benutzt. (6) Der einmalige Hinweis der Statusleiste mit Link zum Schalter kommt mit der Seite.
- **Stand 4b, Motor, gebaut am 2026-12-24.** Ruff, Oxlint und Oxfmt sind Zweitserver (`Language::{Ruff, Oxlint, Oxfmt}`), die Wahl je Sprache steht in `crates/ide-lsp/src/choices.rs` und in den Einstellungen `checker`, `formatter` und `phpServer`, `ide_ui_lsp::choices_changed` lässt offene Editoren folgen. Die Prüfer aus E547 liegen fensterlos in `crates/ide-lsp/src/checks.rs` (Ort, Lesen der Ausgabe, Lebenslauf) und werden von `crates/ide-ui-lsp/src/checks.rs` nach dem Sichern gestartet. Der Lizenzschlüssel für Intelephense liegt unter `php:intelephense` im Schlüsselbund. *Abweichungen:* (1) Fehlt das Werkzeug, das formatiert, oder läuft es noch nicht, springt kein anderes ein: Die Datei wird unformatiert gesichert, und die Statusleiste sagt es; bisher sprang bei fehlendem Prettier der Sprachserver ein. (2) „Korrigieren beim Sichern“ führt weiter nur ESLint aus, denn so heißt die Einstellung. (3) Eine Prüfung aus E547 läuft nur nach dem Sichern im Editor, nicht nach Änderungen durch andere Programme. (4) Ein gescheiterter Prüfer steht in der Statusleiste und als Fehler in Zeile 1 seiner Konfigurationsdatei, damit ihn die Problemansicht zeigt. (5) Befunde von markdownlint erscheinen als Warnung, weil es von sich aus jeden Stilbefund „error“ nennt. (6) Auf der Kopie bleibt PHP bei Intelephense, und staticcheck ist dort aus.
- **Stand 5, gebaut am 2026-12-24.** Der abgeschottete Dienst ist `crates/ide-extension-service` (einziges Programm mit Wasmtime), seine Sprache `crates/ide-extension-wire`, die Seite der App `crates/ide-extension-host`. Welche Sprachen und Server die Pakete bringen, liest `crates/ide-ui-lsp/src/catalog.rs`, die Zustimmung steht in `consent.rs` und `asking.rs`, die Farben holt `colouring.rs` und hält der Editor in `package_colours.rs`. Auf der Seite „Sprachen“ zeigt ein Abschnitt jede Sprache aus Erweiterungen, ihren Server und, wo es eine eingebaute gibt, welche von beiden die Dateien öffnet (Einstellungen `extensionLanguages`, `extensionServerChoice`). Der Nachweis je Paket ist der Selbsttest `extension-languages`; er lädt Terraform, Vue, Kotlin, Dart und Elixir aus der Galerie und läuft deshalb nicht in `make ci`. *Abweichungen:* (1) Bringt ein Paket mehrere Server für dieselbe Aufgabe (Kotlin, Elixir, Erlang), startet nur der übliche, bis der Nutzer einen anderen wählt. (2) Die Vervollständigung zeigt die Einträge, wie der Server sie nennt, ohne die Beschriftung der Erweiterung. (3) Programme der Erweiterungen bekommen die Umgebung der Login-Shell, nicht die eines Ordners aus direnv oder mise. (4) Faltung und Gliederung kommen vom Server oder aus der Einrückung, nicht aus der Grammatik des Pakets.
- **Stand der Abnahme, 2026-12-24.** Transparenz kostet nichts Messbares: Tippen liegt bei 0, 40 und 80 % im Rahmen (Median 3,6 bis 5,3 ms, p99 höchstens 12,2 ms), Scrollen ist mit und ohne sie und mit und ohne Dateisymbole gleich schnell. Das Scroll-Ziel von 6 ms (p95) verfehlen Editor und KI-Verlauf auch ohne diese Phase, mit denselben Werten. „Nativ“ stimmt in 12 abgenommenen Bildern hell und dunkel mit dem Stand davor überein. Alle festgeschriebenen Archiv- und npm-Werkzeuge sowie gopls wurden geladen, eingerichtet und gestartet. Unter einem Theme zeichnet `PanelRow` (`crates/ide-ui-common/src/panel_row.rs`) die Auswahl der Listen selbst, weil das Material von AppKit nach einem Wechsel schwarz bleiben kann. Der Selbsttest `language-servers` spielt den Lizenzdialog durch, die Tapa-App startet mit installiertem Theme und Transparenz.
- **Abnahme von 4b, frisches Konto:** TypeScript/JavaScript, Python, Shell, YAML, JSON, CSS, HTML, TOML, Markdown, Lua und Java zeigen nach dem Öffnen einer Datei Fehler und formatieren, soweit die Tabelle es nennt; PHP nach der Zustimmung.
- **Abnahme von 4b, nach dem gezeigten Befehl:** Rust, Go, C/C++, Swift, Ruby und C# leisten dasselbe, sobald ihre Toolchain da ist. Vorher steht dort genau, was fehlt.

## Risiken

- **R193 Zeds Server ohne Zusage.** Eine Erlaubnis für fremde Programme ist nicht dokumentiert; Zed kann den Zugriff sperren oder beanstanden. Installiertes funktioniert dann weiter, Themes, Symbole und Snippets lassen sich über E534 laden, für neue Sprachen mit Code gibt es aber keinen Ersatzweg. Bewusst in Kauf genommen (Eigentümer), eine Anfrage bei Zed entfällt.
- **R194 Geladene Sprachserver haben Nutzerrechte.** Die Abschottung aus E548 und E551 gilt dem Erweiterungscode, nicht dem Programm, das er lädt; dessen Version und Prüfsumme kennt Dango nicht. Abhilfe: Zustimmung mit Klartext, nur vertraute Ordner (E22), keine Updates von selbst.
- **R195 Laden ohne Rückfrage.** Mehr Pakete kommen ungefragt auf den Mac. Abhilfe: feste Versionen, Prüfsummen, nur vertraute Ordner, ein Schalter für alles.
- **R196 Breite der Farbumstellung.** 186 Dateien ändern sich, viele davon mit Tapa geteilt, dazu Ansichten ohne eigene Farbe, die keine Suche findet. Abhilfe: eigene Stufe ohne sichtbare Änderung, Bildvergleich, Prüf-Theme in Signalfarben.
- **R197 Transparenz kostet Leistung und Lesbarkeit.** Weichzeichnung belastet die Grafik, das Terminal zeichnet dann nicht mehr deckend. Abhilfe: Prototyp, Budget, Voreinstellung 0 %.
- **R198 Themes sehen anders aus als in Zed.** Dango hat andere Flächen und native Bedienelemente; Apples Regler, Menüs und Dialoge bleiben neutral.
- **R199 Größe und Speicher.** Wasmtime und rund 15 neue Grammatiken sprengen die heutige Toleranz von 3 % je Bestandteil, in einem universellen Bundle doppelt. Abhilfe: Budget aus Stufe 0b, bewusstes Anheben der Grundlinie, Dienst nur bei Bedarf starten und nach Leerlauf beenden. Gemessen im Probelauf: Apple Silicon 134,6 auf 175,3 MB, Intel 147,9 auf 192,2 MB; Images 66 und 75 MB. Die Grundlinie ist angehoben.
- **R200 Zed ändert Schnittstelle oder Format.** Neue Versionen funktionieren erst nach einem Dango-Update; die Galerie nennt das bei der Erweiterung, statt sie scheitern zu lassen.
- **R201 Pflege der Werkzeuge.** Rund ein Dutzend neue Downloads mit fester Version brauchen regelmäßige Updates; `xtask` meldet veraltete.
- **R202 Verwechslungsgefahr.** „Zed“ erscheint nur als Herkunftsangabe, ohne Logo. Die Regel aus Phase 24 (`xtask/src/rules/origin.rs`) bekommt Ausnahmen für einzelne Dateien von `ide-extensions`, die Schnittstellenbeschreibung und namentlich genannte Textschlüssel, nicht für ganze Sprachdateien.
- **R203 Geteilte Crates.** Jede Stufe ist erst fertig, wenn Tapa baut (E204).
- **R204 Proprietärer PHP-Server.** Voller Umfang kostet bei Intelephense Geld, seine Lizenz verlangt Zustimmung (E556).
- **R205 Pakete ohne erkennbare Lizenz.** Dango zeigt „Lizenz unbekannt“ und liefert nichts mit.
- **R206 Wasmtime-Version ist gebunden.** Tree-sitter gibt sie für WASM-Grammatiken vor; Sicherheitskorrekturen kommen erst mit einem Update dort. Abhilfe: Abschottung des Dienstes.
- **R207 Mehr Rückfragen bei Erweiterungen.** Rechte beim ersten Gebrauch unterbrechen den ersten Start einer Sprache. Abhilfe: ein Dialog je Erweiterung, der mitwächst.
- **R208 GPL-Werkzeuge.** ShellCheck und golangci-lint laufen als eigene Programme und kommen nie ins Bundle.

## Annahmen

- **A1** Debugger aus Erweiterungen gehören nicht zur Phase; Java und C# bleiben bei B34. „Mit allem Drum und Dran“ heißt hier Server, Prüfen und Formatieren.
- **A2** Oxlint und Oxfmt bieten `--lsp` (bestätigt); die Namen der Konfigurationsdateien von Oxfmt und die nötigen Plattformpakete sind zu Beginn von Stufe 4a zu prüfen.
- **A3** Die Eignung der Prüfwerkzeuge ohne eigenen Server (E547) und die Einschalter für Clippy und staticcheck sind zu Beginn von Stufe 4b gegen deren Dokumentation zu prüfen.
  - *Geprüft am 2026-12-24 an der Dokumentation und an den Werkzeugen selbst; was sie antworten, liegt als Testdaten in `crates/ide-lsp/src/checks/parse/tests.rs`:*
  - rust-analyzer: `check.command` ist „check“, mit „clippy“ prüft Clippy; `checkOnSave: false` schaltet beides ab. gopls: `staticcheck` ist als experimentell gekennzeichnet; ohne Angabe läuft eine Auswahl, `true` nimmt alle Regeln, `false` keine.
  - Ruff (`ruff server`) hat keinen Schalter für die Hover-Hilfe und überlässt es dem Client, `hoverProvider` zu übergehen; `lint.enable: false` in den Startoptionen lässt nur das Formatieren übrig. Oxlint und Oxfmt sprechen das Protokoll mit `--lsp`; Oxlint liest Konfigurationen nur ab seinem Startordner abwärts. bash-language-server prüft nicht, wenn `shellcheckPath` leer ist. Intelephense schreibt seine Startoption `licenceKey`.
  - SwiftLint (0.65.1): `lint --reporter json`, 2 heißt Befunde, ein ausgeschlossener Pfad endet mit 1 und „No lintable files found“, eine kaputte Konfiguration mit Absturz und leerer Ausgabe. PHPStan: `analyse --error-format=json`, nur Zeilen ohne Spalten, prüft immer das ganze Projekt; 1 heißt Befunde oder Fehler, unterscheidbar nur an der Ausgabe. golangci-lint (2.16): `run --output.json.path=stdout`, Spalten in Bytes, 3 heißt gescheitert, 5 „keine Go-Dateien“, Compilerfehler stehen mit eigener Position im Text; Version 1 kennt die Schalter nicht und meldet sich als gescheitert.
  - markdownlint-cli2 (0.25) nennt Befunde als Zeilen auf der Fehlerausgabe, markdownlint-cli als JSON; die Einstellungsdateien `.markdownlint-cli2.*` liest nur das erste. Stylelint: `--formatter json`, je nach Version auf der Fehler- oder der Standardausgabe, 2 heißt Befunde, 1 und 78 gescheitert.
  - Phpactor braucht PHP 8.2; seine Anleitung nennt das PHAR, deshalb zeigt der Hinweis diesen Befehl.
- **A4** Themes und Transparenz gelten nur auf dem Mac; die iPhone-App bleibt nativ.
- **A5** Die Werkzeuge auf Linux-Servern (Phase 16) ändern sich nicht; für die Kopie auf dem Mac gilt E553.
- **A6** „Nur in vertrauten Ordnern“ gilt dem Code der Erweiterung, also Suchen, Laden und Starten von Servern. Grammatiken sind reine Parser ohne Zugriff nach außen und färben auch in nicht vertrauten Ordnern, wie die eingebauten.
- **A7** Dart und Elixir brauchen eine eigene Laufzeit; fehlt sie, zeigt „Sprachen“ die Meldung des Servers. Kotlin startet mit `kotlin-lsp` von JetBrains, das sein Java mitbringt (entpackt rund 1,1 GB); `kotlin-language-server` nutzt das installierte Java und stürzt mit Java 27 ab. Fehler und Vervollständigung liefert `kotlin-lsp` nur in einem Ordner mit Build-Datei wie Gradle.

## Review

- **Übernommen:** Rechte beim ersten Gebrauch und Schutz von Umgebung, Dateien und Netz (K1, F1, F2), ausdrückliche Liste für Kopien (K2, F8), festgeschriebene Werkzeuge vor dem stillen Laden (K3, F7), Funktionsnachweis je Paket (K4, F14), getrennte Aktivierung im gemeinsamen Bestand (K5, F9), geteilte Abnahme der Sprachen (K6, F6), Terminalfarben und Umstieg (K15, K16, F3, F16), begrenzte Transparenz (K14, F5), Farben für alle 18 Sprachen (F12), Färben ohne Warten (K10, F13), Snippets ohne Sprachserver (K20), Lebenszyklus der Prüfungen (K19), neue Stufen (K21, F15, F20, F21) und die Lücken der Einstellungsseiten (K22, F17).
- **Nicht übernommen:** Fable schreibt, Tapa habe keine Seite „Darstellung“; es gibt sie (`Pane::Appearance` in `term-ui-settings`). Ebenso trägt Fables Zählung von 277 Sprachpaketen mit Code nicht: 277 ist die Gesamtzahl. Ein vorübergehendes Freigeben nur der Prototypen (Codex) ist eine Entscheidung des Eigentümers.
- **Nach den Prototypen:** geklärt sind die Berechtigung und das Tempo der Grammatiken (E548, E554) und die Transparenz mit TextKit 2 und Metal (E542). Das Tempo der Transparenz ist an der Umsetzung gemessen („Stand der Abnahme“). Die Intel-App und ihr Erweiterungsdienst starten unter Rosetta; auf einem echten x86-64-Prozessor (Linux) bestehen alle Tests des Dienstes, auch mit der Kotlin-Erweiterung. Nur ein Mac mit Intel-Prozessor wurde nicht probiert.
