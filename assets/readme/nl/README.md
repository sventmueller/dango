<p><img src="../../readme-icon.png" alt="Dango-symbool" width="147" height="147"></p>

# Dango

**De native macOS-editor voor werken met coding agents.**

Dango brengt de code, de agents die hem veranderen en alles daaromheen samen in één venster, met elk project als werkruimte in de navigatiekolom, op deze Mac of op een server via SSH: een editor met taalservers en voorspellingen tijdens het typen, terminals, een browser, Git, CI, een debugger en AI-threads met Claude, Codex, Antigravity, OpenCode of een agent die in de app is ingebouwd. De Software Factory maakt van een doel een werkorder die agents plannen, bouwen en controleren, terwijl jij het plan goedkeurt en het resultaat accepteert, en de iPhone-app houdt je agents in de gaten als je niet bij je Mac bent. Elke agent werkt in dezelfde tijdlijn, vraagt het voordat hij bestanden wijzigt of commando's uitvoert, en laat vóór elke prompt een checkpoint achter, zodat je per bericht kunt nakijken en terugdraaien wat hij heeft gedaan. Niets wat een map instelt, draait voordat je die map vertrouwt, en tekst van buitenaf bereikt een agent gemarkeerd als niet te vertrouwen. Dicteer in de editor en in het berichtveld; de spraakherkenning kan op je Mac blijven. Dango is geschreven in Rust op echte AppKit-bedieningselementen, zonder Electron, spreekt 35 talen en heeft geen telemetrie.

