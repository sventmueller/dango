<p><img src="../../readme-icon.png" alt="Dango-symbol" width="147" height="147"></p>

# Dango

**Den native macOS-editoren for arbeid med kodeagenter.**

Dango samler koden, agentene som endrer den, og alt rundt dem i ett vindu, med hvert prosjekt som et arbeidsområde i sidepanelet, på denne Macen eller på en tjener over SSH: en editor med språktjenere og forutsigelser mens du skriver, terminaler, en nettleser, Git, CI, en debugger og KI-tråder med Claude, Codex, Antigravity, OpenCode eller en agent som er bygd inn i appen. Software Factory gjør et mål om til en arbeidsordre som agenter planlegger, bygger og kontrollerer mens du godkjenner planen og aksepterer resultatet, og iPhone-appen holder øye med agentene dine når du er borte fra Macen. Hver agent arbeider i den samme tidslinjen, spør før den endrer filer eller kjører kommandoer, og etterlater et sjekkpunkt før hver ledetekst, slik at du kan gå gjennom og spole tilbake det den har gjort, melding for melding. Ingenting en mappe konfigurerer, kjører før du stoler på den, og tekst utenfra når en agent merket som ikke klarert. Dikter inn i editoren og meldingsfeltet, og talegjenkjenningen kan bli værende på Macen din. Dango er skrevet i Rust på ekte AppKit-kontroller, uten Electron, snakker 35 språk og har ingen telemetri.

