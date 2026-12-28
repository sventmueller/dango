<p><img src="../../readme-icon.png" alt="Ikona aplikace Dango" width="147" height="147"></p>

# Dango

**Nativní editor pro macOS pro práci s programovacími agenty.**

Dango spojuje kód, agenty, kteří ho mění, a vše kolem nich do jednoho okna, kde je každý projekt pracovním prostorem v jeho bočním panelu, na tomto Macu nebo na serveru přes SSH: editor s jazykovými servery a předpověďmi při psaní, terminály, prohlížeč, Git, CI, ladicí nástroj a AI vlákna s Claude, Codex, Antigravity, OpenCode nebo agentem vestavěným do aplikace. Software Factory promění cíl v zakázku, kterou agenti naplánují, sestaví a zkontrolují, zatímco vy schválíte plán a přijmete výsledek, a aplikace pro iPhone dohlíží na vaše agenty, když jste od Macu pryč. Každý agent pracuje ve stejné časové ose, ptá se, než změní soubory nebo spustí příkazy, a před každým promptem zanechá kontrolní bod, takže můžete zkontrolovat a přetočit zpět, co udělal, zprávu po zprávě. Nic, co složka nastavuje, se nespustí, dokud jí nedůvěřujete, a text zvenčí dorazí k agentovi označený jako nedůvěryhodný. Diktujte do editoru a do pole zprávy; rozpoznávání řeči může zůstat na vašem Macu. Dango je napsané v Rustu na skutečných ovládacích prvcích AppKitu, bez Electronu, mluví 35 jazyky a nemá telemetrii.

