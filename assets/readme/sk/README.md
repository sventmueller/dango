<p><img src="../../readme-icon.png" alt="Ikona aplikácie Dango" width="147" height="147"></p>

# Dango

**Natívny editor pre macOS na prácu s kódovacími agentmi.**

Dango spája kód, agentov, ktorí ho menia, a všetko okolo nich do jedného okna, v ktorom je každý projekt pracovným priestorom v postrannom paneli, na tomto Macu alebo na serveri cez SSH: editor s jazykovými servermi a predpoveďami pri písaní, terminály, prehliadač, Git, CI, ladiaci nástroj a AI vlákna s Claude, Codex, Antigravity, OpenCode alebo s agentom zabudovaným v aplikácii. Software Factory premení cieľ na zákazku, ktorú agenti naplánujú, zostavia a skontrolujú, kým vy schvaľujete plán a prijímate výsledok, a aplikácia pre iPhone dohliada na vašich agentov, keď nie ste pri Macu. Každý agent pracuje v tej istej časovej osi, pýta sa, skôr než zmení súbory alebo spustí príkazy, a pred každým promptom zanechá kontrolný bod, takže to, čo urobil, môžete skontrolovať a pretočiť späť správu po správe. Nič, čo priečinok konfiguruje, sa nespustí, kým mu nedôverujete, a text zvonku sa k agentovi dostane označený ako nedôveryhodný. Diktujte do editora a do poľa správy; rozpoznávanie reči môže zostať na vašom Macu. Dango je napísané v Ruste na skutočných ovládacích prvkoch AppKitu, bez Electronu, hovorí 35 jazykmi a nemá žiadnu telemetriu.

