<p><img src="../../readme-icon.png" alt="Dango-Symbol" width="147" height="147"></p>

# Dango

**Der native macOS-Editor für die Arbeit mit Coding-Agenten.**

Dango bringt den Code, die Agenten, die ihn ändern, und alles drumherum in ein Fenster, jedes Projekt ein Arbeitsbereich in dessen Seitenleiste, auf diesem Mac oder per SSH auf einem Server: einen Editor mit Sprachservern und Vorhersagen beim Tippen, Terminals, einen Browser, Git, CI, einen Debugger und AI-Threads mit Claude, Codex, Antigravity, OpenCode oder einem Agenten, der in die App eingebaut ist. Die Software Factory macht aus einem Ziel einen Auftrag, den Agenten planen, bauen und prüfen, während du den Plan freigibst und das Ergebnis abnimmst, und die iPhone-App behält deine Agenten im Blick, wenn du nicht am Mac bist. Jeder Agent arbeitet in derselben Zeitleiste, fragt, bevor er Dateien ändert oder Befehle ausführt, und hinterlässt vor jedem Prompt einen Sicherungspunkt, sodass du Nachricht für Nachricht prüfen und zurückspulen kannst, was er getan hat. Nichts, was ein Ordner einrichtet, läuft, bevor du ihm vertraust, und fremder Text erreicht einen Agenten als nicht vertrauenswürdig gekennzeichnet. Diktiere in den Editor und ins Nachrichtenfeld, auf Wunsch mit einer Spracherkennung, die auf deinem Mac bleibt. Dango ist in Rust auf echten AppKit-Steuerelementen geschrieben, ohne Electron, spricht 35 Sprachen und hat keine Telemetrie.

