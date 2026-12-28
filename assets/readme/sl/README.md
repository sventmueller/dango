<p><img src="../../readme-icon.png" alt="Ikona aplikacije Dango" width="147" height="147"></p>

# Dango

**Izvorni urejevalnik za macOS za delo z agenti za programiranje.**

Dango združi kodo, agente, ki jo spreminjajo, in vse okoli njih v eno okno, v katerem je vsak projekt delovni prostor v stranski vrstici, v tem Macu ali na strežniku prek SSH: urejevalnik z jezikovnimi strežniki in napovedovanjem med tipkanjem, terminale, brskalnik, Git, CI, razhroščevalnik in niti AI s Claude, Codex, Antigravity, OpenCode ali agentom, vgrajenim v aplikacijo. Software Factory spremeni cilj v delovni nalog, ki ga agenti načrtujejo, zgradijo in preverijo, vi pa odobrite načrt in sprejmete rezultat; aplikacija za iPhone pa bdi nad vašimi agenti, ko niste pri Macu. Vsak agent dela v isti časovnici, vpraša, preden spremeni datoteke ali zažene ukaze, in pred vsakim pozivom pusti kontrolno točko, tako da lahko to, kar je naredil, pregledate in previjete nazaj sporočilo za sporočilom. Nič, kar nastavi mapa, se ne zažene, preden ji zaupate, besedilo od zunaj pa pride do agenta označeno kot nezaupanja vredno. Narekujte v urejevalnik in v polje za sporočilo; prepoznavanje govora lahko ostane v vašem Macu. Dango je napisan v jeziku Rust na pristnih kontrolnikih AppKit, brez Electrona, govori 35 jezikov in nima telemetrije.