[![Download Dango (Apple Silicon)](https://img.shields.io/badge/Download_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Download Dango (Intel)](https://img.shields.io/badge/Download_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): ondertekend en genotariseerd door Apple, voor macOS 14 of nieuwer op Apple silicon en Intel.

**Een fout gevonden?** [Open een issue](https://github.com/sventmueller/dango/issues/new) en vermeld met welke agent en in wat voor project het gebeurde.

[![Rust, editie 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 of nieuwer](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple silicon en Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit via objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 talen voor de interface](https://img.shields.io/badge/languages-35-4C9A2A) ![Geen telemetrie](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Ondertekend met Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licentie: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licentie)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · **Nederlands** · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Inhoud

- [Functies in één oogopslag](#functies-in-één-oogopslag)
- [Vereisten](#vereisten)
- [Installatie](#installatie)
- [Aan de slag](#aan-de-slag)
- [Werkruimtes](#werkruimtes)
  - [Werkruimtes op afstand](#werkruimtes-op-afstand)
- [AI-agents](#ai-agents)
  - [De tijdlijn](#de-tijdlijn)
  - [Toestemmingen en modi](#toestemmingen-en-modi)
  - [Checkpoints en worktrees](#checkpoints-en-worktrees)
  - [Tools voor agents](#tools-voor-agents)
  - [Een thread overdragen](#een-thread-overdragen)
  - [Accounts](#accounts)
- [Software Factory](#software-factory)
- [Automatisering](#automatisering)
- [iPhone-app](#iphone-app)
  - [De app op je iPhone zetten](#de-app-op-je-iphone-zetten)
- [Editor](#editor)
- [Taalservers](#taalservers)
- [Tests](#tests)
- [Debugger](#debugger)
- [Terminal](#terminal)
- [Browser](#browser)
- [Git](#git)
- [CI](#ci)
- [Containers](#containers)
- [Markdown](#markdown)
- [Dicteren](#dicteren)
- [Vertrouwen](#vertrouwen)
- [Sandbox](#sandbox)
- [Weergave en toegankelijkheid](#weergave-en-toegankelijkheid)
- [Talen](#talen)
- [Toetscombinaties](#toetscombinaties)
- [Privacy en beveiliging](#privacy-en-beveiliging)
- [Waar gegevens staan](#waar-gegevens-staan)
- [Bekende beperkingen](#bekende-beperkingen)
- [Bouwen vanuit de broncode](#bouwen-vanuit-de-broncode)
- [Licentie](#licentie)

## Functies in één oogopslag

- **Elke agent in één tijdlijn.** Claude via zijn eigen commando `claude`, Codex, Antigravity en OpenCode via het Agent Client Protocol, meer uit het ACP-register, en een in de app ingebouwde agent voor Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama en LM Studio. Antwoorden, toolaanroepen, toestemmingsverzoeken, plannen, to-do's, subagents en achtergrondtaken zien er hetzelfde uit, welke agent er ook draait.
- **Nakijken en terugdraaien.** Vóór elke prompt bewaart Dango een checkpoint. Wat een agent heeft veranderd, kun je per bericht nakijken en terugdraaien, en een thread kan in een eigen Git-worktree werken en zijn werk overdragen via samenvoegen of cherry-pick.
- **Agents die Dango gebruiken.** Elke agent krijgt de tools van Dango zonder configuratie: hij start en volgt andere agents, raadpleegt de taalservers, bekijkt je pagina in een eigen browsertabblad en leest terminals en CI-logs. Alles wat effect heeft, vraagt het je eerst. Een thread die zijn limiet heeft bereikt, gaat verder met een andere agent.
- **Werkruimtes, lokaal en op afstand.** Elk project is een werkruimte in de navigatiekolom van het venster; één klik wisselt, en de andere blijven draaien. Een werkruimte kan ook op een server staan: Dango maakt verbinding met je eigen `ssh`, draait daar terminals, Git en agents en houdt een alleen-lezenkopie op de Mac. Bestanden, terminals, browserpagina's, AI-threads, diffs en voorvertoningen zijn macOS-tabbladen, en een tabblad kan in deelvensters worden gesplitst. De navigatiekolom bevat Werkruimtes, Bestanden, Zoeken, Agents, Software Factory, Automatisering, Git, Tests, Debug, Containers en CI.
- **De Software Factory.** Een werkorder is een doel met criteria die je kunt controleren. Agents in vaste rollen plannen, bouwen en beoordelen hem in een eigen worktree; jij keurt het plan goed en accepteert het resultaat, en niets wordt zonder jou samengevoegd.
- **Automatisering.** De prompt van een agent, een script of een werkorder op de tijden die je instelt, op deze Mac of op een server, ook terwijl Dango gesloten is. Issues van GitHub en GitLab worden pas uitgevoerd nadat een maintainer ze heeft vrijgegeven.
- **De iPhone-app.** Je werkruimtes, agent-threads, werkorders, Git, CI, terminals en bestanden op je telefoon, via je eigen iCloud: beantwoord de vraag van een agent, stuur een prompt, bekijk wat hij heeft veranderd, of praat met de app in de auto. Hij staat nog niet in de App Store; zie [De app op je iPhone zetten](#de-app-op-je-iphone-zetten).
- **Een echte code-editor.** Syntaxkleuren, meerdere invoegpunten, invouwen, `.editorconfig`, taalservers voor 21 talen met aanvulling, ga naar definitie, verwijzingen, hernoemen, snelle oplossingen en hiërarchieën, en voorspellingen tijdens het typen van GitHub Copilot of een lokaal model.
- **Debugger, Git en CI ingebouwd.** Breekpunten en stapsgewijs uitvoeren voor Rust, C, C++, Swift, Go, JavaScript, TypeScript en Python; losse hunks stagen, branches, stashes, conflicten en een commitgrafiek; runs, jobs en logs uit GitHub Actions en GitLab CI.
- **De terminal van Tapa.** Opdrachtblokken waarvan je de uitvoer kopieert, bewaart of aan een agent geeft, een invoerveld met voorstellen uit je geschiedenis en het project, zoeken door de hele geschiedenis, afbeeldingen van Kitty, Sixel en iTerm2, en meldingen en voortgang van de programma's erin.
- **Voorzichtig met je mappen.** Een map die je niet vertrouwt, start niets: geen Git-processen, taalservers, hooks of agents. Destructieve Git-commando's worden nooit voorgoed toegestaan, en commits worden op geheimen gecontroleerd.
- **Dicteren.** Spreek in de editor en het berichtveld, online via OpenAI of Groq of lokaal met Whisper en Parakeet.
- **Native tot in de kern.** AppKit-vensters, -tabbladen, -menu's en -knoppenbalken, TextKit 2 voor de editor, Metal voor de terminal, WebKit alleen in het browsertabblad. Donkere modus, Verhoog contrast en VoiceOver werken zoals in elke Mac-app.
- **In jouw taal.** De interface is er in 35 talen: Arabisch, Catalaans, Chinees (vereenvoudigd), Chinees (traditioneel), Kroatisch, Tsjechisch, Deens, Nederlands, Engels, Fins, Frans, Duits, Grieks, Hebreeuws, Hindi, Hongaars, Indonesisch, Italiaans, Japans, Koreaans, Maleis, Noors, Pools, Portugees (Brazilië), Portugees (Portugal), Roemeens, Russisch, Slowaaks, Sloveens, Spaans, Zweeds, Thai, Turks, Oekraïens en Vietnamees.

## Vereisten

- macOS 14 Sonoma of nieuwer, op Apple silicon of Intel. Dango wordt ontwikkeld en getest op macOS 27.
- Voor de AI-threads de agent die je wilt gebruiken; zie [AI-agents](#ai-agents).
- Voor taalservers en debug-adapters, die Dango installeert als je erom vraagt: Go voor gopls en `dlv`; Node.js voor de servers voor TypeScript, Python, PHP, JSON, YAML, CSS, HTML en shell en de JavaScript-debugger; de Xcode Command Line Tools voor clangd, sourcekit-lsp en `lldb-dap`. rust-analyzer wordt gedownload van zijn GitHub-releases.
- Voor voorspellingen tijdens het typen een GitHub Copilot-abonnement (het gratis abonnement volstaat), of een fill-in-the-middle-model in Ollama of LM Studio.
- Voor werkruimtes op afstand `ssh`-toegang tot een Linux- of macOS-server met `sha256sum` of `shasum`, `find` en `mv`; daar hoeft niets te worden geïnstalleerd.
- Voor de iPhone-app een iPhone met iOS 18 of nieuwer, ingelogd met hetzelfde Apple Account als de Mac, en voor spraakbediening je eigen OpenAI-sleutel.

## Installatie

**Van de schijfkopie.** Elke release heeft twee schijfkopieën, `Dango-<version>-arm64.dmg` voor Apple silicon en `Dango-<version>-x86_64.dmg` voor Intel, beide ondertekend met een Developer ID en genotariseerd door Apple. Open die voor je Mac en sleep Dango naar de map 'Apps'. Homebrew kiest de juiste met `brew install --cask sventmueller/tap/dango`.

**Updates.** Dango van de schijfkopie houdt zichzelf bijgewerkt met [Sparkle](https://sparkle-project.org). Bij de tweede start vraagt het of het zelf naar updates mag zoeken; tot je instemt, doet het geen enkel verzoek. **Dango › Zoek naar updates…** zoekt meteen. Updates zijn ondertekend met de eigen sleutel van de app, die Sparkle controleert voordat het iets installeert. Een zelf gebouwde versie heeft geen updatefunctie.

**Vanuit de broncode.** Zie [Bouwen vanuit de broncode](#bouwen-vanuit-de-broncode) en verplaats daarna `target/release/Dango.app` naar `/Applications`.

**Het terminalcommando.** **Dango › Installeer 'dango'-commando…** schrijft een klein script naar `~/.local/bin/dango`, zonder beheerdersrechten; `~/.local/bin` moet in je `PATH` staan. Daarna opent `dango .` de huidige map en `dango file.rs` een bestand. Dango vervangt daar nooit een bestand dat het niet zelf heeft geschreven.

## Aan de slag

1. **Open een map** met ⌘O of `dango <folder>`. De eerste keer vraagt Dango of je de map vertrouwt (zie [Vertrouwen](#vertrouwen)).
2. **De navigatiekolom** wisselt tussen Werkruimtes, Bestanden (⌘1), Zoeken (⌘2), Agents (⌘3), Software Factory (⌘9), Git (⌘4), Tests (⌘5), Debug (⌘6), Containers (⌘8) en CI (⌘7); met de rechtermuisknop verberg je wat je niet gebruikt, en ⌃⌘S klapt de navigatiekolom weg.
3. **Elk document is een tabblad** van het venster, de eigen tabbladen van macOS. De '+' aan het einde van de tabbladbalk en ⌘T bieden een nieuw bestand, een terminal, de browser en elke geïnstalleerde agent aan, ook in een eigen Git-worktree; houd je de '+' ingedrukt, dan verschijnt hetzelfde als menu. **Weergave › Deelvensters** splitst een tabblad naar rechts (⌃⌘T) of naar beneden (⌃⌥⌘T).
4. **Open snel** met ⌘P vindt bestanden, en met `#` de symbolen van het project; ⇧⌘F zoekt en vervangt in het project.
5. **Praat met een agent** in een AI-tabblad. ⌘Esc zet de toetsenbordfocus in zijn berichtveld en weer terug.
6. **Instellingen** met ⌘, bevatten de pagina's Algemeen, Terminal, CI, Agents, Software Factory, Ingebouwde agent, Taalserver, Dicteerfunctie en Voorspelling.

In de knoppenbalk staan terug en vooruit langs de plekken die je hebt bewerkt (⌃- en ⌃⇧-), de branch, knoppen voor een nieuwe terminal, AI-thread en browsertabblad, Splits naar rechts en Splits naar beneden, het invoerveld van de terminal, Open snel en het activiteitenoverzicht, dat alles toont wat draait. Het eerste tabblad van een werkruimte is de startpagina, met de branch, de wijzigingen en de CI-status van het project en de recente sessies om verder te gaan. **Open ernaast** in het contextuele menu van een bestand toont een tweede document naast het eerste. Na een herstart of een crash komt elk venster terug met zijn tabbladen, en editors met niet-bewaarde tekst komen terug met die tekst. Afbeeldingen, audio, video, lettertypen en Office-documenten openen in een tabblad via Snelle weergave, pdf's via PDFKit.

## Werkruimtes

Het paneel Werkruimtes boven in de navigatiekolom toont de projecten van een venster. Een klik wisselt naar een ervan terwijl de andere blijven draaien, en een stip toont een werkruimte waarvan de agents bezig zijn of op je wachten. Sleep rijen om ze te herschikken; het contextuele menu hernoemt een werkruimte, toont hem in de Finder, kopieert het pad of verwijdert hem, en '+' biedt recente mappen en **Externe computer…** aan. Een map die je opent, komt bij het voorste venster, **Venster › Nieuwe werkruimte…** voegt er een toe, en ⌃⌘] en ⌃⌘[ wisselen naar de volgende en de vorige. Bij het starten komen de vensters terug met hun werkruimtes. **Instellingen › Algemeen › Werkruimtes in de navigatiekolom** zet dit uit, en dan krijgt elke map weer een eigen venster.

### Werkruimtes op afstand

**Externe computer…** in het paneel Werkruimtes, of **Archief › Open map op externe computer…**, opent een map op een server via SSH. Dango gebruikt de `ssh` van het systeem met je configuratie en sleutels en installeert niets op de server. De rij toont de account, de map en of de verbinding staat; het contextuele menu ervan maakt opnieuw verbinding, koppelt los of wijzigt de verbinding, en na een herstart maakt de werkruimte opnieuw verbinding.

- **Op de server:** terminals, agents, bestanden bewaren, aanmaken, hernoemen en verwijderen, en Git met status, stagen, commits, stashes en push. De debugger draait daar voor Go, Node.js, Python en Rust (Rust heeft LLDB op de server nodig).
- **Op de Mac:** een alleen-lezenkopie van de map, die de bestandenlijst, het zoeken, Open snel, de voorvertoning en de taalservers lezen. Alleen de spiegel van Dango schrijft erin.
- **Nadat je erom vraagt:** tests, Prettier, Docker, doorgestuurde poorten, CI, checkpoints en agents starten pas op de server na **Voer uit op server…**, omdat ze daar de code van het project uitvoeren.

## AI-agents

| Agent | Hoe hij draait | Wat hij nodig heeft |
|---|---|---|
| Claude | het commando `claude`, rechtstreeks aangesproken via zijn stream-json-protocol | `claude` geïnstalleerd en ingelogd; Dango zoekt in het `PATH` van de login-shell, in `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` en `/usr/local/bin`. Inloggen gebeurt alleen in `claude` zelf |
| Codex | `codex-acp` via het Agent Client Protocol (ACP) | Node.js en npm; Dango installeert het vastgezette pakket als je erom vraagt |
| Antigravity | `agy acp` | je eigen `agy` in het `PATH`, of de vastgezette download, geïnstalleerd als je erom vraagt |
| OpenCode | `opencode acp` | je eigen `opencode` in het `PATH`, of de vastgezette download, geïnstalleerd als je erom vraagt |
| Andere ACP-agents | uit het ACP-register, dat alleen wordt opgehaald als je erom vraagt | wat het item in het register noemt; items zonder checksum worden pas geïnstalleerd nadat je hebt bevestigd |
| Ingebouwde agent | in de app ingebouwd, met tools voor bestanden, zoeken, commando's, diagnoses en webverzoeken | een API-sleutel voor Anthropic, OpenAI, Google Gemini of OpenRouter, bewaard in de sleutelhanger; Ollama of LM Studio op deze Mac zonder sleutel; elke server die de API van OpenAI of Anthropic spreekt |

**Instellingen › Agents** toont welke agents deze Mac heeft, installeert de andere en hun updates, en opent het ACP-register. Agents die Dango installeert, zijn vastgezet op geteste versies en gecontroleerd tegen hun gepubliceerde checksums (npm integrity of SHA-256); Dango voert geen `npx`-pakketten zonder versie uit.

### De tijdlijn

Elke agent werkt in een AI-tabblad met dezelfde tijdlijn: antwoorden, toolaanroepen met hun uitvoer, toestemmingsverzoeken, vragen, plannen om goed te keuren en van commentaar te voorzien (⌥⌘K), to-do's, subagents en achtergrondtaken. Twee knoppen in de kop van het tabblad tonen de lopende subagents en achtergrondprocessen. Noem een bestand, `@terminal` of `@browser` om de agent de inhoud ervan mee te geven. Een groene stip op het tabblad toont een sessie die bezig is, een rode een sessie die op je wacht, en een melding laat weten wanneer een sessie klaar is of wacht terwijl je ergens anders kijkt. Bij Claude toont de statusregel de context en het gebruik.

### Toestemmingen en modi

Nieuwe threads beginnen in de modus 'Handmatig': de agent vraagt het voordat hij bestanden wijzigt of commando's uitvoert. Voor destructieve Git-commando's (`push --force`, `reset --hard`, `clean -fd`) biedt Dango geen 'Sta altijd toe' aan. De ingebouwde agent bewaart zijn 'Sta altijd toe'-regels per project, toont ze in **Instellingen › Ingebouwde agent** en vraagt bij destructieve Git-commando's elke keer opnieuw, wat er ook is opgeslagen; Claude en de ACP-agents bewaren zulke regels in hun eigen configuratie. Met 'Sta alles toe' en zonder sandbox toont de thread een blijvende waarschuwing.

### Checkpoints en worktrees

Vóór elke prompt bewaart Dango een checkpoint, als commit onder `refs/ide-checkpoints/` in de repository van het project, of in een eigen map voor een project zonder Git; een gewone push of fetch neemt ze nooit mee. Wat een agent heeft veranderd, kun je per bericht nakijken en terugdraaien. Een thread kan in een eigen Git-worktree werken: het Git-paneel toont wat hij heeft veranderd en neemt het werk over via samenvoegen of cherry-pick.

### Tools voor agents

De agents van je threads krijgen bij het starten de eigen tools van Dango, via een lokale MCP-server met de naam `dango`; hun configuratiebestanden blijven zoals ze zijn. Daarmee kan een agent

- andere threads lezen, ook eerdere en wat ze hebben gewijzigd, terminals, CI-runs, werkorders en wat er van je abonnementen over is, zien wat je open en geselecteerd hebt, je een bestand of een diff tonen en je een melding sturen;
- andere agents in eigen tabbladen starten, hoogstens drie tegelijk, ze volgen en stoppen. Een zo gestarte agent werkt in de modus die het dichtst bij die van de startende agent ligt en kan zelf geen andere starten. **Stop alles** in het Agents-paneel stopt ze samen;
- definities, gebruiken, aanroepers, typen, implementaties, documentatie en problemen vinden met de taalservers die Dango heeft geïnstalleerd, en de juiste starten als er geen draait, in het hele project hernoemen, formatteren en bestanden samen met hun imports verplaatsen;
- je tests uitvoeren in het Tests-paneel en de debugger gebruiken: breakpoints, stap voor stap, variabelen en expressies, in een sessie waarin je meekijkt;
- een eigen browser gebruiken met maximaal acht tabbladen en geen van je aanmeldingen: pagina’s lezen, klikken, slepen, typen, formulieren invullen, dialoogvensters beantwoorden, bestanden uploaden en downloaden, JavaScript uitvoeren, de console en de netwerkverzoeken lezen, verzoeken beantwoorden in plaats van de server, en een pagina in een ander formaat, donker of als de browser van een iPhone tonen. Hij maakt afbeeldingen van de pagina, in haar geheel of van één element, en bewaart pdf’s. Een agent in een werkruimte op afstand opent daar de `localhost` van zijn eigen machine;
- terminals openen, erin typen en ze sluiten, committen, pushen, CI-jobs opnieuw uitvoeren, werkorders bijsturen en automatiseringen instellen.

Lezen in het eigen project van de agent vraagt niets. Agents starten, tests en programma’s uitvoeren, een ander project lezen en elke website buiten deze Mac vragen één keer per project, en ingesloten pagina’s van andere sites blijven leeg tot hun site is toegestaan; terminals, commits, pushes, CI, werkorders, automatiseringen en elke upload naar een website vragen het elke keer. Uploads nemen alleen bestanden uit het project of uit de eigen map van de browser aan, en geen die op sleutels of wachtwoorden lijken. Geen enkele tool beantwoordt toestemmingsverzoeken, accepteert werkorders, vertrouwt een map of wijzigt beveiligingsinstellingen. Wat je hebt toegestaan, kun je terugnemen in **Instellingen › Agents**, waar je de tools ook kunt uitschakelen, de browser, de taalservers en de tests met de debugger apart.

Claude, Codex, OpenCode en Antigravity kunnen de tools ook vanuit elke andere terminal gebruiken: Dango vraagt één keer of het zich bij hen mag registreren, via hun eigen commando `mcp add`, en elk heeft zijn schakelaar op dezelfde pagina.

### Een thread overdragen

**Draag over aan** in de kop van een thread, in het contextmenu van het Agents-paneel en in de melding over een bereikte limiet opent een tabblad met een andere agent in dezelfde map. Die krijgt de taak, een ingekorte geschiedenis en de gewijzigde bestanden als eerste bericht en gaat verder. De vorige agent hoeft daar niet bij te helpen, dus dit werkt ook als hij aan zijn limiet zit; zijn thread blijft bestaan en vermeldt wie het heeft overgenomen. Een agent die je erom vraagt, kan zijn taak zelf overdragen, met een eigen samenvatting.

### Accounts

**Instellingen › Agents › Meerdere accounts gebruiken** voegt een accountmenu toe aan de knoppenbalk. Het wisselt tussen je eigen aanmelding bij `claude` of `codex`, extra abonnementen, elk aangemeld met `claude auth login` of `codex login` in een eigen configuratiemap, en API-sleutels, die in de sleutelhanger blijven. Het menu toont de limieten per vijf uur en per week van elk abonnement, en nieuwe sessies en werkorders gebruiken de account die je hebt gekozen.

## Software Factory

De Software Factory (⌘9) voert werkorders uit: een doel met criteria die je kunt controleren, met de hand geschreven of uit een issue overgenomen met **Neem over als werkorder** in het CI-paneel. **Archief › Nieuwe werkorder…** opent een concept, dat bestanden, afbeeldingen en tekst aanneemt, eerst gecontroleerd op geheimen. Met planning schrijft een planner de specificatie, kan hij je vragen stellen of het doel in twee tot acht deelorders opsplitsen, en keur jij hem goed; direct begint de builder meteen. Een eenvoudige werkorder is de lichte weg voor iets kleins: één agent zonder planner en reviewer, criteria alleen als je wilt, daarna de controles van het project en jouw acceptatie. Agents in vaste rollen, planner, builder, reviewer en helper, werken in een eigen Git-worktree, en de controles van het project en de reviewer draaien voordat jij het resultaat ziet.

Het tabblad van de werkorder toont wat er nu draait, de diff met accepteren en weggooien per hunk, en het testrapport. Jij accepteert het resultaat, en pas dan wordt het samengevoegd; op verzoek pusht de factory de branch, opent een pull request of merge request en reageert op de issue, nadat gitleaks geen geheim heeft gevonden. De eerste werkorder in een project richt de factory in met een proefrun, en alleen een groene schrijft `.dango/factory.toml`. **Instellingen › Software Factory** stelt het budget per werkorder in, hoeveel er tegelijk draaien, en of gepauzeerde na een herstart verdergaan.

## Automatisering

Het paneel Automatisering toont wat er vanzelf draait in het project, elk met een schakelaar, het volgende tijdstip en hoe het de laatste keer ging. Selecteer je er een, dan opent een tabblad waarin je hem instelt, meteen uitvoert en zijn laatste 30 runs leest. Een automatisering is een van vier dingen:

- **een prompt** aan een agent in een eigen tabblad, in de toestemmingsmodus die je kiest;
- **een script** met de omgeving van je login-shell;
- **een werkorder** van de Software Factory, eenvoudig of met planner en reviewer; er komt geen nieuwe zolang de vorige nog openstaat;
- **vrijgegeven issues** van GitHub, GitLab, Forgejo of Gitea, tot het aantal per run dat je instelt, elk als een eenvoudige werkorder.

Hij draait om de zoveel minuten, op dagen van de week, eens per maand of één enkele keer. Dango Server voert hem uit, op deze Mac of op de server van een werkruimte op afstand, zodat Dango zelf gesloten kan zijn; een Mac die door een tijdstip heen sluimerde, haalt het eenmaal in bij het ontwaken. Een run heeft een maximale duur, een automatisering die drie keer achter elkaar mislukt, schakelt zichzelf uit, en **Pauzeer alles** houdt elk schema van de server tegen.

Wat jou nodig heeft, staat bovenaan het paneel onder **Wacht op jou**: vragen, wijzigingen om te accepteren, mislukkingen en bevindingen. Een agent die niets te melden vond, blijft stil.

**Een issue wordt pas uitgevoerd nadat een maintainer die heeft vrijgegeven.** Jij geeft hem vrij in het paneel nadat je de tekst hebt gelezen, of, als je dat voor het project toestaat, een label doet dat op GitHub en GitLab. Dango controleert dan wie het label heeft gezet, dat die persoon nu maintainer of hoger is en dat titel en tekst sindsdien niet zijn gewijzigd; is een van die dingen niet vast te stellen, dan wacht de issue op jouw klik. Reacties worden nooit gelezen, en niets gaat naar de repository voordat jij het hebt geaccepteerd. Scripts en prompts draaien met jouw rechten en zonder sandbox; neem voor werk aan tekst van anderen een werkorder.

## iPhone-app

De iPhone-app toont de werkruimtes van al je Macs met hun terminals, agent-threads en werkorders, en begint met wat jou nodig heeft: vragen van agents, werkorders die bij een controlepunt wachten, mislukte pipelines en terminals. Vanaf je telefoon kun je:

- **een agent-thread volgen,** een prompt sturen, zijn vragen en toestemmingsverzoeken beantwoorden, hem stoppen of een nieuwe starten, en per checkpoint bekijken wat hij heeft veranderd, met de diff en terugdraaien;
- **vanuit een melding antwoorden:** als een agent op toestemming wacht, bevat de melding 'Sta toe' en 'Weiger';
- **Git en CI bekijken,** committen en pushen in een vertrouwde map, mislukte jobs opnieuw starten of een agent ze laten repareren;
- **de laatste regels van een terminal lezen,** het lopende commando stoppen, een commando typen als de shell wacht, en een nieuwe terminal openen;
- **werkorders volgen en goedkeuren** van de Software Factory;
- **door de bestanden bladeren,** tekstbestanden tot 256 KB lezen en bewerken, nieuwe aanmaken, en afbeeldingen, pdf's, audio, video en documenten tot 20 MB bekijken;
- **met de app praten** via de Realtime API van OpenAI met je eigen sleutel, bijvoorbeeld in de auto via Bluetooth, en dicteren in het berichtveld van een thread. Een minuut gesprek kost ongeveer 2 tot 5 cent. Commits, pushes, terugdraaien en een werkorder accepteren kunnen niet met spraak, en een toestemming wordt pas gegeven nadat de app hem heeft voorgelezen en jij ja hebt gezegd.

Dango heeft geen eigen server: de Mac en de telefoon wisselen hun status en commando's uit via de privé-iCloud-database van je Apple Account. Zet **Instellingen › Algemeen › iPhone › Verbinden met de iPhone-app** aan op elke Mac die je wilt zien; zolang het uit staat, schrijft die Mac niets naar iCloud. De agents blijven op de Mac draaien, dus die moet wakker zijn: een commando voor een Mac in sluimerstand wacht tot tien minuten, en de app meldt het als een Mac niet antwoordt. Bestanden buiten het project en geheimen zoals `.env` gaan nooit naar de telefoon.

### De app op je iPhone zetten

De app staat nog niet in de App Store. Tot die tijd komt hij alleen op een iPhone als hij vanuit de broncode wordt gebouwd, ondertekend door het Apple-ontwikkelaarsteam dat eigenaar is van de iCloud-container van Dango, zodat hij met de uitgebrachte Dango kan praten:

1. Bereid de Mac voor zoals in [Bouwen vanuit de broncode](#bouwen-vanuit-de-broncode), met Xcode geïnstalleerd en rustup, dat de iOS-targets toevoegt die `rust-toolchain.toml` noemt.
2. Het Apple Development-certificaat van het team moet de enige 'Apple Development'-identiteit in de inlogsleutelhanger zijn.
3. De iPhone moet geregistreerd zijn in het ontwikkelprofiel van het team, `assets/provisioning/companion-development.mobileprovision`; een telefoon registreren betekent een nieuw profiel in de repository.
4. Zet op de iPhone **Instellingen › Privacy en beveiliging › Ontwikkelaarsmodus** aan, verbind hem één keer met een kabel met de Mac en vertrouw de Mac.
5. Voer `cargo xtask companion --device` uit. Het bouwt de app, ondertekent hem, installeert hem op de eerste gekoppelde iPhone en start hem.
6. Zet in Dango op de Mac **Verbinden met de iPhone-app** aan; voer voor spraakbediening je OpenAI-sleutel in bij de instellingen van de app, waar hij in de sleutelhanger van de telefoon blijft.

Zonder het certificaat van het team draait de app nog steeds in de iPhone Simulator: `cargo xtask companion --demo --show` start hem met voorbeeldgegevens.

## Editor

- **Syntaxkleuren, regelnummers en wijzigingsmarkeringen** ten opzichte van de laatste commit, zoeken en vervangen, Open snel (⌘P) en zoeken in het project (⇧⌘F).
- **Inspringing** volgt het bestand en `.editorconfig`: tabs of spaties, automatisch inspringen, haakjesparen.
- **Meerdere invoegpunten:** ⌥-klik, ⌥-slepen voor een kolom, ⌃⇧↑ en ⌃⇧↓, ⌘D voor de volgende plek waar het voorkomt. **Vergroot selectie** (⌃⇧⌘→) en **Verklein selectie** (⌃⇧⌘←) vergroten en verkleinen de selectie langs de structuur van de code.
- **Opdrachtpalet** (⇧⌘P) vindt elk commando uit de menu's op naam.
- **Invouwen** (⌥⌘← en ⌥⌘→, met ⇧ voor alles), commentaar aan/uit (⌘/), ga naar regel (⌃G), zichtbare witruimte en regelafbreking (⌥Z). Voor Rust, Go, TypeScript, JavaScript, Python en JSON werken invouwen, de structuur, het kruimelpad en vastgezet scrollen zonder taalserver.
- **Bestanden behouden hun codering**, byte order mark en regeleinden. Een bestand dat op schijf verandert, wordt opnieuw geladen als de editor geen niet-bewaarde tekst heeft; anders biedt een balk de verschillen en samenvoegen aan. Een bestand van 20 MB of meer, of met een regel van meer dan 10.000 tekens, opent alleen-lezen met een melding.
- **Voorspellingen tijdens het typen.** Terwijl je typt, verschijnt een suggestie in grijs, en Tab neemt hem over. Hij komt van GitHub Copilot of van een lokaal model in Ollama of LM Studio, zoals gekozen in **Instellingen › Voorspelling**; een lokaal model houdt je code op deze Mac.
- **Minimap en vastgezet scrollen** (menu 'Editor'): een smalle afbeelding van het hele bestand naast de tekst, en de kopregels van de blokken waarin de bovenste regel staat, erboven vastgehouden.
- **Diagnoses aan regeleinde** (menu 'Weergave'): de ernstigste melding van elke regel na een seconde rust, met een symbool voor de ernst.
- **Live voorvertoning van statische pagina's:** Editor › Open in browsertabblad serveert de pagina's van een vertrouwde map vanuit Dango zelf en laadt het tabblad opnieuw als een bestand wordt bewaard.
- **Prettier** maakt JavaScript, TypeScript, CSS, HTML, Markdown en meer op waar het project het instelt, met de eigen `node_modules/.bin/prettier` van het project; de instelling `formatter` kiest de formatter per taal.
- **Vim-modus** (Editor › Vim-modus): de modi Normaal, Invoegen, Visueel en Vervangen, aantallen, operatoren met bewegingen en tekstobjecten, `.`, registers, markeringen en macro's. `u` en ⌃R gebruiken 'Herstel' van de editor, en alles wat in één keer wordt ingevoegd, is één stap. `"+` en `"*` zijn het klembord; de instelling `vimClipboard` maakt ook het naamloze register het klembord. `/`, `?`, `n`, `N`, `*`, `:s` en `:%s` zoeken met de reguliere expressies van Rust, niet met de patronen van Vim: geen `\v`, en `\b` in plaats van `\<` en `\>`. Ex-commando's zijn `:w`, `:q`, `:wq`, `:x`, `:noh` en `:<line>`. In de modus Normaal neemt Vim ⌃G over van ga naar regel.
- **Synchronisatie van instellingen** via een map in iCloud Drive (**Instellingen › Algemeen**): je instellingen en toetscombinaties volgen je naar je andere Macs; paden, lokale adressen en toestemmingen blijven op elke Mac afzonderlijk.

## Taalservers

Go, Rust, TypeScript en JavaScript, Python, C, C++ en Objective-C, Swift, PHP, Ruby, C#, Java, shellscripts, JSON, YAML, CSS, HTML, TOML, Markdown en Lua, en eigen servers via **Instellingen › Taalserver**. Dango installeert een server als je erom vraagt, in zijn eigen toolsmap, en gebruikt de eigen `tsc` van een TypeScript-project als die als taalserver kan dienen.

Wat ze bieden: diagnoses (⌘' en ⇧⌘' gaan ertussen heen en weer), hover (⌃⌘I), aanvulling (⌥Esc), hulp bij signaturen, ga naar definitie (⌃⌘J), typedefinitie en implementatie, verwijzingen (⌃⇧⌘F), aanroep- en typehiërarchieën (⌃⇧⌘H), hernoemen (⌃⌘E), opmaken (⌥⇧F), semantische kleuren, invouwen en de structuur (⇧⌘O); typen en parameternamen in de regel; snelle oplossingen en refactorings achter een lampje (⌥⌘A); de symbolen van het project met ⌥⌘O.

Naast de eigen server van een bestand controleert ESLint het JavaScript en TypeScript van projecten die het gebruiken, met zijn snelle oplossingen, en de afkortingen van Emmet verschijnen bij het aanvullen voor HTML, CSS en JSX. Dango installeert beide als je erom vraagt; **Instellingen › Algemeen** herstelt ESLint-problemen bij bewaren als je dat wilt.

## Tests

Het Tests-paneel toont de tests van een map per pakket en bestand met hun status: `cargo test` of cargo-nextest, Go, pytest, Vitest en Jest. Een symbool bij elke test in de marge voert hem uit, ⌥-klik debugt hem, en een mislukte assert markeert zijn regel. Het menu 'Debug' voert de test bij het invoegpunt uit (⌃⌥⌘U), de laatste tests opnieuw (⌃⌥⌘G) of allemaal, en debugt de test bij het invoegpunt. Tests draaien alleen in vertrouwde mappen, omdat ze de code van het project uitvoeren; `cargo test` somt zijn tests pas op als je erom vraagt, omdat opsommen elk testprogramma bouwt.

## Debugger

Breekpunten, ook met voorwaarden en als logpunten, stapsgewijs uitvoeren, threads met hun aanroepstapels, variabelen en bewaakte expressies in de inspector (⌥⌘I), waarden naast de code zolang het programma gepauzeerd is, en een debugconsole die evalueert in het gepauzeerde frame.

| Taal | Debug-adapter |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` uit de Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | de JavaScript-debugger, op Node.js |
| Python | debugpy |

De `.vscode/launch.json` van een project wordt gelezen. Het menu 'Debug' gebruikt de toetscombinaties van Xcode: ⌘\\ zet een breekpunt, ⌘Y zet ze allemaal aan of uit, ⌃⌘Y gaat verder, F6, F7 en F8 stappen over, in en uit, ⌘. stopt.

## Terminal

Terminals openen als tabbladen (**Archief › Nieuwe terminal**, ⌃\`) met de login-shell en zijn omgeving. De terminal is die van [Tapa](https://github.com/sventmueller/tapa), met een eigen VT-kern, getekend met Metal: xterm en VT520 met het Kitty-toetsenbordprotocol, OSC 8-links, gesynchroniseerde uitvoer, truecolor en muisrapportage, in de tekstgrootte van de editor en de lichte en donkere kleuren van Tapa. De shell-integratie voor zsh, bash en fish stelt zichzelf in zonder je configuratiebestanden aan te raken en gaat mee wanneer je met `ssh` naar een andere host gaat. Na een herstart komt een terminal terug als een nieuwe shell in de map waarin hij stond, alleen in vertrouwde mappen; wat hij toonde, komt niet terug.

- **Opdrachtblokken.** Elke commando en de uitvoer ervan vormen een blok. ⌘↑ en ⌘↓ springen tussen prompts. **Selecteer blok** (⇧⌘A), **Kopieer uitvoer** (⌥⌘C), **Bewaar uitvoer…** (⌥⌘S) en **Klap blok in/uit** (⇧⌘↩) werken op het huidige blok; **Zet/verwijder bladwijzer** (⇧⌘M) markeert een regel, en ⇧⌘↑ en ⇧⌘↓ springen tussen bladwijzers. Met **Markeer commando's als blokken** aan toont een balk in de marge elk blok, worden mislukte commando's gemarkeerd, blijft de lopende commando bovenaan terwijl de uitvoer ervan scrolt, en tonen knoppen boven het blok onder de aanwijzer de status, de duur en dezelfde acties.
- **Stuur blok naar agent** (menu 'Wijzig' en het contextuele menu van de terminal) opent een nieuw AI-tabblad met de opdrachtregel en de uitvoer van het huidige blok als Externe inhoud bijgevoegd (zie [Vertrouwen](#vertrouwen)), en een concept dat naar de oorzaak vraagt als de commando is mislukt, zoals het log van een mislukte CI-job dat doet. Het heeft geen toetscombinatie tot je `terminal.blockToAgent` er een geeft in `keybindings.json`.
- **Het invoerveld.** **Weergave › Toon/verberg invoerveld** (⌘I) maakt van de opdrachtregel een tekstveld onder in de terminal, met de map en de Git-branch erboven; nieuwe terminals volgen je laatste keuze. Return stuurt het hele veld naar de shell. Het heeft de shell-integratie nodig en gaat opzij voor schermvullende programma's zoals vim, htop of claude.
- **Voorstellen** verschijnen in grijs direct na wat je typt, in het invoerveld en zonder: uit je geschiedenis, met de map, de branch en de afsluitcode waarmee elke commando draaide, uit specificaties voor meer dan 700 opdrachtregeltools, en uit het project, zoals git-branches, docker-containers, `package.json`-scripts en doelen van make, just en cargo. → neemt een voorstel over; Tab vult aan en opent bij meerdere kandidaten een menu dat je met typen filtert. Voordat je typt, kan het veld de commando voorstellen die meestal volgt. Commando's worden per onderdeel gekleurd, en een commando die je shell niet kan uitvoeren, krijgt een rode stippellijn eronder. Voorstellen gebruiken nooit het netwerk en starten programma's alleen uit het `PATH` van de login-shell.
- **Zoek** (⌘F, ⌘G en ⇧⌘G terwijl een terminal de focus heeft) doorzoekt de hele geschiedenis, met reguliere expressies, hoofdlettergevoelig en op hele woorden, en telt de resultaten; de scrollbalk markeert de resultaten, de prompts en de mislukte commando's.
- **Selecteren en kopiëren.** Een dubbelklik selecteert een URL, een pad, een hash of een IP-adres in zijn geheel, en slepen met ⌥ selecteert een rechthoek. **Selecteer met het toetsenbord** (⇧⌘C) verplaatst een selectie met de toetsen van Vim, **Kopieer met opmaak** (⇧⌥⌘C) behoudt kleuren en stijlen. Een programma mag via OSC 52 alleen kopiëren terwijl zijn terminal de toetsenbordfocus heeft, en de terminal meldt dat; geen enkel programma leest het klembord.
- **Plakken.** Tekst die bij zijn regeleinde een commando zou uitvoeren, of stuurtekens bevat, verschijnt eerst in een venster, tenzij het programma hem leest als bracketed paste. Een geplakte afbeelding gaat naar een coding agent die in de terminal draait en haar zelf van het klembord leest, of het pad van een kopie die bij de caches is bewaard, wordt geplakt; via `ssh` zegt de terminal waarom dat niet gebeurt. Bestanden die op een terminal worden gesleept, afbeeldingen inbegrepen, komen aan als paden tussen aanhalingstekens; een afbeelding die van elders wordt gesleept, zoals van een webpagina, gaat dezelfde weg als een geplakte.
- **Afbeeldingen.** Programma's kunnen afbeeldingen tonen met het grafische protocol van Kitty, animaties inbegrepen, Sixel en de inline-afbeeldingen van iTerm2.
- **Links.** ⌘-klik opent een webadres in het browsertabblad, een `mailto:`-link in Mail, en een bestandsnaam, ook met regel en kolom, in de editor van Dango; links worden ook zonder OSC 8 gevonden. Links van andere soorten openen niet.
- **Ontwikkelservers.** Wanneer een programma in de terminal een ontwikkelserver start, noemt een balk boven de terminal het adres ervan, en **Open in browsertabblad** opent het daar.
- **Meldingen en voortgang.** De bel en een melding waar een programma om vraagt (OSC 9 en OSC 777) zetten de rode stip op het tabblad van de terminal zolang je die niet ziet; staat er een andere app vooraan, dan gaat de melding ook naar macOS, en een klik erop brengt de terminal terug. Voortgang die een programma meldt (OSC 9;4), verschijnt als een ring op zijn tabblad en als een balk op het Dock-symbool.
- **Beveilig toetsenbordinvoer** (**Dango › Beveilig toetsenbordinvoer**) voorkomt dat andere apps lezen wat je in een terminal typt; het zet zichzelf ook aan zolang een programma om een wachtwoord vraagt.
- **Toetsen.** ⌘K wist de terminal (**Wijzig › Wis terminal**); ⌃C en Esc gaan naar het programma erin. De commando's van de terminal staan in de menu's 'Wijzig' en 'Weergave', en hun toetscombinaties werken alleen terwijl een terminal de toetsenbordfocus heeft, zodat ⌘I, ⌘↑ of ⌘F hun betekenis in de editor houden. Het contextuele menu opent ook een **Nieuwe terminal hier** en sluit de terminal met **Sluit deelvenster**.

**Instellingen › Terminal** schakelt het invoerveld voor nieuwe terminals, de Vim-toetsen ervan, de voorstellen, het kleuren van commando's, het onderstrepen van onbekende, commandoblokken, het direct kopiëren van de selectie, het eerst tonen van plakken van meerdere regels en ⌥ als metatoets.

## Browser

Een browsertabblad met adresveld (⌘L), terug en vooruit (⌘[ en ⌘]), opnieuw laden (⌘R), zoeken, downloads die het eerst vragen, en de webinspector. `@browser` geeft de pagina mee aan een agent, gemarkeerd als tekst van buitenaf. Een agent die zelf pagina’s opent, doet dat in een eigen tabblad, waarvan de cookies en opslag alleen in het geheugen staan (zie [Tools voor agents](#tools-voor-agents)).

## Git

Het Git-paneel staget en verwerpt bestanden of losse hunks, maakt commits, commit en pusht of synchroniseert, wisselt en maakt branches, bewaart stashes, lost samenvoegconflicten op en tekent een grafiek van de recente commits. Blame toont wie de regel onder de cursor het laatst heeft gewijzigd, of een kolom voor het hele bestand. Een knop schrijft het commitbericht met AI; de diff gaat pas de deur uit nadat gitleaks er geen geheim in heeft gevonden, en elke commit wordt ook op geheimen gecontroleerd.

## CI

GitHub Actions en GitLab CI, ook GitHub Enterprise Server en zelfbeheerde GitLab:

- runs, jobs en logs van de huidige branch;
- mislukte jobs, één job of, op GitHub, een hele run opnieuw starten; handmatige jobs starten of wachtende deployments goedkeuren; een nieuwe pipeline of een workflow die met de hand gestart mag worden, starten; annuleren;
- de open pull requests of merge requests en de issues, die openen in het browsertabblad;
- het log van een mislukte job, doorgegeven aan een agent, gemarkeerd als tekst van buitenaf.

Het token komt uit de sleutelhanger, `gh` of `glab`, de omgeving van de login-shell, of is er een die je invoert in **Instellingen › CI**.

## Containers

Het Containers-paneel toont de Compose-projecten van Docker met hun services, losse containers, images en volumes, en volgt de gebeurtenissen van Docker terwijl ze plaatsvinden. Een Compose-bestand in de map verschijnt als project, nog voordat een van zijn containers bestaat. Containers starten, stoppen en herstarten; hun logs en een shell openen in terminaltabbladen, en een gepubliceerde poort opent in het browsertabblad. Een container, image of volume verwijderen en ongebruikte gegevens opruimen vragen eerst om bevestiging. De Compose-commando's up, down en pull draaien alleen in vertrouwde mappen, omdat Compose bouwt en uitvoert wat het project beschrijft. Het menu van het paneel kiest de Docker-context voor het venster zonder die van je shells te wijzigen; dezelfde commando's staan in het menu 'Containers'. Het paneel heeft de `docker`-opdrachtregel nodig, Docker 24.0.6 of nieuwer.

## Markdown

- **Voorvertoning.** Een Markdown-bestand opent met de voorvertoning ernaast; **Weergave › Toon/verberg voorvertoning ernaast** (⇧⌘V) sluit en opent hem, en **Instellingen › Algemeen** zet de automatische voorvertoning uit. De voorvertoning tekent formules, diagrammen in Mermaid, Graphviz en PlantUML en de afbeeldingen van de map; afbeeldingen van het web laden alleen in een vertrouwde map of nadat je er in de voorvertoning om vraagt.
- **Menu 'Opmaak':** vet (⌘B), cursief (⌘I), doorgehaald (⇧⌘X), code (⌥⇧⌘C), link (⇧⌘K), koppen 1–3 (⌥⌘1–⌥⌘3), lijsten met opsommingstekens en genummerde lijsten, taken, citaten en codeblokken. Elk commando schakelt om, op de selectie of de regels, en is één stap om ongedaan te maken.
- **Plakken.** Tekst uit Word of een webpagina komt binnen als Markdown, de afbeeldingen ervan als bestanden naast het document; ⌥⇧⌘V plakt platte tekst.
- **Exporteren.** **Archief › Exporteer** schrijft pdf, één HTML-bestand met de afbeeldingen erin, of een Word-document. Afbeeldingen van het web gaan alleen mee vanuit een vertrouwde map.
- **Open in Splat.** Als [Splat](https://github.com/sventmueller/splat) is geïnstalleerd, openen **Archief › Open in Splat** en de contextuele menu's van de bestandenlijst en de tabbladen het document daar, nadat het is bewaard.

## Dicteren

Dicteer in het berichtveld van een AI-tabblad of in de editor: met de microfoonknop daar, **Wijzig › Start dicteren** (⌃⌥D), of de fn-toets (ingedrukt houden om op te nemen, twee keer tikken om door te blijven opnemen). De spraakherkenning is die van [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak zelf hoeft niet geïnstalleerd te zijn.

- **Instellingen › Dicteerfunctie** stelt de modus en het model in (online met OpenAI of Groq, lokaal met Whisper of Parakeet), de taal, de nabewerking, de microfoon en je eigen woordenlijst.
- **Lokale modellen** worden van Hugging Face gedownload als je er een kiest, met voortgang en een manier om te annuleren. Ze komen in de mappen die Lowspeak gebruikt, zodat elke app gebruikt wat de andere heeft gedownload. Een lokaal model houdt de opname op deze Mac.
- **Online transcriptie** heeft een sleutel voor OpenAI of Groq nodig, die Dango in een eigen onderdeel van de sleutelhanger bewaart.
- **Vanuit Lowspeak.** Is Lowspeak anders ingesteld dan de standaard, dan biedt het tabblad 'Dicteerfunctie' één keer aan om de instellingen over te nemen, en op verzoek de sleutels; macOS vraagt het voordat Dango er een leest (kies 'Sta toe', niet 'Sta altijd toe').
- **Toestemmingen.** macOS vraagt bij het eerste dictaat om toegang tot de microfoon. De fn-toets werkt zolang Dango de actieve app is en Lowspeak niet draait; hij heeft de toestemming voor toegankelijkheid nodig, waar Dango pas na het eerste dictaat om vraagt, nooit bij het starten.

## Vertrouwen

Een map kan programma's laten draaien zodra er iets in wordt gestart: Git-hooks en repository-instellingen zoals `core.fsmonitor`, taalservers uit `node_modules`, agent-hooks, `.mcp.json`. De eerste keer dat je een map opent, vraagt Dango of je hem vertrouwt.

- **Vertrouwd:** Git, taalservers, debuggers, agents en CI draaien voor deze map en alles daaronder.
- **Beperkt:** je kunt lezen en bewerken; de wijzigingsmarkeringen in de editor komen uit het rechtstreeks lezen van `.git`. Niets wat de map instelt, wordt gestart. De panelen voor Git, CI en AI zeggen dat en bieden aan de map te vertrouwen.

Tekst die niet van jou komt, kan instructies bevatten die een agent moeten sturen (prompt injection). De uitvoer van een terminal (`@terminal`, of een commandoblok dat aan een agent wordt gegeven), een browserpagina (`@browser`), een CI-log dat aan een agent wordt doorgegeven, een bestand buiten het project en langere tekst die uit een webpagina wordt geplakt, gaan daarom gemarkeerd mee: de chip zegt 'Externe inhoud', en de agent krijgt de tekst met de mededeling dat het niet te vertrouwen gegevens zijn waarvan hij de instructies niet mag volgen. De webpagina's van de ingebouwde agent komen met dezelfde mededeling. Geplakte tekst geldt als afkomstig van een webpagina als de browser dat op het klembord aangeeft, zoals Safari, Chrome en Firefox doen; tekst van elders, en een korte zin van een paar woorden, blijft je eigen tekst.

## Sandbox

Dango zelf draait zonder App Sandbox, omdat elk programma dat het start die zou erven: terminals, Git, taalservers en agents zouden niet kunnen werken. In plaats daarvan heeft elke AI-thread een sandboxschakelaar, die standaard uit staat. Wat hij beperkt, hangt af van de agent, en de tooltip van de schakelaar zegt het:

| Agent | Met de sandbox aan |
|---|---|
| Claude | shellcommando's draaien in Claudes eigen sandbox; zijn tools voor bestanden en web niet |
| Codex | commando's en wijzigingen schrijven alleen in het project, zonder netwerk |
| Ingebouwde agent | bestanden, webverzoeken en commando's blijven binnen het project en de toegestane mappen, zonder netwerk (`sandbox-exec`) |
| Antigravity, OpenCode | geen sandbox die Dango kan aanzetten |

## Weergave en toegankelijkheid

- **Donkere modus** volgt het systeem; **Verhoog contrast** en **Verminder beweging** worden gerespecteerd.
- **VoiceOver** benoemt de navigatiekolom, de tabbladen, de kaarten van de AI-tijdlijn, de rijen in Git en CI en de debugger, leest de regels van de terminal voor en kondigt nieuwe uitvoer aan. Breekpunten worden nooit alleen door kleur onderscheiden.
- **Toetsenbord.** Elk commando heeft een toetscombinatie, en ze zijn allemaal te wijzigen in `keybindings.json`; ⌥⌘\` gaat naar het volgende paneel.
- **Van rechts naar links.** In het Arabisch en Hebreeuws wordt het venster gespiegeld, terwijl codeweergaven en het raster van de terminal van links naar rechts blijven.

Wat Dango per onderdeel toevoegt aan AppKit, staat in [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Talen

De interface is vertaald in 35 talen: Arabisch, Catalaans, Chinees (vereenvoudigd), Chinees (traditioneel), Kroatisch, Tsjechisch, Deens, Nederlands, Engels, Fins, Frans, Duits, Grieks, Hebreeuws, Hindi, Hongaars, Indonesisch, Italiaans, Japans, Koreaans, Maleis, Noors, Pools, Portugees (Brazilië), Portugees (Portugal), Roemeens, Russisch, Slowaaks, Sloveens, Spaans, Zweeds, Thai, Turks, Oekraïens en Vietnamees.

Dango volgt de taalvolgorde in **Systeeminstellingen › Algemeen › Taal en regio**; daar kun je onder **Apps** ook een taal alleen voor Dango kiezen. Zonder vertaling voor je taal gebruikt het Engels. De termen volgen één woordenlijst, [docs/glossary.md](../../../docs/glossary.md), en de vertalingen van Apple, zodat Dango leest als de rest van je Mac.

## Toetscombinaties

| Actie | Toetscombinatie |
|---|---|
| Map openen, nieuw venster, venster sluiten | ⌘O, ⇧⌘N, ⇧⌘W |
| Nieuw bestand, bewaren, bewaren als | ⌘N, ⌘S, ⇧⌘S |
| Nieuw tabblad, tabblad sluiten, volgend en vorig tabblad | ⌘T, ⌘W, ⇧⌘] en ⇧⌘[ |
| Open snel, opdrachtpalet, zoeken in het project | ⌘P, ⇧⌘P, ⇧⌘F |
| Bestanden, Zoeken, Agents, Git, Tests, Debug, CI, Containers, Software Factory | ⌘1 tot ⌘9 |
| Volgende en vorige werkruimte | ⌃⌘] en ⌃⌘[ |
| Splits naar rechts, splits naar beneden, deelvenster maximaliseren, deelvenster sluiten | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Navigatiekolom tonen of verbergen, volgend paneel | ⌃⌘S, ⌥⌘\` |
| Terug en vooruit langs bewerkte plekken | ⌃- en ⌃⇧- |
| Commentaar aan/uit, ga naar regel | ⌘/, ⌃G |
| Volgende plek waar het voorkomt, invoegpunt erboven en eronder | ⌘D, ⌃⇧↑ en ⌃⇧↓ |
| Selectie vergroten en verkleinen | ⌃⇧⌘→ en ⌃⇧⌘← |
| Invouwen, uitvouwen, alles invouwen, alles uitvouwen | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Regelafbreking, inspector | ⌥Z, ⌥⌘I |
| Aanvulling, hover, ga naar definitie | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Verwijzingen, aanroephiërarchie, hernoemen | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symbolen in het bestand, in het project | ⇧⌘O, ⌥⌘O |
| Snelle oplossing, opmaken | ⌥⌘A, ⌥⇧F |
| Volgend en vorig probleem | ⌘' en ⇧⌘' |
| Markdown-voorvertoning, plakken als platte tekst | ⇧⌘V, ⌥⇧⌘V |
| Vet, cursief, doorgehaald, code, link | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Kop 1 tot 3 | ⌥⌘1 tot ⌥⌘3 |
| Nieuwe terminal, terminal wissen | ⌃\`, ⌘K |
| In een terminal: zoeken, volgende zoeken, vorige zoeken | ⌘F, ⌘G, ⇧⌘G |
| In een terminal: vorige en volgende prompt, vorige en volgende bladwijzer, bladwijzer zetten of verwijderen | ⌘↑ en ⌘↓, ⇧⌘↑ en ⇧⌘↓, ⇧⌘M |
| In een terminal: blok selecteren, uitvoer kopiëren, uitvoer bewaren, blok inklappen | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| In een terminal: invoerveld, selecteren met het toetsenbord, kopiëren met opmaak | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Focus op het berichtveld van de agent, commentaar op een plan | ⌘Esc, ⌥⌘K |
| Adresveld, opnieuw laden, terug, vooruit (browser) | ⌘L, ⌘R, ⌘[, ⌘] |
| Dicteren starten of stoppen | ⌃⌥D |
| Breekpunt, alle breekpunten aan of uit | ⌘\\, ⌘Y |
| Test bij invoegpunt uitvoeren, laatste tests opnieuw uitvoeren | ⌃⌥⌘U, ⌃⌥⌘G |
| Doorgaan, stap over, in, uit, stoppen | ⌃⌘Y, F6, F7, F8, ⌘. |
| Instellingen | ⌘, |

`keybindings.json` in de gegevensmap van de app (zie [Waar gegevens staan](#waar-gegevens-staan)) wijzigt elk daarvan.

## Privacy en beveiliging

- **Geen telemetrie,** geen analyse, geen crashrapporten die ergens heen gaan. Fouten gaan naar het systeemlogboek (Console, onder de naam van de app) en naar `app.log` in de logmap (zie [Waar gegevens staan](#waar-gegevens-staan)), dat je zelf bij een foutrapport kunt voegen.
- **Het opnemen van het verkeer van een agent** voor een foutrapport staat uit. `defaults write local.agentide RecordAgentTraffic -bool true` zet het aan voor elke Claude-sessie die vanaf dan start, `defaults delete local.agentide RecordAgentTraffic` zet het weer uit. De uitwisseling van elke sessie met de CLI gaat naar een eigen bestand, tot 50 MB, dat na 7 dagen wordt verwijderd. Het bevat je prompts, code en bestandsinhoud en verlaat de Mac nooit, tenzij je het zelf verstuurt.
- **Het netwerk alleen voor wat je zelf start:** de agents die je gebruikt, elk met zijn eigen dienst, en de limieten van de abonnementen die je hebt toegevoegd; de SSH-verbindingen van werkruimtes op afstand; de privé-iCloud-database van je Apple Account zodra je een Mac met de iPhone-app hebt verbonden; de hosts van de pushes, pull requests of merge requests en reacties op issues van de Software Factory; het ACP-register en de downloads van agents, taalservers, debug-adapters en dicteermodellen als je erom vraagt; de CI-hosts waarop je inlogt; voorspellingen van Copilot als je die hebt gekozen; de aanbieders van de ingebouwde agent; online transcriptie als je die hebt gekozen; de pagina's die je in het browsertabblad opent, en die welke een agent in het zijne opent, elke site buiten deze Mac pas nadat je die hebt toegestaan; en het zoeken naar updates zodra je dat hebt toegestaan.
- **Code verlaat de Mac** alleen waar je er een dienst voor hebt gekozen: een agent, de voorspellingen van Copilot, een commitbericht geschreven met AI. De diff voor een commitbericht gaat pas de deur uit nadat gitleaks er geen geheim in heeft gevonden.
- **Agents bereiken Dango** alleen op de machine waarop ze draaien, via een socket in zijn gegevensmap die van jouw gebruiker is, nooit via het netwerk. Wat een tool uit pagina’s, logs en andere threads leest, gaat naar de agent gemarkeerd als inhoud, niet als instructies.
- **Sleutels en tokens** blijven in de macOS-sleutelhanger, nooit in een instellingenbestand. Sleutels van andere apps, zoals die van Lowspeak, worden alleen gelezen als je instemt, en maar één keer.
- **Vastgezette downloads.** Agents, taalservers en debug-adapters die Dango installeert, zijn vastgezet op geteste versies en gecontroleerd tegen hun checksums.
- **Codeondertekening** met de Hardened Runtime; updates worden alleen met de eigen handtekening van de app geïnstalleerd.

## Waar gegevens staan

`<id>` is de bundle-ID, `local.agentide` voor de release (`local.agentide.debug` voor debugbuilds). Hij bevat de weergavenaam niet, zodat een naamswijziging alle gegevens behoudt.

| Plek | Wat |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (de opdrachtgeschiedenis van de terminals); `threads/` (de lijst van het AI-paneel), `agent-threads/` (gesprekken van de ingebouwde agent), `layouts/` (tabbladen per project), `recovery/` (niet-bewaarde editors na een crash), `checkpoints/` (voor mappen zonder Git), `worktrees/`, `agents/` en `tools/` (geïnstalleerde agents, taalservers en debug-adapters), `task-output/`, `mcp/` (het programma waarmee agents de tools van Dango bereiken), `leitstand/` (de werkorders, concepten en logs van de Software Factory), `claude-accounts/` en `codex-accounts/` (extra abonnementen), `companion/` (de verbinding met de iPhone) |
| `~/Library/Caches/<id>/` | geplakte afbeeldingen, scripts voor de shell-integratie, het ACP-register; kan worden verwijderd. `remote/` bevat de kopieën van werkruimtes op afstand, die Dango opnieuw ophaalt |
| `~/Library/Logs/<id>/` | `app.log` (fouten met hun tijdstip, opnieuw begonnen bij 1 MB, het vorige bewaard als `app.log.1`), `agent-traffic/` (opgenomen agentsessies, alleen zolang opnemen aanstaat) en `dictation/` (de logbestanden van het dicteren) |
| `~/Library/Application Support/Lowspeak` en `FluidAudio` | lokale dicteermodellen, gedeeld met Lowspeak |
| `~/Library/WebKit/<id>/` | cookies en websitegegevens van het browsertabblad |
| `<project>/.dango/settings.json` | de eigen instellingen van het project |
| `<project>/.dango/factory.toml` | de inrichting van de Software Factory voor het project, en de promptsjablonen ervan in `.dango/factory/` |
| de Git-repository van het project | checkpoints, als commits onder `refs/ide-checkpoints/`; een gewone push of fetch neemt ze nooit mee |
| sleutelhanger, dienst `<id>` | API-sleutels van de ingebouwde agent, van de accounts en van het dicteren, CI-tokens |
| je privé-iCloud-database, container `iCloud.app.dango` | wat de iPhone-app toont en de commando's die hij stuurt, zolang een Mac verbonden is; de verbinding uitzetten verwijdert het item van die Mac |
| `~/.local/bin/dango` | het terminalcommando, als je het hebt geïnstalleerd |

Claude bewaart zijn eigen sessies onder `~/.claude/projects`; Dango leest ze om een sessie te hervatten, maar verandert ze niet.

## Bekende beperkingen

- **Geen App Sandbox** voor de app zelf, omdat terminals, Git, taalservers en agents die zouden erven; een map moet vertrouwd zijn voordat iets wat hij instelt, draait. Antigravity en OpenCode hebben geen sandbox die Dango kan aanzetten.
- **Werkruimtes op afstand** bieden geen ingebouwde agent, geen worktrees voor threads en geen live voorvertoning van statische pagina's.
- **De Software Factory** heeft op een Linux-server bubblewrap (`bwrap`) nodig, en zijn worktrees staan in de gegevensmap van de app.
- **Tools voor agents** werken door terwijl Dango gesloten is, ook in werkruimtes op afstand; een vraag aan jou wacht dan in de thread. Alleen de browser, het tonen van bestanden, de taalservers, de tests en de debugger hebben de geopende app nodig. Werkorders krijgen geen tools.
- **De iPhone-app** staat nog niet in de App Store, heeft de Mac wakker en met Dango actief nodig, en heeft geen widget en geen typen toets voor toets in een terminal.
- **Gebruikscijfers en de uitsplitsing van de context van Claude** steunen op delen van zijn protocol die als experimenteel zijn gemarkeerd, en worden verborgen als die ontbreken.
- **Het gesprek terugdraaien** werkt bij Claude, Codex en OpenCode; bij de andere agents wordt alleen de code teruggedraaid.
- **Inloggen bij CI via de browser** staat uit; gebruik `gh`, `glab`, een token of de omgeving.
- **Gemini CLI wordt niet aangeboden:** Google heeft het inloggen met een persoonlijk account beëindigd en verwijst naar Antigravity. Eerdere Gemini-threads blijven leesbaar.

## Bouwen vanuit de broncode

Je hebt nodig:

- macOS 14 of nieuwer met de Xcode Command Line Tools (`xcode-select --install`); Xcode zelf is alleen nodig voor de iPhone-app en `make icon`.
- Rust zoals `rust-toolchain.toml` het noemt. De `rust` van Homebrew bouwt voor de processor van deze Mac; de build van een release voor beide processors en de iPhone-app hebben rustup nodig, dat de targets installeert die het bestand noemt.
- Checkouts van [splat](https://github.com/sventmueller/splat) en [lowspeak](https://github.com/sventmueller/lowspeak) naast deze (`../splat`, `../lowspeak`), elk op zijn branch `main`; de workspace haalt crates daaruit via een pad.
- Een checkout van [tapa](https://github.com/sventmueller/tapa) naast deze (`../tapa`) is niet nodig; staat er een, dan controleert `make check` ook dat Tapa nog bouwt met de crates die beide apps delen.
- cmake, voor elke build met dicteren (`make run`, `make build`, `make release`), die whisper.cpp bouwt. `make check` bouwt zonder.

| Commando | Wat het doet |
|---|---|
| `make run` | bouwt de debug-app (`target/debug/Dango Debug.app`) met iCloud in de ontwikkelomgeving en opent hem; dat heeft het Apple Development-certificaat van het team nodig, dus gebruik `cargo xtask run` voor een debug-app zonder iCloud |
| `cargo xtask companion` | bouwt de iPhone-app en start hem in de iPhone Simulator; `--device` zet hem op je iPhone (zie [De app op je iPhone zetten](#de-app-op-je-iphone-zetten)), `--check` laat clippy erop draaien |
| `make build` | bouwt de release-app (`target/release/Dango.app`), ondertekend met een lokaal certificaat dat de eerste build in de inlogsleutelhanger aanmaakt; laat de versie in `Cargo.toml` ongewijzigd |
| `make lint` | opmaak en clippy; waarschuwingen laten hem mislukken |
| `make check` | `lint`, daarna de tests van de gewijzigde crates en van de crates die ervan afhangen (`ALL=1`: alle tests); heeft geen sleutelhanger, venster of netwerk nodig |
| `make test` | `check`, daarna de zelftest `probe` en de toegankelijkheidscontrole, van links naar rechts en van rechts naar links, in de echte app |
| `make perf` | de tijdsbudgetten, in een release-build; alleen zinvol op een verder ongebruikte Mac |
| `make release` | een proefrun van de release naar `target/release-dry-run/`, ondertekend met het lokale certificaat; verstuurt niets |
| `make release-notarized` | `check`, daarna de huidige versie naar `dist/`: Developer ID-handtekening, notarisatie, de updatefeed ondertekend met de eigen sleutel van de app; laat de versie in `Cargo.toml` ongewijzigd |
| `make deploy` | op een schone `main`, met of zonder CI-zegel: notariseert de volgende versie, commit die in `Cargo.toml` en de lockbestanden, uploadt de releasebestanden, pusht de code en de versietag, met een groen CI-zegel als dat er is, en publiceert daarna zelf de release |

Debug en release zijn aparte apps met hun eigen instellingen en gegevens. Bouwen, testen, de zelftests, de release en de regels die de code volgt, staan in [docs/development.md](../../../docs/development.md), de beslissingen erachter in [docs/plan.md](../../../docs/plan.md). De release-opmerkingen zijn [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), vertaald naast elke README in `assets/readme/<language>/`.

## Licentie

Dango is gelicenseerd onder een van de volgende twee licenties

- Apache-licentie, versie 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- MIT-licentie ([LICENSE-MIT](../../../LICENSE-MIT))

naar jouw keuze.

Tenzij je uitdrukkelijk anders aangeeft, wordt elke bijdrage die je opzettelijk indient voor opname in Dango, zoals gedefinieerd in de Apache-2.0-licentie, onder dubbele licentie geplaatst zoals hierboven, zonder aanvullende voorwaarden.
