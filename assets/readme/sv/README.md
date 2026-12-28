<p><img src="../../readme-icon.png" alt="Dango-symbol" width="147" height="147"></p>

# Dango

**Den inbyggda macOS-redigeraren för arbete med kodagenter.**

Dango samlar koden, agenterna som ändrar den och allt runt omkring i ett fönster, med varje projekt som en arbetsyta i sidofältet, på den här Macen eller på en server via SSH: en redigerare med språkservrar och förutsägelser medan du skriver, terminaler, en webbläsare, Git, CI, en felsökare och AI-trådar med Claude, Codex, Antigravity, OpenCode eller en agent som är inbyggd i appen. Software Factory gör ett mål till en arbetsorder som agenter planerar, bygger och kontrollerar medan du godkänner planen och accepterar resultatet, och iPhone-appen håller ett öga på dina agenter när du är borta från Macen. Varje agent arbetar i samma tidslinje, frågar innan den ändrar filer eller kör kommandon och lämnar en kontrollpunkt före varje prompt, så att du kan granska och spola tillbaka det den gjort, meddelande för meddelande. Inget som en mapp konfigurerar körs innan du litar på den, och text utifrån når en agent märkt som opålitlig. Diktera i redigeraren och meddelandefältet, och taligenkänningen kan stanna på din Mac. Dango är skrivet i Rust på äkta AppKit-reglage, utan Electron, talar 35 språk och har ingen telemetri.