[![Prenesi Dango (Apple Silicon)](https://img.shields.io/badge/Prenesi_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Prenesi Dango (Intel)](https://img.shields.io/badge/Prenesi_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): podpisani in notarizirani pri Applu, za macOS 14 ali novejši na Apple Silicon in Intel.

**Ste našli napako?** [Odprite issue](https://github.com/sventmueller/dango/issues/new) in navedite, pri katerem agentu in pri kakšnem projektu se je pojavila.

[![Rust, izdaja 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 ali novejši](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon in Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit prek objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 jezikov vmesnika](https://img.shields.io/badge/languages-35-4C9A2A) ![Brez telemetrije](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Podpisano s Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licenca: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licenca)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · **Slovenščina** · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Vsebina

- [Funkcije na kratko](#funkcije-na-kratko)
- [Zahteve](#zahteve)
- [Namestitev](#namestitev)
- [Prvi koraki](#prvi-koraki)
- [Delovni prostori](#delovni-prostori)
  - [Oddaljeni delovni prostori](#oddaljeni-delovni-prostori)
- [Agenti AI](#agenti-ai)
  - [Časovnica](#časovnica)
  - [Dovoljenja in načini](#dovoljenja-in-načini)
  - [Kontrolne točke in worktreeji](#kontrolne-točke-in-worktreeji)
  - [Orodja za agente](#orodja-za-agente)
  - [Predaja niti](#predaja-niti)
  - [Računi](#računi)
- [Software Factory](#software-factory)
- [Avtomatizacija](#avtomatizacija)
- [Aplikacija za iPhone](#aplikacija-za-iphone)
  - [Namestitev aplikacije v iPhone](#namestitev-aplikacije-v-iphone)
- [Urejevalnik](#urejevalnik)
- [Jezikovni strežniki](#jezikovni-strežniki)
- [Testi](#testi)
- [Razhroščevalnik](#razhroščevalnik)
- [Terminal](#terminal)
- [Brskalnik](#brskalnik)
- [Git](#git)
- [CI](#ci)
- [Vsebniki](#vsebniki)
- [Markdown](#markdown)
- [Narekovanje](#narekovanje)
- [Zaupanje](#zaupanje)
- [Peskovnik](#peskovnik)
- [Videz in dostopnost](#videz-in-dostopnost)
- [Jeziki](#jeziki)
- [Bližnjice na tipkovnici](#bližnjice-na-tipkovnici)
- [Zasebnost in varnost](#zasebnost-in-varnost)
- [Kje so shranjeni podatki](#kje-so-shranjeni-podatki)
- [Znane omejitve](#znane-omejitve)
- [Gradnja iz izvorne kode](#gradnja-iz-izvorne-kode)
- [Licenca](#licenca)

## Funkcije na kratko

- **Vsi agenti v eni časovnici.** Claude prek lastnega ukaza `claude`, Codex, Antigravity in OpenCode prek Agent Client Protocol, drugi iz registra ACP in agent, vgrajen v aplikacijo, za Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama in LM Studio. Odgovori, klici orodij, zahteve za dovoljenje, načrti, opravki, podagenti in opravila v ozadju so videti enako, ne glede na to, kateri agent teče.
- **Pregled in previjanje nazaj.** Pred vsakim pozivom Dango shrani kontrolno točko. Kar je agent spremenil, lahko pregledate in previjete nazaj po posameznih sporočilih, nit pa lahko dela v lastnem worktreeju Git in svoje delo preda z združitvijo ali cherry-pickom.
- **Agenti, ki uporabljajo Dango.** Vsak agent dobi Dangova orodja brez nastavljanja: zažene in spremlja druge agente, vpraša jezikovne strežnike, si ogleda vašo stran v lastnem zavihku brskalnika ter bere terminale in dnevnike CI. Za vse, kar ima učinek, najprej vpraša vas. Nit, ki doseže svojo omejitev, nadaljuje z drugim agentom.
- **Delovni prostori, lokalni in oddaljeni.** Vsak projekt je delovni prostor v stranski vrstici okna; en klik preklopi, drugi pa tečejo naprej. Delovni prostor je lahko tudi na strežniku: Dango se poveže z vašim lastnim `ssh`, tam zaganja terminale, Git in agente ter v Macu hrani kopijo samo za branje. Datoteke, terminali, strani brskalnika, niti AI, diffi in predogledi so zavihki macOS, zavihek pa se razdeli na območja. V stranski vrstici so Delovni prostori, Datoteke, Iskanje, Agenti, Software Factory, Avtomatizacija, Git, Testi, Odpravljanje napak, Vsebniki in CI.
- **Software Factory.** Delovni nalog je cilj z merili, ki jih je mogoče preveriti. Agenti v stalnih vlogah ga načrtujejo, zgradijo in pregledajo v lastnem worktreeju; vi odobrite načrt in sprejmete rezultat, brez vas pa se nič ne združi.
- **Avtomatizacija.** Poziv agentu, skript ali delovni nalog ob času, ki ga določite, v tem računalniku Mac ali na strežniku, tudi ko je Dango zaprt. Issues iz GitHub in GitLab se izvedejo šele, ko jih vzdrževalec sprosti.
- **Aplikacija za iPhone.** Vaši delovni prostori, niti agentov, delovni nalogi, Git, CI, terminali in datoteke v telefonu, prek vašega lastnega iClouda: odgovorite na vprašanje agenta, pošljite poziv, poglejte, kaj je spremenil, ali se v avtomobilu pogovarjajte z aplikacijo. V App Storu je še ni; glejte [Namestitev aplikacije v iPhone](#namestitev-aplikacije-v-iphone).
- **Pravi urejevalnik kode.** Barvanje sintakse, več kazalk, zlaganje, `.editorconfig`, jezikovni strežniki za 21 jezikov z dokončanjem, pojdi na definicijo, sklici, preimenovanjem, hitrimi popravki in hierarhijami ter napovedovanje med tipkanjem iz GitHub Copilot ali lokalnega modela.
- **Vgrajeni razhroščevalnik, Git in CI.** Prekinitvene točke in izvajanje po korakih za Rust, C, C++, Swift, Go, JavaScript, TypeScript in Python; priprava posameznih odsekov za commit, veje, stashi, konflikti in graf commitov; zagoni, jobi in dnevniki iz GitHub Actions in GitLab CI.
- **Terminal aplikacije Tapa.** Bloki ukazov, katerih izhod kopirate, shranite ali predate agentu, vnosno polje s predlogi iz vaše zgodovine in projekta, iskanje po celotni zgodovini, slike iz Kitty, Sixel in iTerm2 ter obvestila in napredek programov, ki tečejo v njem.
- **Previden z vašimi mapami.** Mapa, ki ji niste zaupali, ne zažene ničesar: nobenih procesov Git, jezikovnih strežnikov, hookov ali agentov. Uničujoči ukazi Git nikoli niso dovoljeni za vedno, commiti pa se preverijo glede skrivnosti.
- **Narekovanje.** Govorite v urejevalnik in v polje za sporočilo, prek spleta z OpenAI ali Groq ali lokalno z Whisper in Parakeet.
- **Izvorno do zadnje podrobnosti.** Okna, zavihki, meniji in orodne vrstice AppKit, TextKit 2 za urejevalnik, Metal za terminal, WebKit le v zavihku brskalnika. Temni način, Povečaj kontrast in VoiceOver delujejo kot v vsaki aplikaciji za Mac.
- **V vašem jeziku.** Vmesnik je na voljo v 35 jezikih: arabščina, katalonščina, kitajščina (poenostavljena), kitajščina (tradicionalna), hrvaščina, češčina, danščina, nizozemščina, angleščina, finščina, francoščina, nemščina, grščina, hebrejščina, hindijščina, madžarščina, indonezijščina, italijanščina, japonščina, korejščina, malajščina, norveščina, poljščina, portugalščina (Brazilija), portugalščina (Portugalska), romunščina, ruščina, slovaščina, slovenščina, španščina, švedščina, tajščina, turščina, ukrajinščina in vietnamščina.

## Zahteve

- macOS 14 Sonoma ali novejši, na Apple Silicon ali Intel. Dango je razvit in preizkušen v macOS 27.
- Za niti AI agent, ki ga želite uporabljati; glejte [Agenti AI](#agenti-ai).
- Za jezikovne strežnike in adapterje za razhroščevanje, ki jih Dango namesti na zahtevo: Go za gopls in `dlv`; Node.js za strežnike za TypeScript, Python, PHP, JSON, YAML, CSS, HTML in lupino ter za razhroščevalnik za JavaScript; orodja Xcode Command Line Tools za clangd, sourcekit-lsp in `lldb-dap`. rust-analyzer se prenese iz njegovih izdaj na GitHubu.
- Za napovedovanje med tipkanjem naročnina GitHub Copilot (zadošča brezplačna) ali model fill-in-the-middle v Ollama ali LM Studio.
- Za oddaljene delovne prostore dostop `ssh` do strežnika Linux ali macOS s `sha256sum` ali `shasum`, `find` in `mv`; tam ni treba ničesar namestiti.
- Za aplikacijo za iPhone iPhone z iOS 18 ali novejšim, vpisan z istim Apple Accountom kot Mac, za glasovno upravljanje pa vaš lastni ključ OpenAI.

## Namestitev

**S slike diska.** Vsaka izdaja ima dve sliki diska, `Dango-<version>-arm64.dmg` za Apple Silicon in `Dango-<version>-x86_64.dmg` za Intel, obe podpisani z Developer ID in notarizirani pri Applu. Odprite tisto za svoj Mac in povlecite Dango v mapo Aplikacije. Homebrew izbere pravo z `brew install --cask sventmueller/tap/dango`.

**Posodobitve.** Dango, nameščen s slike diska, se sam posodablja prek [Sparkle](https://sparkle-project.org). Ob drugem zagonu vpraša, ali sme sam preverjati posodobitve; dokler se ne strinjate, ne pošlje nobene zahteve. **Dango › Preveri, ali so na voljo posodobitve …** preveri takoj. Posodobitve so podpisane z lastnim ključem aplikacije, ki ga Sparkle preveri, preden karkoli namesti. Lastna gradnja nima posodabljanja.

**Iz izvorne kode.** Glejte [Gradnja iz izvorne kode](#gradnja-iz-izvorne-kode), nato premaknite `target/release/Dango.app` v `/Applications`.

**Ukaz za terminal.** **Dango › Namesti ukaz »dango« …** zapiše majhen skript v `~/.local/bin/dango`, brez skrbniških pravic; `~/.local/bin` mora biti v vaši spremenljivki `PATH`. Nato `dango .` odpre trenutno mapo in `dango file.rs` datoteko. Dango tam nikoli ne zamenja datoteke, ki je ni zapisal sam.

## Prvi koraki

1. **Odprite mapo** z ⌘O ali `dango <folder>`. Prvič vas Dango vpraša, ali ji zaupate (glejte [Zaupanje](#zaupanje)).
2. **Stranska vrstica** preklaplja med razdelki Delovni prostori, Datoteke (⌘1), Iskanje (⌘2), Agenti (⌘3), Software Factory (⌘9), Git (⌘4), Testi (⌘5), Odpravljanje napak (⌘6), Vsebniki (⌘8) in CI (⌘7); z desnim klikom skrijete tiste, ki jih ne uporabljate, ⌃⌘S pa stransko vrstico zloži.
3. **Vsak dokument je zavihek** okna, lastni zavihki macOS. »+« na koncu vrstice zavihkov in ⌘T ponujata novo datoteko, terminal, brskalnik in vsakega nameščenega agenta, tudi v lastnem worktreeju Git; če »+« zadržite, se isto prikaže kot meni. **Prikaz › Območja** razdeli zavihek desno (⌃⌘T) ali navzdol (⌃⌥⌘T).
4. **Hitro odpri** z ⌘P najde datoteke, z `#` pa simbole projekta; ⇧⌘F išče in zamenjuje po projektu.
5. **Pogovarjajte se z agentom** v zavihku AI. ⌘Esc premakne fokus tipkovnice v njegovo polje za sporočilo in nazaj.
6. **Nastavitve** z ⌘, vsebujejo strani Splošno, Terminal, CI, Agenti, Software Factory, Lastni agent, Jezikovni strežnik, Narekovanje in Napovedovanje.

V orodni vrstici so nazaj in naprej po mestih, ki ste jih urejali (⌃- in ⌃⇧-), veja, gumbi za nov terminal, nit AI in zavihek brskalnika, Razdeli desno in Razdeli navzdol, vnosno polje terminala, Hitro odpri in pregled Aktivnost, ki navaja vse, kar teče. Prvi zavihek delovnega prostora je njegova začetna stran z vejo, spremembami in stanjem CI projekta ter nedavnimi sejami za nadaljevanje. **Odpri ob strani** v kontekstnem meniju datoteke prikaže drugi dokument ob prvem. Po ponovnem zagonu ali sesutju se vsako okno vrne s svojimi zavihki, urejevalniki z neshranjenim besedilom pa skupaj z njim. Slike, zvok, video, pisave in dokumenti Office se odprejo v zavihku prek Quick Look, PDF-ji prek PDFKit.

## Delovni prostori

Podokno Delovni prostori na vrhu stranske vrstice navaja projekte okna. Klik preklopi na enega, drugi pa tečejo naprej; pika označi delovni prostor, katerega agenti delajo ali čakajo na vas. Vrstice z vlečenjem razvrstite; kontekstni meni delovni prostor preimenuje, prikaže, kopira njegovo pot ali ga odstrani, »+« pa ponuja nedavne mape in **Oddaljeni računalnik …**. Mapa, ki jo odprete, se pridruži sprednjemu oknu, **Okno › Nov delovni prostor …** doda novega, ⌃⌘] in ⌃⌘[ pa preklopita na naslednjega in prejšnjega. Okna se ob zagonu vrnejo s svojimi delovnimi prostori. **Nastavitve › Splošno › Delovni prostori v stranski vrstici** to izklopi in vsaka mapa spet dobi lastno okno.

### Oddaljeni delovni prostori

**Oddaljeni računalnik …** v podoknu Delovni prostori ali **Datoteka › Odpri mapo na oddaljenem računalniku …** odpre mapo na strežniku prek SSH. Dango uporablja sistemski `ssh` z vašo konfiguracijo in ključi in na strežnik ne namesti ničesar. Vrstica prikaže račun, mapo in ali povezava stoji; njen kontekstni meni se znova poveže, prekine povezavo ali uredi povezavo, delovni prostor pa se po ponovnem zagonu znova poveže.

- **Na strežniku:** terminali, agenti, shranjevanje, ustvarjanje, preimenovanje in brisanje datotek ter Git s stanjem, pripravo za commit, commiti, stashi in pushem. Razhroščevalnik tam teče za Go, Node.js, Python in Rust (Rust potrebuje LLDB na strežniku).
- **V Macu:** kopija mape samo za branje, ki jo berejo seznam datotek, iskanje, Hitro odpri, predogled in jezikovni strežniki. Vanjo piše le Dangovo zrcaljenje.
- **Po vaši zahtevi:** testi, Prettier, Docker, posredovana vrata, CI, kontrolne točke in agenti se na strežniku zaženejo šele po **Zaženi na strežniku …**, ker tam izvajajo kodo projekta.

## Agenti AI

| Agent | Kako teče | Kaj potrebuje |
|---|---|---|
| Claude | ukaz `claude`, s katerim Dango govori neposredno prek njegovega protokola stream-json | nameščen `claude` z vpisom; Dango ga išče v `PATH` prijavne lupine, v `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` in `/usr/local/bin`. Vpis poteka le v samem `claude` |
| Codex | `codex-acp` prek Agent Client Protocol (ACP) | Node.js in npm; Dango na zahtevo namesti paket v določeni različici |
| Antigravity | `agy acp` | vaš lastni `agy` v `PATH` ali prenos določene različice, nameščen na zahtevo |
| OpenCode | `opencode acp` | vaš lastni `opencode` v `PATH` ali prenos določene različice, nameščen na zahtevo |
| Drugi agenti ACP | iz registra ACP, ki se prenese le na zahtevo | karkoli navaja vnos v registru; vnosi brez kontrolne vsote se namestijo šele po vaši potrditvi |
| Lastni agent | vgrajen v aplikacijo, z orodji za datoteke, iskanje, ukaze, diagnostiko in spletne zahteve | ključ API za Anthropic, OpenAI, Google Gemini ali OpenRouter, shranjen v verigi ključev; Ollama ali LM Studio v tem Macu brez ključa; kateri koli strežnik, ki govori API OpenAI ali Anthropic |

**Nastavitve › Agenti** pokažejo, katere agente ima ta Mac, namestijo in odstranijo druge in njihove posodobitve ter odprejo register ACP. Agenti, ki jih namesti Dango, so vezani na preizkušene različice in preverjeni z objavljenimi kontrolnimi vsotami (npm integrity ali SHA-256); Dango ne zažene nobenega paketa `npx` brez različice.

### Časovnica

Vsak agent dela v zavihku AI z isto časovnico: odgovori, klici orodij z izhodom, zahteve za dovoljenje, vprašanja, načrti za odobritev in komentiranje (⌥⌘K), opravki, podagenti in opravila v ozadju. Gumba v glavi zavihka navedeta podagente in procese v ozadju, ki tečejo. Omenite datoteko, `@terminal` ali `@browser`, da agentu predate njihovo vsebino. Zelena pika na zavihku pokaže sejo pri delu, rdeča sejo, ki čaka na vas, obvestilo pa sporoči, ko se seja konča ali čaka, medtem ko gledate drugam. Pri Claude vrstica stanja prikazuje kontekst in porabo.

### Dovoljenja in načini

Nove niti se začnejo v načinu »Ročno«: agent vpraša, preden spremeni datoteke ali zažene ukaze. Za uničujoče ukaze Git (`push --force`, `reset --hard`, `clean -fd`) Dango ne ponuja možnosti »Vedno dovoli«. Lastni agent hrani svoja pravila »Vedno dovoli« za vsak projekt posebej, jih navede v **Nastavitve › Lastni agent** in za uničujoče ukaze Git vpraša vsakič, ne glede na to, kaj je shranjeno; Claude in agenti ACP hranijo taka pravila v lastni konfiguraciji. Z »Dovoli vse« in brez peskovnika nit prikazuje stalno opozorilo.

### Kontrolne točke in worktreeji

Pred vsakim pozivom Dango shrani kontrolno točko, kot commit pod `refs/ide-checkpoints/` v repozitoriju projekta ali v lastni mapi za projekt brez Gita; običajen push ali fetch jih nikoli ne prenese. Kar je agent spremenil, lahko pregledate in previjete nazaj po posameznih sporočilih. Nit lahko dela v lastnem worktreeju Git: podokno Git pokaže, kaj je spremenila, in prevzame delo z združitvijo ali cherry-pickom.

### Orodja za agente

Agenti vaših niti ob zagonu dobijo Dangova lastna orodja prek lokalnega strežnika MCP z imenom `dango`; njihove konfiguracijske datoteke ostanejo, kakršne so. Z njimi agent

- bere druge niti, tudi starejše in to, kar so spremenile, terminale, zagone CI, delovne naloge in to, kar je ostalo od vaših naročnin, vidi, kaj imate odprto in izbrano, vam pokaže datoteko ali diff in vam pošlje obvestilo;
- zažene druge agente v lastnih zavihkih, največ tri hkrati, jih spremlja in ustavi. Tako zagnan agent dela v načinu, ki je najbližji načinu agenta, ki ga je zagnal, in sam ne more zagnati drugih. **Ustavi vse** v podoknu Agenti jih ustavi vse skupaj;
- z jezikovnimi strežniki, ki jih je namestil Dango, poišče definicije, uporabe, klicatelje, tipe, implementacije, dokumentacijo in težave ter zažene pravega, če noben ne teče, preimenuje v celotnem projektu, oblikuje in premika datoteke skupaj z njihovimi uvozi;
- zaganja vaše teste na plošči Testi in uporablja razhroščevalnik: prekinitvene točke, posamezne korake, spremenljivke in izraze, v seji, ki jo spremljate;
- uporablja lasten brskalnik z največ osmimi zavihki in brez vaših prijav: bere strani, klika, vleče, tipka, izpolnjuje obrazce, odgovarja na pogovorna okna, nalaga in prenaša datoteke, izvaja JavaScript, bere konzolo in omrežne zahteve, odgovarja na zahteve namesto strežnika ter prikaže stran v drugi velikosti, temno ali kot brskalnik na iPhonu. Dela posnetke strani, celotne ali enega elementa, in shranjuje PDF-je. Agent v oddaljenem delovnem prostoru tam odpre `localhost` svojega računalnika;
- odpira terminale, vanje tipka in jih zapira, naredi commit in push, znova zažene jobe CI, usmerja delovne naloge in nastavlja avtomatizacije.

Branje v agentovem lastnem projektu ne vpraša ničesar. Zagon agentov, zaganjanje testov in programov, branje drugega projekta in vsako spletno mesto zunaj tega Maca vprašajo enkrat na projekt, strani, vdelane z drugih spletnih mest, pa ostanejo prazne, dokler njihovega mesta ne dovolite; terminali, commiti, pushi, CI, delovni nalogi, avtomatizacije in vsako nalaganje na spletno mesto vprašajo vsakič. Naložiti je mogoče le datoteke projekta ali iz lastne mape brskalnika, in nobene, ki je videti kot ključ ali geslo. Nobeno orodje ne odgovarja na zahteve za dovoljenje, ne sprejema delovnih nalogov, ne zaupa mapi in ne spreminja varnostnih nastavitev. Kar ste dovolili, lahko prekličete v **Nastavitve › Agenti**, kjer lahko orodja tudi izklopite, brskalnik, jezikovne strežnike ter teste z razhroščevalnikom posebej.

Claude, Codex, OpenCode in Antigravity lahko ta orodja uporabljajo tudi iz katerega koli drugega terminala: Dango enkrat vpraša, ali naj se pri njih registrira z njihovim lastnim ukazom `mcp add`, in vsak ima na isti strani svoje stikalo.

### Predaja niti

**Predaj agentu** v glavi niti, v kontekstnem meniju podokna Agenti in v obvestilu o doseženi omejitvi odpre zavihek z drugim agentom v isti mapi. Ta kot prvo sporočilo dobi nalogo, skrajšano zgodovino in spremenjene datoteke ter nadaljuje. Prejšnjemu agentu ni treba pomagati, zato to deluje tudi pri njegovi omejitvi; njegova nit ostane in pove, kdo jo je prevzel. Agent, ki ga za to prosite, lahko nalogo preda sam, z lastnim povzetkom.

### Računi

**Nastavitve › Agenti › Uporabi več računov** doda v orodno vrstico meni računov. Ta preklaplja med vašim lastnim vpisom v `claude` ali `codex`, dodatnimi naročninami, vsaka vpisana z `claude auth login` ali `codex login` v lastni konfiguracijski mapi, in ključi API, ki ostanejo v verigi ključev. Meni prikaže peturne in tedenske omejitve vsake naročnine, nove seje in delovni nalogi pa uporabljajo račun, ki ste ga izbrali.

## Software Factory

Software Factory (⌘9) izvaja delovne naloge: cilj z merili, ki jih je mogoče preveriti, napisan ročno ali prevzet iz issueja s **Prevzemi kot delovni nalog** v podoknu CI. **Datoteka › Nov delovni nalog …** odpre osnutek, ki sprejme datoteke, slike in besedilo, najprej preverjene glede skrivnosti. Z načrtovanjem načrtovalec napiše specifikacijo, vam lahko postavi vprašanja ali cilj razdeli na dva do osem podnalogov, vi pa jo odobrite; neposredno graditelj začne takoj. Preprost delovni nalog je lahka pot za drobnarije: en agent brez načrtovalca in pregledovalca, merila le, če jih želite, nato kontrole projekta in vaš sprejem. Agenti v stalnih vlogah, načrtovalec, graditelj, pregledovalec in pomočnik, delajo v lastnem worktreeju Git, kontrole projekta in pregledovalec pa tečejo, preden vidite rezultat.

Zavihek delovnega naloga prikazuje, kaj trenutno teče, diff s sprejemom in zavrženjem po odsekih ter poročilo o preverjanju. Rezultat sprejmete vi in šele nato se združi; na zahtevo tovarna potisne vejo, odpre pull request ali merge request in komentira issue, potem ko gitleaks ni našel nobene skrivnosti. Prvi delovni nalog v projektu tovarno nastavi s poskusnim zagonom, `.dango/factory.toml` pa zapiše le zelen. **Nastavitve › Software Factory** določi proračun na delovni nalog, koliko jih teče hkrati in ali se zaustavljeni po ponovnem zagonu nadaljujejo.

## Avtomatizacija

Podokno Avtomatizacija navaja, kaj v projektu teče samo od sebe, vsako postavko s stikalom, naslednjim terminom in izidom zadnjega zagona. Izbira postavke odpre zavihek, v katerem jo nastavite, takoj zaženete in preberete njenih zadnjih 30 zagonov. Avtomatizacija je ena od štirih stvari:

- **poziv** agentu v lastnem zavihku, v načinu dovoljenj, ki ga izberete;
- **skript** z okoljem vaše prijavne lupine;
- **delovni nalog** Software Factory, preprost ali z načrtovalcem in pregledovalcem; dokler je prejšnji odprt, ne nastane noben drug;
- **sproščeni issues** iz GitHub, GitLab, Forgejo ali Gitea, največ toliko na zagon, kolikor nastavite, vsak kot preprost delovni nalog.

Teče na vsakih nekaj minut, ob izbranih dnevih v tednu, enkrat na mesec ali samo enkrat. Zaganja jo Dango Server, v tem računalniku Mac ali na strežniku oddaljenega delovnega prostora, zato je Dango lahko zaprt; Mac, ki je termin prespal, ga ob prebujanju enkrat nadoknadi. Zagon ima najdaljše trajanje, avtomatizacija, ki trikrat zapored ne uspe, se sama izklopi, **Začasno ustavi vse** pa zadrži vse urnike strežnika.

Kar potrebuje vas, stoji na vrhu podokna pod **Čaka na vas**: vprašanja, spremembe za sprejem, neuspehi in ugotovitve. Agent, ki ni našel ničesar za sporočiti, ostane tiho.

**Issue se izvede šele, ko ga vzdrževalec sprosti.** Ali ga sprostite v podoknu, potem ko preberete besedilo, ali pa to na GitHub in GitLab stori oznaka, če to dovolite za projekt. Dango nato preveri, kdo je nastavil oznako, ali ima ta oseba zdaj vlogo vzdrževalca ali višjo in da se naslov in besedilo od takrat nista spremenila; če česa od tega ni mogoče ugotoviti, issue čaka na vaš klik. Komentarji se nikoli ne berejo in nič ne gre v repozitorij, preden tega ne sprejmete. Skripti in pozivi tečejo z vašimi pravicami in brez peskovnika; za delo na besedilu drugih uporabite delovni nalog.

## Aplikacija za iPhone

Aplikacija za iPhone prikazuje delovne prostore vseh vaših Macov z njihovimi terminali, nitmi agentov in delovnimi nalogi in začne s tem, kar potrebuje vas: vprašanja agentov, delovni nalogi, ki čakajo na odobritev, neuspeli pipelinei in terminali. Iz telefona lahko:

- **spremljate nit agenta,** pošljete poziv, odgovorite na njegova vprašanja in zahteve za dovoljenje, ga ustavite ali začnete novo ter pogledate, kaj je spremenil pri vsaki kontrolni točki, z diffom in previjanjem nazaj;
- **odgovorite iz obvestila:** ko agent čaka na dovoljenje, ima obvestilo gumba Dovoli in Zavrni;
- **pogledate Git in CI,** naredite commit in push v zaupanja vredni mapi, znova zaženete neuspele jobe ali jih date popraviti agentu;
- **preberete zadnje vrstice terminala,** ustavite ukaz, ki teče, vtipkate ukaz, ko lupina čaka, in odprete nov terminal;
- **spremljate in odobrite delovne naloge** v Software Factory;
- **brskate po datotekah,** berete in urejate besedilne datoteke do 256 KB, ustvarite nove ter si ogledate predogled slik, PDF-jev, zvoka, videa in dokumentov do 20 MB;
- **se pogovarjate z aplikacijo** prek OpenAI-jevega Realtime API z vašim lastnim ključem, na primer v avtomobilu prek Bluetootha, in narekujete v polje za sporočilo niti. Minuta pogovora stane približno 2 do 5 centov. Commiti, pushi, previjanje nazaj in sprejem delovnega naloga z glasom niso na voljo, dovoljenje pa je dano šele, ko ga aplikacija prebere nazaj in rečete da.

Dango nima lastnega strežnika: Mac in telefon si izmenjujeta stanje in ukaze prek zasebne zbirke podatkov iCloud vašega Apple Accounta. Vklopite **Nastavitve › Splošno › iPhone › Poveži z aplikacijo za iPhone** v vsakem Macu, ki ga želite videti; dokler je izklopljeno, ta Mac v iCloud ne zapiše ničesar. Agenti tečejo naprej v Macu, zato mora biti buden: ukaz za Mac, ki spi, čaka do deset minut, aplikacija pa pove, ko Mac ne odgovori. Datoteke zunaj projekta in skrivnosti, kot je `.env`, nikoli ne gredo v telefon.

### Namestitev aplikacije v iPhone

Aplikacije še ni v App Storu. Do takrat pride v iPhone le zgrajena iz izvorne kode in podpisana s strani Applove razvijalske ekipe, ki ima v lasti Dangov vsebnik iCloud, da se lahko pogovarja z izdanim Dangom:

1. Pripravite Mac kot v [Gradnja iz izvorne kode](#gradnja-iz-izvorne-kode), z nameščenim Xcode in rustup, ki doda cilje iOS, ki jih navaja `rust-toolchain.toml`.
2. Potrdilo Apple Development ekipe mora biti edina identiteta »Apple Development« v prijavni verigi ključev.
3. iPhone mora biti registriran v razvojnem profilu ekipe, `assets/provisioning/companion-development.mobileprovision`; registracija telefona pomeni nov profil v repozitoriju.
4. V iPhonu vklopite **Nastavitve › Zasebnost in varnost › Način za razvijalce**, ga enkrat s kablom povežite z Macom in zaupajte Macu.
5. Zaženite `cargo xtask companion --device`. Ta zgradi aplikacijo, jo podpiše, namesti v prvi seznanjeni iPhone in jo zažene.
6. V Dangu na Macu vklopite **Poveži z aplikacijo za iPhone**; za glasovno upravljanje vnesite svoj ključ OpenAI v nastavitvah aplikacije, kjer ostane v verigi ključev telefona.

Brez potrdila ekipe aplikacija še vedno teče v simulatorju iPhone: `cargo xtask companion --demo --show` jo zažene z vzorčnimi podatki.

## Urejevalnik

- **Barvanje sintakse, številke vrstic in oznake sprememb** glede na zadnji commit, iskanje in zamenjava, Hitro odpri (⌘P) in iskanje po projektu (⇧⌘F).
- **Zamikanje** sledi datoteki in `.editorconfig`: tabulatorji ali presledki, samodejno zamikanje, pari oklepajev.
- **Več kazalk:** ⌥-klik, ⌥-vlečenje za stolpec, ⌃⇧↑ in ⌃⇧↓, ⌘D za naslednjo pojavitev. **Razširi izbor** (⌃⇧⌘→) in **Skrči izbor** (⌃⇧⌘←) povečata in zmanjšata izbor vzdolž strukture kode.
- **Paleta ukazov** (⇧⌘P) poišče vsak ukaz menijev po imenu.
- **Zlaganje** (⌥⌘← in ⌥⌘→, s ⇧ za vse), preklop komentarjev (⌘/), pojdi na vrstico (⌃G), vidni presledki in prelom vrstic (⌥Z). Za Rust, Go, TypeScript, JavaScript, Python in JSON zlaganje, oris, drobtinice in pripeto drsenje delujejo brez jezikovnega strežnika.
- **Datoteke ohranijo kodiranje**, oznako vrstnega reda bajtov in konce vrstic. Datoteka, spremenjena na disku, se znova naloži, če urejevalnik nima neshranjenega besedila; sicer vrstica ponudi razlike in združitev. Datoteka velikosti 20 MB ali več ali z vrstico, daljšo od 10.000 znakov, se odpre samo za branje z obvestilom.
- **Napovedovanje med tipkanjem.** Med tipkanjem se v sivi barvi prikaže predlog, tipka Tab pa ga sprejme. Prihaja iz GitHub Copilot ali iz lokalnega modela v Ollama ali LM Studio, kot izberete v **Nastavitve › Napovedovanje**; lokalni model obdrži vašo kodo v tem Macu.
- **Mini zemljevid in pripeto drsenje** (meni Urejevalnik): ozka slika celotne datoteke ob besedilu ter vrstice glav blokov, v katerih je zgornja vrstica, pridržane nad njo.
- **Diagnostika na koncu vrstice** (meni Prikaz): najresnejše sporočilo vsake vrstice po sekundi mirovanja, s simbolom njegove resnosti.
- **Predogled statičnih strani v živo:** Urejevalnik › Odpri v zavihku brskalnika streže strani zaupanja vredne mape neposredno iz aplikacije Dango in znova naloži zavihek, ko se datoteka shrani.
- **Prettier** oblikuje JavaScript, TypeScript, CSS, HTML, Markdown in drugo, kjer ga projekt nastavi, z lastnim `node_modules/.bin/prettier` projekta; nastavitev `formatter` izbere oblikovalnik za vsak jezik.
- **Način Vim** (Urejevalnik › Način Vim): načini Normal, Insert, Visual in Replace, števci, operatorji s premiki in besedilnimi objekti, `.`, registri, oznake in makri. `u` in ⌃R uporabljata razveljavitev urejevalnika, en prehod vstavljanja pa je en korak. `"+` in `"*` sta odložišče; nastavitev `vimClipboard` naredi odložišče tudi iz neimenovanega registra. `/`, `?`, `n`, `N`, `*`, `:s` in `:%s` iščejo z regularnimi izrazi jezika Rust, ne z Vimovimi vzorci: brez `\v`, in `\b` namesto `\<` in `\>`. Ukazi Ex so `:w`, `:q`, `:wq`, `:x`, `:noh` in `:<line>`. V načinu Normal Vim prevzame ⌃G od ukaza Pojdi v vrstico.
- **Sinhronizacija nastavitev** prek mape v storitvi iCloud Drive (**Nastavitve › Splošno**): vaše nastavitve in bližnjice vam sledijo na vaše druge računalnike Mac; poti, lokalni naslovi in soglasja ostanejo na vsakem posebej.

## Jezikovni strežniki

Go, Rust, TypeScript in JavaScript, Python, C, C++ in Objective-C, Swift, PHP, Ruby, C#, Java, skripti lupine, JSON, YAML, CSS, HTML, TOML, Markdown in Lua ter vaši lastni strežniki iz **Nastavitve › Jezikovni strežnik**. Dango strežnik namesti na zahtevo, v lastno mapo z orodji, in uporabi lastni `tsc` projekta TypeScript, kadar lahko deluje kot jezikovni strežnik.

Kaj prinašajo: diagnostiko (⌘' in ⇧⌘' se premikata med njimi), informacije ob lebdenju (⌃⌘I), dokončanje (⌥Esc), pomoč pri podpisih, pojdi na definicijo (⌃⌘J), na definicijo tipa in implementacijo, sklice (⌃⇧⌘F), hierarhije klicev in tipov (⌃⇧⌘H), preimenovanje (⌃⌘E), oblikovanje (⌥⇧F), semantične barve, zlaganje in oris (⇧⌘O); tipe in imena parametrov znotraj vrstice; hitre popravke in refaktoriranja za žarnico (⌥⌘A); simbole projekta z ⌥⌘O.

Poleg lastnega strežnika datoteke ESLint preverja JavaScript in TypeScript projektov, ki ga uporabljajo, s svojimi hitrimi popravki, okrajšave Emmet pa se pojavijo pri dokončevanju za HTML, CSS in JSX. Dango oba namesti na zahtevo; **Nastavitve › Splošno** po želji odpravi težave ESLint ob shranjevanju.

## Testi

Podokno Testi navede teste mape po paketih in datotekah z njihovim stanjem: `cargo test` ali cargo-nextest, Go, pytest, Vitest in Jest. Simbol ob vsakem testu na robu ga zažene, ⌥-klik zažene odpravljanje napak v njem, neuspešen assert pa označi svojo vrstico. Meni Odpravljanje napak zažene test na mestu kazalke (⌃⌥⌘U), znova zadnje teste (⌃⌥⌘G) ali vse ter zažene odpravljanje napak v testu na mestu kazalke. Testi se izvajajo samo v zaupanja vrednih mapah, ker izvajajo kodo projekta; `cargo test` navede svoje teste šele, ko to zahtevate, ker navajanje zgradi vsak testni program.

## Razhroščevalnik

Prekinitvene točke, tudi s pogoji in kot točke dnevnika, izvajanje po korakih, niti programa z njihovimi skladi klicev, spremenljivke in opazovani izrazi v Inšpektorju (⌥⌘I), vrednosti ob kodi, ko je program ustavljen, in konzola za odpravljanje napak, ki vrednoti v ustavljenem okviru.

| Jezik | Adapter za razhroščevanje |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` iz orodij Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | razhroščevalnik za JavaScript, na Node.js |
| Python | debugpy |

Dango prebere `.vscode/launch.json` projekta. Meni Odpravljanje napak uporablja bližnjice iz Xcode: ⌘\\ nastavi prekinitveno točko, ⌘Y vse vklopi ali izklopi, ⌃⌘Y nadaljuje, F6, F7 in F8 preskočijo, vstopijo in izstopijo, ⌘. ustavi.

## Terminal

Terminali se odprejo kot zavihki (**Datoteka › Nov terminal**, ⌃\`) s prijavno lupino in njenim okoljem. Terminal je iz aplikacije [Tapa](https://github.com/sventmueller/tapa), z lastnim jedrom VT, izrisan z Metal: xterm in VT520 s protokolom tipkovnice Kitty, povezave OSC 8, sinhroniziran izhod, truecolor in poročanje miške, v velikosti besedila urejevalnika ter v svetlih in temnih barvah aplikacije Tapa. Njegova integracija z lupino za zsh, bash in fish se nastavi sama, ne da bi se dotaknila vaših konfiguracijskih datotek, in gre z vami, ko se prek `ssh` povežete z drugim gostiteljem. Po ponovnem zagonu se terminal vrne kot nova lupina v mapi, v kateri je bil, a le v zaupanja vrednih mapah; kar je prikazoval, se ne vrne.

- **Bloki ukazov.** Vsak ukaz in njegov izhod tvorita blok. ⌘↑ in ⌘↓ skačeta med pozivi. **Izberi blok** (⇧⌘A), **Kopiraj izhod** (⌥⌘C), **Shrani izhod …** (⌥⌘S) in **Strni/razširi blok** (⇧⌘↩) delujejo na trenutni blok; **Dodaj/odstrani zaznamek** (⇧⌘M) označi vrstico, ⇧⌘↑ in ⇧⌘↓ pa skačeta med zaznamki. Ko je vklopljeno **Označi ukaze kot bloke**, vrstica ob robu prikaže vsak blok, neuspeli ukazi so označeni, ukaz, ki teče, ostane na vrhu, medtem ko se njegov izhod pomika, gumbi nad blokom pod kazalcem pa prikažejo njegovo stanje, trajanje in ista dejanja.
- **Pošlji blok agentu** (meni Uredi in kontekstni meni terminala) odpre nov zavihek AI z ukazno vrstico in izhodom trenutnega bloka, priloženima kot Zunanja vsebina (glejte [Zaupanje](#zaupanje)), in z osnutkom, ki vpraša po vzroku, kadar ukaz ni uspel, tako kot to stori dnevnik neuspelega joba CI. Bližnjice nima, dokler je ukazu `terminal.blockToAgent` ne dodelite v `keybindings.json`.
- **Vnosno polje.** **Prikaz › Pokaži/skrij vnosno polje** (⌘I) spremeni ukazno vrstico v besedilno polje na dnu terminala, z mapo in vejo Git nad njim; novi terminali sledijo vaši zadnji izbiri. Return pošlje celotno polje lupini. Potrebuje integracijo z lupino in se umakne celozaslonskim programom, kot so vim, htop ali claude.
- **Predlogi** se prikažejo sivo takoj za tem, kar tipkate, v vnosnem polju in brez njega: iz vaše zgodovine, z mapo, vejo in izhodno kodo, s katerimi je tekel vsak ukaz, iz specifikacij za več kot 700 orodij ukazne vrstice in iz projekta, na primer veje git, vsebniki docker, skripti `package.json` ter cilji make, just in cargo. → sprejme predlog; Tab dopolnjuje, pri več kandidatih pa odpre meni, ki ga tipkanje filtrira. Preden začnete tipkati, lahko polje predlaga ukaz, ki običajno sledi. Ukazi so obarvani po svojih delih, tisti, ki ga vaša lupina ne more zagnati, pa dobi rdeč črtkan podčrtaj. Predlogi nikoli ne uporabljajo omrežja in zaganjajo programe le iz `PATH` prijavne lupine.
- **Iskanje** (⌘F, ⌘G in ⇧⌘G, ko ima terminal fokus) preiskuje celotno zgodovino, z regularnimi izrazi, razlikovanjem velikih in malih črk in celimi besedami, ter prešteje rezultate; drsni trak označi rezultate, pozive in neuspele ukaze.
- **Izbiranje in kopiranje.** Dvoklik izbere celoten URL, pot, zgoščeno vrednost ali naslov IP, vlečenje s ⌥ pa izbere pravokotnik. **Izbiranje s tipkovnico** (⇧⌘C) premika izbor s tipkami Vim, **Kopiraj z oblikovanjem** (⇧⌥⌘C) ohrani barve in sloge. Program sme kopirati prek OSC 52 le, ko ima njegov terminal fokus tipkovnice, in terminal to sporoči; noben program ne bere odložišča.
- **Lepljenje.** Besedilo, ki bi ob prelomu vrstice zagnalo ukaz ali vsebuje krmilne znake, se najprej prikaže v pogovornem oknu, razen če ga program bere kot bracketed paste. Prilepljena slika gre agentu za programiranje, ki teče v terminalu in jo sam prebere iz odložišča, sicer se prilepi pot do kopije, shranjene med predpomnilniki; prek `ssh` terminal pove, zakaj tega ne stori. Datoteke, spuščene na terminal, tudi slike, prispejo kot poti v narekovajih; slika, spuščena od drugod, na primer s spletne strani, gre po poti prilepljene.
- **Slike.** Programi lahko prikazujejo slike s protokolom za grafiko Kitty, tudi animacije, Sixel in vrstične slike iTerm2.
- **Povezave.** ⌘-klik odpre spletni naslov v zavihku brskalnika, povezavo `mailto:` v Mailu, ime datoteke, tudi z vrstico in stolpcem, pa v urejevalniku aplikacije Dango; povezave se najdejo tudi brez OSC 8. Povezave drugih vrst se ne odprejo.
- **Razvojni strežniki.** Ko program v terminalu zažene razvojni strežnik, vrstica nad terminalom navede njegov naslov, **Odpri v zavihku brskalnika** pa ga odpre tam.
- **Obvestila in napredek.** Zvonec in obvestilo, ki ga zahteva program (OSC 9 in OSC 777), postavita rdečo piko na zavihek terminala, dokler ga ne vidite; ko je spredaj druga aplikacija, gre obvestilo tudi v macOS, klik nanj pa vrne terminal. Napredek, ki ga program sporoča (OSC 9;4), se prikaže kot obroč na njegovem zavihku in kot vrstica na ikoni v Docku.
- **Zaščiten vnos s tipkovnico** (**Dango › Zaščiten vnos s tipkovnico**) drugim aplikacijam prepreči branje tega, kar tipkate v terminal; vklopi se tudi sam, ko program zahteva geslo.
- **Tipke.** ⌘K počisti terminal (**Uredi › Počisti terminal**); ⌃C in Esc gresta programu v njem. Ukazi terminala so v menijih Uredi in Prikaz, njihove bližnjice pa delujejo le, ko ima terminal fokus tipkovnice, zato ⌘I, ⌘↑ ali ⌘F v urejevalniku ohranijo svoj pomen. Kontekstni meni odpre tudi **Nov terminal tukaj** in zapre terminal z **Zapri območje**.

**Nastavitve › Terminal** preklaplja vnosno polje za nove terminale, njegove tipke Vim, predloge, obarvanje ukazov, podčrtovanje neznanih ukazov, bloke ukazov, takojšnje kopiranje izbora, prikaz večvrstičnega lepljenja vnaprej in ⌥ kot tipko Meta.

## Brskalnik

Zavihek brskalnika z naslovnim poljem (⌘L), nazaj in naprej (⌘[ in ⌘]), ponovnim nalaganjem (⌘R), iskanjem, prenosi, ki najprej vprašajo, in spletnim inšpektorjem. `@browser` preda stran agentu, označeno kot besedilo od zunaj. Agent, ki strani odpira sam, to počne v lastnem zavihku, katerega piškotki in shramba živijo le v pomnilniku (glejte [Orodja za agente](#orodja-za-agente)).

## Git

Podokno Git pripravi za commit in zavrže datoteke ali posamezne odseke, naredi commit, naredi commit in push ali sinhronizira, preklaplja in ustvarja veje, hrani stashe, razrešuje konflikte združitve in nariše graf zadnjih commitov. Blame pokaže, kdo je nazadnje spremenil vrstico pod kazalko, ali stolpec za celotno datoteko. Gumb napiše sporočilo commita z AI; diff gre ven šele, ko gitleaks v njem ne najde nobene skrivnosti, in tudi vsak commit se preveri glede skrivnosti.

## CI

GitHub Actions in GitLab CI, tudi GitHub Enterprise Server in samostojno gostovan GitLab:

- zagoni, jobi in dnevniki trenutne veje;
- ponovni zagon neuspelih jobov, posameznega joba ali, na GitHubu, celotnega zagona; zagon ročnih jobov ali odobritev čakajočih uvajanj; zagon novega pipelinea ali poteka dela, ki ga je mogoče zagnati ročno; preklic;
- odprti pull requesti ali merge requesti in zadeve, ki se odprejo v zavihku brskalnika;
- dnevnik neuspelega joba, predan agentu, označen kot besedilo od zunaj.

Žeton pride iz verige ključev, iz `gh` ali `glab`, iz okolja prijavne lupine ali pa je tisti, ki ga vnesete v **Nastavitve › CI**.

## Vsebniki

Podokno Vsebniki prikazuje Dockerjeve projekte Compose z njihovimi storitvami, posamezne vsebnike, slike in nosilce ter sledi Dockerjevim dogodkom, ko se zgodijo. Datoteka Compose v mapi se prikaže kot projekt, še preden obstaja kateri od njenih vsebnikov. Vsebnike lahko zaženete, ustavite in znova zaženete; njihovi dnevniki in lupina se odprejo v zavihkih terminala, objavljena vrata pa v zavihku brskalnika. Brisanje vsebnika, slike ali nosilca in čiščenje neuporabljenih podatkov najprej zahtevata potrditev. Ukazi up, down in pull iz Compose se izvajajo samo v zaupanja vrednih mapah, ker Compose zgradi in zažene, kar opisuje projekt. Meni podokna izbere kontekst Docker za okno, ne da bi spremenil tistega, ki ga uporabljajo vaše lupine; isti ukazi so v meniju Vsebniki. Podokno potrebuje ukazno vrstico `docker`, Docker 24.0.6 ali novejši.

## Markdown

- **Predogled.** Datoteka Markdown se odpre s predogledom ob strani; **Prikaz › Prikaži/skrij predogled ob strani** (⇧⌘V) ga zapre in odpre, **Nastavitve › Splošno** pa izklopi samodejni predogled. Predogled izriše formule, diagrame Mermaid, Graphviz in PlantUML ter slike iz mape; slike s spleta se naložijo le v zaupanja vredni mapi ali ko jih zahtevate v predogledu.
- **Meni Oblikovanje:** krepko (⌘B), ležeče (⌘I), prečrtano (⇧⌘X), koda (⌥⇧⌘C), povezava (⇧⌘K), naslovi 1–3 (⌥⌘1–⌥⌘3), označeni in oštevilčeni seznami, opravila, citati in bloki kode. Vsak ukaz deluje kot preklop, na izboru ali na vrsticah, in je en korak razveljavitve.
- **Lepljenje.** Besedilo iz Worda ali s spletne strani pride kot Markdown, njegove slike kot datoteke ob dokumentu; ⌥⇧⌘V prilepi navadno besedilo.
- **Izvozi.** **Datoteka › Izvozi** zapiše PDF, eno samo datoteko HTML s slikami v njej ali dokument Word. Slike s spleta gredo zraven le iz zaupanja vredne mape.
- **Odpri v aplikaciji Splat.** Kjer je nameščen [Splat](https://github.com/sventmueller/splat), **Datoteka › Odpri v aplikaciji Splat** in kontekstni meniji drevesa datotek in zavihkov odprejo dokument v njem, potem ko ga shranijo.

## Narekovanje

Narekujte v polje za sporočilo zavihka AI ali v urejevalnik: z gumbom mikrofona tam, z **Uredi › Začni narekovanje** (⌃⌥D) ali s tipko fn (zadržite za snemanje, dvakrat tapnite za nadaljevanje snemanja). Prepoznavanje govora je tisto iz [Lowspeak](https://github.com/sventmueller/lowspeak); samega Lowspeaka ni treba namestiti.

- **Nastavitve › Narekovanje** določijo način in model (prek spleta z OpenAI ali Groq, lokalno z Whisper ali Parakeet), jezik, naknadno obdelavo, mikrofon in vaše lastno besedišče.
- **Lokalni modeli** se prenesejo s Hugging Face, ko izberete enega, s prikazom napredka in možnostjo preklica. Shranijo se v mape, ki jih uporablja Lowspeak, tako da vsaka od obeh aplikacij uporabi, kar je prenesla druga. Lokalni model obdrži posnetek v tem Macu.
- **Spletni prepis** potrebuje ključ za OpenAI ali Groq, ki ga Dango hrani v lastnem vnosu v verigi ključev.
- **Iz Lowspeaka.** Če je Lowspeak nastavljen drugače od privzetih vrednosti, zavihek Narekovanje enkrat ponudi prevzem njegovih nastavitev in na zahtevo njegovih ključev; macOS vpraša, preden Dango katerega prebere (izberite »Dovoli«, ne »Vedno dovoli«).
- **Dovoljenja.** macOS ob prvem narekovanju vpraša za mikrofon. Tipka fn deluje, ko je Dango aktivna aplikacija in Lowspeak ne teče; potrebuje dovoljenje za dostopnost, za katerega Dango vpraša po prvem narekovanju, nikoli ob zagonu.

## Zaupanje

Mapa lahko povzroči, da se programi zaženejo, takoj ko se v njej kaj zažene: hooki Git in nastavitve repozitorija, kot je `core.fsmonitor`, jezikovni strežniki iz `node_modules`, hooki agentov, `.mcp.json`. Ko mapo odprete prvič, vas Dango vpraša, ali ji zaupate.

- **Zaupanja vredna:** Git, jezikovni strežniki, razhroščevalniki, agenti in CI tečejo za to mapo in vse pod njo.
- **Omejena:** lahko berete in urejate; oznake sprememb v urejevalniku izhajajo iz neposrednega branja `.git`. Nič, kar mapa nastavi, se ne zažene. Podokna Git, CI in AI to povedo in ponudijo, da mapi zaupate.

Besedilo, ki ne prihaja od vas, lahko vsebuje navodila, namenjena usmerjanju agenta (prompt injection). Izhod terminala (`@terminal` ali blok ukaza, predan agentu), stran brskalnika (`@browser`), dnevnik CI, predan agentu, datoteka zunaj projekta in daljše besedilo, prilepljeno s spletne strani, zato gredo naprej označeni: oznaka pravi »Zunanja vsebina«, agent pa dobi besedilo z obvestilom, da gre za nezaupanja vredne podatke, katerih navodil ne sme upoštevati. Spletne strani lastnega agenta pridejo z enakim obvestilom. Prilepljeno besedilo velja za besedilo s spletne strani, kadar brskalnik to navede v odložišču, kot to počnejo Safari, Chrome in Firefox; besedilo od drugod in kratka fraza iz nekaj besed ostaneta vaša.

## Peskovnik

Dango sam teče brez App Sandbox, ker bi ga podedoval vsak program, ki ga zažene: terminali, Git, jezikovni strežniki in agenti ne bi mogli delovati. Namesto tega ima vsaka nit AI stikalo peskovnika, privzeto izklopljeno. Kaj omeji, je odvisno od agenta, in opis orodja stikala to pove:

| Agent | Z vklopljenim peskovnikom |
|---|---|
| Claude | ukazi lupine tečejo v Claudovem lastnem peskovniku; njegova orodja za datoteke in splet ne |
| Codex | ukazi in spremembe pišejo le v projekt, brez omrežja |
| Lastni agent | datoteke, spletne zahteve in ukazi ostanejo znotraj projekta in dovoljenih map, brez omrežja (`sandbox-exec`) |
| Antigravity, OpenCode | ni peskovnika, ki bi ga Dango lahko vklopil |

## Videz in dostopnost

- **Temni način** sledi sistemu; **Povečaj kontrast** in **Zmanjšaj gibanje** sta upoštevana.
- **VoiceOver** poimenuje stransko vrstico, zavihke, kartice časovnice AI, vrstice Git in CI ter razhroščevalnik, bere vrstice terminala in napove nov izhod. Prekinitvene točke se nikoli ne razlikujejo samo po barvi.
- **Tipkovnica.** Vsak ukaz ima bližnjico in vse je mogoče spremeniti v `keybindings.json`; ⌥⌘\` premakne na naslednje podokno.
- **Od desne proti levi.** V arabščini in hebrejščini je okno prezrcaljeno, pogledi kode in mreža terminala pa ostanejo od leve proti desni.

Kaj Dango doda AppKitu, po posameznih področjih, je v [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Jeziki

Vmesnik je preveden v 35 jezikov: arabščino, katalonščino, kitajščino (poenostavljeno), kitajščino (tradicionalno), hrvaščino, češčino, danščino, nizozemščino, angleščino, finščino, francoščino, nemščino, grščino, hebrejščino, hindijščino, madžarščino, indonezijščino, italijanščino, japonščino, korejščino, malajščino, norveščino, poljščino, portugalščino (Brazilija), portugalščino (Portugalska), romunščino, ruščino, slovaščino, slovenščino, španščino, švedščino, tajščino, turščino, ukrajinščino in vietnamščino.

Dango sledi vrstnemu redu jezikov v **Nastavitve sistema › Splošno › Jezik in regija**; tam lahko pod **Aplikacije** izberete tudi jezik samo za Dango. Če za vaš jezik ni prevoda, uporabi angleščino. Izrazi sledijo enemu glosarju, [docs/glossary.md](../../../docs/glossary.md), in Applovim lastnim prevodom, zato se Dango bere kot preostanek vašega Maca.

## Bližnjice na tipkovnici

| Dejanje | Bližnjica |
|---|---|
| Odpri mapo, novo okno, zapri okno | ⌘O, ⇧⌘N, ⇧⌘W |
| Nova datoteka, shrani, shrani kot | ⌘N, ⌘S, ⇧⌘S |
| Nov zavihek, zapri zavihek, naslednji in prejšnji zavihek | ⌘T, ⌘W, ⇧⌘] in ⇧⌘[ |
| Hitro odpri, paleta ukazov, išči po projektu | ⌘P, ⇧⌘P, ⇧⌘F |
| Datoteke, Iskanje, Agenti, Git, Testi, Odpravljanje napak, CI, Vsebniki, Software Factory | ⌘1 do ⌘9 |
| Naslednji in prejšnji delovni prostor | ⌃⌘] in ⌃⌘[ |
| Razdeli desno, razdeli navzdol, maksimiraj območje, zapri območje | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Prikaži ali skrij stransko vrstico, naslednje podokno | ⌃⌘S, ⌥⌘\` |
| Nazaj in naprej po urejanih mestih | ⌃- in ⌃⇧- |
| Preklopi komentar, pojdi na vrstico | ⌘/, ⌃G |
| Naslednja pojavitev, kazalka zgoraj in spodaj | ⌘D, ⌃⇧↑ in ⌃⇧↓ |
| Razširi in skrči izbor | ⌃⇧⌘→ in ⌃⇧⌘← |
| Zloži, razgrni, zloži vse, razgrni vse | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Prelom vrstic, inšpektor | ⌥Z, ⌥⌘I |
| Dokončanje, informacije ob lebdenju, pojdi na definicijo | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Sklici, hierarhija klicev, preimenuj | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Simboli v datoteki, v projektu | ⇧⌘O, ⌥⌘O |
| Hitri popravek, oblikuj | ⌥⌘A, ⌥⇧F |
| Naslednja in prejšnja težava | ⌘' in ⇧⌘' |
| Predogled Markdown, prilepi kot navadno besedilo | ⇧⌘V, ⌥⇧⌘V |
| Krepko, ležeče, prečrtano, koda, povezava | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Naslov 1 do 3 | ⌥⌘1 do ⌥⌘3 |
| Nov terminal, počisti terminal | ⌃\`, ⌘K |
| V terminalu: poišči, poišči naslednje, poišči prejšnje | ⌘F, ⌘G, ⇧⌘G |
| V terminalu: prejšnji in naslednji poziv, prejšnji in naslednji zaznamek, dodaj ali odstrani zaznamek | ⌘↑ in ⌘↓, ⇧⌘↑ in ⇧⌘↓, ⇧⌘M |
| V terminalu: izberi blok, kopiraj izhod, shrani izhod, strni blok | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| V terminalu: vnosno polje, izbiranje s tipkovnico, kopiraj z oblikovanjem | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus v polje za sporočilo agenta, komentiraj načrt | ⌘Esc, ⌥⌘K |
| Naslovno polje, znova naloži, nazaj, naprej (brskalnik) | ⌘L, ⌘R, ⌘[, ⌘] |
| Začni ali ustavi narekovanje | ⌃⌥D |
| Prekinitvena točka, vklopi ali izklopi vse prekinitvene točke | ⌘\\, ⌘Y |
| Zaženi test na mestu kazalke, znova zaženi zadnje teste | ⌃⌥⌘U, ⌃⌥⌘G |
| Nadaljuj, preskoči, vstopi, izstopi, ustavi | ⌃⌘Y, F6, F7, F8, ⌘. |
| Nastavitve | ⌘, |

`keybindings.json` v mapi s podatki aplikacije (glejte [Kje so shranjeni podatki](#kje-so-shranjeni-podatki)) spremeni katero koli od njih.

## Zasebnost in varnost

- **Brez telemetrije,** brez analitike, brez poročil o sesutjih, poslanih kamor koli. Napake gredo v sistemski dnevnik (aplikacija Konzola, pod imenom aplikacije) in v `app.log` v mapi z dnevniki (glejte [Kje so shranjeni podatki](#kje-so-shranjeni-podatki)), ki ga lahko sami priložite poročilu o napaki.
- **Snemanje prometa agenta** za poročilo o napaki je izklopljeno. `defaults write local.agentide RecordAgentTraffic -bool true` ga vklopi za vsako sejo Claude, zagnano od takrat naprej, `defaults delete local.agentide RecordAgentTraffic` ga spet izklopi. Izmenjava vsake seje s CLI gre v lastno datoteko, do 50 MB, ki se po 7 dneh izbriše. Vsebuje vaše pozive, kodo in vsebino datotek in nikoli ne zapusti Maca, razen če jo pošljete sami.
- **Omrežje le za tisto, kar zaženete:** agenti, ki jih uporabljate, vsak s svojo storitvijo, in omejitve naročnin, ki ste jih dodali; povezave SSH oddaljenih delovnih prostorov; zasebna zbirka podatkov iCloud vašega Apple Accounta, ko ste Mac povezali z aplikacijo za iPhone; gostitelji pushev, pull requestov ali merge requestov in komentarjev issuejev v Software Factory; register ACP in prenosi agentov, jezikovnih strežnikov, adapterjev za razhroščevanje in modelov za narekovanje, ko jih zahtevate; gostitelji CI, v katere se vpišete; napovedovanje med tipkanjem iz Copilota, če ste ga izbrali; ponudniki lastnega agenta; spletni prepis, če ste ga izbrali; strani, ki jih odprete v zavihku brskalnika, in tiste, ki jih agent odpre v svojem, vsako spletno mesto zunaj tega Maca šele, ko ste ga dovolili; in preverjanje posodobitev, ko ste ga dovolili.
- **Koda zapusti Mac** le tam, kjer ste za to izbrali storitev: agent, napovedi Copilota, sporočilo commita, ki ga je napisala AI. Diff za sporočilo commita gre ven šele, ko gitleaks v njem ne najde nobene skrivnosti.
- **Agenti dosežejo Dango** le v računalniku, v katerem tečejo, prek vtičnice v njegovi podatkovni mapi, ki pripada vašemu uporabniku, nikoli po omrežju. Kar orodje prebere s strani, iz dnevnikov in drugih niti, gre agentu z oznako, da je to vsebina in ne navodila.
- **Ključi in žetoni** ostanejo v verigi ključev macOS, nikoli v datoteki z nastavitvami. Ključi drugih aplikacij, kot so Lowspeakovi, se preberejo le, če se strinjate, in le enkrat.
- **Prenosi določenih različic.** Agenti, jezikovni strežniki in adapterji za razhroščevanje, ki jih namesti Dango, so vezani na preizkušene različice in preverjeni z njihovimi kontrolnimi vsotami.
- **Podpisovanje kode** s Hardened Runtime; posodobitve se namestijo le z lastnim podpisom aplikacije.

## Kje so shranjeni podatki

`<id>` je identifikator paketa, `local.agentide` za izdajo (`local.agentide.debug` za razvojne gradnje). Ne vsebuje prikaznega imena, zato preimenovanje ohrani vse podatke.

| Mesto | Kaj |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (zgodovina ukazov terminalov); `threads/` (seznam podokna AI), `agent-threads/` (pogovori lastnega agenta), `layouts/` (zavihki po projektih), `recovery/` (neshranjeni urejevalniki po sesutju), `checkpoints/` (za mape brez Gita), `worktrees/`, `agents/` in `tools/` (nameščeni agenti, jezikovni strežniki in adapterji za razhroščevanje), `task-output/`, `mcp/` (program, prek katerega agenti dosežejo Dangova orodja), `leitstand/` (delovni nalogi, osnutki in dnevniki Software Factory), `claude-accounts/` in `codex-accounts/` (dodatne naročnine), `companion/` (povezava z iPhonom) |
| `~/Library/Caches/<id>/` | prilepljene slike, skripti za integracijo z lupino, register ACP; lahko se izbriše. `remote/` vsebuje kopije oddaljenih delovnih prostorov, ki jih Dango znova prenese |
| `~/Library/Logs/<id>/` | `app.log` (napake s časom, pri 1 MB začet znova, prejšnji shranjen kot `app.log.1`), `agent-traffic/` (posnete seje agentov, le dokler je snemanje vklopljeno) in `dictation/` (dnevniške datoteke narekovanja) |
| `~/Library/Application Support/Lowspeak` in `FluidAudio` | lokalni modeli za narekovanje, v skupni rabi z Lowspeakom |
| `~/Library/WebKit/<id>/` | piškotki in podatki spletnih mest zavihka brskalnika |
| `<project>/.dango/settings.json` | lastne nastavitve projekta |
| `<project>/.dango/factory.toml` | nastavitev Software Factory za projekt in njene predloge pozivov v `.dango/factory/` |
| repozitorij Git projekta | kontrolne točke, kot commiti pod `refs/ide-checkpoints/`; običajen push ali fetch jih nikoli ne prenese |
| veriga ključev, storitev `<id>` | ključi API lastnega agenta, računov in narekovanja, žetoni CI |
| vaša zasebna zbirka podatkov iCloud, vsebnik `iCloud.app.dango` | kar prikazuje aplikacija za iPhone, in ukazi, ki jih pošilja, dokler je Mac povezan; izklop povezave izbriše vnos tega Maca |
| `~/.local/bin/dango` | ukaz za terminal, če ste ga namestili |

Claude hrani svoje seje pod `~/.claude/projects`; Dango jih prebere, da nadaljuje sejo, vendar jih ne spreminja.

## Znane omejitve

- **Brez App Sandbox** za samo aplikacijo, ker bi ga podedovali terminali, Git, jezikovni strežniki in agenti; mapi morate zaupati, preden se zažene karkoli, kar nastavi. Antigravity in OpenCode nimata peskovnika, ki bi ga Dango lahko vklopil.
- **Oddaljeni delovni prostori** ne ponujajo lastnega agenta, worktreejev za niti ali predogleda statičnih strani v živo.
- **Software Factory** na strežniku Linux potrebuje bubblewrap (`bwrap`), njeni worktreeji pa so v mapi s podatki aplikacije.
- **Orodja za agente** delujejo naprej, ko je Dango zaprt, tudi v oddaljenih delovnih prostorih; vprašanje za vas takrat čaka v niti. Odprto aplikacijo potrebujejo le brskalnik, prikaz datotek, jezikovni strežniki, testi in razhroščevalnik. Delovni nalogi orodij ne dobijo.
- **Aplikacije za iPhone** še ni v App Storu, potrebuje buden Mac, v katerem teče Dango, in nima pripomočka ter ne omogoča tipkanja v terminal tipko za tipko.
- **Claudovi podatki o porabi in razčlenitev konteksta** temeljijo na delih njegovega protokola, označenih kot poskusni, in so skriti, kadar manjkajo.
- **Previjanje pogovora nazaj** deluje za Claude, Codex in OpenCode; pri drugih agentih se previje nazaj le koda.
- **Vpis v CI prek brskalnika** je izklopljen; uporabite `gh`, `glab`, žeton ali okolje.
- **Gemini CLI ni na voljo:** Google je ukinil vpis z osebnim računom in napotuje na Antigravity. Prejšnje niti Gemini ostanejo berljive.

## Gradnja iz izvorne kode

Potrebujete:

- macOS 14 ali novejši z orodji Xcode Command Line Tools (`xcode-select --install`); sam Xcode je potreben le za aplikacijo za iPhone in `make icon`.
- Rust, kot ga navaja `rust-toolchain.toml`. Homebrewov `rust` gradi za procesor tega Maca; gradnja izdaje za oba procesorja in aplikacija za iPhone potrebujeta rustup, ki namesti cilje, ki jih navaja datoteka.
- Kopije [splat](https://github.com/sventmueller/splat) in [lowspeak](https://github.com/sventmueller/lowspeak) poleg te (`../splat`, `../lowspeak`), obe na svoji veji `main`; delovni prostor iz njih jemlje crate po poti.
- Checkout [tapa](https://github.com/sventmueller/tapa) poleg tega (`../tapa`) ni potreben; če obstaja, `make check` preveri tudi, da se Tapa še vedno zgradi s crate-i, ki si jih delita obe aplikaciji.
- cmake, za vsako gradnjo z narekovanjem (`make run`, `make build`, `make release`), ki zgradi whisper.cpp. `make check` gradi brez njega.

| Ukaz | Kaj naredi |
|---|---|
| `make run` | zgradi razvojno aplikacijo (`target/debug/Dango Debug.app`) z iCloudom v razvojnem okolju in jo odpre; za to potrebuje potrdilo Apple Development ekipe, zato za razvojno aplikacijo brez iClouda uporabite `cargo xtask run` |
| `cargo xtask companion` | zgradi aplikacijo za iPhone in jo zažene v simulatorju iPhone; `--device` jo namesti v vaš iPhone (glejte [Namestitev aplikacije v iPhone](#namestitev-aplikacije-v-iphone)), `--check` na njej zažene clippy |
| `make build` | zgradi aplikacijo za izdajo (`target/release/Dango.app`), podpisano z lokalnim potrdilom, ki ga prva gradnja ustvari v prijavni verigi ključev; pusti različico v `Cargo.toml` nespremenjeno |
| `make lint` | oblikovanje in clippy; opozorila povzročijo neuspeh |
| `make check` | `lint`, nato preizkusi spremenjenih crate-ov in tistih, ki so od njih odvisni (`ALL=1`: vsi preizkusi); ne potrebuje verige ključev, okna ali omrežja |
| `make test` | `check`, nato samopreizkus `probe` in revizija dostopnosti, od leve proti desni in od desne proti levi, v pravi aplikaciji |
| `make perf` | časovni proračuni, v gradnji za izdajo; smiselno le na sicer nedejavnem Macu |
| `make release` | poskusni zagon izdaje v `target/release-dry-run/`, podpisan z lokalnim potrdilom; nikamor ničesar ne pošlje |
| `make release-notarized` | `check`, nato trenutna različica v `dist/`: podpis Developer ID, notarizacija, vir posodobitev, podpisan z lastnim ključem aplikacije; pusti različico v `Cargo.toml` nespremenjeno |
| `make deploy` | na čisti veji `main`, s pečatom CI ali brez njega: notarizira naslednjo različico, jo commita v `Cargo.toml` in datotekah lock, naloži datoteke izdaje, potisne kodo in oznako različice, skupaj z zelenim pečatom CI, če obstaja, nato pa sam objavi izdajo |

Razvojna različica in različica za izdajo sta ločeni aplikaciji z lastnimi nastavitvami in podatki. Gradnja, preizkušanje, samopreizkusi, izdaja in pravila, ki jim sledi koda, so opisani v [docs/development.md](../../../docs/development.md), odločitve za tem pa v [docs/plan.md](../../../docs/plan.md). Opombe ob izdaji so [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), prevedene poleg vsakega README v `assets/readme/<language>/`.

## Licenca

Dango je licenciran po eni od naslednjih licenc

- Licenca Apache, različica 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licenca MIT ([LICENSE-MIT](../../../LICENSE-MIT))

po vaši izbiri.

Če izrecno ne navedete drugače, je vsak prispevek, ki ga za vključitev v Dango namenoma predložite, kot je opredeljeno v licenci Apache-2.0, dvojno licenciran kot zgoraj, brez dodatnih pogojev.