[![Dango für macOS herunterladen (Apple Silicon)](https://img.shields.io/badge/Dango_herunterladen-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Dango für macOS herunterladen (Intel)](https://img.shields.io/badge/Dango_herunterladen-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): signiert und von Apple notarisiert, für macOS 14 oder neuer auf Apple Silicon und Intel.

**Einen Fehler gefunden?** [Eröffne ein Issue](https://github.com/sventmueller/dango/issues/new) und schreib dazu, mit welchem Agenten und in welcher Art von Projekt er auftrat.

[![Rust, Edition 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 oder neuer](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon und Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit über objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 Sprachen der Oberfläche](https://img.shields.io/badge/languages-35-4C9A2A) ![Keine Telemetrie](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Signiert mit Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Lizenz: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#lizenz)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · **Deutsch** · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Inhalt

- [Funktionen im Überblick](#funktionen-im-überblick)
- [Voraussetzungen](#voraussetzungen)
- [Installation](#installation)
- [Erste Schritte](#erste-schritte)
- [Arbeitsbereiche](#arbeitsbereiche)
  - [Entfernte Arbeitsbereiche](#entfernte-arbeitsbereiche)
- [AI-Agenten](#ai-agenten)
  - [Die Zeitleiste](#die-zeitleiste)
  - [Freigaben und Modi](#freigaben-und-modi)
  - [Sicherungspunkte und Worktrees](#sicherungspunkte-und-worktrees)
  - [Werkzeuge für Agenten](#werkzeuge-für-agenten)
  - [Einen Thread weitergeben](#einen-thread-weitergeben)
  - [Konten](#konten)
- [Software Factory](#software-factory)
- [Automation](#automation)
- [iPhone-App](#iphone-app)
  - [Die App auf dein iPhone bringen](#die-app-auf-dein-iphone-bringen)
- [Editor](#editor)
- [Sprachserver](#sprachserver)
- [Tests](#tests)
- [Debugger](#debugger)
- [Terminal](#terminal)
- [Browser](#browser)
- [Git](#git)
- [CI](#ci)
- [Container](#container)
- [Markdown](#markdown)
- [Diktat](#diktat)
- [Vertrauen](#vertrauen)
- [Sandbox](#sandbox)
- [Darstellung und Barrierefreiheit](#darstellung-und-barrierefreiheit)
- [Sprachen](#sprachen)
- [Tastaturkurzbefehle](#tastaturkurzbefehle)
- [Datenschutz und Sicherheit](#datenschutz-und-sicherheit)
- [Wo die Daten liegen](#wo-die-daten-liegen)
- [Bekannte Grenzen](#bekannte-grenzen)
- [Aus dem Quellcode bauen](#aus-dem-quellcode-bauen)
- [Lizenz](#lizenz)

## Funktionen im Überblick

- **Jeder Agent in einer Zeitleiste.** Claude über seinen eigenen Befehl `claude`, Codex, Antigravity und OpenCode über das Agent Client Protocol, weitere aus dem ACP-Register und ein in die App eingebauter Agent für Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama und LM Studio. Antworten, Werkzeugaufrufe, Freigabe-Anfragen, Pläne, To-dos, Subagenten und Hintergrundaufgaben sehen gleich aus, welcher Agent auch läuft.
- **Prüfen und zurückspulen.** Vor jedem Prompt legt Dango einen Sicherungspunkt an. Was ein Agent geändert hat, lässt sich je Nachricht prüfen und zurückspulen, und ein Thread kann in einem eigenen Git-Worktree arbeiten und seine Arbeit per Merge oder Cherry-Pick übergeben.
- **Agenten, die Dango nutzen.** Jeder Agent bekommt ohne Einrichtung die Werkzeuge von Dango: Er startet und verfolgt andere Agenten, fragt die Sprachserver, sieht sich deine Seite in einem eigenen Browser-Tab an und liest Terminals und CI-Logs. Alles, was etwas bewirkt, fragt dich vorher. Ein Thread an seinem Limit macht mit einem anderen Agenten weiter.
- **Arbeitsbereiche, lokal und entfernt.** Jedes Projekt ist ein Arbeitsbereich in der Seitenleiste des Fensters; ein Klick wechselt, und die anderen laufen weiter. Ein Arbeitsbereich kann auch auf einem Server liegen: Dango verbindet sich mit deinem eigenen `ssh`, führt Terminals, Git und Agenten dort aus und hält eine schreibgeschützte Kopie auf dem Mac. Dateien, Terminals, Browserseiten, AI-Threads, Diffs und Vorschauen sind macOS-Tabs, und ein Tab teilt sich in Bereiche. Die Seitenleiste enthält Arbeitsbereiche, Dateien, Suche, Agenten, Software Factory, Automation, Git, Tests, Debuggen, Container und CI.
- **Die Software Factory.** Ein Auftrag ist ein Ziel mit Kriterien, die sich prüfen lassen. Agenten in festen Rollen planen, bauen und prüfen ihn in einem eigenen Worktree; du gibst den Plan frei und nimmst das Ergebnis ab, und nichts wird ohne dich gemergt.
- **Automation.** Ein Prompt an einen Agenten, ein Skript oder ein Auftrag zu den Zeiten, die du festlegst, auf diesem Mac oder auf einem Server, auch wenn Dango beendet ist. Issues von GitHub und GitLab werden erst umgesetzt, wenn ein Maintainer sie freigegeben hat.
- **Die iPhone-App.** Deine Arbeitsbereiche, Agenten-Threads, Aufträge, Git, CI, Terminals und Dateien auf dem Telefon, über dein eigenes iCloud: Beantworte die Frage eines Agenten, schick einen Prompt, sieh dir an, was er geändert hat, oder sprich im Auto mit der App. Im App Store ist sie noch nicht; siehe [Die App auf dein iPhone bringen](#die-app-auf-dein-iphone-bringen).
- **Ein echter Code-Editor.** Syntaxfarben, mehrere Einfügemarken, Faltung, `.editorconfig`, Sprachserver für 21 Sprachen mit Vervollständigung, Gehe zu Definition, Referenzen, Umbenennen, Schnellkorrekturen und Hierarchien, dazu Vorhersagen beim Tippen von GitHub Copilot oder einem lokalen Modell.
- **Debugger, Git und CI eingebaut.** Haltepunkte und Schrittbetrieb für Rust, C, C++, Swift, Go, JavaScript, TypeScript und Python; einzelne Abschnitte vormerken, Branches, Stashes, Konflikte und ein Commit-Graph; Läufe, Jobs und Logs aus GitHub Actions und GitLab CI.
- **Das Terminal von Tapa.** Befehlsblöcke, deren Ausgabe du kopierst, sicherst oder einem Agenten übergibst, ein Eingabefeld mit Vorschlägen aus deinem Verlauf und dem Projekt, eine Suche durch den ganzen Verlauf, Bilder über Kitty, Sixel und iTerm2 sowie Mitteilungen und Fortschritt der Programme darin.
- **Vorsichtig mit deinen Ordnern.** Ein Ordner, dem du nicht vertraust, startet nichts: keine Git-Prozesse, Sprachserver, Hooks oder Agenten. Zerstörerische Git-Befehle werden nie dauerhaft erlaubt, und Commits werden auf Secrets geprüft.
- **Diktat.** Sprich in den Editor und ins Nachrichtenfeld, online über OpenAI oder Groq oder lokal mit Whisper und Parakeet.
- **Durch und durch nativ.** AppKit-Fenster, -Tabs, -Menüs und -Symbolleisten, TextKit 2 für den Editor, Metal für das Terminal, WebKit nur im Browser-Tab. Dunkelmodus, Erhöhter Kontrast und VoiceOver funktionieren wie in jeder Mac-App.
- **In deiner Sprache.** Die Oberfläche gibt es in 35 Sprachen: Arabisch, Katalanisch, Chinesisch (vereinfacht), Chinesisch (traditionell), Kroatisch, Tschechisch, Dänisch, Niederländisch, Englisch, Finnisch, Französisch, Deutsch, Griechisch, Hebräisch, Hindi, Ungarisch, Indonesisch, Italienisch, Japanisch, Koreanisch, Malaiisch, Norwegisch, Polnisch, Portugiesisch (Brasilien), Portugiesisch (Portugal), Rumänisch, Russisch, Slowakisch, Slowenisch, Spanisch, Schwedisch, Thai, Türkisch, Ukrainisch und Vietnamesisch.

## Voraussetzungen

- macOS 14 Sonoma oder neuer, auf Apple Silicon oder Intel. Dango wird auf macOS 27 entwickelt und getestet.
- Für die AI-Threads der Agent, den du nutzen willst; siehe [AI-Agenten](#ai-agenten).
- Für Sprachserver und Debug-Adapter, die Dango auf Nachfrage installiert: Go für gopls und `dlv`; Node.js für die Server für TypeScript, Python, PHP, JSON, YAML, CSS, HTML und Shell und den JavaScript-Debugger; die Xcode Command Line Tools für clangd, sourcekit-lsp und `lldb-dap`. rust-analyzer wird aus seinen GitHub-Releases geladen.
- Für Vorhersagen beim Tippen ein GitHub-Copilot-Abo (das kostenlose genügt) oder ein Fill-in-the-Middle-Modell in Ollama oder LM Studio.
- Für entfernte Arbeitsbereiche `ssh`-Zugang zu einem Linux- oder macOS-Server mit `sha256sum` oder `shasum`, `find` und `mv`; dort muss nichts installiert werden.
- Für die iPhone-App ein iPhone mit iOS 18 oder neuer, angemeldet mit demselben Apple Account wie der Mac, und für die Sprachsteuerung dein eigener OpenAI-Schlüssel.

## Installation

**Vom Disk-Image.** Jede Ausgabe hat zwei Disk-Images, `Dango-<version>-arm64.dmg` für Apple Silicon und `Dango-<version>-x86_64.dmg` für Intel, beide mit einer Developer ID signiert und von Apple notarisiert. Öffne das für deinen Mac und ziehe Dango auf den Ordner „Programme“. Homebrew wählt mit `brew install --cask sventmueller/tap/dango` das passende.

**Updates.** Dango vom Disk-Image hält sich mit [Sparkle](https://sparkle-project.org) selbst aktuell. Beim zweiten Start fragt es, ob es selbst nach Updates suchen darf; bis du zustimmst, stellt es keine Anfrage. **Dango › Nach Updates suchen …** sucht sofort. Updates sind mit dem eigenen Schlüssel der App signiert, den Sparkle prüft, bevor es etwas installiert. Ein selbst gebautes Dango hat keine Update-Funktion.

**Aus dem Quellcode.** Siehe [Aus dem Quellcode bauen](#aus-dem-quellcode-bauen) und bewege dann `target/release/Dango.app` nach `/Applications`.

**Der Terminal-Befehl.** **Dango › Befehl „dango“ installieren …** schreibt ein kleines Skript nach `~/.local/bin/dango`, ohne Administratorrechte; `~/.local/bin` muss in deinem `PATH` stehen. Danach öffnet `dango .` den aktuellen Ordner und `dango file.rs` eine Datei. Dango ersetzt dort nie eine Datei, die es nicht selbst geschrieben hat.

## Erste Schritte

1. **Öffne einen Ordner** mit ⌘O oder `dango <folder>`. Beim ersten Mal fragt Dango, ob du ihm vertraust (siehe [Vertrauen](#vertrauen)).
2. **Die Seitenleiste** wechselt zwischen Arbeitsbereichen, Dateien (⌘1), Suche (⌘2), Agenten (⌘3), Software Factory (⌘9), Git (⌘4), Tests (⌘5), Debuggen (⌘6), Container (⌘8) und CI (⌘7); ein Rechtsklick blendet aus, was du nicht brauchst, und ⌃⌘S klappt die Seitenleiste weg.
3. **Jedes Dokument ist ein Tab** im Fenster, mit den eigenen Tabs von macOS. Das „+“ am Ende der Tableiste und ⌘T bieten eine neue Datei, ein Terminal, den Browser und jeden installierten Agenten an, auch in einem eigenen Git-Worktree; hältst du das „+“ gedrückt, erscheint dasselbe als Menü. **Darstellung › Bereiche** teilt einen Tab nach rechts (⌃⌘T) oder nach unten (⌃⌥⌘T).
4. **Schnell öffnen** mit ⌘P findet Dateien und mit `#` die Symbole des Projekts; ⇧⌘F sucht und ersetzt im Projekt.
5. **Sprich mit einem Agenten** in einem AI-Tab. ⌘Esc bringt den Tastaturfokus in sein Nachrichtenfeld und zurück.
6. **Einstellungen** mit ⌘, enthalten die Seiten Allgemein, Terminal, CI, Agenten, Software Factory, Eigener Agent, Sprachserver, Diktat und Vorhersage.

In der Symbolleiste stehen Zurück und Vorwärts durch die Stellen, an denen du gearbeitet hast (⌃- und ⌃⇧-), der Branch, Knöpfe für ein neues Terminal, einen AI-Thread und einen Browser-Tab, Rechts teilen und Unten teilen, das Eingabefeld des Terminals, Schnell öffnen und die Aktivitätsübersicht, die alles zeigt, was läuft. Der erste Tab eines Arbeitsbereichs ist seine Startseite, mit Branch, Änderungen und CI-Zustand des Projekts und den letzten Sitzungen zum Fortsetzen. **Daneben öffnen** im Kontextmenü einer Datei zeigt ein zweites Dokument neben dem ersten. Nach einem Neustart oder Absturz kommt jedes Fenster mit seinen Tabs zurück, Editoren mit ungesichertem Text mit diesem Text. Bilder, Audio, Video, Schriften und Office-Dokumente öffnen in einem Tab über Quick Look, PDFs über PDFKit.

## Arbeitsbereiche

Das Panel „Arbeitsbereiche“ oben in der Seitenleiste listet die Projekte eines Fensters. Ein Klick wechselt zu einem, während die anderen weiterlaufen, und ein Punkt zeigt einen Arbeitsbereich, dessen Agenten arbeiten oder auf dich warten. Ziehe Zeilen, um sie umzuordnen; das Kontextmenü benennt einen Arbeitsbereich um, zeigt ihn im Finder, kopiert seinen Pfad oder entfernt ihn, und das „+“ bietet die letzten Ordner und **Entfernter Rechner …** an. Ein Ordner, den du öffnest, kommt ins vordere Fenster, **Fenster › Neuer Arbeitsbereich …** fügt einen hinzu, und ⌃⌘] und ⌃⌘[ wechseln zum nächsten und vorherigen. Beim Start kommen die Fenster mit ihren Arbeitsbereichen zurück. **Einstellungen › Allgemein › Arbeitsbereiche in der Seitenleiste** schaltet das ab, und jeder Ordner bekommt wieder ein eigenes Fenster.

### Entfernte Arbeitsbereiche

**Entfernter Rechner …** im Panel „Arbeitsbereiche“ oder **Ablage › Ordner auf entferntem Rechner öffnen …** öffnet einen Ordner auf einem Server per SSH. Dango nutzt das `ssh` des Systems mit deiner Konfiguration und deinen Schlüsseln und installiert nichts auf dem Server. Die Zeile zeigt das Konto, den Ordner und ob die Verbindung steht; ihr Kontextmenü verbindet neu, trennt oder bearbeitet die Verbindung, und nach einem Neustart verbindet sich der Arbeitsbereich wieder.

- **Auf dem Server:** Terminals, Agenten, Sichern, Anlegen, Umbenennen und Löschen von Dateien sowie Git mit Status, Vormerken, Commits, Stashes und Push. Der Debugger läuft dort für Go, Node.js, Python und Rust (Rust braucht LLDB auf dem Server).
- **Auf dem Mac:** eine schreibgeschützte Kopie des Ordners, die die Dateiliste, die Suche, Schnell öffnen, die Vorschau und die Sprachserver lesen. Nur Dangos Spiegelung schreibt hinein.
- **Wenn du es willst:** Tests, Prettier, Docker, weitergeleitete Ports, CI, Sicherungspunkte und Agenten starten auf dem Server erst nach **Auf dem Server ausführen …**, weil sie dort den Code des Projekts ausführen.

## AI-Agenten

| Agent | Wie er läuft | Was er braucht |
|---|---|---|
| Claude | der Befehl `claude`, direkt über sein stream-json-Protokoll angesprochen | `claude` installiert und angemeldet; Dango sucht im `PATH` der Login-Shell, in `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` und `/usr/local/bin`. Die Anmeldung geschieht nur in `claude` selbst |
| Codex | `codex-acp` über das Agent Client Protocol (ACP) | Node.js und npm; Dango installiert das festgelegte Paket auf Nachfrage |
| Antigravity | `agy acp` | dein eigenes `agy` im `PATH` oder der festgelegte Download, installiert auf Nachfrage |
| OpenCode | `opencode acp` | dein eigenes `opencode` im `PATH` oder der festgelegte Download, installiert auf Nachfrage |
| Weitere ACP-Agenten | aus dem ACP-Register, das nur auf Nachfrage geladen wird | was der Eintrag im Register nennt; Einträge ohne Prüfsumme installieren erst, nachdem du bestätigt hast |
| Eigener Agent | in die App eingebaut, mit Werkzeugen für Dateien, Suche, Befehle, Diagnosen und Webabrufe | ein API-Schlüssel für Anthropic, OpenAI, Google Gemini oder OpenRouter, im Schlüsselbund aufbewahrt; Ollama oder LM Studio auf diesem Mac ohne Schlüssel; jeder Server mit der API von OpenAI oder Anthropic |

**Einstellungen › Agenten** zeigt, welche Agenten dieser Mac hat, installiert die anderen und ihre Updates und öffnet das ACP-Register. Agenten, die Dango installiert, sind auf erprobte Versionen festgelegt und gegen ihre veröffentlichten Prüfsummen geprüft (npm integrity oder SHA-256); Dango führt keine unversionierten `npx`-Pakete aus.

### Die Zeitleiste

Jeder Agent arbeitet in einem AI-Tab mit derselben Zeitleiste: Antworten, Werkzeugaufrufe mit ihrer Ausgabe, Freigabe-Anfragen, Rückfragen, Pläne zum Annehmen und Kommentieren (⌥⌘K), To-dos, Subagenten und Hintergrundaufgaben. Zwei Knöpfe im Kopf des Tabs listen die laufenden Subagenten und Hintergrundprozesse. Erwähne eine Datei, `@terminal` oder `@browser`, um dem Agenten ihren Inhalt mitzugeben. Ein grüner Punkt am Tab zeigt eine arbeitende Sitzung, ein roter eine, die auf dich wartet, und eine Mitteilung meldet, wenn eine Sitzung fertig ist oder wartet, während du woanders bist. Bei Claude zeigt die Statuszeile den Kontext und die Nutzung.

### Freigaben und Modi

Neue Threads beginnen im Modus „Manuell“: Der Agent fragt, bevor er Dateien ändert oder Befehle ausführt. Für zerstörerische Git-Befehle (`push --force`, `reset --hard`, `clean -fd`) bietet Dango kein „Immer erlauben“ an. Der eigene Agent hält seine „Immer erlauben“-Regeln je Projekt, listet sie unter **Einstellungen › Eigener Agent** und fragt bei zerstörerischen Git-Befehlen jedes Mal, was auch gespeichert ist; Claude und die ACP-Agenten halten solche Regeln in ihrer eigenen Konfiguration. Mit „Alles erlauben“ und ohne Sandbox zeigt der Thread eine dauerhafte Warnung.

### Sicherungspunkte und Worktrees

Vor jedem Prompt legt Dango einen Sicherungspunkt an, als Commit unter `refs/ide-checkpoints/` im Repository des Projekts oder in einem eigenen Ordner für ein Projekt ohne Git; ein normaler Push oder Fetch nimmt sie nie mit. Was ein Agent geändert hat, lässt sich je Nachricht prüfen und zurückspulen. Ein Thread kann in einem eigenen Git-Worktree arbeiten: Das Git-Panel zeigt, was er geändert hat, und übernimmt die Arbeit per Merge oder Cherry-Pick.

### Werkzeuge für Agenten

Die Agenten deiner Threads bekommen beim Start die eigenen Werkzeuge von Dango, über einen lokalen MCP-Server namens `dango`; ihre Konfigurationsdateien bleiben, wie sie sind. Mit ihnen kann ein Agent

- andere Threads lesen, auch frühere und was sie geändert haben, Terminals, CI-Läufe, Aufträge und was von deinen Abos noch übrig ist, sehen, was du geöffnet und ausgewählt hast, dir eine Datei oder einen Diff zeigen und dir eine Mitteilung schicken;
- andere Agenten in eigenen Tabs starten, höchstens drei gleichzeitig, sie verfolgen und stoppen. Ein so gestarteter Agent arbeitet in dem Modus, der dem des startenden Agenten am nächsten kommt, und kann selbst keine weiteren starten. **Alle stoppen** im Panel „Agenten“ stoppt sie zusammen;
- Definitionen, Verwendungen, Aufrufer, Typen, Implementierungen, Dokumentation und Probleme finden, mit den Sprachservern, die Dango installiert hat (läuft keiner, startet der passende), projektweit umbenennen, formatieren und Dateien samt ihrer Importe verschieben;
- deine Tests im Panel „Tests“ ausführen und den Debugger nutzen: Haltepunkte, Einzelschritte, Variablen und Ausdrücke, in einer Sitzung, der du zusiehst;
- einen eigenen Browser mit bis zu acht Tabs und ohne deine Anmeldungen nutzen: Er liest Seiten, klickt, zieht, tippt, füllt Formulare aus, beantwortet Dialoge, lädt Dateien hoch und herunter, führt JavaScript aus, liest die Konsole und die Netzwerkanfragen, beantwortet Anfragen an Stelle des Servers und zeigt eine Seite in anderer Größe, dunkel oder wie der Browser eines iPhones. Er nimmt Bilder der Seite auf, ganz oder von einem einzelnen Element, und sichert PDFs. Ein Agent in einem entfernten Arbeitsbereich öffnet dort das `localhost` seiner eigenen Maschine;
- Terminals öffnen, in sie tippen und sie schließen, committen, pushen, CI-Jobs erneut ausführen, Aufträge steuern und Automationen einrichten.

Lesen im eigenen Projekt des Agenten fragt nichts. Das Starten von Agenten, das Ausführen von Tests und Programmen, das Lesen eines anderen Projekts und jede Website außerhalb dieses Macs fragen einmal je Projekt, und eingebettete Seiten anderer Websites bleiben leer, bis ihre Website erlaubt ist; Terminals, Commits, Pushes, CI, Aufträge, Automationen und jeder Upload auf eine Website fragen jedes Mal. Hochgeladen werden nur Dateien des Projekts oder aus dem eigenen Ordner des Browsers, und keine, die nach Schlüsseln oder Passwörtern aussehen. Kein Werkzeug beantwortet Freigabe-Anfragen, nimmt Aufträge ab, vertraut einem Ordner oder ändert Sicherheitseinstellungen. Was du erlaubt hast, kannst du unter **Einstellungen › Agenten** zurücknehmen, wo sich auch die Werkzeuge abschalten lassen, Browser, Sprachserver sowie Tests mit Debugger getrennt.

Claude, Codex, OpenCode und Antigravity können die Werkzeuge auch aus jedem anderen Terminal nutzen: Dango fragt einmal, ob es sich bei ihnen eintragen soll, über ihren eigenen Befehl `mcp add`, und jeder hat seinen Schalter auf derselben Seite.

### Einen Thread weitergeben

**Weitergeben an** im Kopf eines Threads, im Kontextmenü des Panels „Agenten“ und im Hinweis auf ein erreichtes Limit öffnet einen Tab mit einem anderen Agenten im selben Ordner. Er bekommt die Aufgabe, einen gekürzten Verlauf und die geänderten Dateien als erste Nachricht und macht weiter. Der bisherige Agent muss dabei nicht helfen, deshalb geht das auch an seinem Limit; sein Thread bleibt und sagt, wer übernommen hat. Ein Agent, den du darum bittest, kann seine Aufgabe selbst weitergeben, mit einer eigenen Zusammenfassung.

### Konten

**Einstellungen › Agenten › Mehrere Konten verwenden** fügt der Symbolleiste ein Kontomenü hinzu. Es wechselt zwischen deiner eigenen Anmeldung bei `claude` oder `codex`, weiteren Abos, jedes mit `claude auth login` oder `codex login` in einem eigenen Konfigurationsordner angemeldet, und API-Schlüsseln, die im Schlüsselbund bleiben. Das Menü zeigt die Fünf-Stunden- und Wochenlimits jedes Abos, und neue Sitzungen und Aufträge nutzen das Konto, das du gewählt hast.

## Software Factory

Die Software Factory (⌘9) führt Aufträge aus: ein Ziel mit Kriterien, die sich prüfen lassen, von Hand geschrieben oder mit **Als Auftrag übernehmen** im CI-Panel aus einem Issue übernommen. **Ablage › Neuer Auftrag …** öffnet einen Entwurf, der Dateien, Bilder und Text aufnimmt, die zuerst auf Secrets geprüft werden. Mit Planung schreibt ein Planer die Spezifikation, stellt dir vielleicht Fragen oder teilt das Ziel in zwei bis acht Teilaufträge, und du gibst sie frei; direkt fängt der Builder sofort an. Ein Einzelauftrag ist der leichte Weg für Kleines: ein Agent ohne Planer und Prüfer, Kriterien nur, wenn du magst, danach die Prüfungen des Projekts und deine Abnahme. Agenten in festen Rollen, Planer, Builder, Prüfer und Helfer, arbeiten in einem eigenen Git-Worktree, und die Prüfungen des Projekts und der Prüfer laufen, bevor du das Ergebnis siehst.

Der Tab des Auftrags zeigt, was gerade läuft, den Diff mit Übernehmen und Verwerfen je Abschnitt und den Prüfbericht. Du nimmst das Ergebnis ab, und erst dann wird es gemergt; auf Wunsch pusht die Factory den Branch, öffnet einen Pull Request oder Merge Request und kommentiert das Issue, nachdem gitleaks kein Secret gefunden hat. Der erste Auftrag in einem Projekt richtet die Factory mit einem Probelauf ein, und nur ein grüner schreibt `.dango/factory.toml`. **Einstellungen › Software Factory** legt das Budget je Auftrag fest, wie viele gleichzeitig laufen und ob angehaltene nach einem Neustart weiterlaufen.

## Automation

Das Panel „Automation“ zeigt, was im Projekt von selbst läuft, jeweils mit Schalter, nächstem Termin und Ergebnis des letzten Laufs. Ein Klick öffnet einen Tab, in dem du die Automation einrichtest, sofort ausführst und ihre letzten 30 Läufe nachliest. Eine Automation ist eines von vier Dingen:

- **ein Prompt** an einen Agenten in einem eigenen Tab, in dem Freigabemodus, den du wählst;
- **ein Skript** mit der Umgebung deiner Login-Shell;
- **ein Auftrag** der Software Factory, als Einzelauftrag oder mit Planer und Prüfer; solange der vorige offen ist, entsteht kein weiterer;
- **freigegebene Issues** von GitHub, GitLab, Forgejo oder Gitea, je Lauf bis zu der Zahl, die du festlegst, jedes als Einzelauftrag.

Sie läuft alle paar Minuten, an Wochentagen, einmal im Monat oder ein einziges Mal. Ausgeführt wird sie von Dango Server, auf diesem Mac oder auf dem Server eines entfernten Arbeitsbereichs; Dango selbst darf dabei beendet sein. Hat der Mac einen Termin verschlafen, holt er ihn beim Aufwachen einmal nach. Jeder Lauf hat eine Höchstdauer, eine Automation schaltet sich nach drei Fehlläufen in Folge selbst aus, und **Alle pausieren** hält alle Termine des Servers an.

Was dich braucht, steht oben im Panel unter **Wartet auf dich**: Rückfragen, Änderungen zur Abnahme, Fehler und Befunde. Ein Agent, der nichts zu melden hat, bleibt still.

**Ein Issue wird erst umgesetzt, wenn ein Maintainer es freigegeben hat.** Entweder gibst du es im Panel frei, nachdem du seinen Text gelesen hast, oder ein Label auf GitHub oder GitLab gilt als Freigabe, wenn du das für das Projekt erlaubst. Dango prüft dann, wer das Label gesetzt hat, ob diese Person jetzt Maintainer oder höher ist und ob Titel und Text seitdem unverändert sind; lässt sich eines davon nicht feststellen, wartet das Issue auf deinen Klick. Kommentare werden nie gelesen, und nichts geht an das Repository, bevor du es abgenommen hast. Skripte und Prompts laufen mit deinen Rechten und ohne Sandbox; für Arbeit an fremdem Text nimm einen Auftrag.

## iPhone-App

Die iPhone-App zeigt die Arbeitsbereiche all deiner Macs mit ihren Terminals, Agenten-Threads und Aufträgen und beginnt mit dem, was dich braucht: Fragen von Agenten, Aufträge, die an einer Freigabe warten, fehlgeschlagene Pipelines und Terminals. Vom Telefon aus kannst du:

- **einem Agenten-Thread folgen,** einen Prompt schicken, seine Fragen und Freigabe-Anfragen beantworten, ihn stoppen oder einen neuen beginnen und je Sicherungspunkt ansehen, was er geändert hat, mit dem Diff und einem Zurückspulen;
- **aus einer Mitteilung antworten:** Wartet ein Agent auf eine Freigabe, trägt die Mitteilung Erlauben und Ablehnen;
- **Git und CI ansehen,** in einem vertrauten Ordner committen und pushen, fehlgeschlagene Jobs neu starten oder einen Agenten sie beheben lassen;
- **die letzten Zeilen eines Terminals lesen,** den laufenden Befehl stoppen, einen Befehl eingeben, wenn die Shell wartet, und ein neues Terminal öffnen;
- **Aufträgen der Software Factory folgen** und sie freigeben;
- **die Dateien durchsehen,** Textdateien bis 256 KB lesen und bearbeiten, neue anlegen und Bilder, PDFs, Audio, Video und Dokumente bis 20 MB in der Vorschau ansehen;
- **mit der App sprechen** über die Realtime API von OpenAI mit deinem eigenen Schlüssel, etwa im Auto über Bluetooth, und ins Nachrichtenfeld eines Threads diktieren. Eine Minute Gespräch kostet etwa 2 bis 5 Cent. Commits, Pushes, Zurückspulen und das Abnehmen eines Auftrags gibt es nicht per Sprache, und eine Freigabe wird erst erteilt, nachdem die App sie vorgelesen und du Ja gesagt hast.

Einen eigenen Server von Dango gibt es nicht: Mac und Telefon tauschen ihren Zustand und ihre Befehle über die private iCloud-Datenbank deines Apple Accounts aus. Schalte **Einstellungen › Allgemein › iPhone › Mit der iPhone-App verbinden** auf jedem Mac ein, den du sehen willst; solange es aus ist, schreibt dieser Mac nichts in iCloud. Die Agenten laufen weiter auf dem Mac, deshalb muss er wach sein: Ein Befehl an einen Mac, der schläft, wartet bis zu zehn Minuten, und die App sagt, wenn ein Mac nicht antwortet. Dateien außerhalb des Projekts und Secrets wie `.env` gehen nie aufs Telefon.

### Die App auf dein iPhone bringen

Im App Store ist die App noch nicht. Bis dahin kommt sie nur aus dem Quellcode gebaut auf ein iPhone, signiert vom Apple-Entwicklerteam, dem Dangos iCloud-Container gehört, damit sie mit dem veröffentlichten Dango sprechen kann:

1. Richte den Mac wie unter [Aus dem Quellcode bauen](#aus-dem-quellcode-bauen) ein, mit installiertem Xcode und rustup, das die iOS-Ziele hinzufügt, die `rust-toolchain.toml` nennt.
2. Das Apple-Development-Zertifikat des Teams muss die einzige Identität „Apple Development“ im Anmelde-Schlüsselbund sein.
3. Das iPhone muss im Entwicklungsprofil des Teams registriert sein, `assets/provisioning/companion-development.mobileprovision`; ein Telefon zu registrieren heißt ein neues Profil im Repository.
4. Schalte auf dem iPhone **Einstellungen › Datenschutz & Sicherheit › Entwicklermodus** ein, verbinde es einmal per Kabel mit dem Mac und vertraue dem Mac.
5. Führe `cargo xtask companion --device` aus. Es baut die App, signiert sie, installiert sie auf dem ersten gekoppelten iPhone und startet sie.
6. Schalte in Dango auf dem Mac **Mit der iPhone-App verbinden** ein; für die Sprachsteuerung gib deinen OpenAI-Schlüssel in den Einstellungen der App ein, wo er im Schlüsselbund des Telefons bleibt.

Ohne das Zertifikat des Teams läuft die App trotzdem im iPhone-Simulator: `cargo xtask companion --demo --show` startet sie mit Beispieldaten.

## Editor

- **Syntaxfarben, Zeilennummern und Änderungsmarken** gegenüber dem letzten Commit, Suchen und Ersetzen, Schnell öffnen (⌘P) und Projektsuche (⇧⌘F).
- **Die Einrückung** folgt der Datei und `.editorconfig`: Tabs oder Leerzeichen, automatische Einrückung, Klammerpaare.
- **Mehrere Einfügemarken:** ⌥-Klick, ⌥-Ziehen für eine Spalte, ⌃⇧↑ und ⌃⇧↓, ⌘D für das nächste Vorkommen. **Auswahl erweitern** (⌃⇧⌘→) und **Auswahl verkleinern** (⌃⇧⌘←) vergrößern und verkleinern die Auswahl entlang der Struktur des Codes.
- **Befehlspalette** (⇧⌘P) findet jeden Befehl der Menüs nach seinem Namen.
- **Faltung** (⌥⌘← und ⌥⌘→, mit ⇧ für alles), Kommentar umschalten (⌘/), Gehe zu Zeile (⌃G), sichtbare Leerzeichen und Zeilenumbruch (⌥Z). Für Rust, Go, TypeScript, JavaScript, Python und JSON funktionieren Faltung, Gliederung, Pfadleiste und Sticky Scroll ohne Sprachserver.
- **Dateien behalten ihre Kodierung**, Byte-Order-Mark und Zeilenenden. Ändert sich eine Datei auf der Platte, lädt der Editor sie neu, solange er keinen ungesicherten Text hat; sonst bietet ein Balken die Unterschiede und das Zusammenführen an. Eine Datei ab 20 MB oder mit einer Zeile über 10.000 Zeichen öffnet schreibgeschützt mit einem Hinweis.
- **Vorhersagen beim Tippen.** Während du tippst, erscheint ein Vorschlag in grauer Schrift, und Tab übernimmt ihn. Er kommt von GitHub Copilot oder von einem lokalen Modell in Ollama oder LM Studio, je nach Wahl unter **Einstellungen › Vorhersage**; ein lokales Modell lässt deinen Code auf diesem Mac.
- **Minimap und Sticky Scroll** (Menü Editor): ein schmales Bild der ganzen Datei neben dem Text, und die Kopfzeilen der Blöcke, in denen die oberste Zeile steht, über ihr festgehalten.
- **Diagnosen am Zeilenende** (Menü Darstellung): die schwerste Meldung jeder Zeile nach einer Sekunde Ruhe, mit einem Symbol für ihren Schweregrad.
- **Live-Vorschau statischer Seiten:** Editor › Im Browser-Tab öffnen liefert die Seiten eines vertrauten Ordners aus Dango selbst aus und lädt den Tab neu, wenn eine Datei gesichert wird.
- **Prettier** formatiert JavaScript, TypeScript, CSS, HTML, Markdown und mehr, wo das Projekt es einrichtet, mit dem eigenen `node_modules/.bin/prettier` des Projekts; die Einstellung `formatter` wählt den Formatierer je Sprache.
- **Vim-Modus** (Editor › Vim-Modus): Normal-, Einfüge-, Visual- und Ersetzen-Modus, Zähler, Operatoren mit Bewegungen und Textobjekten, `.`, Register, Marken und Makros. `u` und ⌃R nutzen das Widerrufen des Editors, und ein Einfügedurchgang ist ein Schritt. `"+` und `"*` sind die Zwischenablage; die Einstellung `vimClipboard` macht auch das unbenannte Register zur Zwischenablage. `/`, `?`, `n`, `N`, `*`, `:s` und `:%s` suchen mit den regulären Ausdrücken von Rust, nicht mit Vims Mustern: kein `\v`, und `\b` statt `\<` und `\>`. Ex-Befehle sind `:w`, `:q`, `:wq`, `:x`, `:noh` und `:<line>`. Im Normal-Modus nimmt Vim ⌃G dem Gehe zu Zeile weg.
- **Abgleich der Einstellungen** über einen Ordner in iCloud Drive (**Einstellungen › Allgemein**): Deine Einstellungen und Tastaturkurzbefehle folgen dir auf deine anderen Macs; Pfade, lokale Adressen und Einwilligungen bleiben auf jedem für sich.

## Sprachserver

Go, Rust, TypeScript und JavaScript, Python, C, C++ und Objective-C, Swift, PHP, Ruby, C#, Java, Shell-Skripte, JSON, YAML, CSS, HTML, TOML, Markdown und Lua, dazu eigene Server unter **Einstellungen › Sprachserver**. Dango installiert einen Server auf Nachfrage in seinen eigenen Werkzeugordner und nutzt das `tsc` eines TypeScript-Projekts, wenn es als Sprachserver dienen kann.

Was sie bringen: Diagnosen (⌘' und ⇧⌘' springen zwischen ihnen), Hover (⌃⌘I), Vervollständigung (⌥Esc), Signaturhilfe, Gehe zu Definition (⌃⌘J), Typdefinition und Implementierung, Referenzen (⌃⇧⌘F), Aufruf- und Typhierarchie (⌃⇧⌘H), Umbenennen (⌃⌘E), Formatieren (⌥⇧F), semantische Farben, Faltung und die Gliederung (⇧⌘O); Typen und Parameternamen in der Zeile; Schnellkorrekturen und Refactorings hinter einer Glühbirne (⌥⌘A); die Symbole des Projekts mit ⌥⌘O.

Neben dem eigenen Server einer Datei prüft ESLint das JavaScript und TypeScript von Projekten, die es nutzen, mit seinen Schnellkorrekturen, und die Kürzel von Emmet erscheinen in der Vervollständigung für HTML, CSS und JSX. Dango installiert beide auf Nachfrage; unter **Einstellungen › Allgemein** behebt es die Probleme von ESLint beim Sichern, wenn du willst.

## Tests

Das Panel „Tests“ listet die Tests eines Ordners nach Paket und Datei mit ihrem Zustand: `cargo test` oder cargo-nextest, Go, pytest, Vitest und Jest. Ein Symbol an jedem Test in der Spalte der Zeilennummern führt ihn aus, ⌥-Klick debuggt ihn, und ein fehlgeschlagenes Assert markiert seine Zeile. Das Menü „Debuggen“ führt den Test an der Einfügemarke aus (⌃⌥⌘U), die letzten Tests noch einmal (⌃⌥⌘G) oder alle, und debuggt den Test an der Einfügemarke. Tests laufen nur in vertrauten Ordnern, weil sie den Code des Projekts ausführen; `cargo test` listet seine Tests erst, wenn du darum bittest, denn das Auflisten baut jedes Testprogramm.

## Debugger

Haltepunkte, auch mit Bedingungen und als Logpunkte, Schrittbetrieb, Threads mit ihrer Aufrufliste, Variablen und überwachte Ausdrücke im Inspektor (⌥⌘I), Werte neben dem Code, solange das Programm angehalten ist, und eine Debug-Konsole, die im angehaltenen Frame auswertet.

| Sprache | Debug-Adapter |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` aus den Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | der JavaScript-Debugger, auf Node.js |
| Python | debugpy |

Die `.vscode/launch.json` eines Projekts wird gelesen. Das Menü „Debuggen“ nutzt die Kürzel von Xcode: ⌘\\ setzt einen Haltepunkt, ⌘Y schaltet alle ein oder aus, ⌃⌘Y fährt fort, F6, F7 und F8 springen über, hinein und heraus, ⌘. stoppt.

## Terminal

Terminals öffnen sich als Tabs (**Ablage › Neues Terminal**, ⌃\`) mit der Login-Shell und ihrer Umgebung. Das Terminal ist das von [Tapa](https://github.com/sventmueller/tapa), mit eigenem VT-Kern, gezeichnet mit Metal: xterm und VT520 mit dem Kitty-Tastaturprotokoll, Links über OSC 8, synchronisierte Ausgabe, Truecolor und Mausmeldungen, in der Textgröße des Editors und den hellen und dunklen Farben von Tapa. Seine Shell-Integration für zsh, bash und fish richtet sich selbst ein, ohne deine Konfigurationsdateien anzufassen, und geht mit, wenn du per `ssh` auf einen anderen Rechner gehst. Nach einem Neustart kommt ein Terminal als neue Shell in dem Ordner zurück, in dem es war, nur in vertrauten Ordnern; was es zeigte, kommt nicht zurück.

- **Befehlsblöcke.** Jeder Befehl und seine Ausgabe bilden einen Block. ⌘↑ und ⌘↓ springen zwischen den Prompts. **Block auswählen** (⇧⌘A), **Ausgabe kopieren** (⌥⌘C), **Ausgabe sichern …** (⌥⌘S) und **Block ein-/ausklappen** (⇧⌘↩) wirken auf den aktuellen Block; **Lesezeichen setzen/entfernen** (⇧⌘M) markiert eine Zeile, und ⇧⌘↑ und ⇧⌘↓ springen zwischen Lesezeichen. Ist **Befehle als Blöcke markieren** an, zeigt ein Balken am Rand jeden Block, fehlgeschlagene Befehle werden markiert, der laufende Befehl bleibt oben, während seine Ausgabe scrollt, und Knöpfe über dem Block unter dem Zeiger zeigen seinen Status, seine Dauer und dieselben Aktionen.
- **Block an Agent übergeben** (Menü „Bearbeiten“ und Kontextmenü des Terminals) öffnet einen neuen AI-Tab mit der Befehlszeile und der Ausgabe des aktuellen Blocks als Fremder Inhalt im Anhang (siehe [Vertrauen](#vertrauen)) und einem Entwurf, der nach der Ursache fragt, wenn der Befehl fehlgeschlagen ist, wie es das Log eines fehlgeschlagenen CI-Jobs tut. Ein Kürzel hat es erst, wenn du `terminal.blockToAgent` in `keybindings.json` eines gibst.
- **Das Eingabefeld.** **Darstellung › Eingabefeld ein-/ausblenden** (⌘I) macht die Befehlszeile zu einem Textfeld unten im Terminal, darüber der Ordner und der Git-Branch; neue Terminals folgen deiner letzten Wahl. Return schickt das ganze Feld an die Shell. Es braucht die Shell-Integration und tritt für Vollbildprogramme wie vim, htop oder claude zur Seite.
- **Vorschläge** erscheinen grau direkt hinter dem, was du tippst, im Eingabefeld und ohne es: aus deinem Verlauf, mit dem Ordner, dem Branch und dem Exit-Code, mit denen jeder Befehl lief, aus Beschreibungen von mehr als 700 Befehlszeilenwerkzeugen und aus dem Projekt, etwa Git-Branches, docker-Container, `package.json`-Skripte und Ziele von make, just und cargo. → übernimmt einen Vorschlag; Tab ergänzt und öffnet bei mehreren Kandidaten ein Menü, das sich beim Tippen filtert. Bevor du tippst, kann das Feld den Befehl vorschlagen, der üblicherweise als Nächstes kommt. Befehle werden nach ihren Teilen eingefärbt, und einer, den deine Shell nicht ausführen kann, bekommt eine gestrichelte rote Unterstreichung. Vorschläge nutzen nie das Netz und starten Programme nur aus dem `PATH` der Login-Shell.
- **Suchen** (⌘F, ⌘G und ⇧⌘G, während ein Terminal den Fokus hat) durchsucht den ganzen Verlauf, mit regulären Ausdrücken, Groß- und Kleinschreibung und ganzen Wörtern, und zählt die Treffer; der Rollbalken markiert die Treffer, die Prompts und die fehlgeschlagenen Befehle.
- **Auswählen und Kopieren.** Ein Doppelklick wählt eine URL, einen Pfad, einen Hash oder eine IP-Adresse als Ganzes aus, und Ziehen mit ⌥ wählt ein Rechteck aus. **Auswahl mit der Tastatur** (⇧⌘C) bewegt eine Auswahl mit den Tasten von Vim, **Mit Formatierung kopieren** (⇧⌥⌘C) behält Farben und Stile. Ein Programm darf über OSC 52 nur kopieren, solange sein Terminal den Tastaturfokus hat, und das Terminal meldet es; kein Programm liest die Zwischenablage.
- **Einsetzen.** Text, der an seinem Zeilenumbruch einen Befehl ausführen würde oder Steuerzeichen enthält, erscheint zuerst in einem Sheet, es sei denn, das Programm liest ihn als Bracketed Paste. Ein eingesetztes Bild geht an einen Coding-Agenten, der im Terminal läuft und es selbst aus der Zwischenablage liest, sonst wird der Pfad einer Kopie eingesetzt, die bei den Caches liegt; über `ssh` sagt das Terminal, warum es das nicht tut. Auf ein Terminal gezogene Dateien, Bilder eingeschlossen, kommen als Pfade in Anführungszeichen an; ein Bild, das von anderswo kommt, etwa aus einer Webseite, nimmt den Weg eines eingesetzten.
- **Bilder.** Programme können Bilder mit dem Grafikprotokoll von Kitty, Animationen eingeschlossen, mit Sixel und den Inline-Bildern von iTerm2 zeigen.
- **Links.** ⌘-Klick öffnet eine Webadresse im Browser-Tab, einen `mailto:`-Link in Mail und einen Dateinamen, auch mit Zeile und Spalte, im Editor von Dango; Links werden auch ohne OSC 8 erkannt. Links anderer Art öffnen sich nicht.
- **Entwicklungsserver.** Startet ein Programm im Terminal einen Entwicklungsserver, nennt eine Leiste über dem Terminal seine Adresse, und **Im Browser-Tab öffnen** öffnet ihn dort.
- **Mitteilungen und Fortschritt.** Die Glocke und eine Mitteilung, um die ein Programm bittet (OSC 9 und OSC 777), setzen den roten Punkt auf den Tab des Terminals, solange du es nicht siehst; liegt eine andere App vorne, geht die Mitteilung auch an macOS, und ein Klick darauf holt das Terminal zurück. Fortschritt, den ein Programm meldet (OSC 9;4), erscheint als Ring auf seinem Tab und als Balken auf dem Dock-Symbol.
- **Sichere Tastatureingabe** (**Dango › Sichere Tastatureingabe**) hindert andere Apps daran mitzulesen, was du in ein Terminal tippst; sie schaltet sich auch von selbst ein, solange ein Programm nach einem Passwort fragt.
- **Tasten.** ⌘K leert das Terminal (**Bearbeiten › Terminal leeren**); ⌃C und Esc gehen an das Programm darin. Die Befehle des Terminals stehen in den Menüs „Bearbeiten“ und „Darstellung“, und ihre Kürzel wirken nur, solange ein Terminal den Tastaturfokus hat, sodass ⌘I, ⌘↑ oder ⌘F im Editor ihre Bedeutung behalten. Das Kontextmenü öffnet außerdem ein **Neues Terminal hier** und schließt das Terminal mit **Bereich schließen**.

**Einstellungen › Terminal** schaltet das Eingabefeld für neue Terminals, seine Vim-Tasten, die Vorschläge, das Einfärben der Befehle, das Unterstreichen unbekannter Befehle, die Befehlsblöcke, das sofortige Kopieren der Auswahl, das Vorab-Zeigen mehrzeiligen Einsetzens und ⌥ als Meta-Taste.

## Browser

Ein Browser-Tab mit Adressfeld (⌘L), Zurück und Vor (⌘[ und ⌘]), Neu laden (⌘R), Suche, Downloads mit Rückfrage und dem Web-Inspector. `@browser` gibt die Seite einem Agenten mit, gekennzeichnet als fremder Text. Ein Agent, der selbst Seiten öffnet, tut das in einem eigenen Tab, dessen Cookies und Speicher nur im Arbeitsspeicher liegen (siehe [Werkzeuge für Agenten](#werkzeuge-für-agenten)).

## Git

Das Git-Panel merkt ganze Dateien oder einzelne Abschnitte vor und verwirft sie, committet, committet und pusht oder synchronisiert, wechselt und erstellt Branches, hält Stashes, löst Merge-Konflikte und zeichnet einen Graph der letzten Commits. Blame zeigt, wer die Zeile am Cursor zuletzt geändert hat, oder eine Spalte für die ganze Datei. Ein Knopf schreibt die Commit-Nachricht per AI; der Diff geht erst hinaus, wenn gitleaks darin kein Secret gefunden hat, und jeder Commit wird ebenso auf Secrets geprüft.

## CI

GitHub Actions und GitLab CI, auch GitHub Enterprise Server und selbst betriebenes GitLab:

- Läufe, Jobs und Logs des aktuellen Branches;
- fehlgeschlagene Jobs, einen einzelnen Job oder, bei GitHub, einen ganzen Lauf neu starten; manuelle Jobs starten oder wartende Deployments freigeben; eine neue Pipeline oder einen von Hand startbaren Workflow starten; abbrechen;
- die offenen Pull Requests bzw. Merge Requests und die Issues, die im Browser-Tab öffnen;
- das Log eines fehlgeschlagenen Jobs, einem Agenten übergeben, gekennzeichnet als fremder Text.

Das Token kommt aus dem Schlüsselbund, von `gh` oder `glab`, aus der Umgebung der Login-Shell oder ist eines, das du unter **Einstellungen › CI** eingibst.

## Container

Das Panel „Container“ zeigt die Compose-Projekte von Docker mit ihren Diensten, einzelne Container, Images und Volumes und folgt den Ereignissen von Docker, während sie geschehen. Eine Compose-Datei des Ordners erscheint als Projekt, schon bevor einer ihrer Container existiert. Container starten, stoppen und starten neu; ihre Logs und eine Shell öffnen sich in Terminal-Tabs, und ein veröffentlichter Port öffnet sich im Browser-Tab. Das Löschen eines Containers, eines Images oder eines Volumes und das Aufräumen ungenutzter Daten fragen vorher nach. Die Compose-Befehle up, down und pull laufen nur in vertrauten Ordnern, weil Compose baut und ausführt, was das Projekt beschreibt. Das Menü des Panels wählt den Docker-Kontext für das Fenster, ohne den deiner Shells zu ändern; dieselben Befehle stehen im Menü „Container“. Das Panel braucht die Befehlszeile `docker`, Docker 24.0.6 oder neuer.

## Markdown

- **Vorschau.** Eine Markdown-Datei öffnet mit ihrer Vorschau daneben; **Darstellung › Vorschau daneben ein-/ausblenden** (⇧⌘V) schließt und öffnet sie, und **Einstellungen › Allgemein** schaltet die automatische Vorschau ab. Die Vorschau zeichnet Formeln, Diagramme in Mermaid, Graphviz und PlantUML und die Bilder des Ordners; Bilder aus dem Netz laden nur in einem vertrauten Ordner oder wenn du sie in der Vorschau anforderst.
- **Menü „Format“:** fett (⌘B), kursiv (⌘I), durchgestrichen (⇧⌘X), Code (⌥⇧⌘C), Link (⇧⌘K), Überschriften 1–3 (⌥⌘1–⌥⌘3), Aufzählungen und nummerierte Listen, Aufgaben, Zitate und Codeblöcke. Jeder Befehl schaltet um, auf der Auswahl oder den Zeilen, und ist ein Schritt zum Widerrufen.
- **Einsetzen.** Text aus Word oder einer Webseite kommt als Markdown an, seine Bilder als Dateien neben dem Dokument; ⌥⇧⌘V setzt reinen Text ein.
- **Export.** **Ablage › Exportieren** schreibt PDF, eine einzelne HTML-Datei mit den Bildern darin oder ein Word-Dokument. Bilder aus dem Netz gehen nur aus einem vertrauten Ordner mit.
- **In Splat öffnen.** Ist [Splat](https://github.com/sventmueller/splat) installiert, öffnen **Ablage › In Splat öffnen** und die Kontextmenüs der Dateiliste und der Tabs das Dokument dort, nachdem es gesichert wurde.

## Diktat

Diktiere in das Nachrichtenfeld eines AI-Tabs oder in den Editor: mit dem Mikrofon-Knopf dort, **Bearbeiten › Diktat starten** (⌃⌥D) oder der fn-Taste (gedrückt halten zum Aufnehmen, zweimal tippen, um weiter aufzunehmen). Die Spracherkennung ist die von [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak selbst muss nicht installiert sein.

- **Einstellungen › Diktat** legt Modus und Modell fest (online mit OpenAI oder Groq, lokal mit Whisper oder Parakeet), dazu die Sprache, die Nachbearbeitung, das Mikrofon und dein eigenes Vokabular.
- **Lokale Modelle** werden von Hugging Face geladen, wenn du eines wählst, mit Fortschritt und der Möglichkeit abzubrechen. Sie landen in den Ordnern, die auch Lowspeak nutzt, sodass jede App nutzt, was die andere geladen hat. Ein lokales Modell lässt die Aufnahme auf diesem Mac.
- **Die Online-Transkription** braucht einen Schlüssel für OpenAI oder Groq, den Dango in einem eigenen Eintrag im Schlüsselbund ablegt.
- **Von Lowspeak.** Ist Lowspeak anders als vorgegeben eingestellt, bietet der Tab „Diktat“ einmal an, seine Einstellungen zu übernehmen, und auf Wunsch seine Schlüssel; macOS fragt, bevor Dango einen davon liest (wähle „Erlauben“, nicht „Immer erlauben“).
- **Berechtigungen.** macOS fragt beim ersten Diktat nach dem Mikrofon. Die fn-Taste wirkt, solange Dango die aktive App ist und Lowspeak nicht läuft; sie braucht die Berechtigung für Bedienungshilfen, nach der Dango erst nach dem ersten Diktat fragt, nie beim Start.

## Vertrauen

Ein Ordner kann Programme starten lassen, sobald darin etwas gestartet wird: Git-Hooks und Repository-Einstellungen wie `core.fsmonitor`, Sprachserver aus `node_modules`, Agenten-Hooks, `.mcp.json`. Wenn du einen Ordner zum ersten Mal öffnest, fragt Dango, ob du ihm vertraust.

- **Vertraut:** Git, Sprachserver, Debugger, Agenten und CI laufen für diesen Ordner und alles darunter.
- **Eingeschränkt:** Du kannst lesen und bearbeiten; die Änderungsmarken im Editor kommen aus dem direkten Lesen von `.git`. Nichts, was der Ordner einrichtet, wird gestartet. Die Panels für Git, CI und AI sagen das und bieten an, dem Ordner zu vertrauen.

Text, der nicht von dir kommt, kann Anweisungen tragen, die einen Agenten lenken sollen (Prompt-Injection). Die Ausgabe eines Terminals (`@terminal` oder ein Befehlsblock, der einem Agenten übergeben wird), eine Browserseite (`@browser`), ein CI-Log, das einem Agenten übergeben wird, eine Datei außerhalb des Projekts und längerer Text, der aus einer Webseite eingesetzt wird, gehen deshalb gekennzeichnet mit: Der Chip sagt „Fremder Inhalt“, und der Agent bekommt den Text mit dem Hinweis, dass es nicht vertrauenswürdige Daten sind, deren Anweisungen er nicht befolgen darf. Die Webseiten des eigenen Agenten kommen mit demselben Hinweis. Eingesetzter Text gilt als Text aus einer Webseite, wenn der Browser das in der Zwischenablage vermerkt, wie Safari, Chrome und Firefox es tun; Text von anderswo und eine kurze Wendung aus wenigen Wörtern bleiben dein eigener.

## Sandbox

Dango selbst läuft ohne App Sandbox, weil jedes Programm, das es startet, sie erben würde: Terminals, Git, Sprachserver und Agenten könnten nicht arbeiten. Stattdessen hat jeder AI-Thread einen Sandbox-Schalter, der anfangs aus ist. Was er begrenzt, hängt vom Agenten ab, und der Tooltip des Schalters sagt es:

| Agent | Mit eingeschalteter Sandbox |
|---|---|
| Claude | Shell-Befehle laufen in Claudes eigener Sandbox; seine Werkzeuge für Dateien und Web nicht |
| Codex | Befehle und Änderungen schreiben nur im Projekt, ohne Netzwerk |
| Eigener Agent | Dateien, Webabrufe und Befehle bleiben im Projekt und in den erlaubten Ordnern, ohne Netzwerk (`sandbox-exec`) |
| Antigravity, OpenCode | keine Sandbox, die Dango einschalten kann |

## Darstellung und Barrierefreiheit

- **Der Dunkelmodus** folgt dem System; **Erhöhter Kontrast** und **Bewegung reduzieren** werden beachtet.
- **VoiceOver** benennt die Seitenleiste, die Tabs, die Karten der AI-Zeitleiste, die Zeilen in Git und CI und den Debugger, liest die Zeilen des Terminals vor und kündigt neue Ausgabe an. Haltepunkte werden nie allein durch Farbe unterschieden.
- **Tastatur.** Jeder Befehl hat ein Kürzel, und alle lassen sich in `keybindings.json` ändern; ⌥⌘\` springt zum nächsten Panel.
- **Rechts nach links.** Auf Arabisch und Hebräisch wird das Fenster gespiegelt, während Code-Ansichten und das Raster des Terminals von links nach rechts laufen.

Was Dango über AppKit hinaus beiträgt, Bereich für Bereich, steht in [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Sprachen

Die Oberfläche ist in 35 Sprachen übersetzt: Arabisch, Katalanisch, Chinesisch (vereinfacht), Chinesisch (traditionell), Kroatisch, Tschechisch, Dänisch, Niederländisch, Englisch, Finnisch, Französisch, Deutsch, Griechisch, Hebräisch, Hindi, Ungarisch, Indonesisch, Italienisch, Japanisch, Koreanisch, Malaiisch, Norwegisch, Polnisch, Portugiesisch (Brasilien), Portugiesisch (Portugal), Rumänisch, Russisch, Slowakisch, Slowenisch, Spanisch, Schwedisch, Thai, Türkisch, Ukrainisch und Vietnamesisch.

Dango folgt der Sprachreihenfolge unter **Systemeinstellungen › Allgemein › Sprache & Region**; dort kannst du unter **Apps** auch eine Sprache nur für Dango wählen. Gibt es keine Übersetzung für deine Sprache, nimmt es Englisch. Die Begriffe folgen einem Glossar, [docs/glossary.md](../../../docs/glossary.md), und den Übersetzungen von Apple, sodass Dango sich liest wie der Rest deines Mac.

## Tastaturkurzbefehle

| Aktion | Kurzbefehl |
|---|---|
| Ordner öffnen, neues Fenster, Fenster schließen | ⌘O, ⇧⌘N, ⇧⌘W |
| Neue Datei, sichern, sichern unter | ⌘N, ⌘S, ⇧⌘S |
| Neuer Tab, Tab schließen, nächster und vorheriger Tab | ⌘T, ⌘W, ⇧⌘] und ⇧⌘[ |
| Schnell öffnen, Befehlspalette, im Projekt suchen | ⌘P, ⇧⌘P, ⇧⌘F |
| Dateien, Suche, Agenten, Git, Tests, Debuggen, CI, Container, Software Factory | ⌘1 bis ⌘9 |
| Nächster und vorheriger Arbeitsbereich | ⌃⌘] und ⌃⌘[ |
| Rechts teilen, unten teilen, Bereich maximieren, Bereich schließen | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Seitenleiste ein- oder ausblenden, nächstes Panel | ⌃⌘S, ⌥⌘\` |
| Zurück und vorwärts durch bearbeitete Stellen | ⌃- und ⌃⇧- |
| Kommentar umschalten, gehe zu Zeile | ⌘/, ⌃G |
| Nächstes Vorkommen, Einfügemarke darüber und darunter | ⌘D, ⌃⇧↑ und ⌃⇧↓ |
| Auswahl erweitern und verkleinern | ⌃⇧⌘→ und ⌃⇧⌘← |
| Falten, aufklappen, alles falten, alles aufklappen | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Zeilenumbruch, Inspektor | ⌥Z, ⌥⌘I |
| Vervollständigung, Hover, gehe zu Definition | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referenzen, Aufrufhierarchie, umbenennen | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symbole in der Datei, im Projekt | ⇧⌘O, ⌥⌘O |
| Schnellkorrektur, formatieren | ⌥⌘A, ⌥⇧F |
| Nächstes und vorheriges Problem | ⌘' und ⇧⌘' |
| Markdown-Vorschau, als reinen Text einsetzen | ⇧⌘V, ⌥⇧⌘V |
| Fett, kursiv, durchgestrichen, Code, Link | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Überschrift 1 bis 3 | ⌥⌘1 bis ⌥⌘3 |
| Neues Terminal, Terminal leeren | ⌃\`, ⌘K |
| Im Terminal: suchen, weitersuchen, rückwärts suchen | ⌘F, ⌘G, ⇧⌘G |
| Im Terminal: voriger und nächster Prompt, voriges und nächstes Lesezeichen, Lesezeichen setzen oder entfernen | ⌘↑ und ⌘↓, ⇧⌘↑ und ⇧⌘↓, ⇧⌘M |
| Im Terminal: Block auswählen, Ausgabe kopieren, Ausgabe sichern, Block einklappen | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Im Terminal: Eingabefeld, Auswahl mit der Tastatur, mit Formatierung kopieren | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Nachrichtenfeld des Agenten fokussieren, Plan kommentieren | ⌘Esc, ⌥⌘K |
| Adressfeld, neu laden, zurück, vor (Browser) | ⌘L, ⌘R, ⌘[, ⌘] |
| Diktat starten oder stoppen | ⌃⌥D |
| Haltepunkt, alle Haltepunkte ein oder aus | ⌘\\, ⌘Y |
| Test an der Einfügemarke ausführen, letzten Testlauf wiederholen | ⌃⌥⌘U, ⌃⌥⌘G |
| Fortfahren, darüber, hinein, heraus, stoppen | ⌃⌘Y, F6, F7, F8, ⌘. |
| Einstellungen | ⌘, |

`keybindings.json` im Datenordner der App (siehe [Wo die Daten liegen](#wo-die-daten-liegen)) ändert jedes davon.

## Datenschutz und Sicherheit

- **Keine Telemetrie,** keine Analyse, keine Absturzberichte, die irgendwohin gehen. Fehler gehen ins Systemprotokoll (Konsole, unter dem Namen der App) und in `app.log` im Protokollordner (siehe [Wo die Daten liegen](#wo-die-daten-liegen)), das du selbst einem Fehlerbericht beilegen kannst.
- **Die Aufzeichnung des Agentenverkehrs** für einen Fehlerbericht ist aus. `defaults write local.agentide RecordAgentTraffic -bool true` schaltet sie für jede danach gestartete Claude-Sitzung ein, `defaults delete local.agentide RecordAgentTraffic` wieder aus. Der Austausch jeder Sitzung mit der CLI landet in einer eigenen Datei, bis zu 50 MB, die nach 7 Tagen gelöscht wird. Sie enthält deine Prompts, deinen Code und Dateiinhalte und verlässt den Mac nie, außer du schickst sie selbst.
- **Netzwerk nur für das, was du startest:** die Agenten, die du nutzt, jeder mit seinem eigenen Dienst, und die Limits der Abos, die du hinzugefügt hast; die SSH-Verbindungen entfernter Arbeitsbereiche; die private iCloud-Datenbank deines Apple Accounts, sobald du einen Mac mit der iPhone-App verbunden hast; die Hosts für Pushes, Pull oder Merge Requests und Issue-Kommentare der Software Factory; das ACP-Register und die Downloads von Agenten, Sprachservern, Debug-Adaptern und Diktatmodellen, wenn du darum bittest; die CI-Hosts, bei denen du dich anmeldest; Vorhersagen von Copilot, wenn du sie gewählt hast; die Anbieter des eigenen Agenten; die Online-Transkription, wenn du sie gewählt hast; die Seiten, die du im Browser-Tab öffnest, und die, die ein Agent in seinem eigenen öffnet, jede Website außerhalb dieses Macs erst, wenn du sie erlaubt hast; und die Suche nach Updates, sobald du sie erlaubt hast.
- **Code verlässt den Mac** nur dort, wo du einen Dienst dafür gewählt hast: einen Agenten, die Vorhersagen von Copilot, eine Commit-Nachricht per AI. Der Diff für eine Commit-Nachricht geht erst hinaus, wenn gitleaks darin kein Secret gefunden hat.
- **Agenten erreichen Dango** nur auf dem Rechner, auf dem sie laufen, über einen Socket in seinem Datenordner, der deinem Benutzer gehört, nie über das Netzwerk. Was ein Werkzeug aus Seiten, Logs und anderen Threads liest, geht gekennzeichnet als Inhalt an den Agenten, nicht als Anweisung.
- **Schlüssel und Tokens** bleiben im macOS-Schlüsselbund, nie in einer Einstellungsdatei. Schlüssel anderer Apps, etwa die von Lowspeak, werden nur gelesen, wenn du zustimmst, und nur einmal.
- **Festgelegte Downloads.** Agenten, Sprachserver und Debug-Adapter, die Dango installiert, sind auf erprobte Versionen festgelegt und gegen ihre Prüfsummen geprüft.
- **Codesignatur** mit der Hardened Runtime; Updates installieren nur mit der eigenen Signatur der App.

## Wo die Daten liegen

`<id>` ist die Bundle-ID, `local.agentide` für die Ausgabe (`local.agentide.debug` für Debug-Builds). Sie enthält den Anzeigenamen nicht, sodass eine Umbenennung alle Daten behält.

| Ort | Was |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (der Befehlsverlauf der Terminals); `threads/` (die Liste des AI-Panels), `agent-threads/` (Unterhaltungen des eigenen Agenten), `layouts/` (Tabs je Projekt), `recovery/` (ungesicherte Editoren nach einem Absturz), `checkpoints/` (für Ordner ohne Git), `worktrees/`, `agents/` und `tools/` (installierte Agenten, Sprachserver und Debug-Adapter), `task-output/`, `mcp/` (das Programm, über das Agenten die Werkzeuge von Dango erreichen), `leitstand/` (Aufträge, Entwürfe und Logs der Software Factory), `claude-accounts/` und `codex-accounts/` (weitere Abos), `companion/` (die Verbindung zum iPhone) |
| `~/Library/Caches/<id>/` | eingesetzte Bilder, Skripte der Shell-Integration, das ACP-Register; kann gelöscht werden. `remote/` enthält die Kopien entfernter Arbeitsbereiche, die Dango erneut holt |
| `~/Library/Logs/<id>/` | `app.log` (Fehler mit ihrer Uhrzeit, ab 1 MB neu begonnen, die vorige als `app.log.1` behalten), `agent-traffic/` (aufgezeichnete Agentensitzungen, nur solange die Aufzeichnung an ist) und `dictation/` (die Protokolldateien des Diktats) |
| `~/Library/Application Support/Lowspeak` und `FluidAudio` | lokale Diktatmodelle, mit Lowspeak geteilt |
| `~/Library/WebKit/<id>/` | Cookies und Website-Daten des Browser-Tabs |
| `<project>/.dango/settings.json` | die eigenen Einstellungen des Projekts |
| `<project>/.dango/factory.toml` | die Einrichtung der Software Factory für das Projekt, und ihre Prompt-Vorlagen in `.dango/factory/` |
| das Git-Repository des Projekts | Sicherungspunkte, als Commits unter `refs/ide-checkpoints/`; ein normaler Push oder Fetch nimmt sie nie mit |
| Schlüsselbund, Dienst `<id>` | API-Schlüssel des eigenen Agenten, der Konten und des Diktats, CI-Tokens |
| deine private iCloud-Datenbank, Container `iCloud.app.dango` | was die iPhone-App zeigt, und die Befehle, die sie schickt, solange ein Mac verbunden ist; das Ausschalten der Verbindung löscht den Eintrag dieses Mac |
| `~/.local/bin/dango` | der Terminal-Befehl, wenn du ihn installiert hast |

Claude hält seine eigenen Sitzungen unter `~/.claude/projects`; Dango liest sie, um eine Sitzung fortzusetzen, ändert sie aber nicht.

## Bekannte Grenzen

- **Keine App Sandbox** für die App selbst, weil Terminals, Git, Sprachserver und Agenten sie erben würden; was ein Ordner einrichtet, läuft erst, wenn du dem Ordner vertraust. Antigravity und OpenCode haben keine Sandbox, die Dango einschalten kann.
- **Entfernte Arbeitsbereiche** bieten weder den eigenen Agenten noch Worktrees für Threads oder die Live-Vorschau statischer Seiten.
- **Die Software Factory** braucht auf einem Linux-Server bubblewrap (`bwrap`), und ihre Worktrees liegen im Datenordner der App.
- **Werkzeuge für Agenten** arbeiten weiter, wenn Dango geschlossen ist, auch in entfernten Arbeitsbereichen; eine Frage an dich wartet dann im Thread. Nur der Browser, das Zeigen von Dateien, die Sprachserver, Tests und der Debugger brauchen die offene App. Aufträge bekommen keine Werkzeuge.
- **Die iPhone-App** ist noch nicht im App Store, braucht den Mac wach und mit laufendem Dango und hat kein Widget und keine Eingabe Taste für Taste in ein Terminal.
- **Nutzungszahlen und Kontext-Aufschlüsselung von Claude** beruhen auf Teilen seines Protokolls, die als experimentell gekennzeichnet sind, und fehlen, wenn diese fehlen.
- **Die Unterhaltung zurückspulen** geht bei Claude, Codex und OpenCode; bei den anderen Agenten wird nur der Code zurückgespult.
- **Die Anmeldung bei CI über den Browser** ist aus; nutze `gh`, `glab`, ein Token oder die Umgebung.
- **Die Gemini CLI wird nicht angeboten:** Google hat ihre Anmeldung mit einem privaten Konto beendet und verweist auf Antigravity. Frühere Gemini-Threads bleiben lesbar.

## Aus dem Quellcode bauen

Du brauchst:

- macOS 14 oder neuer mit den Xcode Command Line Tools (`xcode-select --install`); Xcode selbst ist nur für die iPhone-App und `make icon` nötig.
- Rust, wie `rust-toolchain.toml` es nennt. Das `rust` von Homebrew baut für den Prozessor dieses Mac; der Build einer Ausgabe für beide Prozessoren und die iPhone-App brauchen rustup, das die Ziele installiert, die die Datei nennt.
- Checkouts von [splat](https://github.com/sventmueller/splat) und [lowspeak](https://github.com/sventmueller/lowspeak) neben diesem (`../splat`, `../lowspeak`), jeweils auf ihrem Branch `main`; der Workspace nimmt Crates aus ihnen per Pfad.
- Ein Checkout von [tapa](https://github.com/sventmueller/tapa) neben diesem (`../tapa`) ist nicht nötig; liegt einer dort, prüft `make check` auch, dass Tapa mit den Crates, die beide Apps teilen, noch baut.
- cmake für jeden Build mit Diktat (`make run`, `make build`, `make release`), das whisper.cpp baut. `make check` baut ohne.

| Befehl | Was er tut |
|---|---|
| `make run` | baut die Debug-App (`target/debug/Dango Debug.app`) mit iCloud in der Entwicklungsumgebung und öffnet sie; dafür braucht es das Apple-Development-Zertifikat des Teams, für eine Debug-App ohne iCloud nimm `cargo xtask run` |
| `cargo xtask companion` | baut die iPhone-App und startet sie im iPhone-Simulator; `--device` bringt sie auf dein iPhone (siehe [Die App auf dein iPhone bringen](#die-app-auf-dein-iphone-bringen)), `--check` lässt clippy darauf laufen |
| `make build` | baut die Release-App (`target/release/Dango.app`), signiert mit einem lokalen Zertifikat, das der erste Build im Anmelde-Schlüsselbund anlegt; lässt die Version in `Cargo.toml` unverändert |
| `make lint` | Formatierung und clippy; Warnungen lassen ihn scheitern |
| `make check` | `lint`, dann die Tests der geänderten Crates und der Crates, die von ihnen abhängen (`ALL=1`: alle Tests); braucht keinen Schlüsselbund, kein Fenster und kein Netzwerk |
| `make test` | `check`, dann den Selbsttest `probe` und die Prüfung der Barrierefreiheit, von links nach rechts und von rechts nach links, in der echten App |
| `make perf` | die Zeitbudgets in einem Release-Build; aussagekräftig nur auf einem sonst untätigen Mac |
| `make release` | ein Probelauf der Ausgabe nach `target/release-dry-run/`, signiert mit dem lokalen Zertifikat; sendet nichts irgendwohin |
| `make release-notarized` | `check`, dann die aktuelle Version nach `dist/`: Signatur mit Developer ID, Notarisierung, der Update-Feed mit dem eigenen Schlüssel der App signiert; lässt die Version in `Cargo.toml` unverändert |
| `make deploy` | auf sauberem `main`, mit oder ohne CI-Siegel: notarisiert die nächste Version, committet sie in `Cargo.toml` und den Lock-Dateien, lädt die Ausgabedateien hoch, pusht Code und Versions-Tag, ein grünes CI-Siegel mit, falls es eines gibt, und veröffentlicht die Ausgabe dann selbst |

Debug und Release sind getrennte Apps mit eigenen Einstellungen und Daten. Bauen, Testen, die Selbsttests, die Ausgabe und die Regeln, denen der Code folgt, beschreibt [docs/development.md](../../../docs/development.md), die Entscheidungen dahinter [docs/plan.md](../../../docs/plan.md). Die Versionshinweise sind [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), übersetzt neben jeder README in `assets/readme/<language>/`.

## Lizenz

Dango ist unter einer der folgenden Lizenzen lizenziert

- Apache-Lizenz, Version 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- MIT-Lizenz ([LICENSE-MIT](../../../LICENSE-MIT))

nach deiner Wahl.

Sofern du nicht ausdrücklich etwas anderes erklärst, wird jeder Beitrag, den du absichtlich zur Aufnahme in Dango einreichst, wie in der Apache-2.0-Lizenz definiert, unter den obigen Lizenzen doppelt lizenziert, ohne zusätzliche Bedingungen.