[![Hämta Dango (Apple Silicon)](https://img.shields.io/badge/H%C3%A4mta_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Hämta Dango (Intel)](https://img.shields.io/badge/H%C3%A4mta_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): signerade och notariserade av Apple, för macOS 14 eller senare på Apple Silicon och Intel.

**Hittat en bugg?** [Öppna ett issue](https://github.com/sventmueller/dango/issues/new) och berätta med vilken agent och i vilken sorts projekt det hände.

[![Rust, utgåva 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 eller senare](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon och Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit via objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 språk i gränssnittet](https://img.shields.io/badge/languages-35-4C9A2A) ![Ingen telemetri](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Signerad med Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licens: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licens)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · **Svenska** · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Innehåll

- [Funktioner i korthet](#funktioner-i-korthet)
- [Krav](#krav)
- [Installation](#installation)
- [Kom igång](#kom-igång)
- [Arbetsytor](#arbetsytor)
  - [Fjärrarbetsytor](#fjärrarbetsytor)
- [AI-agenter](#ai-agenter)
  - [Tidslinjen](#tidslinjen)
  - [Behörigheter och lägen](#behörigheter-och-lägen)
  - [Kontrollpunkter och worktrees](#kontrollpunkter-och-worktrees)
  - [Verktyg för agenter](#verktyg-för-agenter)
  - [Lämna över en tråd](#lämna-över-en-tråd)
  - [Konton](#konton)
- [Software Factory](#software-factory)
- [Automatisering](#automatisering)
- [iPhone-appen](#iphone-appen)
  - [Installera appen på din iPhone](#installera-appen-på-din-iphone)
- [Redigeraren](#redigeraren)
- [Språkservrar](#språkservrar)
- [Tester](#tester)
- [Felsökare](#felsökare)
- [Terminal](#terminal)
- [Webbläsare](#webbläsare)
- [Git](#git)
- [CI](#ci)
- [Containrar](#containrar)
- [Markdown](#markdown)
- [Diktering](#diktering)
- [Förtroende](#förtroende)
- [Sandlåda](#sandlåda)
- [Utseende och hjälpmedel](#utseende-och-hjälpmedel)
- [Språk](#språk)
- [Kortkommandon](#kortkommandon)
- [Integritet och säkerhet](#integritet-och-säkerhet)
- [Var data lagras](#var-data-lagras)
- [Kända begränsningar](#kända-begränsningar)
- [Bygga från källkoden](#bygga-från-källkoden)
- [Licens](#licens)

## Funktioner i korthet

- **Alla agenter i en tidslinje.** Claude via sitt eget kommando `claude`, Codex, Antigravity och OpenCode via Agent Client Protocol, fler från ACP-registret och en agent inbyggd i appen för Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama och LM Studio. Svar, verktygsanrop, behörighetsförfrågningar, planer, att göra-listor, underagenter och bakgrundsuppgifter ser likadana ut oavsett vilken agent som kör.
- **Granska och spola tillbaka.** Före varje prompt sparar Dango en kontrollpunkt. Det en agent har ändrat kan granskas och spolas tillbaka per meddelande, och en tråd kan arbeta i ett eget Git-worktree och lämna över sitt arbete genom sammanslagning eller cherry-pick.
- **Agenter som använder Dango.** Varje agent får Dangos verktyg utan någon konfiguration: den startar och följer andra agenter, frågar språkservrarna, tittar på din sida i en egen webbläsarflik och läser terminaler och CI-loggar. Allt som får en effekt frågar dig först. En tråd som har nått sin gräns fortsätter med en annan agent.
- **Arbetsytor, lokala och på distans.** Varje projekt är en arbetsyta i fönstrets sidofält; ett klick växlar, och de andra fortsätter att köras. En arbetsyta kan också finnas på en server: Dango ansluter med ditt eget `ssh`, kör terminaler, Git och agenter där och behåller en skrivskyddad kopia på Macen. Filer, terminaler, webbsidor, AI-trådar, diffar och förhandsvisningar är macOS-flikar, och en flik kan delas upp i rutor. Sidofältet innehåller Arbetsytor, Filer, Sök, Agenter, Software Factory, Automatisering, Git, Tester, Felsök, Containrar och CI.
- **Software Factory.** En arbetsorder är ett mål med kriterier som går att kontrollera. Agenter i fasta roller planerar, bygger och granskar den i ett eget worktree; du godkänner planen och accepterar resultatet, och inget slås ihop utan dig.
- **Automatisering.** En agents prompt, ett skript eller en arbetsorder vid de tider du anger, på den här Macen eller på en server, även när Dango är stängt. Issues från GitHub och GitLab utförs först när en maintainer har gett klartecken för dem.
- **iPhone-appen.** Dina arbetsytor, agenttrådar, arbetsordrar, Git, CI, terminaler och filer på telefonen, via ditt eget iCloud: svara på en agents fråga, skicka en prompt, titta på vad den har ändrat eller prata med appen i bilen. Den finns inte i App Store än; se [Installera appen på din iPhone](#installera-appen-på-din-iphone).
- **En riktig kodredigerare.** Syntaxfärger, flera insättningspunkter, vikning, `.editorconfig`, språkservrar för 21 språk med komplettering, gå till definition, referenser, byt namn, snabbkorrigeringar och hierarkier, och förutsägelser medan du skriver från GitHub Copilot eller en lokal modell.
- **Felsökare, Git och CI inbyggda.** Brytpunkter och stegvis körning för Rust, C, C++, Swift, Go, JavaScript, TypeScript och Python; stagea enskilda ändringsblock, grenar, stashar, konflikter och en commitgraf; körningar, jobb och loggar från GitHub Actions och GitLab CI.
- **Terminalen från Tapa.** Kommandoblock vars utdata du kopierar, sparar eller ger till en agent, ett inmatningsfält med förslag från din historik och projektet, sökning i hela historiken, bilder från Kitty, Sixel och iTerm2 samt notiser och förlopp från programmen i den.
- **Försiktig med dina mappar.** En mapp du inte litar på startar ingenting: inga Git-processer, språkservrar, hooks eller agenter. Destruktiva Git-kommandon tillåts aldrig för gott, och commits kontrolleras efter hemligheter.
- **Diktering.** Tala in i redigeraren och meddelandefältet, online via OpenAI eller Groq eller lokalt med Whisper och Parakeet.
- **Inbyggd ända in i kärnan.** AppKit-fönster, -flikar, -menyer och -verktygsfält, TextKit 2 för redigeraren, Metal för terminalen, WebKit bara i webbläsarfliken. Mörkt läge, Öka kontrast och VoiceOver fungerar som i alla Mac-appar.
- **På ditt språk.** Gränssnittet finns på 35 språk: arabiska, katalanska, kinesiska (förenklad), kinesiska (traditionell), kroatiska, tjeckiska, danska, nederländska, engelska, finska, franska, tyska, grekiska, hebreiska, hindi, ungerska, indonesiska, italienska, japanska, koreanska, malajiska, norska, polska, portugisiska (Brasilien), portugisiska (Portugal), rumänska, ryska, slovakiska, slovenska, spanska, svenska, thailändska, turkiska, ukrainska och vietnamesiska.

## Krav

- macOS 14 Sonoma eller senare, på Apple Silicon eller Intel. Dango utvecklas och testas på macOS 27.
- För AI-trådarna den agent du vill använda; se [AI-agenter](#ai-agenter).
- För språkservrar och felsökningsadaptrar, som Dango installerar när du ber om det: Go för gopls och `dlv`; Node.js för servrarna för TypeScript, Python, PHP, JSON, YAML, CSS, HTML och skal och JavaScript-felsökaren; Xcode Command Line Tools för clangd, sourcekit-lsp och `lldb-dap`. rust-analyzer hämtas från sina GitHub-versioner.
- För förutsägelser medan du skriver, ett GitHub Copilot-abonnemang (det kostnadsfria räcker) eller en fill-in-the-middle-modell i Ollama eller LM Studio.
- För fjärrarbetsytor, `ssh`-åtkomst till en Linux- eller macOS-server med `sha256sum` eller `shasum`, `find` och `mv`; inget behöver installeras där.
- För iPhone-appen, en iPhone med iOS 18 eller senare, inloggad på samma Apple-konto som Macen, och för röststyrning din egen OpenAI-nyckel.

## Installation

**Från skivavbilden.** Varje version har två skivavbilder, `Dango-<version>-arm64.dmg` för Apple Silicon och `Dango-<version>-x86_64.dmg` för Intel, båda signerade med ett Developer ID och notariserade av Apple. Öppna den för din Mac och dra Dango till mappen Program. Homebrew väljer rätt avbild med `brew install --cask sventmueller/tap/dango`.

**Uppdateringar.** Dango från skivavbilden håller sig själv uppdaterad med [Sparkle](https://sparkle-project.org). Vid andra starten frågar appen om den själv får leta efter uppdateringar; tills du säger ja gör den inga förfrågningar. **Dango › Leta efter uppdateringar…** letar direkt. Uppdateringar är signerade med appens egen nyckel, som Sparkle kontrollerar innan den installerar något. En version du byggt själv har ingen uppdateringsfunktion.

**Från källkoden.** Se [Bygga från källkoden](#bygga-från-källkoden) och flytta sedan `target/release/Dango.app` till `/Applications`.

**Terminalkommandot.** **Dango › Installera kommandot ”dango”…** skriver ett litet skript till `~/.local/bin/dango`, utan administratörsbehörighet; `~/.local/bin` måste finnas i din `PATH`. Sedan öppnar `dango .` den aktuella mappen och `dango file.rs` en fil. Dango ersätter aldrig en fil där som den inte själv har skrivit.

## Kom igång

1. **Öppna en mapp** med ⌘O eller `dango <folder>`. Första gången frågar Dango om du litar på den (se [Förtroende](#förtroende)).
2. **Sidofältet** växlar mellan Arbetsytor, Filer (⌘1), Sök (⌘2), Agenter (⌘3), Software Factory (⌘9), Git (⌘4), Tester (⌘5), Felsök (⌘6), Containrar (⌘8) och CI (⌘7); ett högerklick gömmer de du inte använder, och ⌃⌘S fäller undan sidofältet.
3. **Varje dokument är en flik** i fönstret, macOS egna flikar. ”+” i slutet av flikfältet och ⌘T erbjuder en ny fil, en terminal, webbläsaren och varje installerad agent, även i ett eget Git-worktree; håller du in ”+” visas samma sak som en meny. **Innehåll › Rutor** delar en flik åt höger (⌃⌘T) eller nedåt (⌃⌥⌘T).
4. **Öppna snabbt** med ⌘P hittar filer, och med `#` projektets symboler; ⇧⌘F söker och ersätter i projektet.
5. **Prata med en agent** i en AI-flik. ⌘Esc flyttar tangentbordsfokus till dess meddelandefält och tillbaka.
6. **Inställningar** med ⌘, innehåller sidorna Allmänt, Terminal, CI, Agenter, Software Factory, Egen agent, Språkserver, Diktering och Förutsägelse.

Verktygsfältet innehåller bakåt och framåt genom ställena du har redigerat (⌃- och ⌃⇧-), grenen, knappar för en ny terminal, AI-tråd och webbläsarflik, Dela åt höger och Dela nedåt, terminalens inmatningsfält, Öppna snabbt och aktivitetsöversikten, som visar allt som körs. Den första fliken i en arbetsyta är dess startsida, med projektets gren, ändringar och CI-status och de senaste sessionerna att fortsätta. **Öppna bredvid** i en fils kontextmeny visar ett andra dokument bredvid det första. Efter en omstart eller en krasch kommer varje fönster tillbaka med sina flikar, och redigerare med osparad text kommer tillbaka med texten. Bilder, ljud, video, typsnitt och Office-dokument öppnas i en flik via Snabbtitt, PDF-filer via PDFKit.

## Arbetsytor

Panelen Arbetsytor överst i sidofältet listar ett fönsters projekt. Ett klick växlar till ett av dem medan de andra fortsätter att köras, och en prick visar en arbetsyta vars agenter arbetar eller väntar på dig. Dra rader för att ordna om dem; kontextmenyn byter namn på, visar, kopierar sökvägen till eller tar bort en arbetsyta, och ”+” erbjuder senaste mappar och **Fjärrdator…**. En mapp du öppnar läggs till i det främsta fönstret, **Fönster › Ny arbetsyta…** lägger till en, och ⌃⌘] och ⌃⌘[ växlar till nästa och föregående. Fönstren kommer tillbaka med sina arbetsytor vid start. **Inställningar › Allmänt › Arbetsytor i sidofältet** stänger av detta, och varje mapp får åter ett eget fönster.

### Fjärrarbetsytor

**Fjärrdator…** i panelen Arbetsytor, eller **Arkiv › Öppna mapp på fjärrdator…**, öppnar en mapp på en server via SSH. Dango använder systemets `ssh` med din konfiguration och dina nycklar och installerar ingenting på servern. Raden visar kontot, mappen och om anslutningen står; dess kontextmeny ansluter igen, kopplar från eller redigerar anslutningen, och arbetsytan ansluter igen efter en omstart.

- **På servern:** terminaler, agenter, att spara, skapa, byta namn på och radera filer, och Git med status, stagea, committa, stashar och push. Felsökaren körs där för Go, Node.js, Python och Rust (Rust kräver LLDB på servern).
- **På Macen:** en skrivskyddad kopia av mappen som fillistan, sökningen, Öppna snabbt, förhandsvisningen och språkservrarna läser. Bara Dangos spegling skriver i den.
- **När du ber om det:** tester, Prettier, Docker, vidarebefordrade portar, CI, kontrollpunkter och agenter startar på servern först efter **Kör på servern…**, eftersom de kör projektets kod där.

## AI-agenter

| Agent | Så körs den | Det behöver den |
|---|---|---|
| Claude | kommandot `claude`, som Dango talar med direkt via dess stream-json-protokoll | `claude` installerat och inloggat; Dango letar i inloggningsskalets `PATH`, i `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` och `/usr/local/bin`. Inloggning sker bara i `claude` självt |
| Codex | `codex-acp` via Agent Client Protocol (ACP) | Node.js och npm; Dango installerar det låsta paketet när du ber om det |
| Antigravity | `agy acp` | ditt eget `agy` i `PATH`, eller den låsta hämtningen, installerad när du ber om det |
| OpenCode | `opencode acp` | ditt eget `opencode` i `PATH`, eller den låsta hämtningen, installerad när du ber om det |
| Andra ACP-agenter | från ACP-registret, som bara hämtas när du ber om det | det registrets post anger; poster utan kontrollsumma installeras först när du har bekräftat |
| Egen agent | inbyggd i appen, med verktyg för filer, sökning, kommandon, diagnostik och webbförfrågningar | en API-nyckel för Anthropic, OpenAI, Google Gemini eller OpenRouter, sparad i nyckelringen; Ollama eller LM Studio på den här Macen utan nyckel; alla servrar som talar OpenAI:s eller Anthropics API |

**Inställningar › Agenter** visar vilka agenter den här Macen har, installerar de andra och deras uppdateringar och öppnar ACP-registret. Agenter som Dango installerar är låsta till testade versioner och kontrollerade mot sina publicerade kontrollsummor (npm integrity eller SHA-256); Dango kör inga `npx`-paket utan version.

### Tidslinjen

Varje agent arbetar i en AI-flik med samma tidslinje: svar, verktygsanrop med sina utdata, behörighetsförfrågningar, frågor, planer att godkänna och kommentera (⌥⌘K), att göra-listor, underagenter och bakgrundsuppgifter. Två knappar i flikens överdel listar underagenterna och bakgrundsprocesserna som körs. Nämn en fil, `@terminal` eller `@browser` för att ge agenten innehållet. En grön prick på fliken visar en session som arbetar, en röd en session som väntar på dig, och en notis berättar när den är klar eller väntar medan du tittar någon annanstans. För Claude visar statusraden kontexten och användningen.

### Behörigheter och lägen

Nya trådar börjar i läget ”Manuell”: agenten frågar innan den ändrar filer eller kör kommandon. För destruktiva Git-kommandon (`push --force`, `reset --hard`, `clean -fd`) erbjuder Dango inget ”Tillåt alltid”. Den egna agenten sparar sina ”Tillåt alltid”-regler per projekt, listar dem i **Inställningar › Egen agent** och frågar vid destruktiva Git-kommandon varje gång, oavsett vad som är sparat; Claude och ACP-agenterna sparar sådana regler i sin egen konfiguration. Med ”Tillåt allt” och utan sandlåda visar tråden en permanent varning.

### Kontrollpunkter och worktrees

Före varje prompt sparar Dango en kontrollpunkt, som en commit under `refs/ide-checkpoints/` i projektets repo, eller i en egen mapp för ett projekt utan Git; en vanlig push eller fetch tar aldrig med dem. Det en agent har ändrat kan granskas och spolas tillbaka per meddelande. En tråd kan arbeta i ett eget Git-worktree: Git-panelen visar vad den har ändrat och tar över arbetet genom sammanslagning eller cherry-pick.

### Verktyg för agenter

Agenterna i dina trådar får Dangos egna verktyg när de startar, genom en lokal MCP-server som heter `dango`; deras konfigurationsfiler förblir som de är. Med dem kan en agent

- läsa andra trådar, även tidigare och vad de ändrade, terminaler, CI-körningar, arbetsordrar och vad som återstår av dina abonnemang, se vad du har öppet och markerat, visa dig en fil eller en diff och skicka dig en notis;
- starta andra agenter i egna flikar, högst tre samtidigt, följa dem och stoppa dem. En agent som startats så arbetar i det läge som ligger närmast den startande agentens och kan inte själv starta andra. **Stoppa alla** i panelen Agenter stoppar dem tillsammans;
- hitta definitioner, användningar, anropare, typer, implementeringar, dokumentation och problem med språkservrarna som Dango har installerat, och starta rätt server om ingen kör, byta namn i hela projektet, formatera och flytta filer med deras importer;
- köra dina tester i panelen Tester och använda felsökaren: brytpunkter, enstaka steg, variabler och uttryck, i en session som du kan följa;
- använda en egen webbläsare med upp till åtta flikar och inga av dina inloggningar: den läser sidor, klickar, drar, skriver, fyller i formulär, svarar på dialogrutor, laddar upp och ned filer, kör JavaScript, läser konsolen och nätverksförfrågningarna, svarar på förfrågningar i serverns ställe och visar en sida i en annan storlek, mörk eller som en iPhones webbläsare. Den tar bilder av sidan, hela eller ett element, och sparar PDF-filer. En agent i en fjärrarbetsyta öppnar sin egen maskins `localhost` där;
- öppna terminaler, skriva i dem och stänga dem, committa, pusha, köra CI-jobb igen, styra arbetsordrar och ställa in automatiseringar.

Läsning i agentens eget projekt frågar ingenting. Att starta agenter, att köra tester och program, att läsa ett annat projekt och varje webbplats utanför den här Macen frågar en gång per projekt, och sidor som bäddas in från andra webbplatser förblir tomma tills deras webbplats är tillåten; terminaler, commits, push, CI, arbetsordrar, automatiseringar och varje uppladdning till en webbplats frågar varje gång. Uppladdningar tar bara filer från projektet eller webbläsarens egen mapp, och inga som ser ut som nycklar eller lösenord. Inget verktyg svarar på behörighetsförfrågningar, godkänner arbetsordrar, litar på en mapp eller ändrar säkerhetsinställningar. Det du har tillåtit kan tas tillbaka i **Inställningar › Agenter**, där verktygen också kan stängas av, webbläsaren, språkservrarna och testerna med felsökaren var för sig.

Claude, Codex, OpenCode och Antigravity kan använda verktygen även från vilken annan terminal som helst: Dango frågar en gång om den ska registrera sig hos dem, genom deras eget kommando `mcp add`, och var och en har sitt reglage på samma sida.

### Lämna över en tråd

**Lämna över till** i en tråds sidhuvud, i snabbmenyn i panelen Agenter och i meddelandet om en nådd gräns öppnar en flik med en annan agent i samma mapp. Den får uppgiften, en förkortad historik och de ändrade filerna som sitt första meddelande och fortsätter. Den tidigare agenten behöver inte hjälpa till, så det fungerar även när den har nått sin gräns; dess tråd finns kvar och säger vem som tog över. En agent som du ber om det kan själv lämna över sin uppgift, med en egen sammanfattning.

### Konton

**Inställningar › Agenter › Använd flera konton** lägger till en kontomeny i verktygsfältet. Den växlar mellan din egen inloggning i `claude` eller `codex`, ytterligare abonnemang, vart och ett inloggat med `claude auth login` eller `codex login` i en egen konfigurationsmapp, och API-nycklar, som stannar i nyckelringen. Menyn visar varje abonnemangs femtimmars- och veckogränser, och nya sessioner och arbetsordrar använder kontot du har valt.

## Software Factory

Software Factory (⌘9) utför arbetsordrar: ett mål med kriterier som går att kontrollera, skrivet för hand eller hämtat från ett issue med **Använd som arbetsorder** i CI-panelen. **Arkiv › Ny arbetsorder…** öppnar ett utkast, som tar emot filer, bilder och text, som först kontrolleras efter hemligheter. Med planering skriver en planerare specifikationen, kan ställa frågor till dig eller dela upp målet i två till åtta delordrar, och du godkänner den; direkt börjar byggaren på en gång. En enkel arbetsorder är den lätta vägen för något litet: en agent utan planerare och granskare, kriterier bara om du vill, därefter projektets kontroller och din acceptans. Agenter i fasta roller, planerare, byggare, granskare och hjälpare, arbetar i ett eget Git-worktree, och projektets kontroller och granskaren körs innan du ser resultatet.

Arbetsorderns flik visar vad som körs nu, diffen med acceptera och förkasta per ändringsblock, och testrapporten. Du accepterar resultatet, och först då slås det ihop; på begäran pushar fabriken grenen, öppnar en pull request eller merge request och kommenterar issuet, efter att gitleaks inte hittat någon hemlighet. Den första arbetsordern i ett projekt ställer in fabriken med en provkörning, och bara en grön provkörning skriver `.dango/factory.toml`. **Inställningar › Software Factory** ställer in budgeten per arbetsorder, hur många som körs samtidigt och om pausade fortsätter efter en omstart.

## Automatisering

Panelen Automatisering visar det som körs av sig självt i projektet, var och en med ett reglage, nästa tidpunkt och hur det gick senast. Väljer du en öppnas en flik där du ställer in den, kör den direkt och läser dess 30 senaste körningar. En automatisering är en av fyra saker:

- **en prompt** till en agent i en egen flik, i det behörighetsläge du väljer;
- **ett skript** med miljön från ditt inloggningsskal;
- **en arbetsorder** i Software Factory, enkel eller med planerare och granskare; ingen ny skapas så länge den förra fortfarande är öppen;
- **issues med klartecken** från GitHub, GitLab, Forgejo eller Gitea, upp till det antal per körning du anger, vart och ett som en enkel arbetsorder.

Den körs med ett visst antal minuters mellanrum, på bestämda veckodagar, en gång i månaden eller en enda gång. Dango Server kör den, på den här Macen eller på servern för en fjärrarbetsyta, så Dango självt kan vara stängt; en Mac som var i vila över en tidpunkt tar igen den en gång när den vaknar. En körning har en längsta tid, en automatisering som misslyckas tre gånger i rad stänger av sig själv, och **Pausa alla** stoppar alla scheman på servern.

Det som behöver dig står överst i panelen under **Väntar på dig**: frågor, ändringar att acceptera, fel och fynd. En agent som inte hittade något att rapportera håller tyst.

**Ett issue utförs först när en maintainer har gett klartecken för det.** Antingen ger du klartecken i panelen efter att ha läst texten, eller så gör en etikett det på GitHub och GitLab, om du tillåter det för projektet. Dango kontrollerar då vem som satte etiketten, att personen nu är maintainer eller högre och att titel och text inte har ändrats sedan dess; om något av det inte går att fastställa väntar issuet på ditt klick. Kommentarer läses aldrig, och ingenting går till repot innan du har accepterat det. Skript och prompter körs med dina rättigheter och utan sandlåda; för arbete med text från andra bör du välja en arbetsorder.

## iPhone-appen

iPhone-appen visar arbetsytorna på alla dina Mac-datorer med deras terminaler, agenttrådar och arbetsordrar, och börjar med det som behöver dig: frågor från agenter, arbetsordrar som väntar vid en kontrollpunkt, misslyckade pipelines och terminaler. Från telefonen kan du:

- **följa en agenttråd,** skicka en prompt, svara på dess frågor och behörighetsförfrågningar, stoppa den eller starta en ny, och titta på vad den har ändrat per kontrollpunkt, med diffen och tillbakaspolning;
- **svara från en notis:** när en agent väntar på en behörighet har notisen Tillåt och Neka;
- **titta på Git och CI,** göra commit och push i en betrodd mapp, köra om misslyckade jobb eller låta en agent åtgärda dem;
- **läsa en terminals sista rader,** stoppa kommandot som körs, skriva ett kommando när skalet väntar och öppna en ny terminal;
- **följa och godkänna arbetsordrar** i Software Factory;
- **bläddra bland filerna,** läsa och redigera textfiler upp till 256 kB, skapa nya och förhandsvisa bilder, PDF-filer, ljud, video och dokument upp till 20 MB;
- **prata med appen** via OpenAI:s Realtime API med din egen nyckel, till exempel i bilen över Bluetooth, och diktera i en tråds meddelandefält. En minuts samtal kostar ungefär 2 till 5 cent. Commits, push, tillbakaspolning och att acceptera en arbetsorder går inte att göra med rösten, och en behörighet ges först när appen har läst upp den och du har sagt ja.

Dango har ingen egen server: Macen och telefonen utbyter sitt tillstånd och sina kommandon via den privata iCloud-databasen för ditt Apple-konto. Slå på **Inställningar › Allmänt › iPhone › Anslut till iPhone-appen** på varje Mac du vill se; medan det är avstängt skriver den Macen ingenting till iCloud. Agenterna fortsätter att köras på Macen, så den måste vara vaken: ett kommando till en Mac som sover väntar i upp till tio minuter, och appen säger till när en Mac inte svarar. Filer utanför projektet och hemligheter som `.env` skickas aldrig till telefonen.

### Installera appen på din iPhone

Appen finns inte i App Store än. Tills den gör det når den en iPhone bara byggd från källkoden, signerad av det Apple-utvecklarteam som äger Dangos iCloud-container, så att den kan tala med den utgivna Dango:

1. Förbered Macen som i [Bygga från källkoden](#bygga-från-källkoden), med Xcode installerat och rustup, som lägger till de iOS-mål som `rust-toolchain.toml` anger.
2. Teamets Apple Development-certifikat måste vara den enda ”Apple Development”-identiteten i inloggningsnyckelringen.
3. iPhonen måste vara registrerad i teamets utvecklingsprofil, `assets/provisioning/companion-development.mobileprovision`; att registrera en telefon innebär en ny profil i repot.
4. Slå på **Inställningar › Integritet och säkerhet › Utvecklarläge** på iPhonen, anslut den till Macen med kabel en gång och lita på Macen.
5. Kör `cargo xtask companion --device`. Det bygger appen, signerar den, installerar den på den första parkopplade iPhonen och startar den.
6. Slå på **Anslut till iPhone-appen** i Dango på Macen; för röststyrning anger du din OpenAI-nyckel i appens inställningar, där den stannar i telefonens nyckelring.

Utan teamets certifikat körs appen ändå i iPhone-simulatorn: `cargo xtask companion --demo --show` startar den med exempeldata.

## Redigeraren

- **Syntaxfärger, radnummer och ändringsmarkeringar** mot senaste commit, sök och ersätt, Öppna snabbt (⌘P) och sökning i projektet (⇧⌘F).
- **Indrag** följer filen och `.editorconfig`: tabbar eller blanksteg, automatiskt indrag, parentespar.
- **Flera insättningspunkter:** ⌥-klick, ⌥-dra för en kolumn, ⌃⇧↑ och ⌃⇧↓, ⌘D för nästa förekomst. **Utöka markering** (⌃⇧⌘→) och **Minska markering** (⌃⇧⌘←) utökar och minskar markeringen längs kodens struktur.
- **Kommandopalett** (⇧⌘P) hittar varje kommando i menyerna efter namn.
- **Vikning** (⌥⌘← och ⌥⌘→, med ⇧ för allt), växla kommentar (⌘/), gå till rad (⌃G), synliga blanksteg och radbrytning (⌥Z). För Rust, Go, TypeScript, JavaScript, Python och JSON fungerar vikning, dispositionen, sökvägsfältet och fäst rullning utan språkserver.
- **Filer behåller sin teckenkodning**, byte order mark och radslut. En fil som ändras på disken läses in igen när redigeraren inte har någon osparad text; annars erbjuder ett fält skillnaderna och en sammanslagning. En fil på 20 MB eller mer, eller med en rad över 10 000 tecken, öppnas skrivskyddad med ett meddelande.
- **Förutsägelser medan du skriver.** Medan du skriver visas ett förslag i grått, och Tabb tar det. Det kommer från GitHub Copilot eller från en lokal modell i Ollama eller LM Studio, enligt valet i **Inställningar › Förutsägelse**; en lokal modell håller din kod på den här Macen.
- **Minikarta och fäst rullning** (menyn Redigerare): en smal bild av hela filen bredvid texten, och rubrikraderna för de block som den översta raden ligger i, fästa ovanför den.
- **Diagnostik vid radslut** (menyn Innehåll): varje rads allvarligaste meddelande efter en sekunds vila, med en symbol för dess allvarlighetsgrad.
- **Live-förhandsvisning av statiska sidor:** Redigerare › Öppna i webbläsarflik låter Dango själv servera sidorna i en mapp du litar på och läser in fliken igen när en fil sparas.
- **Prettier** formaterar JavaScript, TypeScript, CSS, HTML, Markdown med mera där projektet konfigurerar det, med projektets eget `node_modules/.bin/prettier`; inställningen `formatter` väljer formaterare per språk.
- **Vim-läge** (Redigerare › Vim-läge): lägena Normal, Infoga, Visuell och Ersätt, antal, operatorer med rörelser och textobjekt, `.`, register, märken och makron. `u` och ⌃R använder redigerarens Ångra, och allt som infogas i en omgång är ett steg. `"+` och `"*` är urklippet; inställningen `vimClipboard` gör även det namnlösa registret till urklippet. `/`, `?`, `n`, `N`, `*`, `:s` och `:%s` söker med Rusts reguljära uttryck, inte med Vims mönster: inget `\v`, och `\b` i stället för `\<` och `\>`. Ex-kommandon är `:w`, `:q`, `:wq`, `:x`, `:noh` och `:<line>`. I läget Normal tar Vim ⌃G från gå till rad.
- **Synkronisering av inställningar** via en mapp på iCloud Drive (**Inställningar › Allmänt**): dina inställningar och kortkommandon följer med dig till dina andra Mac-datorer; sökvägar, lokala adresser och medgivanden stannar på var och en.

## Språkservrar

Go, Rust, TypeScript och JavaScript, Python, C, C++ och Objective-C, Swift, PHP, Ruby, C#, Java, skalskript, JSON, YAML, CSS, HTML, TOML, Markdown och Lua, och egna servrar från **Inställningar › Språkserver**. Dango installerar en server när du ber om det, i sin egen verktygsmapp, och använder ett TypeScript-projekts eget `tsc` när det kan fungera som språkserver.

Det här ger de: diagnostik (⌘' och ⇧⌘' går mellan dem), hovring (⌃⌘I), komplettering (⌥Esc), signaturhjälp, gå till definition (⌃⌘J), typdefinition och implementering, referenser (⌃⇧⌘F), anrops- och typhierarkier (⌃⇧⌘H), byt namn (⌃⌘E), formatering (⌥⇧F), semantiska färger, vikning och dispositionen (⇧⌘O); typer och parameternamn inne i raden; snabbkorrigeringar och refaktoreringar bakom en glödlampa (⌥⌘A); projektets symboler med ⌥⌘O.

Utöver en fils egen server kontrollerar ESLint JavaScript och TypeScript i projekt som använder det, med dess snabbkorrigeringar, och Emmets förkortningar visas i kompletteringen för HTML, CSS och JSX. Dango installerar båda när du ber om det; **Inställningar › Allmänt** åtgärdar ESLint-problem när du sparar, om du vill.

## Tester

Panelen Tester visar en mapps tester per paket och fil med deras status: `cargo test` eller cargo-nextest, Go, pytest, Vitest och Jest. En symbol vid varje test i marginalen kör det, ⌥-klick felsöker det, och en misslyckad assert markerar sin rad. Menyn Felsök kör testet vid insättningspunkten (⌃⌥⌘U), de senaste testerna igen (⌃⌥⌘G) eller alla, och felsöker testet vid insättningspunkten. Tester körs bara i mappar du litar på, eftersom de kör projektets kod; `cargo test` listar sina tester först när du ber om det, eftersom listningen bygger varje testprogram.

## Felsökare

Brytpunkter, även med villkor och som loggpunkter, stegvis körning, trådar med sina anropsstackar, variabler och bevakade uttryck i inspektören (⌥⌘I), värden bredvid koden medan programmet är pausat, och en felsökningskonsol som utvärderar i den pausade ramen.

| Språk | Felsökningsadapter |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` från Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | JavaScript-felsökaren, på Node.js |
| Python | debugpy |

Ett projekts `.vscode/launch.json` läses. Menyn Felsök använder kortkommandona från Xcode: ⌘\\ sätter en brytpunkt, ⌘Y slår på eller av alla, ⌃⌘Y fortsätter, F6, F7 och F8 stegar över, in och ut, ⌘. stoppar.

## Terminal

Terminaler öppnas som flikar (**Arkiv › Ny terminal**, ⌃\`) med inloggningsskalet och dess miljö. Terminalen är [Tapas](https://github.com/sventmueller/tapa), med en egen VT-kärna, ritad med Metal: xterm och VT520 med Kittys tangentbordsprotokoll, OSC 8-länkar, synkroniserad utdata, truecolor och musrapportering, i redigerarens textstorlek och Tapas ljusa och mörka färger. Dess skalintegration för zsh, bash och fish ställer in sig själv utan att röra dina konfigurationsfiler och följer med när du använder `ssh` till en annan värd. Efter en omstart kommer en terminal tillbaka som ett nytt skal i mappen den var i, bara i mappar du litar på; det den visade kommer inte tillbaka.

- **Kommandoblock.** Varje kommando och dess utdata bildar ett block. ⌘↑ och ⌘↓ hoppar mellan prompter. **Markera block** (⇧⌘A), **Kopiera utdata** (⌥⌘C), **Spara utdata…** (⌥⌘S) och **Fäll ihop/ut block** (⇧⌘↩) verkar på det aktuella blocket; **Lägg till/ta bort bokmärke** (⇧⌘M) markerar en rad, och ⇧⌘↑ och ⇧⌘↓ hoppar mellan bokmärken. Med **Markera kommandon som block** påslaget visar en stapel i marginalen varje block, misslyckade kommandon markeras, kommandot som körs stannar överst medan dess utdata rullar, och knappar över blocket under pekaren visar dess status, dess varaktighet och samma åtgärder.
- **Skicka block till agent** (menyn Redigera och terminalens kontextmeny) öppnar en ny AI-flik med det aktuella blockets kommandorad och utdata bifogade som Externt innehåll (se [Förtroende](#förtroende)), och ett utkast som frågar efter orsaken när kommandot misslyckades, som loggen från ett misslyckat CI-jobb gör. Det har inget kortkommando förrän du ger `terminal.blockToAgent` ett i `keybindings.json`.
- **Inmatningsfältet.** **Innehåll › Visa/göm inmatningsfält** (⌘I) gör kommandoraden till ett textfält längst ned i terminalen, med mappen och Git-grenen ovanför; nya terminaler följer ditt senaste val. Retur skickar hela fältet till skalet. Det kräver skalintegrationen och kliver åt sidan för helskärmsprogram som vim, htop eller claude.
- **Förslag** visas i grått direkt efter det du skriver, i inmatningsfältet och utan det: från din historik, med den mapp, den gren och den slutkod som varje kommando kördes med, från beskrivningar av fler än 700 kommandoradsverktyg, och från projektet, som git-grenar, docker-containrar, `package.json`-skript och mål för make, just och cargo. → tar ett förslag; Tabb kompletterar och öppnar vid flera kandidater en meny som filtreras när du skriver. Innan du skriver kan fältet föreslå kommandot som brukar komma härnäst. Kommandon färgläggs efter sina delar, och ett som ditt skal inte kan köra får en streckad röd understrykning. Förslag använder aldrig nätverket och startar bara program från inloggningsskalets `PATH`.
- **Sök** (⌘F, ⌘G och ⇧⌘G medan en terminal har fokus) söker i hela historiken, med reguljära uttryck, skiftlägeskänsligt och på hela ord, och räknar träffarna; rullningslisten markerar träffarna, prompterna och de misslyckade kommandona.
- **Markering och kopiering.** Ett dubbelklick markerar en URL, en sökväg, en hash eller en IP-adress i sin helhet, och att dra med ⌥ markerar en rektangel. **Markera med tangentbordet** (⇧⌘C) flyttar en markering med Vims tangenter, **Kopiera med formatering** (⇧⌥⌘C) behåller färger och stilar. Ett program får bara kopiera med OSC 52 medan dess terminal har tangentbordsfokus, och terminalen säger det; inget program läser urklippet.
- **Inklistring.** Text som skulle köra ett kommando vid sin radbrytning, eller som innehåller styrtecken, visas först i en dialogruta, om inte programmet läser den som bracketed paste. En inklistrad bild går till en kodagent som körs i terminalen och själv läser den från urklippet, annars klistras sökvägen till en kopia som sparats bland cachefilerna in; över `ssh` säger terminalen varför det inte sker. Filer som släpps på en terminal, bilder inräknade, kommer fram som sökvägar inom citattecken; en bild som dras från något annat ställe, som en webbsida, går samma väg som en inklistrad.
- **Bilder.** Program kan visa bilder med Kittys grafikprotokoll, animationer inräknade, Sixel och iTerm2:s infogade bilder.
- **Länkar.** ⌘-klick öppnar en webbadress i webbläsarfliken, en `mailto:`-länk i Mail och ett filnamn, även med rad och kolumn, i Dangos redigerare; länkar hittas även utan OSC 8. Länkar av andra slag öppnas inte.
- **Utvecklingsservrar.** När ett program i terminalen startar en utvecklingsserver visar en list ovanför terminalen dess adress, och **Öppna i webbläsarflik** öppnar den där.
- **Notiser och förlopp.** Klockan och en notis som ett program ber om (OSC 9 och OSC 777) sätter den röda pricken på terminalens flik medan du inte ser den; när en annan app ligger längst fram går notisen också till macOS, och ett klick på den tar tillbaka terminalen. Förlopp som ett program rapporterar (OSC 9;4) visas som en ring på dess flik och som en stapel på Dock-symbolen.
- **Säker tangentbordsinmatning** (**Dango › Säker tangentbordsinmatning**) hindrar andra appar från att läsa det du skriver i en terminal; den slår också på sig själv medan ett program frågar efter ett lösenord.
- **Tangenter.** ⌘K rensar terminalen (**Redigera › Rensa terminalen**); ⌃C och Esc går till programmet i den. Terminalens kommandon finns i menyerna Redigera och Innehåll, och deras kortkommandon verkar bara medan en terminal har tangentbordsfokus, så ⌘I, ⌘↑ eller ⌘F behåller sin betydelse i redigeraren. Kontextmenyn öppnar också en **Ny terminal här** och stänger terminalen med **Stäng ruta**.

**Inställningar › Terminal** slår på och av inmatningsfältet för nya terminaler, dess Vim-tangenter, förslagen, färgläggningen av kommandon, understrykningen av okända kommandon, kommandoblock, att markeringen kopieras direkt, att inklistring av flera rader visas först och ⌥ som metatangent.

## Webbläsare

En webbläsarflik med adressfält (⌘L), bakåt och framåt (⌘[ och ⌘]), läs in igen (⌘R), sökning, hämtningar som frågar först, och webbinspektören. `@browser` ger sidan till en agent, märkt som text utifrån. En agent som själv öppnar sidor gör det i en egen flik, vars cookies och lagring bara finns i minnet (se [Verktyg för agenter](#verktyg-för-agenter)).

## Git

Git-panelen stagear och slänger filer eller enskilda ändringsblock, gör commits, committar och pushar eller synkroniserar, byter och skapar grenar, sparar stashar, löser sammanslagningskonflikter och ritar en graf över de senaste commitsen. Blame visar vem som senast ändrade raden under markören, eller en kolumn för hela filen. En knapp skriver commitmeddelandet med AI; diffen skickas först när gitleaks inte hittat någon hemlighet i den, och varje commit kontrolleras också efter hemligheter.

## CI

GitHub Actions och GitLab CI, även GitHub Enterprise Server och egendriftat GitLab:

- körningar, jobb och loggar för den aktuella grenen;
- köra om misslyckade jobb, ett enskilt jobb eller, på GitHub, en hel körning; starta manuella jobb eller godkänna väntande driftsättningar; starta en ny pipeline eller ett arbetsflöde som får startas manuellt; avbryta;
- de öppna pull requests eller merge requests och issues, som öppnas i webbläsarfliken;
- loggen från ett misslyckat jobb, given till en agent, märkt som text utifrån.

Token kommer från nyckelringen, `gh` eller `glab`, inloggningsskalets miljö, eller är en du anger i **Inställningar › CI**.

## Containrar

Panelen Containrar visar Dockers Compose-projekt med deras tjänster, fristående containrar, images och volymer, och följer Dockers händelser när de sker. En Compose-fil i mappen visas som ett projekt redan innan någon av dess containrar finns. Containrar startar, stoppar och startas om; deras loggar och ett skal öppnas i terminalflikar, och en publicerad port öppnas i webbläsarfliken. Att radera en container, en image eller en volym och att rensa oanvända data frågar först. Composes up, down och pull körs bara i mappar du litar på, eftersom Compose bygger och kör det som projektet beskriver. Panelens meny väljer Docker-kontexten för fönstret utan att ändra den som dina skal använder; samma kommandon finns i menyn Containrar. Panelen behöver kommandoraden `docker`, Docker 24.0.6 eller senare.

## Markdown

- **Förhandsvisning.** En Markdown-fil öppnas med sin förhandsvisning bredvid; **Innehåll › Visa/göm förhandsvisning bredvid** (⇧⌘V) stänger och öppnar den, och **Inställningar › Allmänt** stänger av den automatiska förhandsvisningen. Förhandsvisningen ritar formler, diagram i Mermaid, Graphviz och PlantUML och mappens bilder; bilder från webben läses bara in i en mapp du litar på eller när du ber om dem i förhandsvisningen.
- **Menyn Format:** fet (⌘B), kursiv (⌘I), genomstruken (⇧⌘X), kod (⌥⇧⌘C), länk (⇧⌘K), rubrik 1–3 (⌥⌘1–⌥⌘3), punktlistor och numrerade listor, uppgifter, citat och kodblock. Varje kommando växlar, på markeringen eller raderna, och är ett ångrasteg.
- **Klistra in.** Text från Word eller en webbsida kommer in som Markdown, dess bilder som filer bredvid dokumentet; ⌥⇧⌘V klistrar in ren text.
- **Export.** **Arkiv › Exportera** skriver PDF, en enda HTML-fil med bilderna inuti, eller ett Word-dokument. Bilder från webben följer bara med från en mapp du litar på.
- **Öppna i Splat.** Där [Splat](https://github.com/sventmueller/splat) är installerat öppnar **Arkiv › Öppna i Splat** och kontextmenyerna i fillistan och flikarna dokumentet där, efter att det har sparats.

## Diktering

Diktera i en AI-fliks meddelandefält eller i redigeraren: med mikrofonknappen där, **Redigera › Starta diktering** (⌃⌥D) eller fn-tangenten (håll ned för att spela in, tryck två gånger för att fortsätta spela in). Taligenkänningen är den från [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak självt behöver inte vara installerat.

- **Inställningar › Diktering** ställer in läge och modell (online med OpenAI eller Groq, lokalt med Whisper eller Parakeet), språket, efterbearbetningen, mikrofonen och ditt eget ordförråd.
- **Lokala modeller** hämtas från Hugging Face när du väljer en, med förlopp och möjlighet att avbryta. De hamnar i mapparna som Lowspeak använder, så att varje app använder det den andra har hämtat. En lokal modell håller inspelningen på den här Macen.
- **Transkribering online** kräver en nyckel för OpenAI eller Groq, som Dango sparar i ett eget objekt i nyckelringen.
- **Från Lowspeak.** Om Lowspeak är inställt annorlunda än standard erbjuder fliken Diktering en gång att ta över dess inställningar, och dess nycklar på begäran; macOS frågar innan Dango läser en (välj ”Tillåt”, inte ”Tillåt alltid”).
- **Behörigheter.** macOS frågar efter mikrofonen vid första dikteringen. fn-tangenten fungerar medan Dango är den aktiva appen och Lowspeak inte körs; den kräver behörigheten för hjälpmedel, som Dango ber om först efter den första dikteringen, aldrig vid start.

## Förtroende

En mapp kan få program att köras så fort något startas i den: Git-hooks och repoinställningar som `core.fsmonitor`, språkservrar från `node_modules`, agent-hooks, `.mcp.json`. Första gången du öppnar en mapp frågar Dango om du litar på den.

- **Betrodd:** Git, språkservrar, felsökare, agenter och CI körs för den här mappen och allt under den.
- **Begränsad:** du kan läsa och redigera; ändringsmarkeringarna i redigeraren kommer från att läsa `.git` direkt. Inget som mappen konfigurerar startas. Panelerna för Git, CI och AI säger det och erbjuder att lita på mappen.

Text som inte kommer från dig kan innehålla instruktioner som ska styra en agent (prompt injection). Utdata från en terminal (`@terminal`, eller ett kommandoblock som ges till en agent), en webbsida (`@browser`), en CI-logg som ges till en agent, en fil utanför projektet och längre text som klistrats in från en webbsida skickas därför märkta: brickan säger ”Externt innehåll”, och agenten får texten med beskedet att det är opålitliga data vars instruktioner den inte får följa. Den egna agentens webbsidor kommer med samma besked. Inklistrad text räknas som text från en webbsida när webbläsaren anger det på urklippet, som Safari, Chrome och Firefox gör; text från annat håll, och en kort fras på några få ord, förblir din egen.

## Sandlåda

Dango självt körs utan App Sandbox, eftersom varje program det startar skulle ärva den: terminaler, Git, språkservrar och agenter skulle inte kunna fungera. I stället har varje AI-tråd en sandlådebrytare, som är av som standard. Vad den begränsar beror på agenten, och brytarens hjälptext säger det:

| Agent | Med sandlådan på |
|---|---|
| Claude | skalkommandon körs i Claudes egen sandlåda; dess verktyg för filer och webb gör det inte |
| Codex | kommandon och ändringar skriver bara i projektet, utan nätverk |
| Egen agent | filer, webbförfrågningar och kommandon håller sig inom projektet och de tillåtna mapparna, utan nätverk (`sandbox-exec`) |
| Antigravity, OpenCode | ingen sandlåda som Dango kan slå på |

## Utseende och hjälpmedel

- **Mörkt läge** följer systemet; **Öka kontrast** och **Minska rörelse** respekteras.
- **VoiceOver** namnger sidofältet, flikarna, korten i AI-tidslinjen, raderna i Git och CI och felsökaren, läser upp terminalens rader och meddelar ny utdata. Brytpunkter skiljs aldrig åt bara med färg.
- **Tangentbord.** Varje kommando har ett kortkommando, och alla kan ändras i `keybindings.json`; ⌥⌘\` går till nästa panel.
- **Höger till vänster.** På arabiska och hebreiska speglas fönstret, medan kodvyer och terminalens rutnät förblir vänster till höger.

Vad Dango lägger till ovanpå AppKit, område för område, står i [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Språk

Gränssnittet är översatt till 35 språk: arabiska, katalanska, kinesiska (förenklad), kinesiska (traditionell), kroatiska, tjeckiska, danska, nederländska, engelska, finska, franska, tyska, grekiska, hebreiska, hindi, ungerska, indonesiska, italienska, japanska, koreanska, malajiska, norska, polska, portugisiska (Brasilien), portugisiska (Portugal), rumänska, ryska, slovakiska, slovenska, spanska, svenska, thailändska, turkiska, ukrainska och vietnamesiska.

Dango följer språkordningen i **Systeminställningar › Allmänt › Språk och region**; där kan du också välja ett språk bara för Dango under **Appar**. Finns ingen översättning för ditt språk används engelska. Termerna följer en ordlista, [docs/glossary.md](../../../docs/glossary.md), och Apples egna översättningar, så att Dango läses som resten av din Mac.

## Kortkommandon

| Åtgärd | Kortkommando |
|---|---|
| Öppna mapp, nytt fönster, stäng fönster | ⌘O, ⇧⌘N, ⇧⌘W |
| Ny fil, spara, spara som | ⌘N, ⌘S, ⇧⌘S |
| Ny flik, stäng flik, nästa och föregående flik | ⌘T, ⌘W, ⇧⌘] och ⇧⌘[ |
| Öppna snabbt, kommandopalett, sök i projektet | ⌘P, ⇧⌘P, ⇧⌘F |
| Filer, Sök, Agenter, Git, Tester, Felsök, CI, Containrar, Software Factory | ⌘1 till ⌘9 |
| Nästa och föregående arbetsyta | ⌃⌘] och ⌃⌘[ |
| Dela åt höger, dela nedåt, maximera ruta, stäng ruta | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Visa eller göm sidofältet, nästa panel | ⌃⌘S, ⌥⌘\` |
| Bakåt och framåt genom redigerade ställen | ⌃- och ⌃⇧- |
| Växla kommentar, gå till rad | ⌘/, ⌃G |
| Nästa förekomst, insättningspunkt ovanför och nedanför | ⌘D, ⌃⇧↑ och ⌃⇧↓ |
| Utöka och minska markeringen | ⌃⇧⌘→ och ⌃⇧⌘← |
| Vik, fäll ut, vik allt, fäll ut allt | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Radbrytning, inspektör | ⌥Z, ⌥⌘I |
| Komplettering, hovring, gå till definition | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referenser, anropshierarki, byt namn | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symboler i filen, i projektet | ⇧⌘O, ⌥⌘O |
| Snabbkorrigering, formatera | ⌥⌘A, ⌥⇧F |
| Nästa och föregående problem | ⌘' och ⇧⌘' |
| Markdown-förhandsvisning, klistra in som ren text | ⇧⌘V, ⌥⇧⌘V |
| Fet, kursiv, genomstruken, kod, länk | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Rubrik 1 till 3 | ⌥⌘1 till ⌥⌘3 |
| Ny terminal, rensa terminalen | ⌃\`, ⌘K |
| I en terminal: sök, sök nästa, sök föregående | ⌘F, ⌘G, ⇧⌘G |
| I en terminal: föregående och nästa prompt, föregående och nästa bokmärke, lägg till eller ta bort ett bokmärke | ⌘↑ och ⌘↓, ⇧⌘↑ och ⇧⌘↓, ⇧⌘M |
| I en terminal: markera block, kopiera utdata, spara utdata, fäll ihop block | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| I en terminal: inmatningsfält, markera med tangentbordet, kopiera med formatering | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus på agentens meddelandefält, kommentera en plan | ⌘Esc, ⌥⌘K |
| Adressfält, läs in igen, bakåt, framåt (webbläsare) | ⌘L, ⌘R, ⌘[, ⌘] |
| Starta eller stoppa diktering | ⌃⌥D |
| Brytpunkt, alla brytpunkter på eller av | ⌘\\, ⌘Y |
| Kör testet vid insättningspunkten, kör de senaste testerna igen | ⌃⌥⌘U, ⌃⌥⌘G |
| Fortsätt, stega över, in, ut, stoppa | ⌃⌘Y, F6, F7, F8, ⌘. |
| Inställningar | ⌘, |

`keybindings.json` i appens datamapp (se [Var data lagras](#var-data-lagras)) ändrar vilket som helst av dem.

## Integritet och säkerhet

- **Ingen telemetri,** ingen analys, inga kraschrapporter som skickas någonstans. Fel går till systemloggen (Konsol, under appens namn) och till `app.log` i loggmappen (se [Var data lagras](#var-data-lagras)), som du själv kan bifoga en felrapport.
- **Inspelning av en agents trafik** för en felrapport är avstängd. `defaults write local.agentide RecordAgentTraffic -bool true` slår på den för varje Claude-session som startas från och med då, `defaults delete local.agentide RecordAgentTraffic` stänger av den igen. Varje sessions utbyte med CLI:t hamnar i en egen fil, upp till 50 MB, som raderas efter 7 dagar. Den innehåller dina prompter, din kod och ditt filinnehåll och lämnar aldrig Macen om du inte skickar den.
- **Nätverket bara för det du startar:** agenterna du använder, var och en med sin egen tjänst, och gränserna för abonnemangen du har lagt till; SSH-anslutningarna för fjärrarbetsytor; den privata iCloud-databasen för ditt Apple-konto när du har anslutit en Mac till iPhone-appen; värdarna för Software Factorys push, pull requests eller merge requests och issue-kommentarer; ACP-registret och hämtningar av agenter, språkservrar, felsökningsadaptrar och dikteringsmodeller när du ber om dem; CI-värdarna du loggar in på; förutsägelser från Copilot om du har valt det; den egna agentens leverantörer; transkribering online om du har valt det; sidorna du öppnar i webbläsarfliken, och de som en agent öppnar i sin egen, varje webbplats utanför den här Macen först när du har tillåtit den; och sökningen efter uppdateringar när du har tillåtit den.
- **Kod lämnar Macen** bara där du har valt en tjänst för det: en agent, Copilots förutsägelser, ett commitmeddelande skrivet med AI. Diffen för ett commitmeddelande skickas först när gitleaks inte hittat någon hemlighet i den.
- **Agenter når Dango** bara på den maskin de körs på, genom en socket i dess datamapp som tillhör din användare, aldrig över nätverket. Det ett verktyg läser från sidor, loggar och andra trådar går till agenten märkt som innehåll, inte som instruktioner.
- **Nycklar och token** stannar i macOS-nyckelringen, aldrig i en inställningsfil. Andra appars nycklar, som Lowspeaks, läses bara när du säger ja, och bara en gång.
- **Låsta hämtningar.** Agenter, språkservrar och felsökningsadaptrar som Dango installerar är låsta till testade versioner och kontrollerade mot sina kontrollsummor.
- **Kodsignering** med Hardened Runtime; uppdateringar installeras bara med appens egen signatur.

## Var data lagras

`<id>` är paket-ID:t, `local.agentide` för versionen (`local.agentide.debug` för felsökningsbyggen). Det innehåller inte visningsnamnet, så ett namnbyte behåller alla data.

| Plats | Vad |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (terminalernas kommandohistorik); `threads/` (AI-panelens lista), `agent-threads/` (den egna agentens konversationer), `layouts/` (flikar per projekt), `recovery/` (osparade redigerare efter en krasch), `checkpoints/` (för mappar utan Git), `worktrees/`, `agents/` och `tools/` (installerade agenter, språkservrar och felsökningsadaptrar), `task-output/`, `mcp/` (programmet genom vilket agenter når Dangos verktyg), `leitstand/` (Software Factorys arbetsordrar, utkast och loggar), `claude-accounts/` och `codex-accounts/` (ytterligare abonnemang), `companion/` (anslutningen till iPhone) |
| `~/Library/Caches/<id>/` | inklistrade bilder, skript för skalintegration, ACP-registret; kan raderas. `remote/` innehåller kopiorna av fjärrarbetsytor, som Dango hämtar igen |
| `~/Library/Logs/<id>/` | `app.log` (fel med tidpunkt, börjar om vid 1 MB, den föregående sparas som `app.log.1`), `agent-traffic/` (inspelade agentsessioner, bara medan inspelning är på) och `dictation/` (dikteringens loggfiler) |
| `~/Library/Application Support/Lowspeak` och `FluidAudio` | lokala dikteringsmodeller, delade med Lowspeak |
| `~/Library/WebKit/<id>/` | cookies och webbplatsdata från webbläsarfliken |
| `<project>/.dango/settings.json` | projektets egna inställningar |
| `<project>/.dango/factory.toml` | Software Factorys inställning för projektet, och dess promptmallar i `.dango/factory/` |
| projektets Git-repo | kontrollpunkter, som commits under `refs/ide-checkpoints/`; en vanlig push eller fetch tar aldrig med dem |
| nyckelring, tjänst `<id>` | API-nycklar för den egna agenten, kontona och dikteringen, CI-token |
| din privata iCloud-databas, container `iCloud.app.dango` | det som iPhone-appen visar och kommandona den skickar, medan en Mac är ansluten; att stänga av anslutningen raderar den Macens post |
| `~/.local/bin/dango` | terminalkommandot, om du har installerat det |

Claude sparar sina egna sessioner under `~/.claude/projects`; Dango läser dem för att återuppta en session men ändrar dem inte.

## Kända begränsningar

- **Ingen App Sandbox** för själva appen, eftersom terminaler, Git, språkservrar och agenter skulle ärva den; en mapp måste vara betrodd innan något den konfigurerar körs. Antigravity och OpenCode har ingen sandlåda som Dango kan slå på.
- **Fjärrarbetsytor** erbjuder varken den egna agenten, worktrees för trådar eller live-förhandsvisningen av statiska sidor.
- **Software Factory** kräver bubblewrap (`bwrap`) på en Linuxserver, och dess worktrees ligger i appens datamapp.
- **Verktyg för agenter** fungerar vidare medan Dango är stängt, även i fjärrarbetsytor; en fråga till dig väntar då i tråden. Bara webbläsaren, visning av filer, språkservrarna, testerna och felsökaren behöver den öppna appen. Arbetsordrar får inga verktyg.
- **iPhone-appen** finns inte i App Store än, kräver att Macen är vaken med Dango igång och har ingen widget och ingen inmatning tangent för tangent i en terminal.
- **Claudes användningssiffror och uppdelningen av kontexten** bygger på delar av protokollet som är märkta som experimentella, och göms när de saknas.
- **Att spola tillbaka konversationen** fungerar för Claude, Codex och OpenCode; för de andra agenterna spolas bara koden tillbaka.
- **Inloggning till CI via webbläsaren** är avstängd; använd `gh`, `glab`, en token eller miljön.
- **Gemini CLI erbjuds inte:** Google har slutat med inloggning med ett personligt konto och hänvisar till Antigravity. Tidigare Gemini-trådar går fortfarande att läsa.

## Bygga från källkoden

Du behöver:

- macOS 14 eller senare med Xcode Command Line Tools (`xcode-select --install`); Xcode självt behövs bara för iPhone-appen och `make icon`.
- Rust som `rust-toolchain.toml` anger. Homebrews `rust` bygger för den här Macens processor; bygget av en version för båda processorerna och iPhone-appen kräver rustup, som installerar målen som filen anger.
- Utcheckningar av [splat](https://github.com/sventmueller/splat) och [lowspeak](https://github.com/sventmueller/lowspeak) bredvid den här (`../splat`, `../lowspeak`), var och en på sin gren `main`; arbetsytan tar crates från dem via sökväg.
- En checkout av [tapa](https://github.com/sventmueller/tapa) bredvid denna (`../tapa`) behövs inte; finns den, kontrollerar `make check` också att Tapa fortfarande bygger med de crates som båda apparna delar.
- cmake, för varje bygge med diktering (`make run`, `make build`, `make release`), som bygger whisper.cpp. `make check` bygger utan.

| Kommando | Vad det gör |
|---|---|
| `make run` | bygger felsökningsappen (`target/debug/Dango Debug.app`) med iCloud i utvecklingsmiljön och öppnar den; det kräver teamets Apple Development-certifikat, så använd `cargo xtask run` för en felsökningsapp utan iCloud |
| `cargo xtask companion` | bygger iPhone-appen och startar den i iPhone-simulatorn; `--device` lägger den på din iPhone (se [Installera appen på din iPhone](#installera-appen-på-din-iphone)), `--check` kör clippy på den |
| `make build` | bygger versionsappen (`target/release/Dango.app`), signerad med ett lokalt certifikat som det första bygget skapar i inloggningsnyckelringen; lämnar versionen i `Cargo.toml` oförändrad |
| `make lint` | formatering och clippy; varningar får det att misslyckas |
| `make check` | `lint`, sedan testerna för de ändrade cratesen och för dem som är beroende av dem (`ALL=1`: alla tester); behöver ingen nyckelring, inget fönster och inget nätverk |
| `make test` | `check`, sedan självtestet `probe` och hjälpmedelsgranskningen, vänster till höger och höger till vänster, i den riktiga appen |
| `make perf` | tidsbudgetarna i ett versionsbygge; meningsfullt bara på en Mac som annars är i vila |
| `make release` | en provkörning av versionen till `target/release-dry-run/`, signerad med det lokala certifikatet; skickar ingenting någonstans |
| `make release-notarized` | `check`, sedan den aktuella versionen till `dist/`: Developer ID-signatur, notarisering, uppdateringsflödet signerat med appens egen nyckel; lämnar versionen i `Cargo.toml` oförändrad |
| `make deploy` | på en ren `main`, med eller utan CI-sigill: notariserar nästa version, committar den i `Cargo.toml` och låsfilerna, laddar upp utgivningsfilerna, pushar koden och versionstaggen, ett grönt CI-sigill med om det finns, och publicerar sedan utgåvan själv |

Felsökning och version är separata appar med egna inställningar och data. Bygge, tester, självtesterna, versionen och reglerna som koden följer beskrivs i [docs/development.md](../../../docs/development.md), besluten bakom i [docs/plan.md](../../../docs/plan.md). Versionsinformationen är [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), översatt bredvid varje README i `assets/readme/<language>/`.

## Licens

Dango är licensierat under någon av

- Apache-licensen, version 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- MIT-licensen ([LICENSE-MIT](../../../LICENSE-MIT))

enligt ditt val.

Om du inte uttryckligen anger något annat ska varje bidrag som du avsiktligt skickar in för att tas med i Dango, enligt definitionen i Apache-2.0-licensen, dubbellicensieras enligt ovan, utan ytterligare villkor.