[![Last ned Dango (Apple Silicon)](https://img.shields.io/badge/Last_ned_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Last ned Dango (Intel)](https://img.shields.io/badge/Last_ned_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): signert og notarisert av Apple, for macOS 14 eller nyere på Apple Silicon og Intel.

**Har du funnet en feil?** [Opprett et issue](https://github.com/sventmueller/dango/issues/new), og skriv hvilken agent og hva slags prosjekt det gjaldt.

[![Rust, 2024-utgaven](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 eller nyere](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon og Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit via objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 språk i grensesnittet](https://img.shields.io/badge/languages-35-4C9A2A) ![Ingen telemetri](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Signert med Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Lisens: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#lisens)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · **Norsk** · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Innhold

- [Funksjoner i korte trekk](#funksjoner-i-korte-trekk)
- [Krav](#krav)
- [Installering](#installering)
- [Kom i gang](#kom-i-gang)
- [Arbeidsområder](#arbeidsområder)
  - [Eksterne arbeidsområder](#eksterne-arbeidsområder)
- [KI-agenter](#ki-agenter)
  - [Tidslinjen](#tidslinjen)
  - [Tillatelser og moduser](#tillatelser-og-moduser)
  - [Sjekkpunkter og worktrees](#sjekkpunkter-og-worktrees)
  - [Verktøy for agenter](#verktøy-for-agenter)
  - [Å overlate en tråd](#å-overlate-en-tråd)
  - [Kontoer](#kontoer)
- [Software Factory](#software-factory)
- [Automatisering](#automatisering)
- [iPhone-appen](#iphone-appen)
  - [Slik får du appen på iPhonen din](#slik-får-du-appen-på-iphonen-din)
- [Editor](#editor)
- [Språktjenere](#språktjenere)
- [Tester](#tester)
- [Debugger](#debugger)
- [Terminal](#terminal)
- [Nettleser](#nettleser)
- [Git](#git)
- [CI](#ci)
- [Containere](#containere)
- [Markdown](#markdown)
- [Diktering](#diktering)
- [Tillit](#tillit)
- [Sandkasse](#sandkasse)
- [Utseende og tilgjengelighet](#utseende-og-tilgjengelighet)
- [Språk](#språk)
- [Tastatursnarveier](#tastatursnarveier)
- [Personvern og sikkerhet](#personvern-og-sikkerhet)
- [Hvor dataene ligger](#hvor-dataene-ligger)
- [Kjente begrensninger](#kjente-begrensninger)
- [Bygg fra kildekoden](#bygg-fra-kildekoden)
- [Lisens](#lisens)

## Funksjoner i korte trekk

- **Alle agenter i én tidslinje.** Claude via sin egen kommando `claude`, Codex, Antigravity og OpenCode via Agent Client Protocol, flere fra ACP-registeret og en agent bygd inn i appen for Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama og LM Studio. Svar, verktøykall, forespørsler om tillatelse, planer, gjøremål, underagenter og bakgrunnsoppgaver ser like ut uansett hvilken agent som kjører.
- **Gå gjennom og spol tilbake.** Før hver ledetekst lagrer Dango et sjekkpunkt. Det en agent har endret, kan gås gjennom og spoles tilbake per melding, og en tråd kan arbeide i sitt eget Git-worktree og levere arbeidet sitt med sammenslåing eller cherry-pick.
- **Agenter som bruker Dango.** Hver agent får Dangos verktøy uten oppsett: Den starter og følger andre agenter, spør språktjenerne, ser på siden din i en egen nettleserfane og leser terminaler og CI-logger. Alt som har en virkning, spør deg først. En tråd som har nådd grensen sin, fortsetter med en annen agent.
- **Arbeidsområder, lokalt og eksternt.** Hvert prosjekt er et arbeidsområde i sidepanelet til vinduet; ett klikk bytter, og de andre fortsetter å kjøre. Et arbeidsområde kan også ligge på en tjener: Dango kobler til med din egen `ssh`, kjører terminaler, Git og agenter der og holder en skrivebeskyttet kopi på Macen. Filer, terminaler, nettsider, KI-tråder, differ og forhåndsvisninger er macOS-faner, og en fane kan deles i ruter. Sidepanelet inneholder Arbeidsområder, Filer, Søk, Agenter, Software Factory, Automatisering, Git, Tester, Feilsøk, Containere og CI.
- **Software Factory.** En arbeidsordre er et mål med kriterier du kan kontrollere. Agenter i faste roller planlegger, bygger og kontrollerer den i et eget worktree; du godkjenner planen og aksepterer resultatet, og ingenting slås sammen uten deg.
- **Automatisering.** En agents prompt, et skript eller en arbeidsordre til de tidene du setter, på denne Macen eller på en tjener, også mens Dango er lukket. Issues fra GitHub og GitLab utføres først etter at en maintainer har frigitt dem.
- **iPhone-appen.** Arbeidsområdene, agenttrådene, arbeidsordrene, Git, CI, terminalene og filene dine på telefonen, via din egen iCloud: svar på et spørsmål fra en agent, send en ledetekst, se hva den har endret, eller snakk med appen i bilen. Den finnes ikke i App Store ennå; se [Slik får du appen på iPhonen din](#slik-får-du-appen-på-iphonen-din).
- **En ekte kodeeditor.** Syntaksfarger, flere innsettingspunkter, bretting, `.editorconfig`, språktjenere for 21 språk med fullføring, gå til definisjon, referanser, endre navn, hurtigrettinger og hierarkier, og forutsigelser mens du skriver fra GitHub Copilot eller en lokal modell.
- **Debugger, Git og CI innebygd.** Stoppunkter og trinnvis kjøring for Rust, C, C++, Swift, Go, JavaScript, TypeScript og Python; stage enkeltblokker, brancher, stasher, konflikter og en commitgraf; kjøringer, jobber og logger fra GitHub Actions og GitLab CI.
- **Terminalen fra Tapa.** Kommandoblokker der du kopierer, lagrer eller gir utdataene til en agent, et inndatafelt med forslag fra historikken din og prosjektet, søk gjennom hele historikken, bilder fra Kitty, Sixel og iTerm2, og varslinger og fremdrift fra programmene i den.
- **Forsiktig med mappene dine.** En mappe du ikke stoler på, starter ingenting: ingen Git-prosesser, språktjenere, hooks eller agenter. Destruktive Git-kommandoer tillates aldri for godt, og commits sjekkes for hemmeligheter.
- **Diktering.** Snakk inn i editoren og meldingsfeltet, på nett via OpenAI eller Groq eller lokalt med Whisper og Parakeet.
- **Native helt inn til beinet.** AppKit-vinduer, -faner, -menyer og -verktøylinjer, TextKit 2 for editoren, Metal for terminalen, WebKit bare i nettleserfanen. Mørk modus, Øk kontrast og VoiceOver fungerer som i enhver Mac-app.
- **På ditt språk.** Grensesnittet finnes på 35 språk: arabisk, katalansk, kinesisk (forenklet), kinesisk (tradisjonelt), kroatisk, tsjekkisk, dansk, nederlandsk, engelsk, finsk, fransk, tysk, gresk, hebraisk, hindi, ungarsk, indonesisk, italiensk, japansk, koreansk, malayisk, norsk, polsk, portugisisk (Brasil), portugisisk (Portugal), rumensk, russisk, slovakisk, slovensk, spansk, svensk, thai, tyrkisk, ukrainsk og vietnamesisk.

## Krav

- macOS 14 Sonoma eller nyere, på Apple Silicon eller Intel. Dango utvikles og testes på macOS 27.
- For KI-trådene agenten du vil bruke; se [KI-agenter](#ki-agenter).
- For språktjenere og feilsøkingsadaptere, som Dango installerer når du ber om det: Go for gopls og `dlv`; Node.js for tjenerne for TypeScript, Python, PHP, JSON, YAML, CSS, HTML og shell og JavaScript-debuggeren; Xcode Command Line Tools for clangd, sourcekit-lsp og `lldb-dap`. rust-analyzer lastes ned fra GitHub-utgivelsene sine.
- For forutsigelser mens du skriver, et GitHub Copilot-abonnement (det gratis holder) eller en fill-in-the-middle-modell i Ollama eller LM Studio.
- For eksterne arbeidsområder, `ssh`-tilgang til en Linux- eller macOS-tjener med `sha256sum` eller `shasum`, `find` og `mv`; ingenting trenger å installeres der.
- For iPhone-appen, en iPhone med iOS 18 eller nyere, logget på den samme Apple-kontoen som Macen, og for talestyring din egen OpenAI-nøkkel.

## Installering

**Fra diskbildet.** Hver utgivelse har to diskbilder, `Dango-<version>-arm64.dmg` for Apple Silicon og `Dango-<version>-x86_64.dmg` for Intel, begge signert med en Developer ID og notarisert av Apple. Åpne det som passer til Macen din, og flytt Dango til Programmer-mappen. Homebrew velger det riktige med `brew install --cask sventmueller/tap/dango`.

**Oppdateringer.** Dango fra diskbildet holder seg selv oppdatert med [Sparkle](https://sparkle-project.org). Ved andre oppstart spør appen om den selv kan se etter oppdateringer; til du sier ja, sender den ingen forespørsler. **Dango › Søk etter oppdateringer…** ser etter med en gang. Oppdateringer er signert med appens egen nøkkel, som Sparkle kontrollerer før den installerer noe. En versjon du har bygd selv, har ingen oppdateringsfunksjon.

**Fra kildekoden.** Se [Bygg fra kildekoden](#bygg-fra-kildekoden), og flytt deretter `target/release/Dango.app` til `/Applications`.

**Terminalkommandoen.** **Dango › Installer kommandoen «dango»…** skriver et lite skript til `~/.local/bin/dango`, uten administratorrettigheter; `~/.local/bin` må være i `PATH`. Deretter åpner `dango .` den gjeldende mappen og `dango file.rs` en fil. Dango erstatter aldri en fil der som den ikke har skrevet selv.

## Kom i gang

1. **Åpne en mappe** med ⌘O eller `dango <folder>`. Første gang spør Dango om du stoler på den (se [Tillit](#tillit)).
2. **Sidepanelet** veksler mellom Arbeidsområder, Filer (⌘1), Søk (⌘2), Agenter (⌘3), Software Factory (⌘9), Git (⌘4), Tester (⌘5), Feilsøk (⌘6), Containere (⌘8) og CI (⌘7); et høyreklikk skjuler dem du ikke bruker, og ⌃⌘S fjerner sidepanelet.
3. **Hvert dokument er en fane** i vinduet, macOS’ egne faner. «+» på slutten av fanelinjen og ⌘T tilbyr en ny fil, en terminal, nettleseren og hver installerte agent, også i et eget Git-worktree; holder du inne «+», vises det samme som en meny. **Vis › Ruter** deler en fane til høyre (⌃⌘T) eller nedover (⌃⌥⌘T).
4. **Åpne raskt** med ⌘P finner filer, og med `#` prosjektets symboler; ⇧⌘F søker og erstatter i prosjektet.
5. **Snakk med en agent** i en KI-fane. ⌘Esc flytter tastaturfokuset til meldingsfeltet og tilbake.
6. **Innstillinger** med ⌘, inneholder sidene Generelt, Terminal, CI, Agenter, Software Factory, Innebygd agent, Språktjener, Diktering og Forutsigelse.

Verktøylinjen har tilbake og fram gjennom stedene du har redigert (⌃- og ⌃⇧-), branchen, knapper for en ny terminal, KI-tråd og nettleserfane, Del til høyre og Del nedover, inndatafeltet til terminalen, Åpne raskt og aktivitetsoversikten, som viser alt som kjører. Den første fanen i et arbeidsområde er startsiden, med prosjektets branch, endringer og CI-status og de siste øktene du kan fortsette. **Åpne ved siden av** i kontekstmenyen til en fil viser et nytt dokument ved siden av det første. Etter en omstart eller et krasj kommer hvert vindu tilbake med fanene sine, og editorer med ulagret tekst kommer tilbake med teksten. Bilder, lyd, video, skrifter og Office-dokumenter åpnes i en fane via Hurtigvisning, PDF-er via PDFKit.

## Arbeidsområder

Arbeidsområder-panelet øverst i sidepanelet viser prosjektene i et vindu. Et klikk bytter til ett av dem mens de andre fortsetter å kjøre, og en prikk viser et arbeidsområde der agentene arbeider eller venter på deg. Dra radene for å endre rekkefølgen; kontekstmenyen endrer navn på, viser, kopierer stien til eller fjerner et arbeidsområde, og «+» tilbyr nylig brukte mapper og **Ekstern datamaskin…**. En mappe du åpner, legges til i det fremste vinduet, **Vindu › Nytt arbeidsområde…** legger til ett, og ⌃⌘] og ⌃⌘[ bytter til neste og forrige. Vinduene kommer tilbake med arbeidsområdene sine ved oppstart. **Innstillinger › Generelt › Arbeidsområder i sidepanelet** slår dette av, og hver mappe får igjen sitt eget vindu.

### Eksterne arbeidsområder

**Ekstern datamaskin…** i Arbeidsområder-panelet, eller **Fil › Åpne mappe på ekstern datamaskin…**, åpner en mappe på en tjener over SSH. Dango bruker systemets `ssh` med konfigurasjonen og nøklene dine og installerer ingenting på tjeneren. Raden viser kontoen, mappen og om tilkoblingen står; kontekstmenyen kobler til på nytt, kobler fra eller redigerer tilkoblingen, og arbeidsområdet kobler seg til igjen etter en omstart.

- **På tjeneren:** terminaler, agenter, lagring, oppretting, navneendring og sletting av filer, og Git med status, staging, commits, stasher og push. Debuggeren kjører der for Go, Node.js, Python og Rust (Rust krever LLDB på tjeneren).
- **På Macen:** en skrivebeskyttet kopi av mappen som fillisten, søket, Åpne raskt, forhåndsvisningen og språktjenerne leser. Bare speilingen i Dango skriver i den.
- **Når du ber om det:** tester, Prettier, Docker, videresendte porter, CI, sjekkpunkter og agenter starter på tjeneren først etter **Kjør på tjeneren…**, siden de kjører prosjektets kode der.

## KI-agenter

| Agent | Slik kjører den | Dette trenger den |
|---|---|---|
| Claude | kommandoen `claude`, snakket direkte med via stream-json-protokollen | `claude` installert og pålogget; Dango leter i `PATH` for påloggingsskallet, i `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` og `/usr/local/bin`. Pålogging skjer bare i `claude` selv |
| Codex | `codex-acp` via Agent Client Protocol (ACP) | Node.js og npm; Dango installerer den fastlåste pakken når du ber om det |
| Antigravity | `agy acp` | din egen `agy` i `PATH`, eller den fastlåste nedlastingen, installert når du ber om det |
| OpenCode | `opencode acp` | din egen `opencode` i `PATH`, eller den fastlåste nedlastingen, installert når du ber om det |
| Andre ACP-agenter | fra ACP-registeret, som bare hentes når du ber om det | det registeroppføringen oppgir; oppføringer uten sjekksum installeres først når du har bekreftet |
| Innebygd agent | bygd inn i appen, med verktøy for filer, søk, kommandoer, diagnostikk og nettforespørsler | en API-nøkkel for Anthropic, OpenAI, Google Gemini eller OpenRouter, lagret i nøkkelringen; Ollama eller LM Studio på denne Macen uten nøkkel; enhver tjener som snakker API-et til OpenAI eller Anthropic |

**Innstillinger › Agenter** viser hvilke agenter denne Macen har, installerer de andre og oppdateringene deres, og åpner ACP-registeret. Agenter Dango installerer, er låst til testede versjoner og kontrollert mot de publiserte sjekksummene (npm integrity eller SHA-256); Dango kjører ingen `npx`-pakker uten versjon.

### Tidslinjen

Hver agent arbeider i en KI-fane med den samme tidslinjen: svar, verktøykall med utdataene, forespørsler om tillatelse, spørsmål, planer til godkjenning og kommentering (⌥⌘K), gjøremål, underagenter og bakgrunnsoppgaver. To knapper i toppen av fanen viser underagentene og bakgrunnsprosessene som kjører. Nevn en fil, `@terminal` eller `@browser` for å gi agenten innholdet. En grønn prikk på fanen viser en økt i arbeid, en rød en økt som venter på deg, og en varsling sier fra når den er ferdig eller venter mens du ser et annet sted. For Claude viser statuslinjen konteksten og forbruket.

### Tillatelser og moduser

Nye tråder starter i modusen «Manuell»: Agenten spør før den endrer filer eller kjører kommandoer. For destruktive Git-kommandoer (`push --force`, `reset --hard`, `clean -fd`) tilbyr Dango ingen «Tillat alltid». Den innebygde agenten lagrer «Tillat alltid»-reglene sine per prosjekt, viser dem i **Innstillinger › Innebygd agent** og spør ved destruktive Git-kommandoer hver gang, uansett hva som er lagret; Claude og ACP-agentene lagrer slike regler i sin egen konfigurasjon. Med «Tillat alt» og uten sandkasse viser tråden en varig advarsel.

### Sjekkpunkter og worktrees

Før hver ledetekst lagrer Dango et sjekkpunkt, som en commit under `refs/ide-checkpoints/` i prosjektets repository, eller i en egen mappe for et prosjekt uten Git; en vanlig push eller fetch tar dem aldri med. Det en agent har endret, kan gås gjennom og spoles tilbake per melding. En tråd kan arbeide i et eget Git-worktree: Git-panelet viser hva den har endret, og tar over arbeidet med sammenslåing eller cherry-pick.

### Verktøy for agenter

Agentene i trådene dine får Dangos egne verktøy når de starter, gjennom en lokal MCP-tjener som heter `dango`; konfigurasjonsfilene deres forblir som de er. Med dem kan en agent

- lese andre tråder, også tidligere og hva de har endret, terminaler, CI-kjøringer, arbeidsordrer og hva som er igjen av abonnementene dine, se hva du har åpent og markert, vise deg en fil eller en diff og sende deg et varsel;
- starte andre agenter i egne faner, høyst tre samtidig, følge dem og stoppe dem. En agent som er startet slik, arbeider i den modusen som ligger nærmest modusen til agenten som startet den, og kan ikke selv starte andre. **Stopp alle** i Agenter-panelet stopper dem samlet;
- finne definisjoner, bruk, kallere, typer, implementasjoner, dokumentasjon og problemer med språktjenerne Dango har installert, og starte den riktige hvis ingen kjører, gi nytt navn i hele prosjektet, formatere og flytte filer sammen med importene deres;
- kjøre testene dine i Tester-panelet og bruke feilsøkeren: brytepunkter, enkeltsteg, variabler og uttrykk, i en økt du kan følge med på;
- bruke en egen nettleser med opptil åtte faner og ingen av påloggingene dine: den leser sider, klikker, drar, skriver, fyller ut skjemaer, svarer på dialoger, laster opp og ned filer, kjører JavaScript, leser konsollen og nettverksforespørslene, svarer på forespørsler i tjenerens sted og viser en side i en annen størrelse, mørk eller som nettleseren på en iPhone. Den tar bilder av siden, hele eller ett element, og arkiverer PDF-er. En agent i et eksternt arbeidsområde åpner `localhost` på sin egen maskin der;
- åpne terminaler, skrive i dem og lukke dem, committe, pushe, kjøre CI-jobber på nytt, styre arbeidsordrer og sette opp automatiseringer.

Lesing i agentens eget prosjekt spør ikke om noe. Å starte agenter, å kjøre tester og programmer, å lese et annet prosjekt og hvert nettsted utenfor denne Macen spør én gang per prosjekt, og sider bygd inn fra andre nettsteder forblir tomme til nettstedet deres er tillatt; terminaler, commits, push, CI, arbeidsordrer, automatiseringer og hver opplasting til et nettsted spør hver gang. Opplastinger tar bare imot filer fra prosjektet eller fra nettleserens egen mappe, og ingen som ser ut som nøkler eller passord. Ingen verktøy svarer på forespørsler om tillatelse, godkjenner arbeidsordrer, stoler på en mappe eller endrer sikkerhetsinnstillinger. Det du har tillatt, kan trekkes tilbake i **Innstillinger › Agenter**, der verktøyene også kan slås av, nettleseren, språktjenerne og testene med feilsøkeren hver for seg.

Claude, Codex, OpenCode og Antigravity kan også bruke verktøyene fra en hvilken som helst annen terminal: Dango spør én gang om den skal registrere seg hos dem, gjennom deres egen kommando `mcp add`, og hver har sin bryter på samme side.

### Å overlate en tråd

**Overlat til** i toppen av en tråd, i kontekstmenyen i Agenter-panelet og i meldingen om en nådd grense åpner en fane med en annen agent i samme mappe. Den får oppgaven, en forkortet historikk og de endrede filene som sin første melding, og fortsetter. Den forrige agenten trenger ikke å hjelpe, så dette virker også når den har nådd grensen sin; tråden dens blir værende og sier hvem som tok over. En agent du ber om det, kan selv overlate oppgaven sin, med sitt eget sammendrag.

### Kontoer

**Innstillinger › Agenter › Bruk flere kontoer** legger til en kontomeny i verktøylinjen. Den bytter mellom din egen pålogging i `claude` eller `codex`, flere abonnementer, hvert pålogget med `claude auth login` eller `codex login` i en egen konfigurasjonsmappe, og API-nøkler, som blir i nøkkelringen. Menyen viser femtimers- og ukesgrensene for hvert abonnement, og nye økter og arbeidsordrer bruker kontoen du har valgt.

## Software Factory

Software Factory (⌘9) utfører arbeidsordrer: et mål med kriterier du kan kontrollere, skrevet for hånd eller hentet fra et issue med **Bruk som arbeidsordre** i CI-panelet. **Fil › Ny arbeidsordre…** åpner et utkast, som tar imot filer, bilder og tekst, sjekket for hemmeligheter først. Med planlegging skriver en planlegger spesifikasjonen, kan stille deg spørsmål eller dele målet i to til åtte delordrer, og du godkjenner den; direkte starter byggeren med en gang. En enkel arbeidsordre er den lette veien for noe lite: én agent uten planlegger og kontrollør, kriterier bare hvis du vil, deretter prosjektets kontroller og din aksept. Agenter i faste roller, planlegger, bygger, kontrollør og hjelper, arbeider i et eget Git-worktree, og prosjektets kontroller og kontrolløren kjører før du ser resultatet.

Fanen til arbeidsordren viser hva som kjører nå, differen med aksepter og forkast per blokk, og testrapporten. Du aksepterer resultatet, og først da slås det sammen; på forespørsel pusher fabrikken branchen, åpner en pull request eller merge request og kommenterer på issuet, etter at gitleaks ikke har funnet noen hemmelighet. Den første arbeidsordren i et prosjekt setter opp fabrikken med en prøvekjøring, og bare en grønn prøvekjøring skriver `.dango/factory.toml`. **Innstillinger › Software Factory** stiller inn budsjettet per arbeidsordre, hvor mange som kjører samtidig, og om arbeidsordrer på pause fortsetter etter en omstart.

## Automatisering

Panelet Automatisering viser det som går av seg selv i prosjektet, hver med en bryter, neste tidspunkt og hvordan det gikk sist. Velger du en, åpnes en fane der du setter den opp, kjører den med en gang og leser de siste 30 kjøringene. En automatisering er én av fire ting:

- **en prompt** til en agent i en egen fane, i tillatelsesmodusen du velger;
- **et skript** med miljøet fra påloggingsskallet ditt;
- **en arbeidsordre** i Software Factory, enkel eller med planlegger og kontrollør; det opprettes ingen ny så lenge den forrige fortsatt er åpen;
- **frigitte issues** fra GitHub, GitLab, Forgejo eller Gitea, opptil det antallet per kjøring du setter, hver som en enkel arbeidsordre.

Den kjører med et visst antall minutters mellomrom, på bestemte ukedager, én gang i måneden eller én enkelt gang. Dango Server kjører den, på denne Macen eller på tjeneren til et eksternt arbeidsområde, så selve Dango kan være lukket; en Mac som sov gjennom et tidspunkt, tar det igjen én gang når den våkner. En kjøring har en lengste varighet, en automatisering som mislykkes tre ganger på rad, slår seg av, og **Sett alle på pause** holder igjen alle tidsplanene på tjeneren.

Det som trenger deg, står øverst i panelet under **Venter på deg**: spørsmål, endringer du skal akseptere, feil og funn. En agent som ikke fant noe å melde, holder seg stille.

**Et issue utføres først etter at en maintainer har frigitt det.** Enten frigir du det i panelet etter å ha lest teksten, eller så gjør en etikett det på GitHub og GitLab, hvis du tillater det for prosjektet. Dango sjekker da hvem som satte etiketten, at vedkommende nå er maintainer eller høyere, og at tittel og tekst ikke er endret siden; kan noe av dette ikke fastslås, venter issuet på klikket ditt. Kommentarer leses aldri, og ingenting går til repositoryet før du har akseptert det. Skript og prompter kjører med dine rettigheter og uten sandkasse; til arbeid med tekst fra andre bør du bruke en arbeidsordre.

## iPhone-appen

iPhone-appen viser arbeidsområdene på alle Mac-maskinene dine med terminalene, agenttrådene og arbeidsordrene deres, og begynner med det som trenger deg: spørsmål fra agenter, arbeidsordrer som venter ved en port, mislykkede pipelines og terminaler. Fra telefonen kan du:

- **følge en agenttråd,** sende en ledetekst, svare på spørsmålene og forespørslene om tillatelse, stoppe den eller starte en ny, og se hva den har endret per sjekkpunkt, med differen og tilbakespoling;
- **svare fra en varsling:** når en agent venter på en tillatelse, har varslingen Tillat og Avslå;
- **se på Git og CI,** committe og pushe i en klarert mappe, kjøre mislykkede jobber på nytt eller la en agent rette dem;
- **lese de siste linjene i en terminal,** stoppe kommandoen som kjører, skrive en kommando når skallet venter, og åpne en ny terminal;
- **følge og godkjenne arbeidsordrer** i Software Factory;
- **bla gjennom filene,** lese og redigere tekstfiler på opptil 256 KB, opprette nye og forhåndsvise bilder, PDF-er, lyd, video og dokumenter på opptil 20 MB;
- **snakke med appen** via Realtime API fra OpenAI med din egen nøkkel, for eksempel i bilen over Bluetooth, og diktere inn i meldingsfeltet til en tråd. Ett minutt samtale koster omtrent 2 til 5 cent. Commits, push, tilbakespoling og aksept av en arbeidsordre er ikke tilgjengelig med stemmen, og en tillatelse gis først når appen har lest den opp og du har sagt ja.

Dango har ingen egen tjener: Macen og telefonen utveksler tilstanden og kommandoene sine via den private iCloud-databasen til Apple-kontoen din. Slå på **Innstillinger › Generelt › iPhone › Koble til iPhone-appen** på hver Mac du vil se; mens den er av, skriver den Macen ingenting til iCloud. Agentene fortsetter å kjøre på Macen, så den må være våken: En kommando til en Mac som sover, venter i opptil ti minutter, og appen sier fra når en Mac ikke svarer. Filer utenfor prosjektet og hemmeligheter som `.env` sendes aldri til telefonen.

### Slik får du appen på iPhonen din

Appen finnes ikke i App Store ennå. Inntil den gjør det, kommer den bare på en iPhone når den er bygd fra kildekoden og signert av Apple-utviklerteamet som eier iCloud-containeren til Dango, slik at den kan snakke med den utgitte Dango:

1. Klargjør Macen som i [Bygg fra kildekoden](#bygg-fra-kildekoden), med Xcode installert og rustup, som legger til iOS-målene som `rust-toolchain.toml` angir.
2. Teamets Apple Development-sertifikat må være den eneste «Apple Development»-identiteten i påloggingsnøkkelringen.
3. iPhonen må være registrert i teamets utviklingsprofil, `assets/provisioning/companion-development.mobileprovision`; å registrere en telefon betyr en ny profil i repositoryet.
4. Slå på **Innstillinger › Personvern og sikkerhet › Utviklermodus** på iPhonen, koble den til Macen med kabel én gang, og stol på Macen.
5. Kjør `cargo xtask companion --device`. Den bygger appen, signerer den, installerer den på den første sammenkoblede iPhonen og starter den.
6. Slå på **Koble til iPhone-appen** i Dango på Macen; for talestyring skriver du inn OpenAI-nøkkelen din i innstillingene til appen, der den blir i nøkkelringen på telefonen.

Uten teamets sertifikat kjører appen likevel i iPhone-simulatoren: `cargo xtask companion --demo --show` starter den med eksempeldata.

## Editor

- **Syntaksfarger, linjenumre og endringsmerker** mot siste commit, søk og erstatt, Åpne raskt (⌘P) og søk i prosjektet (⇧⌘F).
- **Innrykk** følger filen og `.editorconfig`: tabulatorer eller mellomrom, automatisk innrykk, parentespar.
- **Flere innsettingspunkter:** ⌥-klikk, ⌥-dra for en kolonne, ⌃⇧↑ og ⌃⇧↓, ⌘D for neste forekomst. **Utvid markering** (⌃⇧⌘→) og **Forminsk markering** (⌃⇧⌘←) gjør markeringen større og mindre langs strukturen i koden.
- **Kommandopalett** (⇧⌘P) finner hver kommando i menyene etter navn.
- **Bretting** (⌥⌘← og ⌥⌘→, med ⇧ for alt), slå kommentar av/på (⌘/), gå til linje (⌃G), synlige mellomrom og linjebryting (⌥Z). For Rust, Go, TypeScript, JavaScript, Python og JSON virker bretting, disposisjonen, brødsmulestien og festet rulling uten språktjener.
- **Filer beholder tegnkodingen**, byte order mark og linjeskiftene sine. En fil som endres på disken, lastes inn på nytt når editoren ikke har ulagret tekst; ellers tilbyr en linje forskjellene og en sammenslåing. En fil på 20 MB eller mer, eller med en linje på over 10 000 tegn, åpnes skrivebeskyttet med en melding.
- **Forutsigelser mens du skriver.** Mens du skriver, vises et forslag i grått, og Tab tar det. Det kommer fra GitHub Copilot eller fra en lokal modell i Ollama eller LM Studio, som valgt i **Innstillinger › Forutsigelse**; en lokal modell holder koden din på denne Macen.
- **Minikart og festet rulling** (Editor-menyen): et smalt bilde av hele filen ved siden av teksten, og overskriftslinjene til blokkene den øverste linjen står i, holdt fast over den.
- **Diagnostikk på linjeslutt** (Vis-menyen): den alvorligste meldingen for hver linje etter et sekunds ro, med et symbol for alvorlighetsgraden.
- **Live-forhåndsvisning av statiske sider:** Editor › Åpne i nettleserfane lar Dango selv levere sidene i en mappe du stoler på, og laster inn fanen på nytt når en fil lagres.
- **Prettier** formaterer JavaScript, TypeScript, CSS, HTML, Markdown og mer der prosjektet setter det opp, med prosjektets egen `node_modules/.bin/prettier`; innstillingen `formatter` velger formateringsverktøyet per språk.
- **Vim-modus** (Editor › Vim-modus): modusene Normal, Sett inn, Visuell og Erstatt, antall, operatorer med bevegelser og tekstobjekter, `.`, registre, merker og makroer. `u` og ⌃R bruker Angre i editoren, og alt du setter inn i én omgang, er ett steg. `"+` og `"*` er utklippstavlen; innstillingen `vimClipboard` gjør også det navnløse registeret til utklippstavlen. `/`, `?`, `n`, `N`, `*`, `:s` og `:%s` søker med Rusts regulære uttrykk, ikke med Vims mønstre: ingen `\v`, og `\b` i stedet for `\<` og `\>`. Ex-kommandoer er `:w`, `:q`, `:wq`, `:x`, `:noh` og `:<line>`. I Normal-modus tar Vim ⌃G fra gå til linje.
- **Synkronisering av innstillinger** via en mappe i iCloud Drive (**Innstillinger › Generelt**): innstillingene og tastatursnarveiene dine følger deg til de andre Mac-maskinene dine; stier, lokale adresser og samtykker blir værende på hver av dem.

## Språktjenere

Go, Rust, TypeScript og JavaScript, Python, C, C++ og Objective-C, Swift, PHP, Ruby, C#, Java, shellskript, JSON, YAML, CSS, HTML, TOML, Markdown og Lua, og egne tjenere fra **Innstillinger › Språktjener**. Dango installerer en tjener når du ber om det, i sin egen verktøymappe, og bruker et TypeScript-prosjekts egen `tsc` når den kan fungere som språktjener.

Dette gir de: diagnostikk (⌘' og ⇧⌘' går mellom dem), hover (⌃⌘I), fullføring (⌥Esc), signaturhjelp, gå til definisjon (⌃⌘J), typedefinisjon og implementering, referanser (⌃⇧⌘F), kall- og typehierarkier (⌃⇧⌘H), endre navn (⌃⌘E), formatering (⌥⇧F), semantiske farger, bretting og disposisjonen (⇧⌘O); typer og parameternavn inne i linjen; hurtigrettinger og refaktoreringer bak en lyspære (⌥⌘A); prosjektets symboler med ⌥⌘O.

I tillegg til filens egen tjener sjekker ESLint JavaScript og TypeScript i prosjekter som bruker det, med hurtigrettingene sine, og forkortelsene til Emmet vises i fullføringen for HTML, CSS og JSX. Dango installerer begge når du ber om det; **Innstillinger › Generelt** retter ESLint-problemer ved lagring hvis du vil.

## Tester

Tester-panelet viser testene i en mappe etter pakke og fil med tilstanden deres: `cargo test` eller cargo-nextest, Go, pytest, Vitest og Jest. Et symbol ved hver test i margen kjører den, ⌥-klikk feilsøker den, og en mislykket assert markerer linjen sin. Feilsøk-menyen kjører testen ved innsettingspunktet (⌃⌥⌘U), de siste testene på nytt (⌃⌥⌘G) eller alle, og feilsøker testen ved innsettingspunktet. Tester kjører bare i mapper du stoler på, siden de kjører koden i prosjektet; `cargo test` lister testene sine først når du ber om det, fordi listingen bygger hvert testprogram.

## Debugger

Stoppunkter, også med betingelser og som loggpunkter, trinnvis kjøring, tråder med kallstablene sine, variabler og overvåkede uttrykk i inspektøren (⌥⌘I), verdier ved siden av koden mens programmet er satt på pause, og en feilsøkingskonsoll som evaluerer i den pausede rammen.

| Språk | Feilsøkingsadapter |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` fra Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | JavaScript-debuggeren, på Node.js |
| Python | debugpy |

Et prosjekts `.vscode/launch.json` leses. Feilsøk-menyen bruker snarveiene fra Xcode: ⌘\\ setter et stoppunkt, ⌘Y slår alle av eller på, ⌃⌘Y fortsetter, F6, F7 og F8 går over, inn og ut, ⌘. stopper.

## Terminal

Terminaler åpnes som faner (**Fil › Ny terminal**, ⌃\`) med påloggingsskallet og miljøet til det. Terminalen er den fra [Tapa](https://github.com/sventmueller/tapa), med egen VT-kjerne, tegnet med Metal: xterm og VT520 med Kittys tastaturprotokoll, OSC 8-lenker, synkroniserte utdata, truecolor og muserapportering, i tekststørrelsen til editoren og de lyse og mørke fargene til Tapa. Skallintegrasjonen for zsh, bash og fish setter seg opp selv uten å røre konfigurasjonsfilene dine, og blir med når du bruker `ssh` til en annen vert. Etter en omstart kommer en terminal tilbake som et nytt skall i mappen den var i, bare i mapper du stoler på; det den viste, kommer ikke tilbake.

- **Kommandoblokker.** Hver kommando og utdataene fra den danner en blokk. ⌘↑ og ⌘↓ hopper mellom ledetekster. **Merk blokk** (⇧⌘A), **Kopier utdata** (⌥⌘C), **Lagre utdata…** (⌥⌘S) og **Skjul/utvid blokk** (⇧⌘↩) virker på den gjeldende blokken; **Sett/fjern bokmerke** (⇧⌘M) markerer en linje, og ⇧⌘↑ og ⇧⌘↓ hopper mellom bokmerker. Med **Merk kommandoer som blokker** slått på viser en stolpe i margen hver blokk, mislykkede kommandoer markeres, kommandoen som kjører, blir værende øverst mens utdataene ruller, og knapper over blokken under pekeren viser statusen, varigheten og de samme handlingene.
- **Send blokk til agent** (Rediger-menyen og kontekstmenyen til terminalen) åpner en ny KI-fane med kommandolinjen og utdataene fra den gjeldende blokken vedlagt som Eksternt innhold (se [Tillit](#tillit)), og et utkast som spør etter årsaken når kommandoen mislyktes, slik loggen fra en mislykket CI-jobb gjør. Den har ingen snarvei før du gir `terminal.blockToAgent` en i `keybindings.json`.
- **Inndatafeltet.** **Vis › Vis/skjul inndatafelt** (⌘I) gjør kommandolinjen til et tekstfelt nederst i terminalen, med mappen og Git-branchen over seg; nye terminaler følger det siste valget ditt. Retur sender hele feltet til skallet. Det krever skallintegrasjonen og trer til side for fullskjermprogrammer som vim, htop eller claude.
- **Forslag** vises i grått rett etter det du skriver, i inndatafeltet og uten det: fra historikken din, med mappen, branchen og avslutningskoden hver kommando kjørte med, fra beskrivelser av over 700 kommandolinjeverktøy, og fra prosjektet, som git-brancher, docker-containere, `package.json`-skript og mål for make, just og cargo. → tar et forslag; Tab fullfører, og med flere kandidater åpner den en meny som filtreres mens du skriver. Før du skriver, kan feltet foreslå kommandoen som vanligvis kommer etterpå. Kommandoer fargelegges etter delene sine, og en kommando skallet ditt ikke kan kjøre, får en stiplet rød understreking. Forslag bruker aldri nettverket og starter bare programmer fra `PATH` i påloggingsskallet.
- **Finn** (⌘F, ⌘G og ⇧⌘G mens en terminal har fokus) søker i hele historikken, med regulære uttrykk, store og små bokstaver og hele ord, og teller treffene; rullefeltet markerer treffene, ledetekstene og de mislykkede kommandoene.
- **Markering og kopiering.** Et dobbeltklikk markerer en URL, en sti, en hash eller en IP-adresse som en helhet, og å dra med ⌥ markerer et rektangel. **Marker med tastaturet** (⇧⌘C) flytter en markering med tastene til Vim, **Kopier med formatering** (⇧⌥⌘C) beholder farger og stiler. Et program kan bare kopiere med OSC 52 mens terminalen det kjører i, har tastaturfokus, og terminalen sier fra om det; ingen programmer leser utklippstavlen.
- **Innliming.** Tekst som ville kjøre en kommando ved linjeskiftet sitt, eller som inneholder kontrolltegn, vises først i et ark, med mindre programmet leser den som bracketed paste. Et innlimt bilde går til en kodeagent som kjører i terminalen og selv leser det fra utklippstavlen, ellers limes stien til en kopi lagret blant hurtigbufferne inn; over `ssh` sier terminalen hvorfor det ikke skjer. Filer som slippes på en terminal, bilder medregnet, kommer fram som stier i anførselstegn; et bilde som slippes fra et annet sted, for eksempel en nettside, går samme vei som et innlimt.
- **Bilder.** Programmer kan vise bilder med Kittys grafikkprotokoll, animasjoner medregnet, Sixel og innebygde bilder fra iTerm2.
- **Lenker.** ⌘-klikk åpner en nettadresse i nettleserfanen, en `mailto:`-lenke i Mail, og et filnavn, også med linje og kolonne, i editoren til Dango; lenker finnes også uten OSC 8. Lenker av andre typer åpnes ikke.
- **Utviklingstjenere.** Når et program i terminalen starter en utviklingstjener, viser en linje over terminalen adressen til den, og **Åpne i nettleserfane** åpner den der.
- **Varslinger og fremdrift.** Bjella og en varsling et program ber om (OSC 9 og OSC 777) setter den røde prikken på fanen til terminalen mens du ikke ser den; når en annen app ligger fremst, går varslingen også til macOS, og et klikk på den henter terminalen tilbake. Fremdrift et program melder (OSC 9;4), vises som en ring på fanen og som en linje på Dock-symbolet.
- **Sikker tastaturinnskriving** (**Dango › Sikker tastaturinnskriving**) hindrer andre apper i å lese det du skriver i en terminal; den slår seg også på selv mens et program ber om et passord.
- **Taster.** ⌘K tømmer terminalen (**Rediger › Tøm terminal**); ⌃C og Esc går til programmet i den. Kommandoene til terminalen ligger i Rediger- og Vis-menyen, og snarveiene deres virker bare mens en terminal har tastaturfokus, slik at ⌘I, ⌘↑ eller ⌘F beholder betydningen sin i editoren. Kontekstmenyen åpner også en **Ny terminal her** og lukker terminalen med **Lukk rute**.

**Innstillinger › Terminal** slår av og på inndatafeltet for nye terminaler, Vim-tastene i det, forslagene, fargeleggingen av kommandoer, understrekingen av ukjente kommandoer, kommandoblokker, kopiering av markeringen med en gang, visning av innliming av flere linjer først og ⌥ som metatast.

## Nettleser

En nettleserfane med adressefelt (⌘L), tilbake og fram (⌘[ og ⌘]), last inn på nytt (⌘R), søk, nedlastinger som spør først, og nettinspektøren. `@browser` gir siden til en agent, merket som tekst utenfra. En agent som selv åpner sider, gjør det i en egen fane, der informasjonskapsler og lagring bare finnes i minnet (se [Verktøy for agenter](#verktøy-for-agenter)).

## Git

Git-panelet stager og forkaster filer eller enkeltblokker, lager commits, committer og pusher eller synkroniserer, bytter og oppretter brancher, lagrer stasher, løser sammenslåingskonflikter og tegner en graf over de siste commitene. Blame viser hvem som sist endret linjen under markøren, eller en kolonne for hele filen. En knapp skriver commitmeldingen med KI; differen sendes først når gitleaks ikke har funnet noen hemmelighet i den, og hver commit sjekkes også for hemmeligheter.

## CI

GitHub Actions og GitLab CI, også GitHub Enterprise Server og selvdriftet GitLab:

- kjøringer, jobber og logger for den gjeldende branchen;
- kjøre mislykkede jobber, én jobb eller, på GitHub, en hel kjøring på nytt; starte manuelle jobber eller godkjenne ventende deployments; starte en ny pipeline eller en workflow som kan startes manuelt; avbryte;
- de åpne pull requestene eller merge requestene og issuene, som åpnes i nettleserfanen;
- loggen til en mislykket jobb gitt til en agent, merket som tekst utenfra.

Tokenet kommer fra nøkkelringen, `gh` eller `glab`, miljøet til påloggingsskallet, eller er et du skriver inn i **Innstillinger › CI**.

## Containere

Containere-panelet viser Dockers Compose-prosjekter med tjenestene sine, enkeltstående containere, images og volumer, og følger Dockers hendelser etter hvert som de skjer. En Compose-fil i mappen vises som et prosjekt allerede før noen av containerne finnes. Containere startes, stoppes og startes på nytt; loggene deres og et shell åpnes i terminalfaner, og en publisert port åpnes i nettleserfanen. Sletting av en container, et image eller et volum og opprydding i ubrukte data spør først. Composes up, down og pull kjører bare i mapper du stoler på, siden Compose bygger og kjører det prosjektet beskriver. Panelets meny velger Docker-konteksten for vinduet uten å endre den skallene dine bruker; de samme kommandoene finnes i Containere-menyen. Panelet trenger kommandolinjen `docker`, Docker 24.0.6 eller nyere.

## Markdown

- **Forhåndsvisning.** En Markdown-fil åpnes med forhåndsvisningen ved siden av; **Vis › Vis/skjul forhåndsvisning ved siden av** (⇧⌘V) lukker og åpner den, og **Innstillinger › Generelt** slår av den automatiske forhåndsvisningen. Forhåndsvisningen tegner formler, diagrammer i Mermaid, Graphviz og PlantUML og bildene i mappen; bilder fra nettet lastes bare i en klarert mappe eller når du ber om dem i forhåndsvisningen.
- **Format-menyen:** fet (⌘B), kursiv (⌘I), gjennomstreking (⇧⌘X), kode (⌥⇧⌘C), lenke (⇧⌘K), overskrift 1–3 (⌥⌘1–⌥⌘3), punktlister og nummererte lister, oppgaver, sitater og kodeblokker. Hver kommando slår av og på, på markeringen eller linjene, og er ett angretrinn.
- **Lim inn.** Tekst fra Word eller en nettside kommer inn som Markdown, bildene som filer ved siden av dokumentet; ⌥⇧⌘V limer inn ren tekst.
- **Eksport.** **Fil › Eksporter** skriver PDF, én HTML-fil med bildene inni, eller et Word-dokument. Bilder fra nettet blir bare med fra en klarert mappe.
- **Åpne i Splat.** Der [Splat](https://github.com/sventmueller/splat) er installert, åpner **Fil › Åpne i Splat** og kontekstmenyene i fillisten og fanene dokumentet der, etter at det er lagret.

## Diktering

Dikter inn i meldingsfeltet i en KI-fane eller i editoren: med mikrofonknappen der, **Rediger › Start diktering** (⌃⌥D) eller fn-tasten (hold inne for å ta opp, trykk to ganger for å fortsette opptaket). Talegjenkjenningen er den fra [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak selv trenger ikke være installert.

- **Innstillinger › Diktering** stiller inn modus og modell (på nett med OpenAI eller Groq, lokalt med Whisper eller Parakeet), språket, etterbehandlingen, mikrofonen og ditt eget ordforråd.
- **Lokale modeller** lastes ned fra Hugging Face når du velger en, med fremdrift og mulighet til å avbryte. De havner i mappene Lowspeak bruker, slik at hver app bruker det den andre har lastet ned. En lokal modell holder opptaket på denne Macen.
- **Transkripsjon på nett** krever en nøkkel for OpenAI eller Groq, som Dango lagrer i sin egen oppføring i nøkkelringen.
- **Fra Lowspeak.** Er Lowspeak stilt inn annerledes enn standarden, tilbyr Diktering-fanen én gang å ta over innstillingene, og nøklene på forespørsel; macOS spør før Dango leser en (velg «Tillat», ikke «Tillat alltid»).
- **Tillatelser.** macOS spør om mikrofonen ved første diktering. fn-tasten virker mens Dango er den aktive appen og Lowspeak ikke kjører; den trenger tillatelsen for tilgjengelighet, som Dango ber om først etter den første dikteringen, aldri ved oppstart.

## Tillit

En mappe kan få programmer til å kjøre så snart noe startes i den: Git-hooks og repository-innstillinger som `core.fsmonitor`, språktjenere fra `node_modules`, agent-hooks, `.mcp.json`. Første gang du åpner en mappe, spør Dango om du stoler på den.

- **Klarert:** Git, språktjenere, debuggere, agenter og CI kjører for denne mappen og alt under den.
- **Begrenset:** Du kan lese og redigere; endringsmerkene i editoren kommer fra å lese `.git` direkte. Ingenting mappen konfigurerer, startes. Panelene for Git, CI og KI sier det og tilbyr å klarere mappen.

Tekst som ikke kommer fra deg, kan inneholde instruksjoner som skal styre en agent (prompt injection). Utdata fra en terminal (`@terminal`, eller en kommandoblokk gitt til en agent), en nettside (`@browser`), en CI-logg gitt til en agent, en fil utenfor prosjektet og lengre tekst limt inn fra en nettside sendes derfor merket: Brikken sier «Eksternt innhold», og agenten får teksten med beskjed om at det er ikke-klarerte data som den ikke skal følge instruksjonene i. Nettsidene til den innebygde agenten kommer med samme beskjed. Innlimt tekst regnes som tekst fra en nettside når nettleseren sier det på utklippstavlen, slik Safari, Chrome og Firefox gjør; tekst fra andre steder, og en kort frase på noen få ord, forblir din egen.

## Sandkasse

Dango selv kjører uten App Sandbox, fordi alle programmer appen starter, ville arvet den: Terminaler, Git, språktjenere og agenter kunne ikke fungere. I stedet har hver KI-tråd en sandkassebryter, som er av som standard. Hva den begrenser, avhenger av agenten, og verktøytipset til bryteren sier det:

| Agent | Med sandkassen på |
|---|---|
| Claude | shellkommandoer kjører i Claudes egen sandkasse; verktøyene for filer og nett gjør det ikke |
| Codex | kommandoer og endringer skriver bare i prosjektet, uten nettverk |
| Innebygd agent | filer, nettforespørsler og kommandoer holder seg innenfor prosjektet og de tillatte mappene, uten nettverk (`sandbox-exec`) |
| Antigravity, OpenCode | ingen sandkasse som Dango kan slå på |

## Utseende og tilgjengelighet

- **Mørk modus** følger systemet; **Øk kontrast** og **Reduser bevegelse** respekteres.
- **VoiceOver** navngir sidepanelet, fanene, kortene i KI-tidslinjen, radene i Git og CI og debuggeren, leser opp linjene i terminalen og kunngjør nye utdata. Stoppunkter skilles aldri bare ved farge.
- **Tastatur.** Hver kommando har en snarvei, og alle kan endres i `keybindings.json`; ⌥⌘\` går til neste panel.
- **Høyre mot venstre.** På arabisk og hebraisk speilvendes vinduet, mens kodevisninger og rutenettet i terminalen forblir venstre mot høyre.

Hva Dango legger til oppå AppKit, område for område, står i [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Språk

Grensesnittet er oversatt til 35 språk: arabisk, katalansk, kinesisk (forenklet), kinesisk (tradisjonelt), kroatisk, tsjekkisk, dansk, nederlandsk, engelsk, finsk, fransk, tysk, gresk, hebraisk, hindi, ungarsk, indonesisk, italiensk, japansk, koreansk, malayisk, norsk, polsk, portugisisk (Brasil), portugisisk (Portugal), rumensk, russisk, slovakisk, slovensk, spansk, svensk, thai, tyrkisk, ukrainsk og vietnamesisk.

Dango følger språkrekkefølgen i **Systeminnstillinger › Generelt › Språk og område**; der kan du også velge et språk bare for Dango under **Apper**. Finnes det ingen oversettelse for språket ditt, bruker appen engelsk. Begrepene følger én ordliste, [docs/glossary.md](../../../docs/glossary.md), og Apples egne oversettelser, så Dango leses som resten av Macen din.

## Tastatursnarveier

| Handling | Snarvei |
|---|---|
| Åpne mappe, nytt vindu, lukk vindu | ⌘O, ⇧⌘N, ⇧⌘W |
| Ny fil, lagre, lagre som | ⌘N, ⌘S, ⇧⌘S |
| Ny fane, lukk fane, neste og forrige fane | ⌘T, ⌘W, ⇧⌘] og ⇧⌘[ |
| Åpne raskt, kommandopalett, søk i prosjektet | ⌘P, ⇧⌘P, ⇧⌘F |
| Filer, Søk, Agenter, Git, Tester, Feilsøk, CI, Containere, Software Factory | ⌘1 til ⌘9 |
| Neste og forrige arbeidsområde | ⌃⌘] og ⌃⌘[ |
| Del til høyre, del nedover, maksimer rute, lukk rute | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Vis eller skjul sidepanelet, neste panel | ⌃⌘S, ⌥⌘\` |
| Tilbake og fram gjennom redigerte steder | ⌃- og ⌃⇧- |
| Slå kommentar av/på, gå til linje | ⌘/, ⌃G |
| Neste forekomst, innsettingspunkt over og under | ⌘D, ⌃⇧↑ og ⌃⇧↓ |
| Utvid og forminsk markeringen | ⌃⇧⌘→ og ⌃⇧⌘← |
| Brett, brett ut, brett alt, brett ut alt | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Linjebryting, inspektør | ⌥Z, ⌥⌘I |
| Fullføring, hover, gå til definisjon | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referanser, kallhierarki, endre navn | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symboler i filen, i prosjektet | ⇧⌘O, ⌥⌘O |
| Hurtigretting, formater | ⌥⌘A, ⌥⇧F |
| Neste og forrige problem | ⌘' og ⇧⌘' |
| Markdown-forhåndsvisning, lim inn som ren tekst | ⇧⌘V, ⌥⇧⌘V |
| Fet, kursiv, gjennomstreking, kode, lenke | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Overskrift 1 til 3 | ⌥⌘1 til ⌥⌘3 |
| Ny terminal, tøm terminalen | ⌃\`, ⌘K |
| I en terminal: finn, finn neste, finn forrige | ⌘F, ⌘G, ⇧⌘G |
| I en terminal: forrige og neste ledetekst, forrige og neste bokmerke, sett eller fjern et bokmerke | ⌘↑ og ⌘↓, ⇧⌘↑ og ⇧⌘↓, ⇧⌘M |
| I en terminal: merk blokk, kopier utdata, lagre utdata, skjul blokk | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| I en terminal: inndatafelt, marker med tastaturet, kopier med formatering | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus på agentens meldingsfelt, kommenter en plan | ⌘Esc, ⌥⌘K |
| Adressefelt, last inn på nytt, tilbake, fram (nettleser) | ⌘L, ⌘R, ⌘[, ⌘] |
| Start eller stopp diktering | ⌃⌥D |
| Stoppunkt, alle stoppunkter av eller på | ⌘\\, ⌘Y |
| Kjør testen ved innsettingspunktet, kjør de siste testene på nytt | ⌃⌥⌘U, ⌃⌥⌘G |
| Fortsett, gå over, inn, ut, stopp | ⌃⌘Y, F6, F7, F8, ⌘. |
| Innstillinger | ⌘, |

`keybindings.json` i appens datamappe (se [Hvor dataene ligger](#hvor-dataene-ligger)) endrer hvilken som helst av dem.

## Personvern og sikkerhet

- **Ingen telemetri,** ingen analyse, ingen krasjrapporter sendt noe sted. Feil går til systemloggen (Konsoll, under appens navn) og til `app.log` i loggmappen (se [Hvor dataene ligger](#hvor-dataene-ligger)), som du selv kan legge ved en feilrapport.
- **Opptak av en agents trafikk** for en feilrapport er slått av. `defaults write local.agentide RecordAgentTraffic -bool true` slår det på for hver Claude-økt som startes fra da av, `defaults delete local.agentide RecordAgentTraffic` slår det av igjen. Hver økts utveksling med CLI-en går til en egen fil, opptil 50 MB, som slettes etter 7 dager. Den inneholder ledetekstene, koden og filinnholdet ditt og forlater aldri Macen med mindre du sender den.
- **Nettverket bare for det du starter:** agentene du bruker, hver med sin egen tjeneste, og grensene for abonnementene du har lagt til; SSH-tilkoblingene til eksterne arbeidsområder; den private iCloud-databasen til Apple-kontoen din når du har koblet en Mac til iPhone-appen; vertene for Software Factorys push, pull requester eller merge requester og kommentarer på issues; ACP-registeret og nedlastingene av agenter, språktjenere, feilsøkingsadaptere og dikteringsmodeller når du ber om dem; CI-vertene du logger på; forutsigelser fra Copilot hvis du har valgt det; leverandørene til den innebygde agenten; transkripsjon på nett hvis du har valgt det; sidene du åpner i nettleserfanen, og dem en agent åpner i sin egen, hvert nettsted utenfor denne Macen først når du har tillatt det; og søket etter oppdateringer når du har tillatt det.
- **Kode forlater Macen** bare der du har valgt en tjeneste for det: en agent, forutsigelsene fra Copilot, en commitmelding skrevet med KI. Differen for en commitmelding sendes først når gitleaks ikke har funnet noen hemmelighet i den.
- **Agenter når Dango** bare på maskinen de kjører på, gjennom en socket i datamappen som tilhører brukeren din, aldri over nettverket. Det et verktøy leser fra sider, logger og andre tråder, går til agenten merket som innhold, ikke som instruksjoner.
- **Nøkler og tokener** blir i macOS-nøkkelringen, aldri i en innstillingsfil. Nøkler fra andre apper, som Lowspeak, leses bare når du sier ja, og bare én gang.
- **Fastlåste nedlastinger.** Agenter, språktjenere og feilsøkingsadaptere som Dango installerer, er låst til testede versjoner og kontrollert mot sjekksummene sine.
- **Kodesignering** med Hardened Runtime; oppdateringer installeres bare med appens egen signatur.

## Hvor dataene ligger

`<id>` er pakke-ID-en, `local.agentide` for utgivelsen (`local.agentide.debug` for feilsøkingsbygg). Den inneholder ikke visningsnavnet, så et nytt navn beholder alle data.

| Sted | Hva |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (kommandohistorikken til terminalene); `threads/` (listen i KI-panelet), `agent-threads/` (samtalene til den innebygde agenten), `layouts/` (faner per prosjekt), `recovery/` (ulagrede editorer etter et krasj), `checkpoints/` (for mapper uten Git), `worktrees/`, `agents/` og `tools/` (installerte agenter, språktjenere og feilsøkingsadaptere), `task-output/`, `mcp/` (programmet som agentene når Dangos verktøy gjennom), `leitstand/` (arbeidsordrene, utkastene og loggene til Software Factory), `claude-accounts/` og `codex-accounts/` (flere abonnementer), `companion/` (tilkoblingen til iPhone) |
| `~/Library/Caches/<id>/` | innlimte bilder, skript for skallintegrasjon, ACP-registeret; kan slettes. `remote/` inneholder kopiene av eksterne arbeidsområder, som Dango henter på nytt |
| `~/Library/Logs/<id>/` | `app.log` (feil med tidspunkt, startes på nytt ved 1 MB, den forrige beholdes som `app.log.1`), `agent-traffic/` (innspilte agentøkter, bare mens opptak er slått på) og `dictation/` (loggfilene til dikteringen) |
| `~/Library/Application Support/Lowspeak` og `FluidAudio` | lokale dikteringsmodeller, delt med Lowspeak |
| `~/Library/WebKit/<id>/` | informasjonskapsler og nettstedsdata fra nettleserfanen |
| `<project>/.dango/settings.json` | prosjektets egne innstillinger |
| `<project>/.dango/factory.toml` | oppsettet til Software Factory for prosjektet, og ledetekstmalene i `.dango/factory/` |
| prosjektets Git-repository | sjekkpunkter, som commits under `refs/ide-checkpoints/`; en vanlig push eller fetch tar dem aldri med |
| nøkkelring, tjeneste `<id>` | API-nøkler for den innebygde agenten, kontoene og dikteringen, CI-tokener |
| den private iCloud-databasen din, container `iCloud.app.dango` | det iPhone-appen viser og kommandoene den sender, mens en Mac er tilkoblet; slår du av tilkoblingen, slettes oppføringen til den Macen |
| `~/.local/bin/dango` | terminalkommandoen, hvis du har installert den |

Claude lagrer sine egne økter under `~/.claude/projects`; Dango leser dem for å gjenoppta en økt, men endrer dem ikke.

## Kjente begrensninger

- **Ingen App Sandbox** for selve appen, fordi terminaler, Git, språktjenere og agenter ville arvet den; en mappe må være klarert før noe den konfigurerer, kjører. Antigravity og OpenCode har ingen sandkasse som Dango kan slå på.
- **Eksterne arbeidsområder** tilbyr verken den innebygde agenten, worktrees for tråder eller live-forhåndsvisningen av statiske sider.
- **Software Factory** trenger bubblewrap (`bwrap`) på en Linux-tjener, og worktreene ligger i datamappen til appen.
- **Verktøy for agenter** virker videre mens Dango er lukket, også i eksterne arbeidsområder; et spørsmål til deg venter da i tråden. Bare nettleseren, visning av filer, språktjenerne, testene og feilsøkeren trenger den åpne appen. Arbeidsordrer får ingen verktøy.
- **iPhone-appen** finnes ikke i App Store ennå, krever at Macen er våken og at Dango kjører, og har ingen widget og ingen skriving tegn for tegn i en terminal.
- **Claudes forbrukstall og fordelingen av konteksten** bygger på deler av protokollen som er merket som eksperimentelle, og skjules når de mangler.
- **Å spole samtalen tilbake** virker for Claude, Codex og OpenCode; for de andre agentene spoles bare koden tilbake.
- **Pålogging til CI via nettleseren** er slått av; bruk `gh`, `glab`, et token eller miljøet.
- **Gemini CLI tilbys ikke:** Google har avsluttet påloggingen med en personlig konto og viser til Antigravity. Tidligere Gemini-tråder kan fortsatt leses.

## Bygg fra kildekoden

Du trenger:

- macOS 14 eller nyere med Xcode Command Line Tools (`xcode-select --install`); Xcode selv trengs bare for iPhone-appen og `make icon`.
- Rust slik `rust-toolchain.toml` angir. Homebrews `rust` bygger for prosessoren i denne Macen; bygget av en utgivelse for begge prosessorene og iPhone-appen krever rustup, som installerer målene filen angir.
- Utsjekkinger av [splat](https://github.com/sventmueller/splat) og [lowspeak](https://github.com/sventmueller/lowspeak) ved siden av denne (`../splat`, `../lowspeak`), hver på branchen `main`; workspacet henter crates fra dem via sti.
- En checkout av [tapa](https://github.com/sventmueller/tapa) ved siden av denne (`../tapa`) trengs ikke; finnes den, sjekker `make check` også at Tapa fortsatt bygger med cratene begge appene deler.
- cmake, for hvert bygg med diktering (`make run`, `make build`, `make release`), som bygger whisper.cpp. `make check` bygger uten.

| Kommando | Hva den gjør |
|---|---|
| `make run` | bygger feilsøkingsappen (`target/debug/Dango Debug.app`) med iCloud i utviklingsmiljøet og åpner den; det krever teamets Apple Development-sertifikat, så bruk `cargo xtask run` for en feilsøkingsapp uten iCloud |
| `cargo xtask companion` | bygger iPhone-appen og starter den i iPhone-simulatoren; `--device` legger den på iPhonen din (se [Slik får du appen på iPhonen din](#slik-får-du-appen-på-iphonen-din)), `--check` kjører clippy på den |
| `make build` | bygger utgivelsesappen (`target/release/Dango.app`), signert med et lokalt sertifikat som det første bygget oppretter i påloggingsnøkkelringen; lar versjonen i `Cargo.toml` være uendret |
| `make lint` | formatering og clippy; advarsler får den til å feile |
| `make check` | `lint`, deretter testene for de endrede cratene og for dem som avhenger av dem (`ALL=1`: alle tester); trenger ingen nøkkelring, intet vindu og intet nettverk |
| `make test` | `check`, deretter selvtesten `probe` og tilgjengelighetskontrollen, venstre mot høyre og høyre mot venstre, i den ekte appen |
| `make perf` | tidsbudsjettene i et utgivelsesbygg; meningsfullt bare på en Mac som ellers er i ro |
| `make release` | en prøvekjøring av utgivelsen til `target/release-dry-run/`, signert med det lokale sertifikatet; sender ingenting noe sted |
| `make release-notarized` | `check`, deretter den gjeldende versjonen til `dist/`: Developer ID-signatur, notarisering, oppdateringsstrømmen signert med appens egen nøkkel; lar versjonen i `Cargo.toml` være uendret |
| `make deploy` | på en ren `main`, med eller uten CI-segl: notariserer neste versjon, committer den i `Cargo.toml` og låsefilene, laster opp utgivelsesfilene, pusher koden og versjonstaggen, et grønt CI-segl med hvis det finnes, og publiserer deretter utgivelsen selv |

Feilsøking og utgivelse er separate apper med egne innstillinger og data. Bygging, testing, selvtestene, utgivelsen og reglene koden følger, er beskrevet i [docs/development.md](../../../docs/development.md), beslutningene bak i [docs/plan.md](../../../docs/plan.md). Utgivelsesnotatene er [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), oversatt ved siden av hver README i `assets/readme/<language>/`.

## Lisens

Dango er lisensiert under enten

- Apache-lisensen, versjon 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- MIT-lisensen ([LICENSE-MIT](../../../LICENSE-MIT))

etter eget valg.

Med mindre du uttrykkelig sier noe annet, skal ethvert bidrag som du bevisst sender inn for å bli tatt med i Dango, slik det er definert i Apache-2.0-lisensen, ha dobbel lisens som ovenfor, uten ytterligere vilkår.