[![Stiahnuť Dango (Apple Silicon)](https://img.shields.io/badge/Stiahnu%C5%A5_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Stiahnuť Dango (Intel)](https://img.shields.io/badge/Stiahnu%C5%A5_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): podpísané a notarizované spoločnosťou Apple, pre macOS 14 alebo novší na Apple Silicon a Intel.

**Našli ste chybu?** [Otvorte issue](https://github.com/sventmueller/dango/issues/new) a uveďte, s ktorým agentom a pri akom type projektu sa vyskytla.

[![Rust, edícia 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 alebo novší](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon a Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit cez objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminál: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 jazykov rozhrania](https://img.shields.io/badge/languages-35-4C9A2A) ![Bez telemetrie](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Podpísané s Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licencia: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licencia)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · **Slovenčina** · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Obsah

- [Funkcie v skratke](#funkcie-v-skratke)
- [Požiadavky](#požiadavky)
- [Inštalácia](#inštalácia)
- [Začíname](#začíname)
- [Pracovné priestory](#pracovné-priestory)
  - [Vzdialené pracovné priestory](#vzdialené-pracovné-priestory)
- [AI agenti](#ai-agenti)
  - [Časová os](#časová-os)
  - [Povolenia a režimy](#povolenia-a-režimy)
  - [Kontrolné body a worktree](#kontrolné-body-a-worktree)
  - [Nástroje pre agentov](#nástroje-pre-agentov)
  - [Odovzdanie vlákna](#odovzdanie-vlákna)
  - [Účty](#účty)
- [Software Factory](#software-factory)
- [Automatizácia](#automatizácia)
- [Aplikácia pre iPhone](#aplikácia-pre-iphone)
  - [Ako dostať aplikáciu do iPhonu](#ako-dostať-aplikáciu-do-iphonu)
- [Editor](#editor)
- [Jazykové servery](#jazykové-servery)
- [Testy](#testy)
- [Ladiaci nástroj](#ladiaci-nástroj)
- [Terminál](#terminál)
- [Prehliadač](#prehliadač)
- [Git](#git)
- [CI](#ci)
- [Kontajnery](#kontajnery)
- [Markdown](#markdown)
- [Diktovanie](#diktovanie)
- [Dôvera](#dôvera)
- [Sandbox](#sandbox)
- [Vzhľad a prístupnosť](#vzhľad-a-prístupnosť)
- [Jazyky](#jazyky)
- [Klávesové skratky](#klávesové-skratky)
- [Súkromie a bezpečnosť](#súkromie-a-bezpečnosť)
- [Kde sú uložené údaje](#kde-sú-uložené-údaje)
- [Známe obmedzenia](#známe-obmedzenia)
- [Zostavenie zo zdrojového kódu](#zostavenie-zo-zdrojového-kódu)
- [Licencia](#licencia)

## Funkcie v skratke

- **Všetci agenti v jednej časovej osi.** Claude cez vlastný príkaz `claude`, Codex, Antigravity a OpenCode cez Agent Client Protocol, ďalší z registra ACP a agent zabudovaný v aplikácii pre Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama a LM Studio. Odpovede, volania nástrojov, žiadosti o povolenie, plány, zoznamy úloh, subagenti a úlohy na pozadí vyzerajú rovnako, nech beží ktorýkoľvek agent.
- **Kontrola a pretočenie späť.** Pred každým promptom si Dango uloží kontrolný bod. To, čo agent zmenil, možno skontrolovať a pretočiť späť po jednotlivých správach, a vlákno môže pracovať vo vlastnom git worktree a odovzdať svoju prácu zlúčením alebo cherry-pickom.
- **Agenti, ktorí používajú Dango.** Každý agent dostane nástroje Danga bez nastavovania: spúšťa a sleduje ďalších agentov, pýta sa jazykových serverov, pozerá sa na vašu stránku vo vlastnom tabe prehliadača a číta terminály a logy CI. Na všetko, čo má nejaký účinok, sa vás najprv opýta. Vlákno, ktoré narazí na svoj limit, pokračuje s iným agentom.
- **Pracovné priestory, lokálne aj vzdialené.** Každý projekt je pracovným priestorom v postrannom paneli okna; prepnete jedným kliknutím a ostatné bežia ďalej. Pracovný priestor môže byť aj na serveri: Dango sa pripojí vaším vlastným `ssh`, spúšťa tam terminály, git a agentov a na Macu uchováva kópiu iba na čítanie. Súbory, terminály, stránky prehliadača, AI vlákna, diffy a náhľady sú taby macOS a tab sa dá rozdeliť na oblasti. Postranný panel obsahuje Pracovné priestory, Súbory, Vyhľadávanie, Agenti, Software Factory, Automatizácia, Git, Testy, Ladenie, Kontajnery a CI.
- **Software Factory.** Zákazka je cieľ s kritériami, ktoré sa dajú overiť. Agenti v pevne určených rolách ju naplánujú, zostavia a skontrolujú vo vlastnom worktree; vy schvaľujete plán a prijímate výsledok a nič sa nezlúči bez vás.
- **Automatizácia.** Prompt pre agenta, skript alebo zákazka v časoch, ktoré určíte, na tomto Macu alebo na serveri, aj keď je Dango zatvorené. Issues z GitHubu a GitLabu sa realizujú až po tom, čo ich maintainer uvoľní.
- **Aplikácia pre iPhone.** Vaše pracovné priestory, vlákna agentov, zákazky, git, CI, terminály a súbory v telefóne, cez váš vlastný iCloud: odpovedzte na otázku agenta, pošlite prompt, pozrite sa, čo zmenil, alebo sa s aplikáciou rozprávajte v aute. Zatiaľ nie je v App Store; pozrite [Ako dostať aplikáciu do iPhonu](#ako-dostať-aplikáciu-do-iphonu).
- **Skutočný editor kódu.** Zvýrazňovanie syntaxe, viac kurzorov, zbaľovanie, `.editorconfig`, jazykové servery pre 21 jazykov s dopĺňaním, prechodom na definíciu, referenciami, premenovaním, rýchlymi opravami a hierarchiami a predpovede pri písaní z GitHub Copilot alebo z lokálneho modelu.
- **Ladiaci nástroj, Git a CI priamo v aplikácii.** Body prerušenia a krokovanie pre Rust, C, C++, Swift, Go, JavaScript, TypeScript a Python; príprava jednotlivých úsekov na commit, vetvy, stashe, konflikty a graf commitov; spustenia, joby a logy z GitHub Actions a GitLab CI.
- **Terminál aplikácie Tapa.** Bloky príkazov, ktorých výstup skopírujete, uložíte alebo odovzdáte agentovi, vstupné pole s návrhmi z vašej histórie a z projektu, hľadanie v celej histórii, obrázky z Kitty, Sixel a iTerm2 a hlásenia a priebeh od programov, ktoré v ňom bežia.
- **Opatrné s vašimi priečinkami.** Priečinok, ktorému ste nedôverovali, nespustí nič: žiadne procesy gitu, jazykové servery, hooky ani agentov. Deštruktívne príkazy gitu sa nikdy nepovolia natrvalo a commity sa kontrolujú na tajné údaje.
- **Diktovanie.** Hovorte do editora a do poľa správy, online cez OpenAI alebo Groq, alebo lokálne s Whisper a Parakeet.
- **Natívne do poslednej kosti.** Okná, taby, ponuky a panely s nástrojmi z AppKitu, TextKit 2 pre editor, Metal pre terminál, WebKit iba v tabe prehliadača. Tmavý režim, Zvýšiť kontrast a VoiceOver fungujú ako v každej aplikácii pre Mac.
- **Vo vašom jazyku.** Rozhranie je k dispozícii v 35 jazykoch: arabčina, katalánčina, čínština (zjednodušená), čínština (tradičná), chorvátčina, čeština, dánčina, holandčina, angličtina, fínčina, francúzština, nemčina, gréčtina, hebrejčina, hindčina, maďarčina, indonézština, taliančina, japončina, kórejčina, malajčina, nórčina, poľština, portugalčina (Brazília), portugalčina (Portugalsko), rumunčina, ruština, slovenčina, slovinčina, španielčina, švédčina, thajčina, turečtina, ukrajinčina a vietnamčina.

## Požiadavky

- macOS 14 Sonoma alebo novší, na Apple Silicon alebo Intel. Dango sa vyvíja a testuje na macOS 27.
- Pre AI vlákna agent, ktorého chcete používať; pozrite [AI agenti](#ai-agenti).
- Pre jazykové servery a ladiace adaptéry, ktoré Dango nainštaluje na požiadanie: Go pre gopls a `dlv`; Node.js pre servery pre TypeScript, Python, PHP, JSON, YAML, CSS, HTML a shell a pre JavaScriptový debugger; Xcode Command Line Tools pre clangd, sourcekit-lsp a `lldb-dap`. rust-analyzer sa sťahuje z jeho vydaní na GitHube.
- Pre predpovede pri písaní predplatné GitHub Copilot (stačí bezplatné) alebo model typu fill-in-the-middle v Ollama alebo LM Studio.
- Pre vzdialené pracovné priestory prístup cez `ssh` k serveru s Linuxom alebo macOS so `sha256sum` alebo `shasum`, `find` a `mv`; nič sa tam nemusí inštalovať.
- Pre aplikáciu pre iPhone iPhone so systémom iOS 18 alebo novším, prihlásený do toho istého účtu Apple ako Mac, a pre hlasové ovládanie váš vlastný kľúč OpenAI.

## Inštalácia

**Z obrazu disku.** Každé vydanie má dva obrazy disku, `Dango-<version>-arm64.dmg` pre Apple Silicon a `Dango-<version>-x86_64.dmg` pre Intel, oba podpísané identifikátorom Developer ID a notarizované spoločnosťou Apple. Otvorte ten pre svoj Mac a pretiahnite Dango do priečinka Aplikácie. Homebrew vyberie ten správny príkazom `brew install --cask sventmueller/tap/dango`.

**Aktualizácie.** Dango z obrazu disku sa samo udržiava aktuálne cez [Sparkle](https://sparkle-project.org). Pri druhom spustení sa spýta, či môže samo vyhľadávať aktualizácie; kým nesúhlasíte, neodošle žiadnu požiadavku. **Dango › Vyhľadať aktualizácie…** ich vyhľadá hneď. Aktualizácie sú podpísané vlastným kľúčom aplikácie, ktorý Sparkle overí skôr, než čokoľvek nainštaluje. Vlastné zostavenie nemá aktualizátor.

**Zo zdrojového kódu.** Pozrite [Zostavenie zo zdrojového kódu](#zostavenie-zo-zdrojového-kódu) a potom presuňte `target/release/Dango.app` do `/Applications`.

**Príkaz pre terminál.** **Dango › Inštalovať príkaz „dango“…** zapíše malý skript do `~/.local/bin/dango`, bez práv administrátora; `~/.local/bin` musí byť vo vašej premennej `PATH`. Potom `dango .` otvorí aktuálny priečinok a `dango file.rs` súbor. Dango tam nikdy nenahradí súbor, ktorý nezapísalo samo.

## Začíname

1. **Otvorte priečinok** cez ⌘O alebo `dango <folder>`. Pri prvom otvorení sa Dango spýta, či mu dôverujete (pozrite [Dôvera](#dôvera)).
2. **Postranný panel** prepína medzi časťami Pracovné priestory, Súbory (⌘1), Vyhľadávanie (⌘2), Agenti (⌘3), Software Factory (⌘9), Git (⌘4), Testy (⌘5), Ladenie (⌘6), Kontajnery (⌘8) a CI (⌘7); kliknutím pravým tlačidlom skryjete tie, ktoré nepoužívate, a ⌃⌘S postranný panel zbalí.
3. **Každý dokument je tab** okna, vlastné taby macOS. „+“ na konci lišty tabov a ⌘T ponúkajú nový súbor, terminál, prehliadač a každého nainštalovaného agenta, aj vo vlastnom git worktree; podržanie „+“ zobrazí to isté ako ponuku. **Zobraziť › Oblasti** rozdelí tab doprava (⌃⌘T) alebo nadol (⌃⌥⌘T).
4. **Rýchlo otvoriť** cez ⌘P nájde súbory a s `#` symboly projektu; ⇧⌘F vyhľadáva a nahrádza v projekte.
5. **Hovorte s agentom** v AI tabe. ⌘Esc presunie fokus klávesnice do jeho poľa správy a späť.
6. **Nastavenia** cez ⌘, obsahujú stránky Všeobecné, Terminál, CI, Agenti, Software Factory, Vlastný agent, Jazykový server, Diktovanie a Predpoveď.

Na paneli s nástrojmi je späť a dopredu cez miesta, ktoré ste upravovali (⌃- a ⌃⇧-), vetva, tlačidlá pre nový terminál, AI vlákno a tab prehliadača, Rozdeliť doprava a Rozdeliť nadol, vstupné pole terminálu, Rýchlo otvoriť a prehľad Aktivita, ktorý zobrazuje všetko, čo beží. Prvý tab pracovného priestoru je jeho úvodná stránka s vetvou projektu, zmenami a stavom CI a s nedávnymi reláciami, v ktorých môžete pokračovať. **Otvoriť vedľa** v kontextovej ponuke súboru zobrazí druhý dokument vedľa prvého. Po reštarte alebo páde sa každé okno vráti so svojimi tabmi a editory s neuloženým textom sa vrátia aj s ním. Obrázky, zvuk, video, písma a dokumenty Office sa otvárajú v tabe cez Quick Look, PDF cez PDFKit.

## Pracovné priestory

Panel Pracovné priestory v hornej časti postranného panela zobrazuje projekty okna. Kliknutím prepnete na jeden z nich, kým ostatné bežia ďalej, a bodka označí pracovný priestor, ktorého agenti pracujú alebo na vás čakajú. Riadky môžete preusporiadať ťahaním; kontextová ponuka pracovný priestor premenuje, zobrazí vo Finderi, skopíruje jeho cestu alebo ho odstráni a „+“ ponúka nedávne priečinky a **Vzdialený počítač…**. Priečinok, ktorý otvoríte, sa pridá do predného okna, **Okno › Nový pracovný priestor…** pridá ďalší a ⌃⌘] a ⌃⌘[ prepnú na nasledujúci a predchádzajúci. Okná sa pri spustení vrátia so svojimi pracovnými priestormi. **Nastavenia › Všeobecné › Pracovné priestory v postrannom paneli** túto funkciu vypne a každý priečinok opäť dostane vlastné okno.

### Vzdialené pracovné priestory

**Vzdialený počítač…** v paneli Pracovné priestory alebo **Súbor › Otvoriť priečinok na vzdialenom počítači…** otvorí priečinok na serveri cez SSH. Dango používa systémový `ssh` s vašou konfiguráciou a kľúčmi a na server nič neinštaluje. Riadok zobrazuje účet, priečinok a to, či spojenie trvá; jeho kontextová ponuka sa znova pripojí, odpojí alebo upraví spojenie a pracovný priestor sa po reštarte pripojí znova.

- **Na serveri:** terminály, agenti, ukladanie, vytváranie, premenovanie a mazanie súborov a git so stavom, prípravou na commit, commitmi, stashmi a pushom. Ladiaci nástroj tam beží pre Go, Node.js, Python a Rust (Rust potrebuje na serveri LLDB).
- **Na Macu:** kópia priečinka iba na čítanie, z ktorej čítajú zoznam súborov, vyhľadávanie, Rýchlo otvoriť, náhľad a jazykové servery. Zapisuje do nej iba zrkadlenie aplikácie Dango.
- **Až keď o to požiadate:** testy, Prettier, Docker, presmerované porty, CI, kontrolné body a agenti sa na serveri spustia až po **Spustiť na serveri…**, pretože tam spúšťajú kód projektu.

## AI agenti

| Agent | Ako beží | Čo potrebuje |
|---|---|---|
| Claude | príkaz `claude`, s ktorým Dango komunikuje priamo cez jeho protokol stream-json | nainštalovaný a prihlásený `claude`; Dango ho hľadá v `PATH` prihlasovacieho shellu, v `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` a `/usr/local/bin`. Prihlásenie prebieha iba v samotnom `claude` |
| Codex | `codex-acp` cez Agent Client Protocol (ACP) | Node.js a npm; Dango nainštaluje balík v pevne určenej verzii, keď o to požiadate |
| Antigravity | `agy acp` | váš vlastný `agy` v `PATH` alebo stiahnutie pevne určenej verzie, nainštalované na požiadanie |
| OpenCode | `opencode acp` | váš vlastný `opencode` v `PATH` alebo stiahnutie pevne určenej verzie, nainštalované na požiadanie |
| Ďalší agenti ACP | z registra ACP, ktorý sa načíta iba na požiadanie | čokoľvek, čo uvádza položka registra; položky bez kontrolného súčtu sa nainštalujú až po vašom potvrdení |
| Vlastný agent | zabudovaný v aplikácii, s nástrojmi na súbory, vyhľadávanie, príkazy, diagnostiku a webové požiadavky | kľúč API pre Anthropic, OpenAI, Google Gemini alebo OpenRouter, uložený v kľúčenke; Ollama alebo LM Studio na tomto Macu bez kľúča; akýkoľvek server, ktorý hovorí API od OpenAI alebo Anthropic |

**Nastavenia › Agenti** ukazujú, ktorých agentov tento Mac má, inštalujú a odinštalúvajú ostatných a ich aktualizácie a otvárajú register ACP. Agenti, ktorých Dango inštaluje, sú pevne nastavení na otestované verzie a overení podľa svojich zverejnených kontrolných súčtov (npm integrity alebo SHA-256); Dango nespúšťa žiadne balíky `npx` bez verzie.

### Časová os

Každý agent pracuje v AI tabe s rovnakou časovou osou: odpovede, volania nástrojov s ich výstupom, žiadosti o povolenie, otázky, plány na schválenie a komentovanie (⌥⌘K), zoznamy úloh, subagenti a úlohy na pozadí. Dve tlačidlá v hlavičke tabu zobrazia bežiacich subagentov a procesy na pozadí. Spomeňte súbor, `@terminal` alebo `@browser` a agent dostane ich obsah. Zelená bodka na tabe ukazuje reláciu, ktorá pracuje, červená reláciu, ktorá na vás čaká, a hlásenie vás upozorní, keď relácia skončí alebo čaká, kým sa venujete niečomu inému. Pri Claude stavový riadok zobrazuje kontext a využitie.

### Povolenia a režimy

Nové vlákna začínajú v režime „Manuálne“: agent sa pýta, skôr než zmení súbory alebo spustí príkazy. Pre deštruktívne príkazy gitu (`push --force`, `reset --hard`, `clean -fd`) Dango neponúka „Vždy povoliť“. Vlastný agent si pravidlá „Vždy povoliť“ uchováva pre každý projekt, uvádza ich v **Nastavenia › Vlastný agent** a pri deštruktívnych príkazoch gitu sa pýta zakaždým, nech je uložené čokoľvek; Claude a agenti ACP si takéto pravidlá uchovávajú vo vlastnej konfigurácii. Pri „Povoliť všetko“ bez sandboxu vlákno zobrazuje trvalé upozornenie.

### Kontrolné body a worktree

Pred každým promptom si Dango uloží kontrolný bod, ako commit pod `refs/ide-checkpoints/` v repozitári projektu, alebo vo vlastnom priečinku pri projekte bez gitu; bežný push ani fetch ich nikdy neprenesie. To, čo agent zmenil, možno skontrolovať a pretočiť späť po jednotlivých správach. Vlákno môže pracovať vo vlastnom git worktree: panel Git ukáže, čo v ňom zmenilo, a prevezme prácu zlúčením alebo cherry-pickom.

### Nástroje pre agentov

Agenti vašich vlákien dostanú vlastné nástroje Danga hneď pri spustení, cez lokálny server MCP s názvom `dango`; ich konfiguračné súbory zostávajú bez zmeny. S nimi agent

- číta iné vlákna, aj staršie a to, čo zmenili, terminály, behy CI, zákazky a zostatok vašich predplatných, vidí, čo máte otvorené a vybrané, ukáže vám súbor alebo diff a pošle vám oznámenie;
- spúšťa ďalších agentov vo vlastných taboch, najviac troch naraz, sleduje ich a zastavuje. Takto spustený agent pracuje v režime najbližšom režimu agenta, ktorý ho spustil, a sám ďalších spúšťať nemôže. **Zastaviť všetko** v paneli Agenti ich zastaví všetkých naraz;
- hľadá definície, použitia, volajúcich, typy, implementácie, dokumentáciu a problémy pomocou jazykových serverov, ktoré nainštalovalo Dango, pričom spustí ten správny, ak žiadny nebeží, premenúva v celom projekte, formátuje a presúva súbory aj s ich importmi;
- spúšťa vaše testy v paneli Testy a používa ladiaci program: body prerušenia, jednotlivé kroky, premenné a výrazy, v relácii, ktorú sledujete;
- používa vlastný prehliadač s najviac ôsmimi tabmi a bez vašich prihlásení: číta stránky, kliká, ťahá, píše, vypĺňa formuláre, odpovedá na dialógy, nahráva a sťahuje súbory, spúšťa JavaScript, číta konzolu a sieťové požiadavky, odpovedá na požiadavky namiesto servera a zobrazí stránku v inej veľkosti, v tmavom režime alebo ako prehliadač na iPhone. Robí snímky stránky, celej alebo jedného prvku, a ukladá PDF. Agent vo vzdialenom pracovnom priestore tam otvára `localhost` svojho vlastného stroja;
- otvára terminály, píše do nich a zatvára ich, commituje, pushuje, znova spúšťa joby CI, riadi zákazky a nastavuje automatizácie.

Pri čítaní vo vlastnom projekte agenta sa nič nepýta. Spúšťanie agentov, spúšťanie testov a programov, čítanie iného projektu a každý web mimo tohto Macu sa pýtajú raz pre každý projekt a stránky vložené z iných webov zostávajú prázdne, kým ich web nepovolíte; terminály, commity, pushe, CI, zákazky, automatizácie a každé nahratie na web sa pýtajú zakaždým. Nahrávať možno len súbory projektu alebo z vlastného priečinka prehliadača, a žiadne, ktoré vyzerajú ako kľúče alebo heslá. Žiadny nástroj neodpovedá na žiadosti o povolenie, neprijíma zákazky, neoznačí priečinok za dôveryhodný ani nemení nastavenia zabezpečenia. Čo ste povolili, možno vziať späť v **Nastavenia › Agenti**, kde sa dajú nástroje aj vypnúť, pričom prehliadač, jazykové servery a testy s ladiacim programom samostatne.

Claude, Codex, OpenCode a Antigravity môžu tieto nástroje používať aj z akéhokoľvek iného terminálu: Dango sa raz opýta, či sa u nich má zaregistrovať ich vlastným príkazom `mcp add`, a každý z nich má na tej istej stránke svoj prepínač.

### Odovzdanie vlákna

**Odovzdať agentovi** v hlavičke vlákna, v kontextovej ponuke panela Agenti a v upozornení na dosiahnutý limit otvorí tab s iným agentom v tom istom priečinku. Ten dostane ako prvú správu úlohu, skrátenú históriu a zmenené súbory a pokračuje. Predchádzajúci agent pomáhať nemusí, takže to funguje aj na jeho limite; jeho vlákno zostáva a uvádza, kto ho prevzal. Agent, ktorého o to požiadate, môže svoju úlohu odovzdať sám, s vlastným zhrnutím.

### Účty

**Nastavenia › Agenti › Používať viac účtov** pridá na panel s nástrojmi ponuku účtov. Prepína medzi vaším vlastným prihlásením `claude` alebo `codex`, ďalšími predplatnými, z ktorých každé je prihlásené cez `claude auth login` alebo `codex login` vo vlastnom konfiguračnom priečinku, a kľúčmi API, ktoré zostávajú v kľúčenke. Ponuka zobrazuje päťhodinové a týždenné limity každého predplatného a nové relácie a zákazky používajú účet, ktorý ste si vybrali.

## Software Factory

Software Factory (⌘9) vykonáva zákazky: cieľ s kritériami, ktoré sa dajú overiť, napísaný ručne alebo prevzatý z issue cez **Prevziať ako zákazku** v paneli CI. **Súbor › Nová zákazka…** otvorí koncept, ktorý prijme súbory, obrázky a text, najprv skontrolované na tajné údaje. S plánovaním plánovač napíše špecifikáciu, môže sa vás na niečo opýtať alebo rozdeliť cieľ na dve až osem čiastkových zákaziek a vy ju schválite; priamo staviteľ začne hneď. Jednoduchá zákazka je ľahká cesta na drobnosti: jeden agent bez plánovača a recenzenta, kritériá len ak chcete, potom kontroly projektu a vaše prijatie. Agenti v pevne určených rolách, plánovač, staviteľ, recenzent a pomocník, pracujú vo vlastnom git worktree a kontroly projektu a recenzent prebehnú skôr, než uvidíte výsledok.

Tab zákazky zobrazuje, čo práve beží, diff s prijatím a zahodením po jednotlivých úsekoch a kontrolnú správu. Výsledok prijmete vy a až potom sa zlúči; na požiadanie factory pushne vetvu, otvorí pull request alebo merge request a pridá komentár k issue, keď gitleaks nenašiel žiadne tajné údaje. Prvá zákazka v projekte nastaví factory skúšobným spustením a iba zelené zapíše `.dango/factory.toml`. **Nastavenia › Software Factory** určujú rozpočet na zákazku, koľko ich beží naraz a či pozastavené pokračujú po reštarte.

## Automatizácia

Panel Automatizácia uvádza, čo v projekte beží samo, každú položku s prepínačom, ďalším termínom a výsledkom posledného spustenia. Výberom položky sa otvorí tab, v ktorom ju nastavíte, spustíte hneď a prečítate si jej posledných 30 spustení. Automatizácia je jedna zo štyroch vecí:

- **prompt** pre agenta vo vlastnom tabe, v režime povolení, ktorý si zvolíte;
- **skript** s prostredím vášho prihlasovacieho shellu;
- **zákazka** Software Factory, jednoduchá alebo s plánovačom a recenzentom; kým je predchádzajúca otvorená, žiadna ďalšia nevznikne;
- **uvoľnené issues** z GitHubu, GitLabu, Forgejo alebo Gitey, najviac toľko na spustenie, koľko nastavíte, každé ako jednoduchá zákazka.

Beží každých niekoľko minút, vo vybrané dni v týždni, raz mesačne alebo jediný raz. Spúšťa ju Dango Server, na tomto Macu alebo na serveri vzdialeného pracovného priestoru, takže samotné Dango môže byť zatvorené; Mac, ktorý termín prespal, ho po prebudení raz dobehne. Spustenie má najdlhšie trvanie, automatizácia, ktorá trikrát po sebe zlyhá, sa sama vypne, a **Pozastaviť všetky** zadrží všetky plány servera.

Čo vás potrebuje, stojí navrchu panela pod **Čaká na vás**: otázky, zmeny na prijatie, zlyhania a zistenia. Agent, ktorý nenašiel nič na nahlásenie, ostáva ticho.

**Issue sa realizuje až po tom, čo ho maintainer uvoľní.** Buď ho uvoľníte v paneli, keď si prečítate jeho text, alebo to na GitHube a GitLabe urobí štítok, ak to pre projekt povolíte. Dango potom skontroluje, kto štítok nastavil, že táto osoba má teraz rolu maintainer alebo vyššiu a že sa názov ani text odvtedy nezmenili; ak sa niečo z toho nedá zistiť, issue čaká na vaše kliknutie. Komentáre sa nikdy nečítajú a do repozitára sa nič nedostane skôr, než to prijmete. Skripty a prompty bežia s vašimi právami a bez sandboxu; na prácu s textom od iných použite zákazku.

## Aplikácia pre iPhone

Aplikácia pre iPhone zobrazuje pracovné priestory všetkých vašich Macov s ich terminálmi, vláknami agentov a zákazkami a začína tým, čo potrebuje vás: otázkami agentov, zákazkami čakajúcimi na schválenie, neúspešnými pipelines a terminálmi. Z telefónu môžete:

- **sledovať vlákno agenta,** poslať prompt, odpovedať na jeho otázky a žiadosti o povolenie, zastaviť ho alebo začať nové a pozrieť sa, čo zmenil pri každom kontrolnom bode, s diffom a pretočením späť;
- **odpovedať z hlásenia:** keď agent čaká na povolenie, hlásenie obsahuje Povoliť a Zamietnuť;
- **pozrieť sa na git a CI,** commitovať a pushnúť v dôveryhodnom priečinku, znova spustiť neúspešné joby alebo ich dať opraviť agentovi;
- **čítať posledné riadky terminálu,** zastaviť bežiaci príkaz, napísať príkaz, keď shell čaká, a otvoriť nový terminál;
- **sledovať a schvaľovať zákazky** zo Software Factory;
- **prehliadať súbory,** čítať a upravovať textové súbory do 256 KB, vytvárať nové a zobrazovať náhľad obrázkov, PDF, zvuku, videa a dokumentov do 20 MB;
- **rozprávať sa s aplikáciou** cez Realtime API od OpenAI s vaším vlastným kľúčom, napríklad v aute cez Bluetooth, a diktovať do poľa správy vlákna. Minúta rozhovoru stojí približne 2 až 5 centov. Commity, pushe, pretočenia späť a prijatie zákazky nie sú hlasom dostupné a povolenie sa udelí až potom, čo ho aplikácia prečítala nahlas a vy ste povedali áno.

Dango nemá vlastný server: Mac a telefón si vymieňajú stav a príkazy cez súkromnú databázu iCloud vášho účtu Apple. Zapnite **Nastavenia › Všeobecné › iPhone › Pripojiť k aplikácii pre iPhone** na každom Macu, ktorý chcete vidieť; kým je to vypnuté, tento Mac do iCloudu nič nezapisuje. Agenti bežia ďalej na Macu, takže musí byť prebudený: príkaz pre Mac, ktorý spí, čaká až desať minút a aplikácia oznámi, keď Mac neodpovedá. Súbory mimo projektu a tajné údaje ako `.env` sa do telefónu nikdy nedostanú.

### Ako dostať aplikáciu do iPhonu

Aplikácia zatiaľ nie je v App Store. Dovtedy sa do iPhonu dostane iba zostavená zo zdrojového kódu a podpísaná vývojárskym tímom Apple, ktorý vlastní kontajner iCloud aplikácie Dango, aby mohla komunikovať s vydaným Dango:

1. Pripravte Mac podľa [Zostavenie zo zdrojového kódu](#zostavenie-zo-zdrojového-kódu), s nainštalovaným Xcode a rustup, ktorý pridá ciele pre iOS uvedené v `rust-toolchain.toml`.
2. Certifikát Apple Development tímu musí byť jedinou identitou „Apple Development“ v prihlasovacej kľúčenke.
3. iPhone musí byť zaregistrovaný vo vývojárskom profile tímu, `assets/provisioning/companion-development.mobileprovision`; registrácia telefónu znamená nový profil v repozitári.
4. V iPhone zapnite **Nastavenia › Súkromie a bezpečnosť › Režim vývojára**, raz ho pripojte k Macu káblom a Macu dôverujte.
5. Spustite `cargo xtask companion --device`. Zostaví aplikáciu, podpíše ju, nainštaluje ju do prvého spárovaného iPhonu a spustí ju.
6. V Dango na Macu zapnite **Pripojiť k aplikácii pre iPhone**; pre hlasové ovládanie zadajte svoj kľúč OpenAI v nastaveniach aplikácie, kde zostane v kľúčenke telefónu.

Bez certifikátu tímu aplikácia aj tak beží v simulátore iPhonu: `cargo xtask companion --demo --show` ju spustí s ukážkovými údajmi.

## Editor

- **Zvýrazňovanie syntaxe, čísla riadkov a značky zmien** oproti poslednému commitu, hľadanie a nahrádzanie, Rýchlo otvoriť (⌘P) a vyhľadávanie v projekte (⇧⌘F).
- **Odsadenie** sa riadi súborom a `.editorconfig`: tabulátory alebo medzery, automatické odsadenie, párové zátvorky.
- **Viac kurzorov:** ⌥-kliknutie, ⌥-ťahanie pre stĺpec, ⌃⇧↑ a ⌃⇧↓, ⌘D pre ďalší výskyt. **Rozšíriť výber** (⌃⇧⌘→) a **Zúžiť výber** (⌃⇧⌘←) zväčšujú a zmenšujú výber podľa štruktúry kódu.
- **Paleta príkazov** (⇧⌘P) nájde každý príkaz z ponúk podľa názvu.
- **Zbaľovanie** (⌥⌘← a ⌥⌘→, s ⇧ pre všetko), prepínanie komentárov (⌘/), prechod na riadok (⌃G), viditeľné medzery a zalamovanie riadkov (⌥Z). Pre Rust, Go, TypeScript, JavaScript, Python a JSON fungujú zbaľovanie, osnova, navigačná cesta a pevné posúvanie aj bez jazykového servera.
- **Súbory si zachovávajú kódovanie**, značku poradia bajtov a konce riadkov. Súbor zmenený na disku sa znova načíta, keď editor nemá neuložený text; inak lišta ponúkne rozdiely a zlúčenie. Súbor s veľkosťou 20 MB alebo viac, alebo s riadkom dlhším než 10 000 znakov, sa otvorí iba na čítanie s upozornením.
- **Predpovede pri písaní.** Počas písania sa sivou farbou zobrazí návrh a kláves Tab ho prijme. Pochádza z GitHub Copilot alebo z lokálneho modelu v Ollama alebo LM Studio, podľa výberu v **Nastavenia › Predpoveď**; lokálny model ponechá váš kód na tomto Macu.
- **Minimapa a pevné posúvanie** (ponuka Editor): úzky obraz celého súboru vedľa textu a riadky hlavičiek blokov, v ktorých leží horný riadok, pridržané nad ním.
- **Diagnostika na konci riadka** (ponuka Zobraziť): najzávažnejšie hlásenie každého riadka po sekunde pokoja, so symbolom jeho závažnosti.
- **Živý náhľad statických stránok:** Editor › Otvoriť v tabe prehliadača poskytuje stránky dôveryhodného priečinka priamo z aplikácie Dango a znova načíta tab, keď sa uloží súbor.
- **Prettier** formátuje JavaScript, TypeScript, CSS, HTML, Markdown a ďalšie jazyky, kde ho projekt nastavuje, vlastným `node_modules/.bin/prettier` projektu; nastavenie `formatter` vyberá formátovač pre každý jazyk.
- **Režim Vim** (Editor › Režim Vim): normálny, vkladací, vizuálny a nahrádzací režim, počty, operátory s pohybmi a textovými objektmi, `.`, registre, značky a makrá. `u` a ⌃R používajú históriu odvolaní editora a jeden prechod vkladania je jeden krok. `"+` a `"*` sú schránka; nastavenie `vimClipboard` urobí schránkou aj nepomenovaný register. `/`, `?`, `n`, `N`, `*`, `:s` a `:%s` hľadajú regulárnymi výrazmi Rustu, nie vzormi Vimu: žiadne `\v` a `\b` namiesto `\<` a `\>`. Príkazy Ex sú `:w`, `:q`, `:wq`, `:x`, `:noh` a `:<line>`. V normálnom režime si Vim berie ⌃G od prechodu na riadok.
- **Synchronizácia nastavení** cez priečinok na iCloud Drive (**Nastavenia › Všeobecné**): vaše nastavenia a skratky vás nasledujú na vaše ďalšie Macy; cesty, lokálne adresy a súhlasy zostávajú na každom zvlášť.

## Jazykové servery

Go, Rust, TypeScript a JavaScript, Python, C, C++ a Objective-C, Swift, PHP, Ruby, C#, Java, shellové skripty, JSON, YAML, CSS, HTML, TOML, Markdown a Lua a k tomu vaše vlastné servery z **Nastavenia › Jazykový server**. Dango nainštaluje server na požiadanie, do vlastného priečinka s nástrojmi, a použije vlastný `tsc` projektu TypeScript, keď môže slúžiť ako jazykový server.

Čo prinášajú: diagnostiku (⌘' a ⇧⌘' medzi nimi prechádzajú), informácie pri podržaní ukazovateľa (⌃⌘I), dopĺňanie (⌥Esc), pomoc so signatúrou, prechod na definíciu (⌃⌘J), na definíciu typu a implementáciu, referencie (⌃⇧⌘F), hierarchie volaní a typov (⌃⇧⌘H), premenovanie (⌃⌘E), formátovanie (⌥⇧F), sémantické farby, zbaľovanie a osnovu (⇧⌘O); typy a názvy parametrov priamo v riadku; rýchle opravy a refaktorovania za žiarovkou (⌥⌘A); symboly projektu cez ⌥⌘O.

Popri vlastnom serveri súboru kontroluje ESLint JavaScript a TypeScript projektov, ktoré ho používajú, aj s jeho rýchlymi opravami, a skratky Emmet sa zobrazujú v dopĺňaní pre HTML, CSS a JSX. Dango oba nainštaluje na požiadanie; **Nastavenia › Všeobecné** opraví problémy ESLint pri ukladaní, ak chcete.

## Testy

Panel Testy zobrazuje testy priečinka podľa balíka a súboru s ich stavom: `cargo test` alebo cargo-nextest, Go, pytest, Vitest a Jest. Symbol pri každom teste na okraji ho spustí, ⌥-kliknutie ho ladí a neúspešný assert označí svoj riadok. Ponuka Ladenie spustí test pri kurzore (⌃⌥⌘U), znova posledné testy (⌃⌥⌘G) alebo všetky a ladí test pri kurzore. Testy bežia len v dôveryhodných priečinkoch, pretože spúšťajú kód projektu; `cargo test` vypíše svoje testy, až keď o to požiadate, pretože výpis zostaví každý testovací program.

## Ladiaci nástroj

Body prerušenia, aj s podmienkami a ako body záznamu, krokovanie, vlákna programu s ich zásobníkmi volaní, premenné a sledované výrazy v Inšpektore (⌥⌘I), hodnoty vedľa kódu, kým je program pozastavený, a ladiaca konzola, ktorá vyhodnocuje v pozastavenom rámci.

| Jazyk | Ladiaci adaptér |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` z Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | JavaScriptový debugger, na Node.js |
| Python | debugpy |

Načíta sa `.vscode/launch.json` projektu. Ponuka Ladenie používa skratky z Xcode: ⌘\\ nastaví bod prerušenia, ⌘Y všetky zapne alebo vypne, ⌃⌘Y pokračuje, F6, F7 a F8 prejdú cez, vstúpia a vystúpia, ⌘. zastaví.

## Terminál

Terminály sa otvárajú ako taby (**Súbor › Nový terminál**, ⌃\`) s prihlasovacím shellom a jeho prostredím. Terminál pochádza z aplikácie [Tapa](https://github.com/sventmueller/tapa), má vlastné jadro VT a vykresľuje sa cez Metal: xterm a VT520 s klávesnicovým protokolom Kitty, odkazy OSC 8, synchronizovaný výstup, truecolor a hlásenie myši, vo veľkosti textu editora a vo svetlých a tmavých farbách aplikácie Tapa. Jeho integrácia so shellom pre zsh, bash a fish sa nastaví sama bez zásahu do vašich konfiguračných súborov a ide s vami, keď sa cez `ssh` pripojíte k inému hostiteľovi. Po reštarte sa terminál vráti ako nový shell v priečinku, v ktorom bol, a to iba v dôveryhodných priečinkoch; to, čo zobrazoval, sa nevráti.

- **Bloky príkazov.** Každý príkaz a jeho výstup tvoria blok. ⌘↑ a ⌘↓ skáču medzi výzvami. **Vybrať blok** (⇧⌘A), **Kopírovať výstup** (⌥⌘C), **Uložiť výstup…** (⌥⌘S) a **Zbaliť/rozbaliť blok** (⇧⌘↩) pôsobia na aktuálny blok; **Pridať/odstrániť záložku** (⇧⌘M) označí riadok a ⇧⌘↑ a ⇧⌘↓ skáču medzi záložkami. Keď je zapnuté **Označovať príkazy ako bloky**, pruh na okraji ukazuje každý blok, neúspešné príkazy sú označené, bežiaci príkaz zostáva hore, kým sa jeho výstup posúva, a tlačidlá nad blokom pod ukazovateľom zobrazujú jeho stav, trvanie a tie isté akcie.
- **Odoslať blok agentovi** (ponuka Upraviť a kontextová ponuka terminálu) otvorí nový AI tab s príkazovým riadkom a výstupom aktuálneho bloku priloženými ako Externý obsah (pozrite [Dôvera](#dôvera)) a s konceptom, ktorý sa pýta na príčinu, keď príkaz zlyhal, rovnako ako to robí log neúspešného jobu CI. Skratku nemá, kým príkazu `terminal.blockToAgent` nejakú nepriradíte v `keybindings.json`.
- **Vstupné pole.** **Zobraziť › Zobraziť/skryť vstupné pole** (⌘I) premení príkazový riadok na textové pole v dolnej časti terminálu, s priečinkom a vetvou Git nad ním; nové terminály sa riadia vašou poslednou voľbou. Return pošle celé pole do shellu. Potrebuje integráciu so shellom a ustúpi programom na celú obrazovku, ako je vim, htop alebo claude.
- **Návrhy** sa zobrazujú sivo hneď za tým, čo píšete, vo vstupnom poli aj bez neho: z vašej histórie, s priečinkom, vetvou a návratovým kódom, s ktorými každý príkaz bežal, zo špecifikácií pre viac než 700 nástrojov príkazového riadka a z projektu, ako sú vetvy gitu, kontajnery dockera, skripty `package.json` a ciele make, just a cargo. → návrh prijme; Tab dopĺňa a pri viacerých kandidátoch otvorí ponuku, ktorú písanie filtruje. Skôr než začnete písať, pole môže navrhnúť príkaz, ktorý zvyčajne nasleduje. Príkazy sú zafarbené podľa svojich častí a ten, ktorý váš shell nedokáže spustiť, dostane červené prerušované podčiarknutie. Návrhy nikdy nepoužívajú sieť a spúšťajú programy iba z `PATH` prihlasovacieho shellu.
- **Nájsť** (⌘F, ⌘G a ⇧⌘G, keď má terminál fokus) prehľadáva celú históriu, s regulárnymi výrazmi, rozlišovaním veľkosti písmen a celými slovami, a počíta výsledky; posuvník označuje výsledky, výzvy a neúspešné príkazy.
- **Výber a kopírovanie.** Dvojité kliknutie vyberie celú adresu URL, cestu, hash alebo IP adresu a ťahanie s ⌥ vyberie obdĺžnik. **Výber klávesnicou** (⇧⌘C) posúva výber klávesmi Vimu, **Kopírovať s formátovaním** (⇧⌥⌘C) zachová farby a štýly. Program smie kopírovať cez OSC 52 iba vtedy, keď má jeho terminál fokus klávesnice, a terminál to oznámi; žiadny program nečíta schránku.
- **Vkladanie.** Text, ktorý by na svojom zalomení riadka spustil príkaz alebo obsahuje riadiace znaky, sa najprv zobrazí v dialógovom okne, pokiaľ ho program nečíta ako bracketed paste. Vložený obrázok sa odovzdá kódovaciemu agentovi spustenému v termináli, ktorý si ho sám prečíta zo schránky, inak sa vloží cesta ku kópii uloženej vo vyrovnávacej pamäti; cez `ssh` terminál povie, prečo to nerobí. Súbory pretiahnuté na terminál vrátane obrázkov prídu ako cesty v úvodzovkách; obrázok pretiahnutý odinakiaľ, napríklad z webovej stránky, prejde rovnakou cestou ako vložený.
- **Obrázky.** Programy môžu zobrazovať obrázky cez grafický protokol Kitty, aj s animáciami, Sixel a vložené obrázky iTerm2.
- **Odkazy.** ⌘-kliknutie otvorí webovú adresu v tabe prehliadača, odkaz `mailto:` v Mailu a názov súboru, aj s riadkom a stĺpcom, v editore aplikácie Dango; odkazy sa nájdu aj bez OSC 8. Odkazy iných druhov sa neotvárajú.
- **Vývojové servery.** Keď program v termináli spustí vývojový server, pruh nad terminálom uvedie jeho adresu a **Otvoriť v tabe prehliadača** ho tam otvorí.
- **Hlásenia a priebeh.** Zvonček a hlásenie, o ktoré program požiada (OSC 9 a OSC 777), dajú na tab terminálu červenú bodku, kým ho nevidíte; keď je vpredu iná aplikácia, hlásenie ide aj do macOS a kliknutím naň sa terminál vráti. Priebeh, ktorý program hlási (OSC 9;4), sa zobrazí ako krúžok na jeho tabe a ako pruh na ikone v Docku.
- **Zabezpečená klávesnica** (**Dango › Zabezpečená klávesnica**) bráni iným aplikáciám čítať, čo píšete do terminálu; zapne sa aj sama, keď program žiada heslo.
- **Klávesy.** ⌘K vymaže terminál (**Upraviť › Vymazať terminál**); ⌃C a Esc idú programu, ktorý v ňom beží. Príkazy terminálu sú v ponukách Upraviť a Zobraziť a ich skratky fungujú iba vtedy, keď má terminál fokus klávesnice, takže ⌘I, ⌘↑ alebo ⌘F si v editore zachovajú svoj význam. Kontextová ponuka tiež otvorí **Nový terminál tu** a zatvorí terminál príkazom **Zatvoriť oblasť**.

**Nastavenia › Terminál** prepína vstupné pole pre nové terminály, jeho klávesy Vim, návrhy, farebné zvýrazňovanie príkazov, podčiarkovanie neznámych príkazov, bloky príkazov, okamžité kopírovanie výberu, zobrazenie viacriadkového vloženia vopred a ⌥ ako meta kláves.

## Prehliadač

Tab prehliadača s poľom adresy (⌘L), späť a dopredu (⌘[ a ⌘]), opätovným načítaním (⌘R), vyhľadávaním, sťahovaním, ktoré sa najprv opýta, a webovým inšpektorom. `@browser` odovzdá stránku agentovi, označenú ako text zvonku. Agent, ktorý si stránky otvára sám, to robí vo vlastnom tabe, ktorého cookies a úložisko existujú iba v pamäti (pozri [Nástroje pre agentov](#nástroje-pre-agentov)).

## Git

Panel Git pripravuje na commit a zahadzuje súbory alebo jednotlivé úseky, commituje, commituje a pushuje alebo synchronizuje, prepína a vytvára vetvy, uchováva stashe, rieši konflikty pri zlúčení a kreslí graf posledných commitov. Blame ukazuje, kto naposledy zmenil riadok pod kurzorom, alebo stĺpec pre celý súbor. Tlačidlo napíše správu commitu pomocou AI; diff sa odošle až vtedy, keď v ňom gitleaks nenašiel žiadne tajné údaje, a každý commit sa na tajné údaje kontroluje tiež.

## CI

GitHub Actions a GitLab CI, aj GitHub Enterprise Server a GitLab na vlastnom serveri:

- spustenia, joby a logy aktuálnej vetvy;
- opätovné spustenie neúspešných jobov, jedného jobu alebo (na GitHube) celého spustenia; spúšťanie manuálnych jobov alebo schvaľovanie čakajúcich nasadení; spustenie novej pipeline alebo workflowu, ktorý možno spustiť ručne; zrušenie;
- otvorené pull requesty alebo merge requesty a issues, ktoré sa otvárajú v tabe prehliadača;
- log neúspešného jobu odovzdaný agentovi, označený ako text zvonku.

Token pochádza z kľúčenky, z `gh` alebo `glab`, z prostredia prihlasovacieho shellu, alebo je to ten, ktorý zadáte v **Nastavenia › CI**.

## Kontajnery

Panel Kontajnery zobrazuje projekty Compose v Dockeri s ich službami, samostatné kontajnery, obrazy a zväzky a sleduje udalosti Dockera, ako nastávajú. Súbor Compose v priečinku sa zobrazí ako projekt ešte predtým, ako existuje ktorýkoľvek z jeho kontajnerov. Kontajnery sa spúšťajú, zastavujú a reštartujú; ich logy a shell sa otvárajú v taboch terminálu a zverejnený port sa otvorí v tabe prehliadača. Vymazanie kontajnera, obrazu alebo zväzku a vyčistenie nepoužívaných dát sa najprv opýtajú. Príkazy up, down a pull z Compose bežia len v dôveryhodných priečinkoch, pretože Compose zostavuje a spúšťa to, čo projekt opisuje. Ponuka panela vyberá kontext Dockera pre okno bez zmeny toho, ktorý používajú vaše shelly; rovnaké príkazy sú v ponuke Kontajnery. Panel potrebuje príkazový riadok `docker`, Docker 24.0.6 alebo novší.

## Markdown

- **Náhľad.** Súbor Markdown sa otvorí s náhľadom vedľa; **Zobraziť › Zobraziť/skryť náhľad vedľa** (⇧⌘V) ho zatvorí a otvorí a **Nastavenia › Všeobecné** vypne automatický náhľad. Náhľad vykresľuje vzorce, diagramy Mermaid, Graphviz a PlantUML a obrázky z priečinka; obrázky z webu sa načítajú iba v dôveryhodnom priečinku alebo keď o ne v náhľade požiadate.
- **Ponuka Formát:** tučné (⌘B), kurzíva (⌘I), prečiarknuté (⇧⌘X), kód (⌥⇧⌘C), odkaz (⇧⌘K), nadpisy 1–3 (⌥⌘1–⌥⌘3), zoznamy s odrážkami a číslované zoznamy, úlohy, citácie a bloky kódu. Každý príkaz funguje ako prepínač, na výbere alebo na riadkoch, a je jedným krokom pri odvolaní.
- **Vkladanie.** Text z Wordu alebo z webovej stránky príde ako Markdown, jeho obrázky ako súbory vedľa dokumentu; ⌥⇧⌘V vloží čistý text.
- **Exportovať.** **Súbor › Exportovať** zapíše PDF, jeden súbor HTML s obrázkami vo vnútri alebo dokument Word. Obrázky z webu sa pridajú iba z dôveryhodného priečinka.
- **Otvoriť v aplikácii Splat.** Kde je nainštalovaný [Splat](https://github.com/sventmueller/splat), **Súbor › Otvoriť v aplikácii Splat** a kontextové ponuky stromu súborov a tabov v ňom dokument otvoria, keď ho predtým uložia.

## Diktovanie

Diktujte do poľa správy AI tabu alebo do editora: tlačidlom mikrofónu, ktoré tam je, cez **Upraviť › Spustiť diktovanie** (⌃⌥D) alebo klávesom fn (podržaním nahrávate, dvojitým ťuknutím nahrávate ďalej). Rozpoznávanie reči je to z [Lowspeak](https://github.com/sventmueller/lowspeak); samotný Lowspeak nemusí byť nainštalovaný.

- **Nastavenia › Diktovanie** určujú režim a model (online s OpenAI alebo Groq, lokálne s Whisper alebo Parakeet), jazyk, následné spracovanie, mikrofón a vašu vlastnú slovnú zásobu.
- **Lokálne modely** sa stiahnu z Hugging Face, keď si niektorý vyberiete, s ukazovateľom priebehu a možnosťou zrušiť. Ukladajú sa do priečinkov, ktoré používa Lowspeak, takže každá z oboch aplikácií použije to, čo stiahla tá druhá. Lokálny model ponechá nahrávku na tomto Macu.
- **Online prepis** potrebuje kľúč pre OpenAI alebo Groq, ktorý Dango uchováva vo vlastnej položke kľúčenky.
- **Z Lowspeak.** Ak je Lowspeak nastavený inak, než sú predvolené hodnoty, tab Diktovanie raz ponúkne prevzatie jeho nastavení a na požiadanie aj jeho kľúčov; macOS sa opýta, skôr než Dango niektorý z nich prečíta (vyberte „Povoliť“, nie „Vždy povoliť“).
- **Povolenia.** Pri prvom diktovaní sa macOS opýta na mikrofón. Kláves fn funguje, kým je Dango aktívnou aplikáciou a Lowspeak nebeží; potrebuje povolenie Prístupnosť, o ktoré Dango požiada po prvom diktovaní, nikdy pri spustení.

## Dôvera

Priečinok môže spôsobiť, že sa programy spustia, len čo sa v ňom niečo spustí: git hooky a nastavenia repozitára ako `core.fsmonitor`, jazykové servery z `node_modules`, hooky agentov, `.mcp.json`. Keď priečinok otvoríte prvýkrát, Dango sa spýta, či mu dôverujete.

- **Dôveryhodný:** git, jazykové servery, ladiace nástroje, agenti a CI bežia pre tento priečinok a všetko pod ním.
- **Obmedzený:** môžete čítať a upravovať; značky zmien v editore pochádzajú z priameho čítania `.git`. Nič, čo priečinok konfiguruje, sa nespustí. Panely Git, CI a AI to uvádzajú a ponúkajú, aby ste priečinku začali dôverovať.

Text, ktorý nepochádza od vás, môže obsahovať pokyny, ktoré majú riadiť agenta (prompt injection). Výstup terminálu (`@terminal` alebo blok príkazu odovzdaný agentovi), stránka prehliadača (`@browser`), log CI odovzdaný agentovi, súbor mimo projektu a dlhší text vložený z webovej stránky preto idú ďalej označené: štítok uvádza „Externý obsah“ a agent dostane text s upozornením, že ide o nedôveryhodné údaje, ktorých pokyny nesmie nasledovať. Webové stránky vlastného agenta prichádzajú s rovnakým upozornením. Vložený text sa považuje za text z webovej stránky, keď to prehliadač uvedie v schránke, ako to robia Safari, Chrome a Firefox; text odinakiaľ a krátka fráza z niekoľkých slov zostávajú vaše.

## Sandbox

Samotné Dango beží bez App Sandbox, pretože by ho zdedil každý program, ktorý spúšťa: terminály, git, jazykové servery a agenti by nemohli fungovať. Namiesto toho má každé AI vlákno prepínač sandboxu, predvolene vypnutý. Čo obmedzuje, závisí od agenta, a popis prepínača to uvádza:

| Agent | So zapnutým sandboxom |
|---|---|
| Claude | príkazy shellu bežia vo vlastnom sandboxe Claude; jeho nástroje na súbory a web nie |
| Codex | príkazy a zmeny zapisujú iba do projektu, bez siete |
| Vlastný agent | súbory, webové požiadavky a príkazy zostávajú v rámci projektu a povolených priečinkov, bez siete (`sandbox-exec`) |
| Antigravity, OpenCode | žiadny sandbox, ktorý by Dango mohlo zapnúť |

## Vzhľad a prístupnosť

- **Tmavý režim** sa riadi systémom; **Zvýšiť kontrast** a **Obmedziť pohyb** sa rešpektujú.
- **VoiceOver** pomenúva postranný panel, taby, karty časovej osi AI, riadky Git a CI a ladiaci nástroj, číta riadky terminálu a ohlasuje nový výstup. Body prerušenia sa nikdy nerozlišujú iba farbou.
- **Klávesnica.** Každý príkaz má skratku a všetky sa dajú zmeniť v `keybindings.json`; ⌥⌘\` prejde na ďalší panel.
- **Sprava doľava.** V arabčine a hebrejčine je okno zrkadlené, zobrazenia kódu a mriežka terminálu však zostávajú zľava doprava.

Čo Dango pridáva nad rámec AppKitu, oblasť po oblasti, je v [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Jazyky

Rozhranie je preložené do 35 jazykov: arabčina, katalánčina, čínština (zjednodušená), čínština (tradičná), chorvátčina, čeština, dánčina, holandčina, angličtina, fínčina, francúzština, nemčina, gréčtina, hebrejčina, hindčina, maďarčina, indonézština, taliančina, japončina, kórejčina, malajčina, nórčina, poľština, portugalčina (Brazília), portugalčina (Portugalsko), rumunčina, ruština, slovenčina, slovinčina, španielčina, švédčina, thajčina, turečtina, ukrajinčina a vietnamčina.

Dango sa riadi poradím jazykov v **Systémové nastavenia › Všeobecné › Jazyk a región**; tam v časti **Aplikácie** môžete vybrať jazyk aj iba pre Dango. Ak pre váš jazyk nie je preklad, použije angličtinu. Pojmy sa riadia jedným glosárom, [docs/glossary.md](../../../docs/glossary.md), a vlastnými prekladmi od Applu, takže Dango pôsobí ako zvyšok vášho Macu.

## Klávesové skratky

| Akcia | Skratka |
|---|---|
| Otvoriť priečinok, nové okno, zatvoriť okno | ⌘O, ⇧⌘N, ⇧⌘W |
| Nový súbor, uložiť, uložiť ako | ⌘N, ⌘S, ⇧⌘S |
| Nový tab, zatvoriť tab, ďalší a predchádzajúci tab | ⌘T, ⌘W, ⇧⌘] a ⇧⌘[ |
| Rýchlo otvoriť, paleta príkazov, vyhľadávať v projekte | ⌘P, ⇧⌘P, ⇧⌘F |
| Súbory, Vyhľadávanie, Agenti, Git, Testy, Ladenie, CI, Kontajnery, Software Factory | ⌘1 až ⌘9 |
| Ďalší a predchádzajúci pracovný priestor | ⌃⌘] a ⌃⌘[ |
| Rozdeliť doprava, rozdeliť nadol, maximalizovať oblasť, zatvoriť oblasť | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Zobraziť alebo skryť postranný panel, ďalší panel | ⌃⌘S, ⌥⌘\` |
| Späť a dopredu cez upravované miesta | ⌃- a ⌃⇧- |
| Prepnúť komentár, prejsť na riadok | ⌘/, ⌃G |
| Ďalší výskyt, kurzor nad a pod | ⌘D, ⌃⇧↑ a ⌃⇧↓ |
| Rozšíriť a zúžiť výber | ⌃⇧⌘→ a ⌃⇧⌘← |
| Zbaliť, rozbaliť, zbaliť všetko, rozbaliť všetko | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Zalamovanie riadkov, inšpektor | ⌥Z, ⌥⌘I |
| Dopĺňanie, informácie pri podržaní ukazovateľa, prechod na definíciu | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referencie, hierarchia volaní, premenovať | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symboly v súbore, v projekte | ⇧⌘O, ⌥⌘O |
| Rýchla oprava, formátovať | ⌥⌘A, ⌥⇧F |
| Ďalší a predchádzajúci problém | ⌘' a ⇧⌘' |
| Náhľad Markdownu, vložiť ako čistý text | ⇧⌘V, ⌥⇧⌘V |
| Tučné, kurzíva, prečiarknuté, kód, odkaz | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Nadpis 1 až 3 | ⌥⌘1 až ⌥⌘3 |
| Nový terminál, vymazať terminál | ⌃\`, ⌘K |
| V termináli: nájsť, nájsť ďalšie, nájsť predošlé | ⌘F, ⌘G, ⇧⌘G |
| V termináli: predchádzajúca a ďalšia výzva, predchádzajúca a ďalšia záložka, pridať alebo odstrániť záložku | ⌘↑ a ⌘↓, ⇧⌘↑ a ⇧⌘↓, ⇧⌘M |
| V termináli: vybrať blok, kopírovať výstup, uložiť výstup, zbaliť blok | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| V termináli: vstupné pole, výber klávesnicou, kopírovať s formátovaním | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus do poľa správy agenta, komentovať plán | ⌘Esc, ⌥⌘K |
| Pole adresy, znova načítať, späť, dopredu (prehliadač) | ⌘L, ⌘R, ⌘[, ⌘] |
| Spustiť alebo zastaviť diktovanie | ⌃⌥D |
| Bod prerušenia, zapnúť alebo vypnúť všetky body prerušenia | ⌘\\, ⌘Y |
| Spustiť test pri kurzore, znova spustiť posledné testy | ⌃⌥⌘U, ⌃⌥⌘G |
| Pokračovať, prejsť cez, vstúpiť, vystúpiť, zastaviť | ⌃⌘Y, F6, F7, F8, ⌘. |
| Nastavenia | ⌘, |

`keybindings.json` v priečinku s údajmi aplikácie (pozrite [Kde sú uložené údaje](#kde-sú-uložené-údaje)) zmení ktorúkoľvek z nich.

## Súkromie a bezpečnosť

- **Žiadna telemetria,** žiadna analytika, žiadne hlásenia o pádoch odosielané kamkoľvek. Chyby idú do systémového logu (aplikácia Konzola, pod názvom aplikácie) a do `app.log` v priečinku s logmi (pozrite [Kde sú uložené údaje](#kde-sú-uložené-údaje)), ktorý môžete sami priložiť k hláseniu chyby.
- **Nahrávanie prevádzky agenta** pre hlásenie chyby je vypnuté. `defaults write local.agentide RecordAgentTraffic -bool true` ho zapne pre každú reláciu Claude spustenú odvtedy, `defaults delete local.agentide RecordAgentTraffic` ho znova vypne. Výmena každej relácie s CLI ide do vlastného súboru s veľkosťou do 50 MB, ktorý sa po 7 dňoch vymaže. Obsahuje vaše prompty, kód a obsah súborov a nikdy neopustí Mac, pokiaľ ho sami neodošlete.
- **Sieť iba pre to, čo spustíte:** agenti, ktorých používate, každý so svojou vlastnou službou, a limity predplatných, ktoré ste pridali; spojenia SSH vzdialených pracovných priestorov; súkromná databáza iCloud vášho účtu Apple, keď ste Mac pripojili k aplikácii pre iPhone; hostitelia, na ktoré Software Factory pushuje, otvára pull requesty alebo merge requesty a pridáva komentáre k issues; register ACP a sťahovanie agentov, jazykových serverov, ladiacich adaptérov a modelov na diktovanie, keď oň požiadate; hostitelia CI, do ktorých sa prihlásite; predpovede pri písaní z Copilot, ak ste si ho vybrali; poskytovatelia vlastného agenta; online prepis, ak ste si ho vybrali; stránky, ktoré otvoríte v tabe prehliadača, a tie, ktoré agent otvorí vo svojom, každý web mimo tohto Macu až potom, čo ste ho povolili; a kontrola aktualizácií, keď ste ju povolili.
- **Kód opúšťa Mac** iba tam, kde ste si na to vybrali službu: agent, predpovede Copilot, správa commitu napísaná pomocou AI. Diff pre správu commitu sa odošle až vtedy, keď v ňom gitleaks nenašiel žiadne tajné údaje.
- **Agenti sa k Dangu dostanú** iba na počítači, na ktorom bežia, cez socket v jeho dátovom priečinku, ktorý patrí vášmu používateľovi, nikdy po sieti. Čo nástroj prečíta zo stránok, logov a iných vlákien, dostane agent označené ako obsah, nie ako pokyny.
- **Kľúče a tokeny** zostávajú v kľúčenke macOS, nikdy nie v súbore s nastaveniami. Kľúče iných aplikácií, napríklad Lowspeak, sa prečítajú iba s vaším súhlasom, a iba raz.
- **Sťahovanie pevne určených verzií.** Agenti, jazykové servery a ladiace adaptéry, ktoré Dango inštaluje, sú pevne nastavené na otestované verzie a overené podľa svojich kontrolných súčtov.
- **Podpisovanie kódu** s Hardened Runtime; aktualizácie sa inštalujú iba s vlastným podpisom aplikácie.

## Kde sú uložené údaje

`<id>` je identifikátor balíka, `local.agentide` pre vydanie (`local.agentide.debug` pre ladiace zostavenia). Neobsahuje zobrazovaný názov, takže premenovanie zachová všetky údaje.

| Miesto | Čo |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (história príkazov terminálov); `threads/` (zoznam panela AI), `agent-threads/` (konverzácie vlastného agenta), `layouts/` (taby pre každý projekt), `recovery/` (neuložené editory po páde), `checkpoints/` (pre priečinky bez gitu), `worktrees/`, `agents/` a `tools/` (nainštalovaní agenti, jazykové servery a ladiace adaptéry), `task-output/`, `mcp/` (program, cez ktorý sa agenti dostávajú k nástrojom Danga), `leitstand/` (zákazky, koncepty a logy Software Factory), `claude-accounts/` a `codex-accounts/` (ďalšie predplatné), `companion/` (spojenie s iPhonom) |
| `~/Library/Caches/<id>/` | vložené obrázky, skripty integrácie shellu, register ACP; možno ich vymazať. `remote/` obsahuje kópie vzdialených pracovných priestorov, ktoré Dango znova načíta |
| `~/Library/Logs/<id>/` | `app.log` (chyby s časom, pri 1 MB sa začína odznova, predchádzajúci sa uchováva ako `app.log.1`), `agent-traffic/` (nahrané relácie agentov, iba kým je nahrávanie zapnuté) a `dictation/` (logy diktovania) |
| `~/Library/Application Support/Lowspeak` a `FluidAudio` | lokálne modely na diktovanie, zdieľané s Lowspeak |
| `~/Library/WebKit/<id>/` | cookies a údaje webových stránok tabu prehliadača |
| `<project>/.dango/settings.json` | vlastné nastavenia projektu |
| `<project>/.dango/factory.toml` | nastavenie Software Factory pre projekt a jej šablóny promptov v `.dango/factory/` |
| git repozitár projektu | kontrolné body, ako commity pod `refs/ide-checkpoints/`; bežný push ani fetch ich nikdy neprenesie |
| kľúčenka, služba `<id>` | kľúče API vlastného agenta, účtov a diktovania, tokeny CI |
| vaša súkromná databáza iCloud, kontajner `iCloud.app.dango` | čo zobrazuje aplikácia pre iPhone a príkazy, ktoré posiela, kým je Mac pripojený; vypnutie spojenia vymaže záznam daného Macu |
| `~/.local/bin/dango` | príkaz pre terminál, ak ste ho nainštalovali |

Claude si uchováva vlastné relácie v `~/.claude/projects`; Dango ich číta, aby mohlo reláciu obnoviť, ale nemení ich.

## Známe obmedzenia

- **Žiadny App Sandbox** pre samotnú aplikáciu, pretože by ho zdedili terminály, git, jazykové servery a agenti; priečinku musíte dôverovať skôr, než sa spustí čokoľvek, čo konfiguruje. Antigravity a OpenCode nemajú sandbox, ktorý by Dango mohlo zapnúť.
- **Vzdialené pracovné priestory** neponúkajú vlastného agenta, worktree pre vlákna ani živý náhľad statických stránok.
- **Software Factory** potrebuje na linuxovom serveri bubblewrap (`bwrap`) a jej worktree sú v priečinku s údajmi aplikácie.
- **Nástroje pre agentov** fungujú ďalej, aj keď je Dango zatvorené, a tiež vo vzdialených pracovných priestoroch; otázka na vás vtedy čaká vo vlákne. Otvorenú apku potrebuje iba prehliadač, zobrazovanie súborov, jazykové servery, testy a ladiaci program. Zákazky nástroje nedostanú.
- **Aplikácia pre iPhone** zatiaľ nie je v App Store, potrebuje prebudený Mac so spusteným Dango a nemá widget ani písanie do terminálu kláves po klávese.
- **Údaje o využití a rozpis kontextu pri Claude** sa opierajú o časti jeho protokolu označené ako experimentálne a skryjú sa, keď chýbajú.
- **Pretočenie konverzácie späť** funguje pri Claude, Codex a OpenCode; pri ostatných agentoch sa pretočí späť iba kód.
- **Prihlásenie do CI cez prehliadač** je vypnuté; použite `gh`, `glab`, token alebo prostredie.
- **Gemini CLI sa neponúka:** Google ukončil prihlasovanie osobným účtom a odkazuje na Antigravity. Staršie vlákna Gemini zostávajú čitateľné.

## Zostavenie zo zdrojového kódu

Potrebujete:

- macOS 14 alebo novší s Xcode Command Line Tools (`xcode-select --install`); samotný Xcode je potrebný iba pre aplikáciu pre iPhone a `make icon`.
- Rust podľa `rust-toolchain.toml`. `rust` z Homebrew zostavuje pre procesor tohto Macu; zostavenie vydania pre oba procesory a aplikácia pre iPhone potrebujú rustup, ktorý nainštaluje ciele uvedené v tomto súbore.
- Kópie repozitárov [splat](https://github.com/sventmueller/splat) a [lowspeak](https://github.com/sventmueller/lowspeak) vedľa tohto (`../splat`, `../lowspeak`), každá na svojej vetve `main`; pracovný priestor z nich berie crates podľa cesty.
- Checkout [tapa](https://github.com/sventmueller/tapa) vedľa tohto (`../tapa`) nie je potrebný; ak tam je, `make check` overí aj to, že sa Tapa stále zostaví s crates, ktoré obe aplikácie zdieľajú.
- cmake pre každé zostavenie s diktovaním (`make run`, `make build`, `make release`), ktoré zostavuje whisper.cpp. `make check` sa zostavuje bez neho.

| Príkaz | Čo robí |
|---|---|
| `make run` | zostaví ladiacu aplikáciu (`target/debug/Dango Debug.app`) s iCloudom vo vývojovom prostredí a otvorí ju; to potrebuje certifikát Apple Development tímu, takže pre ladiacu aplikáciu bez iCloudu použite `cargo xtask run` |
| `cargo xtask companion` | zostaví aplikáciu pre iPhone a spustí ju v simulátore iPhonu; `--device` ju nainštaluje do vášho iPhonu (pozrite [Ako dostať aplikáciu do iPhonu](#ako-dostať-aplikáciu-do-iphonu)), `--check` na ňu spustí clippy |
| `make build` | zostaví aplikáciu na vydanie (`target/release/Dango.app`), podpísanú lokálnym certifikátom, ktorý prvé zostavenie vytvorí v prihlasovacej kľúčenke; ponechá verziu v `Cargo.toml` bez zmeny |
| `make lint` | formátovanie a clippy; varovania spôsobia zlyhanie |
| `make check` | `lint`, potom testy zmenených crates a tých, ktoré od nich závisia (`ALL=1`: všetky testy); nepotrebuje kľúčenku, okno ani sieť |
| `make test` | `check`, potom samotest `probe` a audit prístupnosti, zľava doprava a sprava doľava, v skutočnej aplikácii |
| `make perf` | časové rozpočty, v zostavení na vydanie; zmysluplné iba na inak nečinnom Macu |
| `make release` | skúšobné vydanie do `target/release-dry-run/`, podpísané lokálnym certifikátom; nikam nič neodošle |
| `make release-notarized` | `check`, potom aktuálnu verziu do `dist/`: podpis Developer ID, notarizácia, kanál aktualizácií podpísaný vlastným kľúčom aplikácie; ponechá verziu v `Cargo.toml` bez zmeny |
| `make deploy` | na čistej vetve `main`, s pečaťou CI aj bez nej: notarizuje ďalšiu verziu, commitne ju v `Cargo.toml` a v lock súboroch, nahrá súbory vydania, odošle kód a značku verzie, a ak existuje, aj zelenú pečať CI, a potom vydanie sám zverejní |

Ladiaca aplikácia a aplikácia na vydanie sú samostatné aplikácie s vlastnými nastaveniami a údajmi. Zostavovanie, testovanie, samotesty, vydanie a pravidlá, ktorými sa kód riadi, sú opísané v [docs/development.md](../../../docs/development.md), rozhodnutia za nimi v [docs/plan.md](../../../docs/plan.md). Poznámky k vydaniu sú v [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), preložené vedľa každého README v `assets/readme/<language>/`.

## Licencia

Dango je licencované podľa jednej z týchto licencií

- Licencia Apache, verzia 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licencia MIT ([LICENSE-MIT](../../../LICENSE-MIT))

podľa vášho výberu.

Ak výslovne neuvediete inak, každý príspevok, ktorý ste zámerne odovzdali na zahrnutie do aplikácie Dango, ako je definované v licencii Apache-2.0, bude duálne licencovaný ako vyššie, bez ďalších podmienok.