[![Stáhnout Dango (Apple Silicon)](https://img.shields.io/badge/St%C3%A1hnout_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Stáhnout Dango (Intel)](https://img.shields.io/badge/St%C3%A1hnout_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): podepsané a notářsky ověřené společností Apple, pro macOS 14 nebo novější na Apple Silicon a Intel.

**Našli jste chybu?** [Založte issue](https://github.com/sventmueller/dango/issues/new) a uveďte, s jakým agentem a v jakém typu projektu nastala.

[![Rust, edice 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 nebo novější](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon a Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit přes objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminál: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 jazyků rozhraní](https://img.shields.io/badge/languages-35-4C9A2A) ![Bez telemetrie](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Podepsáno s Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licence)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · **Čeština** · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Obsah

- [Funkce v kostce](#funkce-v-kostce)
- [Požadavky](#požadavky)
- [Instalace](#instalace)
- [První kroky](#první-kroky)
- [Pracovní prostory](#pracovní-prostory)
  - [Vzdálené pracovní prostory](#vzdálené-pracovní-prostory)
- [AI agenti](#ai-agenti)
  - [Časová osa](#časová-osa)
  - [Oprávnění a režimy](#oprávnění-a-režimy)
  - [Kontrolní body a worktree](#kontrolní-body-a-worktree)
  - [Nástroje pro agenty](#nástroje-pro-agenty)
  - [Předání vlákna](#předání-vlákna)
  - [Účty](#účty)
- [Software Factory](#software-factory)
- [Automatizace](#automatizace)
- [Aplikace pro iPhone](#aplikace-pro-iphone)
  - [Jak dostat aplikaci do iPhonu](#jak-dostat-aplikaci-do-iphonu)
- [Editor](#editor)
- [Jazykové servery](#jazykové-servery)
- [Testy](#testy)
- [Ladicí nástroj](#ladicí-nástroj)
- [Terminál](#terminál)
- [Prohlížeč](#prohlížeč)
- [Git](#git)
- [CI](#ci)
- [Kontejnery](#kontejnery)
- [Markdown](#markdown)
- [Diktování](#diktování)
- [Důvěra](#důvěra)
- [Sandbox](#sandbox)
- [Vzhled a zpřístupnění](#vzhled-a-zpřístupnění)
- [Jazyky](#jazyky)
- [Klávesové zkratky](#klávesové-zkratky)
- [Soukromí a zabezpečení](#soukromí-a-zabezpečení)
- [Kde jsou data](#kde-jsou-data)
- [Známá omezení](#známá-omezení)
- [Sestavení ze zdrojového kódu](#sestavení-ze-zdrojového-kódu)
- [Licence](#licence)

## Funkce v kostce

- **Všichni agenti v jedné časové ose.** Claude přes vlastní příkaz `claude`, Codex, Antigravity a OpenCode přes Agent Client Protocol, další z registru ACP a agent vestavěný do aplikace pro Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama a LM Studio. Odpovědi, volání nástrojů, žádosti o oprávnění, plány, úkoly, subagenti a úlohy na pozadí vypadají stejně, ať běží kterýkoli agent.
- **Kontrola a přetáčení zpět.** Před každým promptem si Dango uloží kontrolní bod. Co agent změnil, lze zkontrolovat a přetočit zpět po jednotlivých zprávách, a vlákno může pracovat ve vlastním worktree Gitu a předat práci sloučením nebo cherry-pickem.
- **Agenti, kteří používají Dango.** Každý agent dostane nástroje Danga bez nastavování: spouští a sleduje další agenty, ptá se jazykových serverů, dívá se na vaši stránku ve vlastním panelu prohlížeče a čte terminály a logy CI. Na všechno, co má nějaký účinek, se vás nejdřív zeptá. Vlákno, které narazí na svůj limit, pokračuje s jiným agentem.
- **Pracovní prostory, lokální i vzdálené.** Každý projekt je pracovním prostorem v bočním panelu okna; jedno kliknutí přepne a ostatní dál běží. Pracovní prostor může být i na serveru: Dango se připojí vaším vlastním `ssh`, spouští tam terminály, Git a agenty a na Macu uchovává kopii jen pro čtení. Soubory, terminály, webové stránky, AI vlákna, rozdíly a náhledy jsou panely macOS a panel lze rozdělit do oblastí. Boční panel obsahuje Pracovní prostory, Soubory, Hledání, Agenti, Software Factory, Automatizace, Git, Testy, Ladit, Kontejnery a CI.
- **Software Factory.** Zakázka je cíl s kritérii, která lze ověřit. Agenti v pevných rolích ji naplánují, sestaví a zrevidují ve vlastním worktree; vy schválíte plán a přijmete výsledek a bez vás se nic nesloučí.
- **Automatizace.** Prompt pro agenta, skript nebo zakázka v časech, které určíte, na tomto Macu nebo na serveru, i když je Dango zavřené. Issues z GitHubu a GitLabu se realizují až poté, co je maintainer uvolní.
- **Aplikace pro iPhone.** Vaše pracovní prostory, vlákna agentů, zakázky, Git, CI, terminály a soubory v telefonu, přes váš vlastní iCloud: odpovězte na otázku agenta, pošlete prompt, podívejte se, co změnil, nebo s aplikací mluvte v autě. Zatím není v App Storu; viz [Jak dostat aplikaci do iPhonu](#jak-dostat-aplikaci-do-iphonu).
- **Skutečný editor kódu.** Barvy syntaxe, více kurzorů, sbalování, `.editorconfig`, jazykové servery pro 21 jazyků s doplňováním, přechodem na definici, odkazy, přejmenováním, rychlými opravami a hierarchiemi, a předpovědi při psaní z GitHub Copilotu nebo lokálního modelu.
- **Vestavěný ladicí nástroj, Git a CI.** Zarážky a krokování pro Rust, C, C++, Swift, Go, JavaScript, TypeScript a Python; příprava jednotlivých bloků k commitu, větve, stashe, konflikty a graf commitů; běhy, joby a logy z GitHub Actions a GitLab CI.
- **Terminál aplikace Tapa.** Bloky příkazů, jejichž výstup zkopírujete, uložíte nebo předáte agentovi, vstupní pole s návrhy z vaší historie a z projektu, hledání v celé historii, obrázky z Kitty, Sixel a iTerm2 a oznámení a průběh od programů, které v něm běží.
- **Opatrnost s vašimi složkami.** Složka, které nedůvěřujete, nic nespustí: žádné procesy Gitu, jazykové servery, hooky ani agenty. Destruktivní příkazy Gitu se nikdy nepovolí natrvalo a commity se kontrolují na tajné údaje.
- **Diktování.** Mluvte do editoru a do pole zprávy, online přes OpenAI nebo Groq, nebo lokálně s Whisper a Parakeet.
- **Nativní až do morku kostí.** Okna, panely, nabídky a nástrojové panely AppKitu, TextKit 2 pro editor, Metal pro terminál, WebKit jen v panelu prohlížeče. Tmavý režim, Zvýšit kontrast a VoiceOver fungují jako v každé aplikaci pro Mac.
- **Ve vašem jazyce.** Rozhraní je dostupné v 35 jazycích: arabština, katalánština, čínština (zjednodušená), čínština (tradiční), chorvatština, čeština, dánština, nizozemština, angličtina, finština, francouzština, němčina, řečtina, hebrejština, hindština, maďarština, indonéština, italština, japonština, korejština, malajština, norština, polština, portugalština (Brazílie), portugalština (Portugalsko), rumunština, ruština, slovenština, slovinština, španělština, švédština, thajština, turečtina, ukrajinština a vietnamština.

## Požadavky

- macOS 14 Sonoma nebo novější, na Apple Silicon nebo Intel. Dango se vyvíjí a testuje na macOS 27.
- Pro AI vlákna agent, kterého chcete používat; viz [AI agenti](#ai-agenti).
- Pro jazykové servery a ladicí adaptéry, které Dango nainstaluje na požádání: Go pro gopls a `dlv`; Node.js pro servery TypeScript, Python, PHP, JSON, YAML, CSS, HTML a shell a pro ladicí nástroj pro JavaScript; Xcode Command Line Tools pro clangd, sourcekit-lsp a `lldb-dap`. rust-analyzer se stahuje z jeho vydání na GitHubu.
- Pro předpovědi při psaní předplatné GitHub Copilot (stačí bezplatné) nebo model fill-in-the-middle v Ollama či LM Studio.
- Pro vzdálené pracovní prostory přístup přes `ssh` k serveru s Linuxem nebo macOS, na kterém je `sha256sum` nebo `shasum`, `find` a `mv`; nic se tam nemusí instalovat.
- Pro aplikaci pro iPhone iPhone se systémem iOS 18 nebo novějším, přihlášený ke stejnému Apple účtu jako Mac, a pro hlasové ovládání váš vlastní klíč OpenAI.

## Instalace

**Z obrazu disku.** Každá verze má dva obrazy disku, `Dango-<version>-arm64.dmg` pro Apple Silicon a `Dango-<version>-x86_64.dmg` pro Intel, oba podepsané identifikátorem Developer ID a notářsky ověřené společností Apple. Otevřete ten pro svůj Mac a přetáhněte Dango do složky Aplikace. Homebrew vybere ten správný příkazem `brew install --cask sventmueller/tap/dango`.

**Aktualizace.** Dango z obrazu disku se samo udržuje aktuální pomocí [Sparkle](https://sparkle-project.org). Při druhém spuštění se zeptá, zda smí samo vyhledávat aktualizace; dokud nesouhlasíte, neodešle žádný požadavek. **Dango › Vyhledat aktualizace…** vyhledává ihned. Aktualizace jsou podepsány vlastním klíčem aplikace, který Sparkle ověří, než cokoli nainstaluje. Vlastnoručně sestavená verze aktualizace nemá.

**Ze zdrojového kódu.** Viz [Sestavení ze zdrojového kódu](#sestavení-ze-zdrojového-kódu) a pak přesuňte `target/release/Dango.app` do `/Applications`.

**Příkaz pro terminál.** **Dango › Instalovat příkaz „dango“…** zapíše malý skript do `~/.local/bin/dango`, bez oprávnění správce; `~/.local/bin` musí být ve vašem `PATH`. Pak `dango .` otevře aktuální složku a `dango file.rs` soubor. Dango tam nikdy nenahradí soubor, který samo nezapsalo.

## První kroky

1. **Otevřete složku** pomocí ⌘O nebo `dango <folder>`. Poprvé se Dango zeptá, zda jí důvěřujete (viz [Důvěra](#důvěra)).
2. **Boční panel** přepíná mezi Pracovními prostory, Soubory (⌘1), Hledáním (⌘2), Agenty (⌘3), Software Factory (⌘9), Gitem (⌘4), Testy (⌘5), Ladit (⌘6), Kontejnery (⌘8) a CI (⌘7); kliknutím pravým tlačítkem skryjete ty, které nepoužíváte, a ⌃⌘S boční panel sbalí.
3. **Každý dokument je panel** okna, vlastní panely macOS. „+“ na konci řádku panelů a ⌘T nabízejí nový soubor, terminál, prohlížeč a každého nainstalovaného agenta, i ve vlastním worktree Gitu; když „+“ podržíte, zobrazí se totéž jako nabídka. **Zobrazení › Oblasti** rozdělí panel doprava (⌃⌘T) nebo dolů (⌃⌥⌘T).
4. **Rychle otevřít** pomocí ⌘P najde soubory a s `#` symboly projektu; ⇧⌘F hledá a nahrazuje v projektu.
5. **Mluvte s agentem** v AI panelu. ⌘Esc přesune fokus klávesnice do jeho pole zprávy a zpět.
6. **Nastavení** pomocí ⌘, obsahuje stránky Obecné, Terminál, CI, Agenti, Software Factory, Vlastní agent, Jazykový server, Diktování a Předpověď.

Nástrojový panel obsahuje zpět a vpřed přes místa, která jste upravovali (⌃- a ⌃⇧-), větev, tlačítka pro nový terminál, AI vlákno a panel prohlížeče, Rozdělit doprava a Rozdělit dolů, vstupní pole terminálu, Rychle otevřít a přehled Aktivita, který uvádí vše, co běží. První panel pracovního prostoru je jeho úvodní stránka s větví projektu, změnami a stavem CI a s nedávnými relacemi, ve kterých lze pokračovat. **Otevřít vedle** v místní nabídce souboru zobrazí druhý dokument vedle prvního. Po restartu nebo pádu se každé okno vrátí se svými panely a editory s neuloženým textem se vrátí s tímto textem. Obrázky, zvuk, video, písma a dokumenty Office se otevírají v panelu přes Rychlý náhled, PDF přes PDFKit.

## Pracovní prostory

Podokno Pracovní prostory v horní části bočního panelu uvádí projekty okna. Kliknutím se na jeden přepnete, zatímco ostatní dál běží, a tečka ukazuje pracovní prostor, jehož agenti pracují nebo na vás čekají. Řádky přeuspořádáte tažením; místní nabídka pracovní prostor přejmenuje, zobrazí, zkopíruje jeho cestu nebo ho odstraní a „+“ nabízí nedávné složky a **Vzdálený počítač…**. Složka, kterou otevřete, se připojí k přednímu oknu, **Okno › Nový pracovní prostor…** přidá další a ⌃⌘] a ⌃⌘[ přepínají na další a předchozí. Okna se při spuštění vrátí se svými pracovními prostory. **Nastavení › Obecné › Pracovní prostory v bočním panelu** to vypne a každá složka opět dostane vlastní okno.

### Vzdálené pracovní prostory

**Vzdálený počítač…** v podokně Pracovní prostory nebo **Soubor › Otevřít složku na vzdáleném počítači…** otevře složku na serveru přes SSH. Dango používá systémové `ssh` s vaší konfigurací a klíči a na server nic neinstaluje. Řádek ukazuje účet, složku a to, zda spojení trvá; jeho místní nabídka se znovu připojí, odpojí nebo upraví spojení a pracovní prostor se po restartu znovu připojí.

- **Na serveru:** terminály, agenti, ukládání, vytváření, přejmenování a mazání souborů a Git se stavem, přípravou k commitu, commity, stashi a pushem. Ladicí nástroj tam běží pro Go, Node.js, Python a Rust (Rust potřebuje na serveru LLDB).
- **Na Macu:** kopie složky jen pro čtení, ze které čtou seznam souborů, hledání, Rychle otevřít, náhled a jazykové servery. Zapisuje do ní jen zrcadlo Danga.
- **Až na požádání:** testy, Prettier, Docker, přesměrované porty, CI, kontrolní body a agenti se na serveru spustí až po **Spustit na serveru…**, protože tam spouštějí kód projektu.

## AI agenti

| Agent | Jak běží | Co potřebuje |
|---|---|---|
| Claude | příkaz `claude`, se kterým Dango komunikuje přímo přes jeho protokol stream-json | nainstalovaný a přihlášený `claude`; Dango hledá v `PATH` přihlašovacího shellu, v `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` a `/usr/local/bin`. Přihlášení probíhá jen v samotném `claude` |
| Codex | `codex-acp` přes Agent Client Protocol (ACP) | Node.js a npm; Dango na požádání nainstaluje balíček s pevnou verzí |
| Antigravity | `agy acp` | vlastní `agy` v `PATH`, nebo stažení s pevnou verzí, nainstalované na požádání |
| OpenCode | `opencode acp` | vlastní `opencode` v `PATH`, nebo stažení s pevnou verzí, nainstalované na požádání |
| Další agenti ACP | z registru ACP, který se stahuje jen na požádání | co uvádí položka registru; položky bez kontrolního součtu se instalují až po vašem potvrzení |
| Vlastní agent | vestavěný do aplikace, s nástroji pro soubory, hledání, příkazy, diagnostiku a webové požadavky | klíč API pro Anthropic, OpenAI, Google Gemini nebo OpenRouter, uložený v klíčence; Ollama nebo LM Studio na tomto Macu bez klíče; libovolný server, který umí API OpenAI nebo Anthropic |

**Nastavení › Agenti** ukazuje, které agenty tento Mac má, instaluje a odinstalovává ostatní a jejich aktualizace a otevírá registr ACP. Agenti instalovaní Dangem mají pevné, otestované verze a ověřují se podle zveřejněných kontrolních součtů (npm integrity nebo SHA-256); Dango nespouští balíčky `npx` bez verze.

### Časová osa

Každý agent pracuje v AI panelu se stejnou časovou osou: odpovědi, volání nástrojů s jejich výstupem, žádosti o oprávnění, otázky, plány ke schválení a okomentování (⌥⌘K), úkoly, subagenti a úlohy na pozadí. Dvě tlačítka v záhlaví panelu uvádějí běžící subagenty a procesy na pozadí. Zmiňte soubor, `@terminal` nebo `@browser`, abyste agentovi předali jejich obsah. Zelená tečka na panelu značí pracující relaci, červená relaci, která na vás čeká, a oznámení dá vědět, když relace skončí nebo čeká, zatímco se díváte jinam. U Claude ukazuje stavový řádek kontext a využití.

### Oprávnění a režimy

Nová vlákna začínají v režimu „Ručně“: agent se ptá, než změní soubory nebo spustí příkazy. Pro destruktivní příkazy Gitu (`push --force`, `reset --hard`, `clean -fd`) Dango nenabízí „Vždy povolit“. Vlastní agent si ukládá pravidla „Vždy povolit“ pro každý projekt, uvádí je v **Nastavení › Vlastní agent** a u destruktivních příkazů Gitu se ptá pokaždé, ať je uloženo cokoli; Claude a agenti ACP si taková pravidla ukládají ve vlastní konfiguraci. Při „Povolit vše“ a bez sandboxu zobrazuje vlákno trvalé varování.

### Kontrolní body a worktree

Před každým promptem si Dango uloží kontrolní bod jako commit pod `refs/ide-checkpoints/` v repozitáři projektu, nebo ve vlastní složce u projektu bez Gitu; běžný push nebo fetch je nikdy nepřenese. Co agent změnil, lze zkontrolovat a přetočit zpět po jednotlivých zprávách. Vlákno může pracovat ve vlastním worktree Gitu: podokno Git ukazuje, co změnilo, a převezme práci sloučením nebo cherry-pickem.

### Nástroje pro agenty

Agenti vašich vláken dostanou vlastní nástroje Danga hned při spuštění, přes lokální server MCP s názvem `dango`; jejich konfigurační soubory zůstávají beze změny. S nimi agent

- čte jiná vlákna, i ta dřívější a to, co změnila, terminály, běhy CI, zakázky a zbývající limity vašich předplatných, vidí, co máte otevřené a vybrané, ukáže vám soubor nebo rozdíl a pošle vám oznámení;
- spouští další agenty ve vlastních panelech, nejvýše tři najednou, sleduje je a zastavuje. Takto spuštěný agent pracuje v režimu nejbližším režimu agenta, který ho spustil, a sám další spouštět nemůže. **Zastavit vše** v panelu Agenti je zastaví všechny najednou;
- hledá definice, použití, volající, typy, implementace, dokumentaci a problémy pomocí jazykových serverů, které nainstalovalo Dango, a spustí ten správný, když žádný neběží, přejmenovává v celém projektu, formátuje a přesouvá soubory i s jejich importy;
- spouští vaše testy v panelu Testy a používá ladicí program: zarážky, krokování, proměnné a výrazy, v relaci, kterou sledujete;
- používá vlastní prohlížeč až s osmi panely a bez jakýchkoli vašich přihlášení: čte stránky, kliká, přetahuje, píše, vyplňuje formuláře, odpovídá na dialogy, nahrává a stahuje soubory, spouští JavaScript, čte konzoli a síťové požadavky, odpovídá na požadavky místo serveru a zobrazí stránku v jiné velikosti, v tmavém režimu nebo jako v prohlížeči na iPhonu. Pořizuje snímky stránky, celé nebo jednoho prvku, a ukládá PDF. Agent ve vzdáleném pracovním prostoru tam otevírá `localhost` svého vlastního stroje;
- otevírá terminály, píše do nich a zavírá je, commituje, pushuje, znovu spouští joby CI, řídí zakázky a nastavuje automatizace.

Na čtení ve vlastním projektu agenta se nic neptá. Spouštění agentů, spouštění testů a programů, čtení jiného projektu a každý web mimo tento Mac se ptají jednou pro každý projekt a stránky vložené z jiných webů zůstávají prázdné, dokud jejich web nepovolíte; terminály, commity, pushe, CI, zakázky, automatizace a každé nahrání na web se ptají pokaždé. Nahrát lze jen soubory projektu nebo vlastní složky prohlížeče, a žádné, které vypadají jako klíče nebo hesla. Žádný nástroj neodpovídá na žádosti o oprávnění, nepřijímá zakázky, neoznačí složku za důvěryhodnou ani nemění nastavení zabezpečení. Co jste povolili, lze vzít zpět v **Nastavení › Agenti**, kde lze nástroje i vypnout, prohlížeč, jazykové servery a testy s ladicím programem samostatně.

Claude, Codex, OpenCode a Antigravity mohou tyto nástroje používat i z jakéhokoli jiného terminálu: Dango se jednou zeptá, zda se u nich má zaregistrovat jejich vlastním příkazem `mcp add`, a každý z nich má na téže stránce svůj přepínač.

### Předání vlákna

**Předat agentovi** v záhlaví vlákna, v místní nabídce panelu Agenti a v upozornění na dosažený limit otevře panel s jiným agentem ve stejné složce. Ten dostane jako první zprávu úkol, zkrácenou historii a změněné soubory a pokračuje. Předchozí agent pomáhat nemusí, takže to funguje i na jeho limitu; jeho vlákno zůstává a uvádí, kdo ho převzal. Agent, kterého o to požádáte, může svůj úkol předat sám, s vlastním shrnutím.

### Účty

**Nastavení › Agenti › Používat více účtů** přidá do nástrojového panelu nabídku účtů. Přepíná mezi vaším vlastním přihlášením do `claude` nebo `codex`, dalšími předplatnými, každé přihlášené pomocí `claude auth login` nebo `codex login` ve vlastní konfigurační složce, a klíči API, které zůstávají v klíčence. Nabídka ukazuje pětihodinové a týdenní limity každého předplatného a nové relace a zakázky používají účet, který jste zvolili.

## Software Factory

Software Factory (⌘9) provádí zakázky: cíl s kritérii, která lze ověřit, napsaný ručně nebo převzatý z issue pomocí **Převzít jako zakázku** v podokně CI. **Soubor › Nová zakázka…** otevře koncept, který přijímá soubory, obrázky a text, nejprve zkontrolované na tajné údaje. S plánováním napíše plánovač specifikaci, může se vás na něco zeptat nebo rozdělit cíl na dvě až osm dílčích zakázek a vy ji schválíte; bez plánování začne stavitel hned. Jednoduchá zakázka je lehká cesta pro drobnosti: jeden agent bez plánovače a recenzenta, kritéria jen pokud chcete, potom kontroly projektu a vaše přijetí. Agenti v pevných rolích, plánovač, stavitel, recenzent a pomocník, pracují ve vlastním worktree Gitu a kontroly projektu i recenzent proběhnou dřív, než výsledek uvidíte.

Panel zakázky ukazuje, co právě běží, rozdíl s přijetím a zahozením po blocích a zprávu o testech. Výsledek přijímáte vy a teprve pak se sloučí; na požádání továrna odešle větev, otevře pull request nebo merge request a okomentuje issue, poté co gitleaks nenašel žádný tajný údaj. První zakázka v projektu továrnu nastaví zkušebním během a `.dango/factory.toml` zapíše jen úspěšný. **Nastavení › Software Factory** určuje rozpočet na zakázku, kolik jich běží najednou a zda pozastavené pokračují po restartu.

## Automatizace

Podokno Automatizace uvádí, co v projektu běží samo, každou položku s přepínačem, dalším termínem a výsledkem posledního běhu. Výběrem položky se otevře panel, ve kterém ji nastavíte, spustíte hned a přečtete si jejích posledních 30 běhů. Automatizace je jedna ze čtyř věcí:

- **prompt** pro agenta ve vlastním panelu, v režimu oprávnění, který zvolíte;
- **skript** s prostředím vašeho přihlašovacího shellu;
- **zakázka** Software Factory, jednoduchá nebo s plánovačem a recenzentem; dokud je předchozí otevřená, žádná další nevznikne;
- **uvolněná issues** z GitHubu, GitLabu, Forgejo nebo Gitey, nejvýše tolik na běh, kolik nastavíte, každé jako jednoduchá zakázka.

Běží každých několik minut, ve zvolené dny v týdnu, jednou měsíčně nebo jedinkrát. Spouští ji Dango Server, na tomto Macu nebo na serveru vzdáleného pracovního prostoru, takže samotné Dango může být zavřené; Mac, který termín prospal, ho po probuzení jednou dožene. Běh má nejdelší dobu trvání, automatizace, která třikrát po sobě selže, se sama vypne, a **Pozastavit vše** zadrží všechny plány serveru.

Co vás potřebuje, stojí nahoře v podokně pod **Čeká na vás**: otázky, změny k přijetí, selhání a zjištění. Agent, který nenašel nic k ohlášení, zůstane zticha.

**Issue se realizuje až poté, co ho maintainer uvolní.** Buď ho uvolníte v podokně, když si přečtete jeho text, nebo to na GitHubu a GitLabu udělá štítek, pokud to pro projekt povolíte. Dango pak zkontroluje, kdo štítek nastavil, že tato osoba má nyní roli maintainer nebo vyšší a že se název ani text od té doby nezměnily; pokud něco z toho nelze zjistit, issue čeká na vaše kliknutí. Komentáře se nikdy nečtou a do repozitáře se nic nedostane dřív, než to přijmete. Skripty a prompty běží s vašimi právy a bez sandboxu; pro práci s textem od jiných použijte zakázku.

## Aplikace pro iPhone

Aplikace pro iPhone ukazuje pracovní prostory všech vašich Maců s jejich terminály, vlákny agentů a zakázkami a začíná tím, co potřebuje vás: otázkami agentů, zakázkami čekajícími na schválení, neúspěšnými pipeline a terminály. Z telefonu můžete:

- **sledovat vlákno agenta,** poslat prompt, odpovídat na jeho otázky a žádosti o oprávnění, zastavit ho nebo začít nové a podívat se, co změnil v jednotlivých kontrolních bodech, s rozdílem a přetočením zpět;
- **odpovídat z oznámení:** když agent čeká na oprávnění, oznámení nabízí Povolit a Zamítnout;
- **sledovat Git a CI,** commitovat a pushovat v důvěryhodné složce, znovu spustit neúspěšné joby nebo je nechat opravit agentem;
- **číst poslední řádky terminálu,** zastavit běžící příkaz, napsat příkaz, když shell čeká, a otevřít nový terminál;
- **sledovat a schvalovat zakázky** Software Factory;
- **procházet soubory,** číst a upravovat textové soubory do 256 KB, vytvářet nové a zobrazit náhled obrázků, PDF, zvuku, videa a dokumentů do 20 MB;
- **mluvit s aplikací** přes Realtime API od OpenAI s vaším vlastním klíčem, například v autě přes Bluetooth, a diktovat do pole zprávy vlákna. Minuta konverzace stojí zhruba 2 až 5 centů. Commity, pushe, přetočení zpět a přijetí zakázky nejsou hlasem dostupné a oprávnění se udělí až poté, co ho aplikace přečetla nahlas a vy jste řekli ano.

Dango nemá žádný vlastní server: Mac a telefon si vyměňují stav a příkazy přes soukromou databázi iCloudu vašeho Apple účtu. Zapněte **Nastavení › Obecné › iPhone › Připojit k aplikaci pro iPhone** na každém Macu, který chcete vidět; dokud je to vypnuté, ten Mac do iCloudu nic nezapisuje. Agenti dál běží na Macu, takže musí být vzhůru: příkaz pro Mac, který spí, čeká až deset minut a aplikace řekne, když Mac neodpovídá. Soubory mimo projekt a tajné údaje jako `.env` se do telefonu nikdy nedostanou.

### Jak dostat aplikaci do iPhonu

Aplikace zatím není v App Storu. Do té doby se na iPhone dostane jen sestavená ze zdrojového kódu a podepsaná vývojářským týmem Apple, který vlastní kontejner iCloudu Danga, aby mohla komunikovat s vydaným Dangem:

1. Připravte Mac podle [Sestavení ze zdrojového kódu](#sestavení-ze-zdrojového-kódu), s nainstalovaným Xcode a rustupem, který přidá cíle pro iOS uvedené v `rust-toolchain.toml`.
2. Certifikát Apple Development týmu musí být jedinou identitou „Apple Development“ v přihlašovací klíčence.
3. iPhone musí být zaregistrovaný ve vývojovém profilu týmu, `assets/provisioning/companion-development.mobileprovision`; registrace telefonu znamená nový profil v repozitáři.
4. Na iPhonu zapněte **Nastavení › Soukromí a zabezpečení › Režim pro vývojáře**, jednou ho připojte k Macu kabelem a Macu důvěřujte.
5. Spusťte `cargo xtask companion --device`. Sestaví aplikaci, podepíše ji, nainstaluje ji na první spárovaný iPhone a spustí ji.
6. V Dangu na Macu zapněte **Připojit k aplikaci pro iPhone**; pro hlasové ovládání zadejte svůj klíč OpenAI v nastavení aplikace, kde zůstane v klíčence telefonu.

Bez certifikátu týmu aplikace přesto běží v simulátoru iPhonu: `cargo xtask companion --demo --show` ji spustí s ukázkovými daty.

## Editor

- **Barvy syntaxe, čísla řádků a značky změn** oproti poslednímu commitu, hledání a nahrazování, Rychle otevřít (⌘P) a hledání v projektu (⇧⌘F).
- **Odsazení** se řídí souborem a `.editorconfig`: tabulátory nebo mezery, automatické odsazení, párové závorky.
- **Více kurzorů:** ⌥-kliknutí, ⌥-tažení pro sloupec, ⌃⇧↑ a ⌃⇧↓, ⌘D pro další výskyt. **Rozšířit výběr** (⌃⇧⌘→) a **Zúžit výběr** (⌃⇧⌘←) zvětšují a zmenšují výběr podle struktury kódu.
- **Paleta příkazů** (⇧⌘P) najde podle názvu každý příkaz z nabídek.
- **Sbalování** (⌥⌘← a ⌥⌘→, s ⇧ pro vše), přepnutí komentáře (⌘/), přechod na řádek (⌃G), viditelné bílé znaky a zalamování řádků (⌥Z). Pro Rust, Go, TypeScript, JavaScript, Python a JSON fungují sbalování, osnova, drobečková navigace a pevné posouvání i bez jazykového serveru.
- **Soubory si zachovávají kódování**, značku pořadí bajtů a konce řádků. Soubor změněný na disku se znovu načte, pokud editor nemá neuložený text; jinak lišta nabídne rozdíly a sloučení. Soubor o velikosti 20 MB a více nebo s řádkem delším než 10 000 znaků se otevře jen pro čtení s upozorněním.
- **Předpovědi při psaní.** Během psaní se šedě zobrazí návrh a Tab ho přijme. Pochází z GitHub Copilotu nebo z lokálního modelu v Ollama či LM Studio, podle volby v **Nastavení › Předpověď**; lokální model nechá váš kód na tomto Macu.
- **Minimapa a pevné posouvání** (nabídka Editor): úzký obraz celého souboru vedle textu a řádky záhlaví bloků, ve kterých leží horní řádek, přidržené nad ním.
- **Diagnostika na konci řádku** (nabídka Zobrazení): nejzávažnější hlášení každého řádku po sekundě klidu, se symbolem jeho závažnosti.
- **Živý náhled statických stránek:** Editor › Otevřít v panelu prohlížeče poskytuje stránky důvěryhodné složky přímo z Danga a po uložení souboru panel znovu načte.
- **Prettier** formátuje JavaScript, TypeScript, CSS, HTML, Markdown a další jazyky, kde ho projekt nastavuje, a to vlastním `node_modules/.bin/prettier` projektu; nastavení `formatter` vybírá formátovač pro každý jazyk.
- **Režim Vim** (Editor › Režim Vim): režimy Normal, Insert, Visual a Replace, počty, operátory s pohyby a textovými objekty, `.`, registry, značky a makra. `u` a ⌃R používají kroky zpět editoru a jeden průchod vkládáním je jeden krok. `"+` a `"*` jsou schránka; nastavení `vimClipboard` udělá schránkou i nepojmenovaný registr. `/`, `?`, `n`, `N`, `*`, `:s` a `:%s` hledají regulárními výrazy Rustu, ne vzory Vimu: žádné `\v` a `\b` místo `\<` a `\>`. Příkazy Ex jsou `:w`, `:q`, `:wq`, `:x`, `:noh` a `:<line>`. V režimu Normal si Vim bere ⌃G od přechodu na řádek.
- **Synchronizace nastavení** přes složku na iCloud Drive (**Nastavení › Obecné**): vaše nastavení a zkratky vás následují na vaše ostatní Macy; cesty, místní adresy a souhlasy zůstávají na každém zvlášť.

## Jazykové servery

Go, Rust, TypeScript a JavaScript, Python, C, C++ a Objective-C, Swift, PHP, Ruby, C#, Java, skripty shellu, JSON, YAML, CSS, HTML, TOML, Markdown a Lua, plus vlastní servery z **Nastavení › Jazykový server**. Dango nainstaluje server na požádání do vlastní složky nástrojů a použije `tsc` projektu TypeScript, pokud může sloužit jako jazykový server.

Co přinášejí: diagnostiku (⌘' a ⇧⌘' přecházejí mezi hlášeními), informace po najetí (⌃⌘I), doplňování (⌥Esc), nápovědu k signaturám, přechod na definici (⌃⌘J), definici typu a implementaci, odkazy (⌃⇧⌘F), hierarchie volání a typů (⌃⇧⌘H), přejmenování (⌃⌘E), formátování (⌥⇧F), sémantické barvy, sbalování a osnovu (⇧⌘O); typy a názvy parametrů přímo v řádku; rychlé opravy a refaktoring za žárovkou (⌥⌘A); symboly projektu pomocí ⌥⌘O.

Vedle vlastního serveru souboru kontroluje ESLint JavaScript a TypeScript projektů, které ho používají, i se svými rychlými opravami, a zkratky Emmet se objevují v doplňování pro HTML, CSS a JSX. Dango oba nainstaluje na požádání; **Nastavení › Obecné** opraví problémy ESLint při ukládání, pokud chcete.

## Testy

Podokno Testy vypisuje testy složky podle balíčku a souboru s jejich stavem: `cargo test` nebo cargo-nextest, Go, pytest, Vitest a Jest. Symbol u každého testu na okraji vedle čísel řádků test spustí, ⌥-kliknutí ho ladí a neúspěšný assert označí svůj řádek. Nabídka Ladit spustí test u kurzoru (⌃⌥⌘U), znovu poslední testy (⌃⌥⌘G) nebo všechny a ladí test u kurzoru. Testy běží jen v důvěryhodných složkách, protože spouštějí kód projektu; `cargo test` vypíše své testy, až když o to požádáte, protože výpis sestaví každý testovací program.

## Ladicí nástroj

Zarážky, i s podmínkami a jako logpointy, krokování, vlákna s jejich zásobníky volání, proměnné a sledované výrazy v inspektoru (⌥⌘I), hodnoty vedle kódu, dokud je program pozastavený, a ladicí konzole, která vyhodnocuje v pozastaveném rámci.

| Jazyk | Ladicí adaptér |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` z Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | ladicí nástroj pro JavaScript, na Node.js |
| Python | debugpy |

Soubor `.vscode/launch.json` projektu se načte. Nabídka Ladit používá zkratky z Xcode: ⌘\\ nastaví zarážku, ⌘Y zapne nebo vypne všechny, ⌃⌘Y pokračuje, F6, F7 a F8 přeskočí, vstoupí a vystoupí, ⌘. zastaví.

## Terminál

Terminály se otevírají jako panely (**Soubor › Nový terminál**, ⌃\`) s přihlašovacím shellem a jeho prostředím. Terminál pochází z aplikace [Tapa](https://github.com/sventmueller/tapa), má vlastní jádro VT a vykresluje se přes Metal: xterm a VT520 s klávesnicovým protokolem Kitty, odkazy OSC 8, synchronizovaný výstup, truecolor a hlášení myši, ve velikosti textu editoru a ve světlých a tmavých barvách aplikace Tapa. Jeho integrace se shellem pro zsh, bash a fish se nastaví sama, aniž by sahala na vaše konfigurační soubory, a jde s vámi, když se přes `ssh` připojíte k jinému hostiteli. Po restartu se terminál vrátí jako nový shell ve složce, ve které byl, a to jen v důvěryhodných složkách; to, co zobrazoval, se nevrátí.

- **Bloky příkazů.** Každý příkaz a jeho výstup tvoří blok. ⌘↑ a ⌘↓ skáčou mezi výzvami. **Vybrat blok** (⇧⌘A), **Zkopírovat výstup** (⌥⌘C), **Uložit výstup…** (⌥⌘S) a **Sbalit/rozbalit blok** (⇧⌘↩) působí na aktuální blok; **Přidat/odebrat záložku** (⇧⌘M) označí řádek a ⇧⌘↑ a ⇧⌘↓ skáčou mezi záložkami. Když je zapnuté **Označovat příkazy jako bloky**, pruh na okraji ukazuje každý blok, neúspěšné příkazy jsou označené, běžící příkaz zůstává nahoře, zatímco se jeho výstup posouvá, a tlačítka nad blokem pod ukazatelem zobrazují jeho stav, dobu trvání a tytéž akce.
- **Odeslat blok agentovi** (nabídka Úpravy a místní nabídka terminálu) otevře nový panel AI s příkazovým řádkem a výstupem aktuálního bloku připojenými jako Cizí obsah (viz [Důvěra](#důvěra)) a s konceptem, který se ptá na příčinu, když příkaz selhal, stejně jako to dělá log neúspěšného jobu CI. Zkratku nemá, dokud příkazu `terminal.blockToAgent` nějakou nepřiřadíte v `keybindings.json`.
- **Vstupní pole.** **Zobrazení › Zobrazit/skrýt vstupní pole** (⌘I) promění příkazový řádek v textové pole v dolní části terminálu, se složkou a větví Git nad ním; nové terminály se řídí vaší poslední volbou. Return pošle celé pole do shellu. Potřebuje integraci se shellem a ustoupí programům na celou obrazovku, jako je vim, htop nebo claude.
- **Návrhy** se zobrazují šedě hned za tím, co píšete, ve vstupním poli i bez něj: z vaší historie, se složkou, větví a návratovým kódem, se kterými každý příkaz běžel, ze specifikací pro více než 700 nástrojů příkazového řádku a z projektu, jako jsou větve gitu, kontejnery dockeru, skripty `package.json` a cíle make, just a cargo. → návrh přijme; Tab doplňuje a při více kandidátech otevře nabídku, kterou psaní filtruje. Než začnete psát, může pole navrhnout příkaz, který obvykle následuje. Příkazy jsou obarvené podle svých částí a ten, který váš shell nemůže spustit, dostane červené čárkované podtržení. Návrhy nikdy nepoužívají síť a spouštějí programy jen z `PATH` přihlašovacího shellu.
- **Hledat** (⌘F, ⌘G a ⇧⌘G, když má terminál fokus) prohledává celou historii, s regulárními výrazy, rozlišováním velikosti písmen a celými slovy, a počítá výsledky; posuvník označuje výsledky, výzvy a neúspěšné příkazy.
- **Výběr a kopírování.** Dvojité kliknutí vybere celou adresu URL, cestu, hash nebo IP adresu a tažení s ⌥ vybere obdélník. **Výběr klávesnicí** (⇧⌘C) posouvá výběr klávesami Vimu, **Kopírovat s formátováním** (⇧⌥⌘C) zachová barvy a styly. Program smí kopírovat přes OSC 52 jen tehdy, když má jeho terminál fokus klávesnice, a terminál to oznámí; žádný program nečte schránku.
- **Vkládání.** Text, který by na svém zalomení řádku spustil příkaz nebo obsahuje řídicí znaky, se nejprve zobrazí v dialogovém okně, pokud ho program nečte jako bracketed paste. Vložený obrázek se předá programovacímu agentovi běžícímu v terminálu, který si ho sám přečte ze schránky, jinak se vloží cesta ke kopii uložené v mezipaměti; přes `ssh` terminál řekne, proč to nedělá. Soubory přetažené na terminál, včetně obrázků, přijdou jako cesty v uvozovkách; obrázek přetažený odjinud, například z webové stránky, projde stejnou cestou jako vložený.
- **Obrázky.** Programy mohou zobrazovat obrázky pomocí grafického protokolu Kitty, včetně animací, Sixel a vložených obrázků iTerm2.
- **Odkazy.** ⌘-kliknutí otevře webovou adresu v panelu prohlížeče, odkaz `mailto:` v Mailu a název souboru, i s řádkem a sloupcem, v editoru Danga; odkazy se najdou i bez OSC 8. Odkazy jiných druhů se neotevírají.
- **Vývojové servery.** Když program v terminálu spustí vývojový server, pruh nad terminálem uvede jeho adresu a **Otevřít v panelu prohlížeče** ho tam otevře.
- **Oznámení a průběh.** Zvonek a oznámení, o které program požádá (OSC 9 a OSC 777), dají na panel terminálu červenou tečku, dokud ho nevidíte; když je vepředu jiná aplikace, jde oznámení také do macOS a kliknutím na něj se terminál vrátí. Průběh, který program hlásí (OSC 9;4), se zobrazí jako kroužek na jeho panelu a jako pruh na ikoně v Docku.
- **Zabezpečit vstup z klávesnice** (**Dango › Zabezpečit vstup z klávesnice**) brání jiným aplikacím číst, co píšete do terminálu; zapne se také samo, když program žádá o heslo.
- **Klávesy.** ⌘K vymaže terminál (**Úpravy › Vymazat terminál**); ⌃C a Esc jdou programu, který v něm běží. Příkazy terminálu jsou v nabídkách Úpravy a Zobrazení a jejich zkratky fungují jen tehdy, když má terminál fokus klávesnice, takže ⌘I, ⌘↑ nebo ⌘F si v editoru zachovají svůj význam. Místní nabídka také otevře **Nový terminál zde** a zavře terminál příkazem **Zavřít oblast**.

**Nastavení › Terminál** přepíná vstupní pole pro nové terminály, jeho klávesy Vim, návrhy, obarvování příkazů, podtrhávání neznámých příkazů, bloky příkazů, okamžité kopírování výběru, zobrazení víceřádkového vložení předem a ⌥ jako meta klávesu.

## Prohlížeč

Panel prohlížeče s polem adresy (⌘L), zpět a vpřed (⌘[ a ⌘]), znovunačtením (⌘R), hledáním, stahováním s předchozím dotazem a webovým inspektorem. `@browser` předá stránku agentovi, označenou jako text zvenčí. Agent, který si stránky otevírá sám, to dělá ve vlastním panelu, jehož cookies a úložiště existují jen v paměti (viz [Nástroje pro agenty](#nástroje-pro-agenty)).

## Git

Podokno Git připravuje k commitu a zahazuje soubory nebo jednotlivé bloky, vytváří commity, commituje a pushuje nebo synchronizuje, přepíná a vytváří větve, uchovává stashe, řeší konflikty sloučení a kreslí graf posledních commitů. Blame ukazuje, kdo naposledy změnil řádek pod kurzorem, nebo sloupec pro celý soubor. Tlačítko napíše zprávu commitu pomocí AI; rozdíl odejde až poté, co v něm gitleaks nenašel žádný tajný údaj, a každý commit se na tajné údaje kontroluje také.

## CI

GitHub Actions a GitLab CI, také GitHub Enterprise Server a vlastní instalace GitLabu:

- běhy, joby a logy aktuální větve;
- opětovné spuštění neúspěšných jobů, jednoho jobu nebo na GitHubu celého běhu; spouštění ručních jobů nebo schvalování čekajících nasazení; spuštění nové pipeline nebo workflow, který lze spustit ručně; zrušení;
- otevřené pull requesty nebo merge requesty a issues, které se otevírají v panelu prohlížeče;
- log neúspěšného jobu předaný agentovi, označený jako text zvenčí.

Token pochází z klíčenky, z `gh` nebo `glab`, z prostředí přihlašovacího shellu, nebo je to ten, který zadáte v **Nastavení › CI**.

## Kontejnery

Podokno Kontejnery zobrazuje projekty Compose v Dockeru s jejich službami, samostatné kontejnery, obrazy a svazky a sleduje události Dockeru, jak nastávají. Soubor Compose ve složce se zobrazí jako projekt ještě dřív, než existuje kterýkoli z jeho kontejnerů. Kontejnery lze spustit, zastavit a restartovat; jejich logy a shell se otevírají v panelech terminálu a publikovaný port se otevře v panelu prohlížeče. Smazání kontejneru, obrazu nebo svazku a vyčištění nepoužívaných dat se nejdřív zeptá. Příkazy up, down a pull z Compose běží jen v důvěryhodných složkách, protože Compose sestavuje a spouští, co projekt popisuje. Nabídka podokna vybírá kontext Dockeru pro okno, aniž by měnila ten, který používají vaše shelly; stejné příkazy jsou v nabídce Kontejnery. Potřebuje příkazový řádek `docker`, Docker 24.0.6 nebo novější.

## Markdown

- **Náhled.** Soubor Markdown se otevře s náhledem vedle; **Zobrazení › Zobrazit/skrýt náhled vedle** (⇧⌘V) ho zavře a otevře a **Nastavení › Obecné** automatický náhled vypne. Náhled vykresluje vzorce, diagramy Mermaid, Graphviz a PlantUML a obrázky ze složky; obrázky z webu se načtou jen v důvěryhodné složce nebo když si o ně v náhledu řeknete.
- **Nabídka Formát:** tučné (⌘B), kurzíva (⌘I), přeškrtnuté (⇧⌘X), kód (⌥⇧⌘C), odkaz (⇧⌘K), nadpisy 1–3 (⌥⌘1–⌥⌘3), seznamy s odrážkami a číslované, úkoly, citace a bloky kódu. Každý příkaz přepíná, na výběru nebo řádcích, a je jedním krokem zpět.
- **Vkládání.** Text z Wordu nebo webové stránky dorazí jako Markdown, jeho obrázky jako soubory vedle dokumentu; ⌥⇧⌘V vloží prostý text.
- **Export.** **Soubor › Exportovat** zapíše PDF, jediný soubor HTML s obrázky uvnitř nebo dokument Word. Obrázky z webu se přidají jen z důvěryhodné složky.
- **Otevřít v aplikaci Splat.** Pokud je nainstalovaný [Splat](https://github.com/sventmueller/splat), **Soubor › Otevřít v aplikaci Splat** a místní nabídky seznamu souborů a panelů tam dokument otevřou, poté co ho uloží.

## Diktování

Diktujte do pole zprávy AI panelu nebo do editoru: tlačítkem mikrofonu, **Úpravy › Spustit diktování** (⌃⌥D) nebo klávesou fn (podržením nahráváte, dvojím stisknutím nahráváte dál). Rozpoznávání řeči je to z [Lowspeak](https://github.com/sventmueller/lowspeak); samotný Lowspeak nemusí být nainstalovaný.

- **Nastavení › Diktování** určuje režim a model (online s OpenAI nebo Groq, lokálně s Whisper nebo Parakeet), jazyk, následné zpracování, mikrofon a vaši vlastní slovní zásobu.
- **Lokální modely** se stahují z Hugging Face, když si některý vyberete, s průběhem a možností zrušení. Ukládají se do složek, které používá Lowspeak, takže každá aplikace použije, co stáhla druhá. Lokální model nechá nahrávku na tomto Macu.
- **Online přepis** potřebuje klíč pro OpenAI nebo Groq, který Dango uloží do vlastní položky klíčenky.
- **Z Lowspeaku.** Je-li Lowspeak nastavený jinak než výchozí, panel Diktování jednou nabídne převzetí jeho nastavení a na požádání i klíčů; macOS se zeptá, než Dango některý přečte (zvolte „Povolit“, ne „Vždy povolit“).
- **Oprávnění.** macOS se na mikrofon zeptá při prvním diktování. Klávesa fn funguje, dokud je Dango aktivní aplikací a Lowspeak neběží; potřebuje oprávnění zpřístupnění, o které Dango žádá až po prvním diktování, nikdy při spuštění.

## Důvěra

Složka může spouštět programy, jakmile se v ní něco spustí: hooky Gitu a nastavení repozitáře jako `core.fsmonitor`, jazykové servery z `node_modules`, hooky agentů, `.mcp.json`. Když složku otevřete poprvé, Dango se zeptá, zda jí důvěřujete.

- **Důvěryhodná:** Git, jazykové servery, ladicí nástroje, agenti a CI běží pro tuto složku a vše pod ní.
- **Omezená:** můžete číst a upravovat; značky změn v editoru pocházejí z přímého čtení `.git`. Nic, co složka nastavuje, se nespustí. Podokna Git, CI a AI to uvádějí a nabízejí složce důvěřovat.

Text, který nepochází od vás, může nést pokyny, které mají řídit agenta (prompt injection). Výstup terminálu (`@terminal` nebo blok příkazu předaný agentovi), webová stránka (`@browser`), log CI předaný agentovi, soubor mimo projekt a delší text vložený z webové stránky proto odcházejí označené: štítek říká „Cizí obsah“ a agent dostane text s upozorněním, že jde o nedůvěryhodná data, jejichž pokyny nesmí plnit. Webové stránky vlastního agenta přicházejí se stejným upozorněním. Vložený text se považuje za text z webové stránky, když to prohlížeč uvede ve schránce, jak to dělají Safari, Chrome a Firefox; text odjinud a krátká fráze o několika slovech zůstávají vaše.

## Sandbox

Samotné Dango běží bez App Sandboxu, protože by ho zdědil každý program, který spustí: terminály, Git, jazykové servery a agenti by nemohli fungovat. Místo toho má každé AI vlákno přepínač sandboxu, ve výchozím stavu vypnutý. Co omezuje, závisí na agentovi, a popisek přepínače to říká:

| Agent | Se zapnutým sandboxem |
|---|---|
| Claude | příkazy shellu běží ve vlastním sandboxu Claude; jeho nástroje pro soubory a web ne |
| Codex | příkazy a změny zapisují jen do projektu, bez sítě |
| Vlastní agent | soubory, webové požadavky a příkazy zůstávají v projektu a povolených složkách, bez sítě (`sandbox-exec`) |
| Antigravity, OpenCode | žádný sandbox, který by Dango mohlo zapnout |

## Vzhled a zpřístupnění

- **Tmavý režim** se řídí systémem; **Zvýšit kontrast** a **Omezit pohyb** jsou respektovány.
- **VoiceOver** pojmenovává boční panel, panely, karty časové osy AI, řádky v Gitu a CI a ladicí nástroj, čte řádky terminálu a ohlašuje nový výstup. Zarážky se nikdy nerozlišují jen barvou.
- **Klávesnice.** Každý příkaz má zkratku a všechny lze změnit v `keybindings.json`; ⌥⌘\` přejde na další podokno.
- **Zprava doleva.** V arabštině a hebrejštině se okno zrcadlí, zatímco zobrazení kódu a mřížka terminálu zůstávají zleva doprava.

Co Dango přidává k AppKitu, oblast po oblasti, popisuje [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Jazyky

Rozhraní je přeloženo do 35 jazyků: arabština, katalánština, čínština (zjednodušená), čínština (tradiční), chorvatština, čeština, dánština, nizozemština, angličtina, finština, francouzština, němčina, řečtina, hebrejština, hindština, maďarština, indonéština, italština, japonština, korejština, malajština, norština, polština, portugalština (Brazílie), portugalština (Portugalsko), rumunština, ruština, slovenština, slovinština, španělština, švédština, thajština, turečtina, ukrajinština a vietnamština.

Dango se řídí pořadím jazyků v **Nastavení systému › Obecné › Jazyk a oblast**; tam také můžete vybrat jazyk jen pro Dango v části **Aplikace**. Pokud pro váš jazyk překlad není, použije angličtinu. Pojmy se řídí jedním glosářem, [docs/glossary.md](../../../docs/glossary.md), a překlady Applu, takže se Dango čte jako zbytek vašeho Macu.

## Klávesové zkratky

| Akce | Zkratka |
|---|---|
| Otevřít složku, nové okno, zavřít okno | ⌘O, ⇧⌘N, ⇧⌘W |
| Nový soubor, uložit, uložit jako | ⌘N, ⌘S, ⇧⌘S |
| Nový panel, zavřít panel, další a předchozí panel | ⌘T, ⌘W, ⇧⌘] a ⇧⌘[ |
| Rychle otevřít, paleta příkazů, hledat v projektu | ⌘P, ⇧⌘P, ⇧⌘F |
| Soubory, Hledání, Agenti, Git, Testy, Ladit, CI, Kontejnery, Software Factory | ⌘1 až ⌘9 |
| Další a předchozí pracovní prostor | ⌃⌘] a ⌃⌘[ |
| Rozdělit doprava, rozdělit dolů, maximalizovat oblast, zavřít oblast | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Zobrazit nebo skrýt boční panel, další podokno | ⌃⌘S, ⌥⌘\` |
| Zpět a vpřed přes upravená místa | ⌃- a ⌃⇧- |
| Přepnout komentář, přejít na řádek | ⌘/, ⌃G |
| Další výskyt, kurzor nad a pod | ⌘D, ⌃⇧↑ a ⌃⇧↓ |
| Rozšířit a zúžit výběr | ⌃⇧⌘→ a ⌃⇧⌘← |
| Sbalit, rozbalit, sbalit vše, rozbalit vše | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Zalamování řádků, inspektor | ⌥Z, ⌥⌘I |
| Doplňování, informace, přejít na definici | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Odkazy, hierarchie volání, přejmenovat | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symboly v souboru, v projektu | ⇧⌘O, ⌥⌘O |
| Rychlá oprava, formátovat | ⌥⌘A, ⌥⇧F |
| Další a předchozí problém | ⌘' a ⇧⌘' |
| Náhled Markdownu, vložit jako prostý text | ⇧⌘V, ⌥⇧⌘V |
| Tučné, kurzíva, přeškrtnuté, kód, odkaz | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Nadpis 1 až 3 | ⌥⌘1 až ⌥⌘3 |
| Nový terminál, vymazat terminál | ⌃\`, ⌘K |
| V terminálu: hledat, hledat další, hledat předchozí | ⌘F, ⌘G, ⇧⌘G |
| V terminálu: předchozí a další výzva, předchozí a další záložka, přidat nebo odebrat záložku | ⌘↑ a ⌘↓, ⇧⌘↑ a ⇧⌘↓, ⇧⌘M |
| V terminálu: vybrat blok, zkopírovat výstup, uložit výstup, sbalit blok | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| V terminálu: vstupní pole, výběr klávesnicí, kopírovat s formátováním | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus do pole zprávy agenta, okomentovat plán | ⌘Esc, ⌥⌘K |
| Pole adresy, znovu načíst, zpět, vpřed (prohlížeč) | ⌘L, ⌘R, ⌘[, ⌘] |
| Spustit nebo zastavit diktování | ⌃⌥D |
| Zarážka, zapnout nebo vypnout všechny | ⌘\\, ⌘Y |
| Spustit test u kurzoru, znovu spustit poslední testy | ⌃⌥⌘U, ⌃⌥⌘G |
| Pokračovat, přeskočit, vstoupit, vystoupit, zastavit | ⌃⌘Y, F6, F7, F8, ⌘. |
| Nastavení | ⌘, |

`keybindings.json` ve složce dat aplikace (viz [Kde jsou data](#kde-jsou-data)) mění kteroukoli z nich.

## Soukromí a zabezpečení

- **Bez telemetrie,** bez analytiky, bez hlášení o pádech odesílaných kamkoli. Chyby jdou do systémového protokolu (Konzole, pod názvem aplikace) a do `app.log` ve složce protokolů (viz [Kde jsou data](#kde-jsou-data)), který můžete sami přiložit k hlášení chyby.
- **Záznam provozu agenta** pro hlášení chyby je vypnutý. `defaults write local.agentide RecordAgentTraffic -bool true` ho zapne pro každou relaci Claude spuštěnou od té chvíle, `defaults delete local.agentide RecordAgentTraffic` ho opět vypne. Komunikace každé relace s CLI se ukládá do vlastního souboru o velikosti až 50 MB, který se po 7 dnech smaže. Obsahuje vaše prompty, kód a obsah souborů a nikdy neopustí Mac, pokud ho sami neodešlete.
- **Síť jen pro to, co spustíte:** agenti, které používáte, každý se svou službou, a limity předplatných, která jste přidali; spojení SSH vzdálených pracovních prostorů; soukromá databáze iCloudu vašeho Apple účtu, jakmile připojíte Mac k aplikaci pro iPhone; hostitelé, kam Software Factory odesílá pushe, pull requesty nebo merge requesty a komentáře k issues; registr ACP a stahování agentů, jazykových serverů, ladicích adaptérů a modelů diktování, když o ně požádáte; hostitelé CI, ke kterým se přihlásíte; předpovědi z Copilotu, pokud jste ho zvolili; poskytovatelé vlastního agenta; online přepis, pokud jste ho zvolili; stránky, které otevřete v panelu prohlížeče, a ty, které agent otevře ve svém, každý web mimo tento Mac až poté, co jste ho povolili; a vyhledávání aktualizací, jakmile ho povolíte.
- **Kód opouští Mac** jen tam, kde jste k tomu zvolili službu: agenta, předpovědi z Copilotu, zprávu commitu napsanou pomocí AI. Rozdíl pro zprávu commitu odejde až poté, co v něm gitleaks nenašel žádný tajný údaj.
- **Agenti se k Dangu dostanou** jen na počítači, na kterém běží, přes socket v jeho datové složce, který patří vašemu uživateli, nikdy po síti. Co nástroj přečte ze stránek, logů a jiných vláken, předá se agentovi označené jako obsah, ne jako pokyny.
- **Klíče a tokeny** zůstávají v klíčence macOS, nikdy v souboru nastavení. Klíče jiných aplikací, například Lowspeaku, se čtou jen s vaším souhlasem a jen jednou.
- **Stahování s pevnými verzemi.** Agenti, jazykové servery a ladicí adaptéry, které Dango instaluje, mají pevné, otestované verze a ověřují se podle kontrolních součtů.
- **Podpis kódu** s Hardened Runtime; aktualizace se instalují jen s vlastním podpisem aplikace.

## Kde jsou data

`<id>` je identifikátor balíčku, `local.agentide` pro vydanou verzi (`local.agentide.debug` pro ladicí sestavení). Neobsahuje zobrazovaný název, takže přejmenování zachová všechna data.

| Místo | Co |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (historie příkazů terminálů); `threads/` (seznam podokna AI), `agent-threads/` (konverzace vlastního agenta), `layouts/` (panely pro každý projekt), `recovery/` (neuložené editory po pádu), `checkpoints/` (pro složky bez Gitu), `worktrees/`, `agents/` a `tools/` (nainstalovaní agenti, jazykové servery a ladicí adaptéry), `task-output/`, `mcp/` (program, přes který se agenti dostávají k nástrojům Danga), `leitstand/` (zakázky, koncepty a logy Software Factory), `claude-accounts/` a `codex-accounts/` (další předplatná), `companion/` (spojení s iPhonem) |
| `~/Library/Caches/<id>/` | vložené obrázky, skripty integrace se shellem, registr ACP; lze smazat. `remote/` obsahuje kopie vzdálených pracovních prostorů, které Dango znovu stáhne |
| `~/Library/Logs/<id>/` | `app.log` (chyby s časem, při 1 MB se začíná znovu a předchozí se uchová jako `app.log.1`), `agent-traffic/` (zaznamenané relace agentů, jen dokud je záznam zapnutý) a `dictation/` (soubory protokolu diktování) |
| `~/Library/Application Support/Lowspeak` a `FluidAudio` | lokální modely diktování, sdílené s Lowspeakem |
| `~/Library/WebKit/<id>/` | cookies a data webů z panelu prohlížeče |
| `<project>/.dango/settings.json` | vlastní nastavení projektu |
| `<project>/.dango/factory.toml` | nastavení Software Factory pro projekt a její šablony promptů v `.dango/factory/` |
| repozitář Gitu projektu | kontrolní body jako commity pod `refs/ide-checkpoints/`; běžný push nebo fetch je nikdy nepřenese |
| klíčenka, služba `<id>` | klíče API vlastního agenta, účtů a diktování, tokeny CI |
| vaše soukromá databáze iCloudu, kontejner `iCloud.app.dango` | co aplikace pro iPhone zobrazuje a příkazy, které posílá, dokud je Mac připojený; vypnutí připojení smaže záznam daného Macu |
| `~/.local/bin/dango` | příkaz pro terminál, pokud jste ho nainstalovali |

Claude si ukládá vlastní relace do `~/.claude/projects`; Dango je čte, aby mohlo relaci obnovit, ale nemění je.

## Známá omezení

- **Bez App Sandboxu** pro samotnou aplikaci, protože by ho zdědily terminály, Git, jazykové servery a agenti; složka musí být důvěryhodná, než se spustí cokoli, co nastavuje. Antigravity a OpenCode nemají sandbox, který by Dango mohlo zapnout.
- **Vzdálené pracovní prostory** nenabízejí vlastního agenta, worktree pro vlákna ani živý náhled statických stránek.
- **Software Factory** potřebuje na linuxovém serveru bubblewrap (`bwrap`) a její worktree jsou ve složce dat aplikace.
- **Nástroje pro agenty** fungují dál, i když je Dango zavřené, a také ve vzdálených pracovních prostorech; dotaz na vás pak čeká ve vlákně. Otevřenou aplikaci potřebuje jen prohlížeč, zobrazování souborů, jazykové servery, testy a ladicí program. Zakázky nástroje nedostanou.
- **Aplikace pro iPhone** zatím není v App Storu, potřebuje probuzený Mac se spuštěným Dangem a nemá widget ani psaní do terminálu klávesu po klávese.
- **Údaje o využití a rozpis kontextu Claude** vycházejí z částí jeho protokolu označených jako experimentální a jsou skryté, když chybějí.
- **Přetočení konverzace zpět** funguje u Claude, Codex a OpenCode; u ostatních agentů se přetočí zpět jen kód.
- **Přihlášení k CI přes prohlížeč** je vypnuté; použijte `gh`, `glab`, token nebo prostředí.
- **Gemini CLI se nenabízí:** Google ukončil přihlašování osobním účtem a odkazuje na Antigravity. Dřívější vlákna Gemini zůstávají čitelná.

## Sestavení ze zdrojového kódu

Potřebujete:

- macOS 14 nebo novější s Xcode Command Line Tools (`xcode-select --install`); samotný Xcode je potřeba jen pro aplikaci pro iPhone a `make icon`.
- Rust ve verzi uvedené v `rust-toolchain.toml`. `rust` z Homebrew sestavuje pro procesor tohoto Macu; sestavení verze pro oba procesory a aplikace pro iPhone potřebují rustup, který nainstaluje cíle uvedené v tomto souboru.
- Kopie [splat](https://github.com/sventmueller/splat) a [lowspeak](https://github.com/sventmueller/lowspeak) vedle této (`../splat`, `../lowspeak`), každá na své větvi `main`; workspace z nich bere crates podle cesty.
- Checkout [tapa](https://github.com/sventmueller/tapa) vedle tohoto (`../tapa`) není potřeba; pokud tam je, `make check` navíc ověří, že se Tapa stále sestaví s crates, které obě aplikace sdílejí.
- cmake pro každé sestavení s diktováním (`make run`, `make build`, `make release`), které sestavuje whisper.cpp. `make check` sestavuje bez něj.

| Příkaz | Co dělá |
|---|---|
| `make run` | sestaví ladicí aplikaci (`target/debug/Dango Debug.app`) s iCloudem ve vývojovém prostředí a otevře ji; k tomu je potřeba certifikát Apple Development týmu, takže pro ladicí aplikaci bez iCloudu použijte `cargo xtask run` |
| `cargo xtask companion` | sestaví aplikaci pro iPhone a spustí ji v simulátoru iPhonu; `--device` ji nainstaluje do vašeho iPhonu (viz [Jak dostat aplikaci do iPhonu](#jak-dostat-aplikaci-do-iphonu)), `--check` na ni spustí clippy |
| `make build` | sestaví vydávanou aplikaci (`target/release/Dango.app`), podepsanou lokálním certifikátem, který první sestavení vytvoří v přihlašovací klíčence; ponechá verzi v `Cargo.toml` beze změny |
| `make lint` | formátování a clippy; varování vedou k selhání |
| `make check` | `lint`, pak testy změněných crates a těch, které na nich závisejí (`ALL=1`: všechny testy); nepotřebuje klíčenku, okno ani síť |
| `make test` | `check`, pak autotest `probe` a audit zpřístupnění, zleva doprava a zprava doleva, ve skutečné aplikaci |
| `make perf` | časové rozpočty ve vydávaném sestavení; vypovídající jen na jinak nečinném Macu |
| `make release` | zkouška vydání do `target/release-dry-run/`, podepsaná lokálním certifikátem; nic nikam neodesílá |
| `make release-notarized` | `check`, pak aktuální verze do `dist/`: podpis Developer ID, notářské ověření, kanál aktualizací podepsaný vlastním klíčem aplikace; ponechá verzi v `Cargo.toml` beze změny |
| `make deploy` | na čisté větvi `main`, s pečetí CI i bez ní: notářsky ověří další verzi, commitne ji v `Cargo.toml` a v souborech zámků, nahraje soubory vydání, odešle kód a značku verze, a pokud existuje, i zelenou pečeť CI, a pak vydání sám zveřejní |

Ladicí a vydávaná verze jsou oddělené aplikace s vlastním nastavením a daty. Sestavení, testy, autotesty, vydání a pravidla, kterými se kód řídí, popisuje [docs/development.md](../../../docs/development.md), rozhodnutí za nimi [docs/plan.md](../../../docs/plan.md). Poznámky k vydání jsou [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), přeložené vedle každého README v `assets/readme/<language>/`.

## Licence

Dango je licencováno podle jedné z těchto licencí:

- Licence Apache, verze 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licence MIT ([LICENSE-MIT](../../../LICENSE-MIT))

dle vaší volby.

Pokud výslovně neuvedete jinak, každý příspěvek, který jste záměrně předložili k zahrnutí do Danga, jak je definováno v licenci Apache-2.0, bude licencován duálně jako výše, bez dalších podmínek.
