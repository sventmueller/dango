<p><img src="../../readme-icon.png" alt="A Dango ikonja" width="147" height="147"></p>

# Dango

**A natív macOS-szerkesztő a kódoló ügynökökkel való munkához.**

A Dango a kódot, az azt módosító ügynököket és mindent, ami körülöttük van, egyetlen ablakba gyűjti, ahol minden projekt egy munkaterület az oldalsávban, ezen a Macen vagy SSH-n keresztül egy szerveren: szerkesztő nyelvi szerverekkel és szerkesztési előrejelzésekkel, terminálok, böngésző, Git, CI, hibakereső és AI-szálak a Claude, a Codex, az Antigravity, az OpenCode vagy egy az appba épített ügynök társaságában. A Software Factory egy célból munkarendelést készít, amelyet ügynökök terveznek meg, építenek fel és ellenőriznek, miközben Ön jóváhagyja a tervet és elfogadja az eredményt, az iPhone-app pedig szemmel tartja az ügynökeit, amikor nincs a Mac mellett. Minden ügynök ugyanazon az idővonalon dolgozik, megkérdezi, mielőtt fájlokat módosít vagy parancsokat futtat, és minden prompt előtt visszaállítási pontot hagy, így üzenetenként átnézheti és visszatekerheti, amit tett. Semmi, amit egy mappa beállít, nem fut, amíg meg nem bízik benne, a kívülről érkező szöveg pedig nem megbízhatóként megjelölve jut el az ügynökhöz. Diktálhat a szerkesztőbe és az üzenetmezőbe, a beszédfelismerés pedig a Macen maradhat. A Dango Rust nyelven, valódi AppKit-vezérlőkre épül, Electron nélkül, 35 nyelven beszél, és nincs benne telemetria.

[![Dango letöltése (Apple Silicon)](https://img.shields.io/badge/Dango_let%C3%B6lt%C3%A9se-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Dango letöltése (Intel)](https://img.shields.io/badge/Dango_let%C3%B6lt%C3%A9se-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): aláírva és az Apple által hitelesítve, macOS 14 vagy újabb rendszerhez, Apple chipes és Intel-alapú Macekre.

**Hibát talált?** [Nyisson egy issue-t](https://github.com/sventmueller/dango/issues/new), és írja meg, melyik ügynökkel és milyen projektben fordult elő.

[![Rust, 2024-es kiadás](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 vagy újabb](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple chip és Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit objc2-n keresztül](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminál: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 felületnyelv](https://img.shields.io/badge/languages-35-4C9A2A) ![Nincs telemetria](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Hardened Runtime-mal aláírva](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licenc: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licenc)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · **Magyar** · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Tartalom

- [Funkciók röviden](#funkciók-röviden)
- [Követelmények](#követelmények)
- [Telepítés](#telepítés)
- [Első lépések](#első-lépések)
- [Munkaterületek](#munkaterületek)
  - [Távoli munkaterületek](#távoli-munkaterületek)
- [AI-ügynökök](#ai-ügynökök)
  - [Az idővonal](#az-idővonal)
  - [Engedélyek és módok](#engedélyek-és-módok)
  - [Visszaállítási pontok és worktree-k](#visszaállítási-pontok-és-worktree-k)
  - [Eszközök az ügynököknek](#eszközök-az-ügynököknek)
  - [Egy szál átadása](#egy-szál-átadása)
  - [Fiókok](#fiókok)
- [Software Factory](#software-factory)
- [Automatizálás](#automatizálás)
- [iPhone-app](#iphone-app)
  - [Az app telepítése az iPhone-ra](#az-app-telepítése-az-iphone-ra)
- [Szerkesztő](#szerkesztő)
- [Nyelvi szerverek](#nyelvi-szerverek)
- [Tesztek](#tesztek)
- [Hibakereső](#hibakereső)
- [Terminál](#terminál)
- [Böngésző](#böngésző)
- [Git](#git)
- [CI](#ci)
- [Konténerek](#konténerek)
- [Markdown](#markdown)
- [Diktálás](#diktálás)
- [Bizalom](#bizalom)
- [Homokozó](#homokozó)
- [Megjelenés és kisegítő lehetőségek](#megjelenés-és-kisegítő-lehetőségek)
- [Nyelvek](#nyelvek)
- [Billentyűparancsok](#billentyűparancsok)
- [Adatvédelem és biztonság](#adatvédelem-és-biztonság)
- [Hol tárolódnak az adatok](#hol-tárolódnak-az-adatok)
- [Ismert korlátok](#ismert-korlátok)
- [Fordítás forráskódból](#fordítás-forráskódból)
- [Licenc](#licenc)

## Funkciók röviden

- **Minden ügynök egy idővonalon.** A Claude a saját `claude` parancsán keresztül, a Codex, az Antigravity és az OpenCode az Agent Client Protocolon keresztül, további ügynökök az ACP-jegyzékből, valamint egy az appba épített ügynök az Anthropichoz, az OpenAI-hoz, a Google Geminihez, az OpenRouterhez, az Ollamához és az LM Studióhoz. A válaszok, eszközhívások, engedélykérések, tervek, teendők, alügynökök és háttérfeladatok ugyanúgy néznek ki, bármelyik ügynök fut is.
- **Átnézés és visszatekerés.** A Dango minden prompt előtt visszaállítási pontot ment. Amit egy ügynök módosított, az üzenetenként átnézhető és visszatekerhető, egy szál pedig dolgozhat saját Git-worktree-ben, és összefésüléssel vagy cherry-pickkel adhatja át a munkáját.
- **Ügynökök, amelyek használják a Dangót.** Minden ügynök beállítás nélkül megkapja a Dango eszközeit: más ügynököket indít és követ, lekérdezi a nyelvi szervereket, saját böngészőlapon megnézi az Ön oldalát, és olvassa a terminálokat és a CI-naplókat. Aminek hatása van, ahhoz előbb engedélyt kér Öntől. A korlátját elérő szál egy másik ügynökkel folytatódik.
- **Munkaterületek, helyben és távolról.** Minden projekt egy munkaterület az ablak oldalsávjában; egy kattintással vált, a többi pedig tovább fut. Egy munkaterület szerveren is lehet: a Dango a saját `ssh`-jával csatlakozik, ott futtatja a terminálokat, a Gitet és az ügynököket, a Macen pedig írásvédett másolatot tart. A fájlok, terminálok, böngészőoldalak, AI-szálak, különbségnézetek és előnézetek macOS-lapok, egy lap pedig ablaktáblákra osztható. Az oldalsávon a Munkaterületek, Fájlok, Keresés, Ügynökök, Software Factory, Automatizálás, Git, Tesztek, Hibakeresés, Konténerek és CI található.
- **A Software Factory.** A munkarendelés egy cél ellenőrizhető kritériumokkal. Rögzített szerepű ügynökök tervezik meg, építik fel és ellenőrzik egy saját worktree-ben; Ön jóváhagyja a tervet és elfogadja az eredményt, Ön nélkül pedig semmi sem kerül összefésülésre.
- **Automatizálás.** Egy ügynöknek szóló prompt, egy szkript vagy egy munkarendelés az Ön által megadott időpontokban, ezen a Macen vagy egy szerveren, akkor is, ha a Dango be van zárva. A GitHub és a GitLab issue-i csak azután valósulnak meg, hogy egy maintainer zöld utat adott nekik.
- **Az iPhone-app.** A munkaterületei, ügynökszálai, munkarendelései, a Git, a CI, a terminálok és a fájlok a telefonon, a saját iCloudján keresztül: válaszoljon egy ügynök kérdésére, küldjön promptot, nézze meg, mit módosított, vagy beszéljen az appal az autóban. Még nincs az App Store-ban; lásd: [Az app telepítése az iPhone-ra](#az-app-telepítése-az-iphone-ra).
- **Valódi kódszerkesztő.** Szintaxisszínezés, több kurzor, összecsukás, `.editorconfig`, nyelvi szerverek 21 nyelvhez kiegészítéssel, ugrással a definícióra, hivatkozásokkal, átnevezéssel, gyorsjavításokkal és hierarchiákkal, valamint szerkesztési előrejelzések a GitHub Copilottól vagy egy helyi modelltől.
- **Beépített hibakereső, Git és CI.** Töréspontok és léptetés Rust, C, C++, Swift, Go, JavaScript, TypeScript és Python nyelvhez; egyes blokkok előkészítése, ágak, stashek, ütközések és commitgráf; futások, jobok és naplók a GitHub Actionsből és a GitLab CI-ból.
- **A Tapa terminálja.** Parancsblokkok, amelyek kimenetét másolhatja, mentheti vagy átadhatja egy ügynöknek, beviteli mező az előzményeiből és a projektből származó javaslatokkal, keresés a teljes előzményben, képek a Kitty, a Sixel és az iTerm2 formátumában, valamint a benne futó programok értesítései és folyamatjelzése.
- **Óvatos a mappáival.** Egy mappa, amelyben nem bízott meg, semmit sem indít: sem Git-folyamatokat, sem nyelvi szervereket, sem hookokat, sem ügynököket. A romboló Git-parancsok soha nem kapnak tartós engedélyt, a commitokat pedig titkos adatok után kutatva ellenőrzi az app.
- **Diktálás.** Beszéljen a szerkesztőbe és az üzenetmezőbe, online az OpenAI vagy a Groq segítségével, vagy helyben a Whisperrel és a Parakeettel.
- **Natív a velejéig.** AppKit-ablakok, -lapok, -menük és -eszközsorok, TextKit 2 a szerkesztőhöz, Metal a terminálhoz, WebKit csak a böngészőlapon. A sötét mód, a Kontraszt növelése és a VoiceOver úgy működik, mint minden Mac-appban.
- **Az Ön nyelvén.** A felület 35 nyelven érhető el: arab, katalán, kínai (egyszerűsített), kínai (hagyományos), horvát, cseh, dán, holland, angol, finn, francia, német, görög, héber, hindi, magyar, indonéz, olasz, japán, koreai, maláj, norvég, lengyel, portugál (Brazília), portugál (Portugália), román, orosz, szlovák, szlovén, spanyol, svéd, thai, török, ukrán és vietnami.

## Követelmények

- macOS 14 Sonoma vagy újabb, Apple chippel vagy Intel processzorral. A Dango fejlesztése és tesztelése macOS 27 alatt történik.
- Az AI-szálakhoz a használni kívánt ügynök; lásd: [AI-ügynökök](#ai-ügynökök).
- A nyelvi szerverekhez és hibakereső adapterekhez, amelyeket a Dango kérésre telepít: Go a gopls és a `dlv` számára; Node.js a TypeScript-, Python-, PHP-, JSON-, YAML-, CSS-, HTML- és shellszerverekhez, valamint a JavaScript-hibakeresőhöz; az Xcode Command Line Tools a clangd, a sourcekit-lsp és az `lldb-dap` számára. A rust-analyzer a GitHubon közzétett kiadásaiból töltődik le.
- A szerkesztési előrejelzésekhez GitHub Copilot-előfizetés (az ingyenes is megfelel), vagy egy fill-in-the-middle modell az Ollamában vagy az LM Studióban.
- A távoli munkaterületekhez `ssh`-hozzáférés egy Linux vagy macOS rendszerű szerverhez, amelyen van `sha256sum` vagy `shasum`, `find` és `mv`; ott semmit sem kell telepíteni.
- Az iPhone-apphoz egy iOS 18 vagy újabb rendszerű iPhone, amely ugyanabba az Apple-fiókba van bejelentkezve, mint a Mac, a hangvezérléshez pedig saját OpenAI-kulcs.

## Telepítés

**A lemezképről.** Minden kiadáshoz két lemezkép tartozik, `Dango-<version>-arm64.dmg` Apple chipes és `Dango-<version>-x86_64.dmg` Intel-alapú Macekhez, mindkettő Developer ID-val aláírva és az Apple által hitelesítve. Nyissa meg a saját Macjéhez valót, és húzza a Dangót az Alkalmazások mappára. A Homebrew a megfelelőt választja a `brew install --cask sventmueller/tap/dango` paranccsal.

**Frissítések.** A lemezképről telepített Dango a [Sparkle](https://sparkle-project.org) segítségével tartja magát naprakészen. A második indításkor megkérdezi, hogy önállóan kereshet-e frissítéseket; amíg bele nem egyezik, nem küld kérést. A **Dango › Frissítések keresése…** azonnal ellenőriz. A frissítéseket az app saját kulcsa írja alá, amelyet a Sparkle ellenőriz, mielőtt bármit telepítene. A saját fordítású példánynak nincs frissítője.

**Forráskódból.** Lásd: [Fordítás forráskódból](#fordítás-forráskódból), majd helyezze át a `target/release/Dango.app` appot az `/Applications` mappába.

**A terminálparancs.** A **Dango › A(z) „dango” parancs telepítése…** egy kis szkriptet ír a `~/.local/bin/dango` helyre, rendszergazdai jogok nélkül; a `~/.local/bin` mappának szerepelnie kell a `PATH` változóban. Ezután a `dango .` megnyitja az aktuális mappát, a `dango file.rs` pedig egy fájlt. A Dango ott soha nem cserél le olyan fájlt, amelyet nem ő maga írt.

## Első lépések

1. **Nyisson meg egy mappát** a ⌘O billentyűkkel vagy a `dango <folder>` paranccsal. Első alkalommal a Dango megkérdezi, megbízik-e benne (lásd: [Bizalom](#bizalom)).
2. **Az oldalsáv** a Munkaterületek, Fájlok (⌘1), Keresés (⌘2), Ügynökök (⌘3), Software Factory (⌘9), Git (⌘4), Tesztek (⌘5), Hibakeresés (⌘6), Konténerek (⌘8) és CI (⌘7) nézetek között vált; jobb kattintással elrejtheti a nem használt nézeteket, a ⌃⌘S pedig összecsukja az oldalsávot.
3. **Minden dokumentum egy lap** az ablakban, a macOS saját lapjai közül. A lapsor végén lévő „+” és a ⌘T új fájlt, terminált, a böngészőt és minden telepített ügynököt felkínál, saját Git-worktree-ben is; a „+” lenyomva tartása ugyanezt menüként jeleníti meg. A **Nézet › Ablaktáblák** jobbra (⌃⌘T) vagy lefelé (⌃⌥⌘T) osztja fel a lapot.
4. **A Gyors megnyitás** a ⌘P billentyűkkel fájlokat talál, `#` jellel pedig a projekt szimbólumait; a ⇧⌘F keres és cserél a projektben.
5. **Beszéljen egy ügynökkel** egy AI-lapon. A ⌘Esc a billentyűzetfókuszt az üzenetmezőjébe viszi, majd vissza.
6. **A Beállítások** a ⌘, billentyűkkel nyílik meg, oldalai: Általános, Terminál, CI, Ügynökök, Software Factory, Beépített ügynök, Nyelvi szerver, Diktálás és Előrejelzés.

Az eszközsoron található a vissza és előre lépés a szerkesztett helyek között (⌃- és ⌃⇧-), az ág, gombok új terminálhoz, AI-szálhoz és böngészőlaphoz, a Felosztás jobbra és a Felosztás lefelé, a terminál beviteli mezője, a Gyors megnyitás és a Tevékenység áttekintése, amely mindent felsorol, ami fut. Egy munkaterület első lapja a kezdőlapja, a projekt ágával, módosításaival és CI-állapotával, valamint a folytatható legutóbbi munkamenetekkel. Egy fájl helyi menüjében a **Megnyitás mellette** egy második dokumentumot jelenít meg az első mellett. Újraindítás vagy összeomlás után minden ablak visszatér a lapjaival, a nem mentett szöveget tartalmazó szerkesztők pedig ezzel a szöveggel. A képek, hang- és videofájlok, betűtípusok és Office-dokumentumok a Quick Look segítségével nyílnak meg lapon, a PDF-ek a PDFKit segítségével.

## Munkaterületek

Az oldalsáv tetején lévő Munkaterületek panel egy ablak projektjeit sorolja fel. Egy kattintás átvált az egyikre, miközben a többi tovább fut, egy pont pedig jelzi azt a munkaterületet, amelynek ügynökei dolgoznak vagy Önre várnak. A sorokat húzással rendezheti át; a helyi menü átnevezi, megmutatja, kimásolja az útvonalát vagy eltávolítja a munkaterületet, a „+” pedig a legutóbbi mappákat és a **Távoli számítógép…** elemet kínálja. A megnyitott mappa az elöl lévő ablakhoz csatlakozik, az **Ablak › Új munkaterület…** újat ad hozzá, a ⌃⌘] és a ⌃⌘[ pedig a következőre és az előzőre vált. Indításkor az ablakok a munkaterületeikkel együtt térnek vissza. A **Beállítások › Általános › Munkaterületek az oldalsávban** ezt kikapcsolja, és minden mappa ismét saját ablakot kap.

### Távoli munkaterületek

A Munkaterületek panel **Távoli számítógép…** eleme vagy a **Fájl › Mappa megnyitása távoli számítógépen…** SSH-n keresztül nyit meg egy mappát egy szerveren. A Dango a rendszer `ssh` parancsát használja az Ön konfigurációjával és kulcsaival, és semmit sem telepít a szerverre. A sor mutatja a fiókot, a mappát és azt, hogy áll-e a kapcsolat; a helyi menüje újracsatlakozik, leválaszt vagy szerkeszti a kapcsolatot, a munkaterület pedig újraindítás után újracsatlakozik.

- **A szerveren:** terminálok, ügynökök, fájlok mentése, létrehozása, átnevezése és törlése, valamint a Git állapottal, előkészítéssel, commitokkal, stashekkel és pushsal. A hibakereső ott fut Go, Node.js, Python és Rust esetén (a Rusthoz LLDB kell a szerveren).
- **A Macen:** a mappa írásvédett másolata, amelyet a fájllista, a keresés, a Gyors megnyitás, az előnézet és a nyelvi szerverek olvasnak. Csak a Dango tükrözése ír bele.
- **Ha kéri:** a tesztek, a Prettier, a Docker, a továbbított portok, a CI, a visszaállítási pontok és az ügynökök csak a **Futtatás a szerveren…** után indulnak el a szerveren, mivel ott a projekt kódját futtatják.

## AI-ügynökök

| Ügynök | Hogyan fut | Mire van szüksége |
|---|---|---|
| Claude | a `claude` parancs, amellyel a Dango közvetlenül, a stream-json protokollján kommunikál | telepített és bejelentkezett `claude`; a Dango a bejelentkezési shell `PATH` változójában, valamint a `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` és `/usr/local/bin` helyen keresi. Bejelentkezni csak magában a `claude` parancsban lehet |
| Codex | `codex-acp` az Agent Client Protocolon (ACP) keresztül | Node.js és npm; a Dango kérésre telepíti a rögzített verziójú csomagot |
| Antigravity | `agy acp` | a saját `agy` parancsa a `PATH` változóban, vagy a rögzített verziójú letöltés, kérésre telepítve |
| OpenCode | `opencode acp` | a saját `opencode` parancsa a `PATH` változóban, vagy a rögzített verziójú letöltés, kérésre telepítve |
| További ACP-ügynökök | az ACP-jegyzékből, amelyet csak kérésre tölt le | amit a jegyzék bejegyzése megad; az ellenőrzőösszeg nélküli bejegyzések csak az Ön megerősítése után települnek |
| Beépített ügynök | az appba építve, eszközökkel fájlokhoz, kereséshez, parancsokhoz, diagnosztikához és webes kérésekhez | API-kulcs az Anthropichoz, az OpenAI-hoz, a Google Geminihez vagy az OpenRouterhez, a kulcskarikában tárolva; Ollama vagy LM Studio ezen a Macen, kulcs nélkül; bármely szerver, amely az OpenAI vagy az Anthropic API-ját beszéli |

A **Beállítások › Ügynökök** megmutatja, mely ügynökök vannak meg ezen a Macen, telepíti a többit és a frissítéseiket, és megnyitja az ACP-jegyzéket. A Dango által telepített ügynökök tesztelt verziókhoz vannak rögzítve, és a közzétett ellenőrzőösszegük (npm integrity vagy SHA-256) alapján vannak ellenőrizve; a Dango nem futtat verzió nélküli `npx`-csomagokat.

### Az idővonal

Minden ügynök AI-lapon dolgozik, ugyanazzal az idővonallal: válaszok, eszközhívások a kimenetükkel, engedélykérések, kérdések, jóváhagyható és véleményezhető tervek (⌥⌘K), teendők, alügynökök és háttérfeladatok. A lap fejlécében két gomb listázza a futó alügynököket és háttérfolyamatokat. Említsen meg egy fájlt, a `@terminal` vagy a `@browser` elemet, és az ügynök megkapja a tartalmát. A lapon egy zöld pont a dolgozó munkamenetet, egy piros az Önre váró munkamenetet jelzi, és értesítés szól, amikor egy munkamenet befejeződik vagy várakozik, miközben Ön máshol jár. A Claude esetében az állapotsor a kontextust és a használatot mutatja.

### Engedélyek és módok

Az új szálak „Kézi” módban indulnak: az ügynök megkérdezi, mielőtt fájlokat módosít vagy parancsokat futtat. A romboló Git-parancsokhoz (`push --force`, `reset --hard`, `clean -fd`) a Dango nem kínál „Engedélyezés mindig” lehetőséget. A beépített ügynök projektenként tárolja az „Engedélyezés mindig” szabályait, felsorolja őket a **Beállítások › Beépített ügynök** lapon, és a romboló Git-parancsoknál minden alkalommal rákérdez, bármi legyen is tárolva; a Claude és az ACP-ügynökök a saját konfigurációjukban tárolják az ilyen szabályokat. „Minden engedélyezése” módban, homokozó nélkül a szál állandó figyelmeztetést jelenít meg.

### Visszaállítási pontok és worktree-k

A Dango minden prompt előtt visszaállítási pontot ment, commitként a `refs/ide-checkpoints/` alatt a projekt tárolójában, vagy Git nélküli projektnél egy saját mappában; egy szokásos push vagy fetch soha nem viszi magával őket. Amit egy ügynök módosított, az üzenetenként átnézhető és visszatekerhető. Egy szál dolgozhat saját Git-worktree-ben: a Git-panel megmutatja, mit módosított, és összefésüléssel vagy cherry-pickkel átveszi a munkát.

### Eszközök az ügynököknek

A szálai ügynökei induláskor megkapják a Dango saját eszközeit egy `dango` nevű helyi MCP-szerveren keresztül; a konfigurációs fájljaik változatlanok maradnak. Ezekkel egy ügynök

- olvassa a többi szálat, a korábbiakat is és azt, amit módosítottak, a terminálokat, a CI-futásokat, a munkarendeléseket és azt, hogy mennyi maradt az előfizetéseiből, látja, mit nyitott meg és jelölt ki, megmutat Önnek egy fájlt vagy egy különbséget, és értesítést küld Önnek;
- más ügynököket indít saját lapokon, egyszerre legfeljebb hármat, követi és leállítja őket. Az így indított ügynök az őt indító ügynökéhez legközelebb álló módban dolgozik, és nem indíthat továbbiakat. Az Ügynökök panel **Összes leállítása** parancsa egyszerre állítja le őket;
- a Dango által telepített nyelvi szerverekkel definíciókat, használatokat, hívókat, típusokat, implementációkat, dokumentációt és problémákat keres (ha egy sem fut, elindítja a megfelelőt), projektszinten átnevez, formáz, és a fájlokat az importjaikkal együtt mozgatja át;
- lefuttatja a teszteket a Tesztek panelen, és használja a hibakeresőt: töréspontok, léptetés, változók és kifejezések egy olyan munkamenetben, amelyet Ön is követ;
- saját böngészőt használ legfeljebb nyolc lappal, az Ön bejelentkezései nélkül: oldalakat olvas, kattint, húz, gépel, űrlapokat tölt ki, párbeszédablakokra válaszol, fájlokat tölt fel és le, JavaScriptet futtat, olvassa a konzolt és a hálózati kéréseket, a szerver helyett válaszol a kérésekre, és egy oldalt más méretben, sötét módban vagy egy iPhone böngészőjeként jelenít meg. Képeket készít az oldalról, az egészről vagy egyetlen eleméről, és PDF-eket ment. Távoli munkaterületen az ügynök a saját gépe `localhost` címét nyitja meg benne;
- terminálokat nyit, gépel beléjük és bezárja őket, commitol, pushol, újra futtat CI-jobokat, irányítja a munkarendeléseket, és automatizálásokat állít be.

Az ügynök saját projektjében az olvasás semmit sem kérdez. Az ügynökök indítása, a tesztek és programok futtatása, egy másik projekt olvasása és minden ezen a Macen kívüli webhely projektenként egyszer kérdez rá, a más webhelyekről beágyazott oldalak pedig üresek maradnak, amíg a webhelyüket nem engedélyezi; a terminálok, commitok, pushok, a CI, a munkarendelések, az automatizálások és minden egyes feltöltés egy webhelyre minden alkalommal rákérdeznek. A feltöltés csak a projekt vagy a böngésző saját mappájának fájljait fogadja el, és egyet sem, amely kulcsnak vagy jelszónak látszik. Egyetlen eszköz sem válaszol engedélykérésekre, nem fogad el munkarendelést, nem nyilvánít megbízhatóvá mappát, és nem módosít biztonsági beállítást. Amit engedélyezett, a **Beállítások › Ügynökök** lapon visszavonható, és ugyanitt az eszközök ki is kapcsolhatók, a böngésző, a nyelvi szerverek, valamint a tesztek a hibakeresővel együtt külön-külön.

A Claude, a Codex, az OpenCode és az Antigravity bármely más terminálból is használhatja az eszközöket: a Dango egyszer megkérdezi, hogy regisztrálja-e magát náluk a saját `mcp add` parancsukkal, és mindegyiknek megvan a kapcsolója ugyanazon az oldalon.

### Egy szál átadása

A szál fejlécében, az Ügynökök panel helyi menüjében és az elért korlátról szóló értesítésben található **Átadás** egy lapot nyit egy másik ügynökkel ugyanabban a mappában. Az első üzenetében megkapja a feladatot, a rövidített előzményeket és a módosított fájlokat, majd folytatja. A korábbi ügynöknek nem kell segítenie, ezért ez a korlátjánál is működik; a szála megmarad, és jelzi, ki vette át. Ha megkér rá egy ügynököt, maga is átadhatja a feladatát, saját összefoglalóval.

### Fiókok

A **Beállítások › Ügynökök › Több fiók használata** fiókmenüt ad az eszközsorhoz. Ez vált a saját `claude`- vagy `codex`-bejelentkezése, a további előfizetések – mindegyik a `claude auth login` vagy a `codex login` paranccsal bejelentkezve egy saját konfigurációs mappában – és az API-kulcsok között, amelyek a kulcskarikában maradnak. A menü mutatja minden előfizetés ötórás és heti korlátját, az új munkamenetek és munkarendelések pedig a választott fiókot használják.

## Software Factory

A Software Factory (⌘9) munkarendeléseket hajt végre: egy célt ellenőrizhető kritériumokkal, kézzel megírva vagy egy issue-ból átvéve a CI-panel **Átvétel munkarendelésként** parancsával. A **Fájl › Új munkarendelés…** piszkozatot nyit, amely fájlokat, képeket és szöveget fogad, előbb titkok szempontjából ellenőrizve. Tervezéssel egy tervező megírja a specifikációt, kérdéseket tehet fel Önnek, vagy a célt két–nyolc alrendelésre bonthatja, Ön pedig jóváhagyja; közvetlenül az építő azonnal elkezdi. Az egyszerű munkarendelés a könnyű út az apróságokhoz: egy ügynök tervező és ellenőr nélkül, kritériumok csak ha szeretné, majd a projekt ellenőrzései és az Ön elfogadása. A rögzített szerepű ügynökök – tervező, építő, ellenőr és segítő – saját Git-worktree-ben dolgoznak, és a projekt ellenőrzései és az ellenőr lefutnak, mielőtt Ön látná az eredményt.

A munkarendelés lapja mutatja, mi fut éppen, a különbségeket blokkonkénti elfogadással és elvetéssel, valamint a tesztjelentést. Az eredményt Ön fogadja el, és csak ezután kerül összefésülésre; kérésre a gyár pusholja az ágat, pull vagy merge requestet nyit, és megjegyzést fűz az issue-hoz, miután a gitleaks nem talált titkot. Egy projekt első munkarendelése próbafuttatással állítja be a gyárat, és csak a sikeres írja meg a `.dango/factory.toml` fájlt. A **Beállítások › Software Factory** megadja a munkarendelésenkénti keretet, azt, hogy egyszerre hány fut, és hogy a szüneteltetettek folytatódnak-e újraindítás után.

## Automatizálás

Az Automatizálás panel felsorolja, mi fut magától a projektben, mindegyiket egy kapcsolóval, a következő időpontjával és azzal, hogyan sikerült legutóbb. Ha kiválaszt egyet, megnyílik egy lap, ahol beállíthatja, azonnal lefuttathatja, és elolvashatja az utolsó 30 futását. Egy automatizálás négyféle lehet:

- **prompt** egy ügynöknek, saját lapon, az Ön által választott engedélymódban;
- **szkript** a bejelentkezési shell környezetével;
- a Software Factory **munkarendelése**, egyszerű vagy tervezővel és ellenőrrel; amíg az előző nyitva van, nem jön létre új;
- a GitHub, a GitLab, a Forgejo vagy a Gitea **zöld utat kapott issue-i**, futásonként legfeljebb a megadott számban, mindegyik egyszerű munkarendelésként.

Megadott percenként, a hét napjain, havonta egyszer vagy egyetlen alkalommal fut. A Dango Server futtatja, ezen a Macen vagy egy távoli munkaterület szerverén, így maga a Dango be lehet zárva; az a Mac, amely átaludt egy időpontot, ébredéskor egyszer pótolja. Egy futásnak van leghosszabb időtartama, az egymás után háromszor sikertelen automatizálás kikapcsolja magát, az **Összes szüneteltetése** pedig a szerver minden ütemezését visszatartja.

Ami Önre vár, a panel tetején áll az **Önre vár** alatt: kérdések, elfogadandó módosítások, hibák és megállapítások. Az az ügynök, amelyik nem talált jelentenivalót, csendben marad.

**Egy issue csak azután valósul meg, hogy egy maintainer zöld utat adott neki.** Vagy Ön ad zöld utat a panelen, miután elolvasta a szövegét, vagy, ha ezt a projektben engedélyezi, egy címke teszi meg a GitHubon és a GitLabon. A Dango ilyenkor ellenőrzi, ki tette ki a címkét, hogy ez a személy most legalább maintainer, és hogy a cím és a szöveg azóta nem változott; ha ezek bármelyike nem állapítható meg, az issue az Ön kattintására vár. A megjegyzéseket soha nem olvassa el, és semmi nem kerül a tárolóba, mielőtt Ön el nem fogadta. A szkriptek és promptok az Ön jogosultságaival, homokozó nélkül futnak; mások szövegén végzett munkához válasszon munkarendelést.

## iPhone-app

Az iPhone-app az összes Macje munkaterületeit mutatja a termináljaikkal, ügynökszálaikkal és munkarendeléseikkel, és azzal kezd, ami Önre vár: ügynökök kérdései, egy kapunál várakozó munkarendelések, sikertelen pipeline-ok és terminálok. A telefonról:

- **követheti az ügynökszálat,** promptot küldhet, válaszolhat a kérdéseire és engedélykéréseire, leállíthatja vagy újat indíthat, és visszaállítási pontonként megnézheti, mit módosított, különbségnézettel és visszatekeréssel;
- **válaszolhat egy értesítésből:** ha egy ügynök engedélyre vár, az értesítésen ott az Engedélyezés és az Elutasítás;
- **megnézheti a Gitet és a CI-t,** commitolhat és pusholhat egy megbízható mappában, újrafuttathatja a sikertelen jobokat, vagy kijavíttathatja őket egy ügynökkel;
- **elolvashatja egy terminál utolsó sorait,** leállíthatja a futó parancsot, beírhat egy parancsot, amikor a shell vár, és új terminált nyithat;
- **követheti és jóváhagyhatja a Software Factory munkarendeléseit;**
- **böngészhet a fájlok között,** 256 KB-ig olvashat és szerkeszthet szövegfájlokat, újakat hozhat létre, és 20 MB-ig megtekintheti a képek, PDF-ek, hang- és videofájlok és dokumentumok előnézetét;
- **beszélhet az appal** az OpenAI Realtime API-ján keresztül a saját kulcsával, például az autóban Bluetooth-on, és diktálhat egy szál üzenetmezőjébe. Egy perc beszélgetés nagyjából 2–5 centbe kerül. Commit, push, visszatekerés és munkarendelés elfogadása hanggal nem érhető el, engedélyt pedig csak akkor ad, miután az app felolvasta, és Ön igent mondott.

A Dangónak nincs saját szervere: a Mac és a telefon az Apple-fiókja privát iCloud-adatbázisán keresztül cseréli az állapotot és a parancsokat. Kapcsolja be a **Beállítások › Általános › iPhone › Kapcsolódás az iPhone-apphoz** beállítást minden Macen, amelyet látni szeretne; amíg ki van kapcsolva, az a Mac semmit sem ír az iCloudba. Az ügynökök a Macen futnak tovább, ezért annak ébren kell lennie: egy alvó Macnek szóló parancs legfeljebb tíz percig vár, és az app jelzi, ha egy Mac nem válaszol. A projekten kívüli fájlok és az olyan titkok, mint a `.env`, soha nem kerülnek a telefonra.

### Az app telepítése az iPhone-ra

Az app még nincs az App Store-ban. Addig csak forráskódból fordítva jut el egy iPhone-ra, a Dango iCloud-tárolóját birtokló Apple-fejlesztői csapat aláírásával, hogy kommunikálni tudjon a kiadott Dangóval:

1. Készítse elő a Macet a [Fordítás forráskódból](#fordítás-forráskódból) szerint, telepített Xcode-dal és rustuppal, amely hozzáadja a `rust-toolchain.toml` által megnevezett iOS-célokat.
2. A csapat Apple Development tanúsítványának kell lennie az egyetlen „Apple Development” identitásnak a bejelentkezési kulcskarikában.
3. Az iPhone-nak regisztrálva kell lennie a csapat fejlesztői profiljában, `assets/provisioning/companion-development.mobileprovision`; egy telefon regisztrálása új profilt jelent a tárolóban.
4. Az iPhone-on kapcsolja be a **Beállítások › Adatvédelem és biztonság › Fejlesztői mód** beállítást, egyszer csatlakoztassa kábellel a Machez, és bízzon meg a Macben.
5. Futtassa a `cargo xtask companion --device` parancsot. Ez lefordítja, aláírja és telepíti az appot az első párosított iPhone-ra, majd elindítja.
6. A Macen a Dangóban kapcsolja be a **Kapcsolódás az iPhone-apphoz** beállítást; a hangvezérléshez adja meg az OpenAI-kulcsát az app beállításaiban, ahol az a telefon kulcskarikájában marad.

A csapat tanúsítványa nélkül az app az iPhone-szimulátorban így is fut: a `cargo xtask companion --demo --show` mintaadatokkal indítja el.

## Szerkesztő

- **Szintaxisszínezés, sorszámok és változásjelek** az utolsó commithoz képest, keresés és csere, Gyors megnyitás (⌘P) és keresés a projektben (⇧⌘F).
- **A behúzás** a fájlt és a `.editorconfig` beállításait követi: tabulátorok vagy szóközök, automatikus behúzás, zárójelpárok.
- **Több kurzor:** ⌥-kattintás, ⌥-húzás oszlophoz, ⌃⇧↑ és ⌃⇧↓, ⌘D a következő előforduláshoz. A **Kijelölés bővítése** (⌃⇧⌘→) és a **Kijelölés szűkítése** (⌃⇧⌘←) a kód szerkezete mentén bővíti és szűkíti a kijelölést.
- **Parancspaletta** (⇧⌘P): név szerint megtalálja a menük bármely parancsát.
- **Összecsukás** (⌥⌘← és ⌥⌘→, ⇧ billentyűvel mindenre), megjegyzés be- és kikapcsolása (⌘/), ugrás sorra (⌃G), látható szóközök és sortördelés (⌥Z). Rust, Go, TypeScript, JavaScript, Python és JSON esetén az összecsukás, a vázlat, a navigációs útvonal és a Sticky Scroll nyelvi szerver nélkül is működik.
- **A fájlok megőrzik a kódolásukat**, a bájtsorrend-jelzőjüket és a sorvégeiket. A lemezen módosult fájl újratöltődik, ha a szerkesztőben nincs mentetlen szöveg; ellenkező esetben egy sáv felkínálja a különbségeket és az összefésülést. A 20 MB-os vagy nagyobb, illetve 10 000 karakternél hosszabb sort tartalmazó fájl írásvédetten, egy figyelmeztetéssel nyílik meg.
- **Szerkesztési előrejelzések.** Gépelés közben szürkén megjelenik egy javaslat, a Tab pedig elfogadja. A GitHub Copilottól vagy egy helyi modelltől érkezik az Ollamában vagy az LM Studióban, aszerint, hogy mit választ a **Beállítások › Előrejelzés** lapon; helyi modellel a kód ezen a Macen marad.
- **Minitérkép és rögzített görgetés** (Szerkesztő menü): a teljes fájl keskeny képe a szöveg mellett, és azoknak a blokkoknak a fejsorai, amelyekben a legfelső sor áll, fölötte rögzítve.
- **Diagnosztika a sor végén** (Nézet menü): minden sor legsúlyosabb üzenete egy másodpercnyi nyugalom után, a súlyosságát jelző szimbólummal.
- **Statikus oldalak élő előnézete:** a Szerkesztő › Megnyitás böngészőlapon egy megbízható mappa oldalait magából a Dangóból szolgálja ki, és egy fájl mentésekor újratölti a lapot.
- **A Prettier** formázza a JavaScriptet, a TypeScriptet, a CSS-t, a HTML-t, a Markdownt és egyebeket, ahol a projekt beállítja, a projekt saját `node_modules/.bin/prettier` programjával; a `formatter` beállítás nyelvenként választja ki a formázót.
- **Vim mód** (Szerkesztő › Vim mód): normál, beszúró, vizuális és csere mód, ismétlésszámok, operátorok mozgásokkal és szövegobjektumokkal, `.`, regiszterek, jelölők és makrók. Az `u` és a ⌃R a szerkesztő visszavonását használja, és egy beszúrási menet egyetlen lépés. A `"+` és a `"*` a vágólap; a `vimClipboard` beállítás a névtelen regisztert is vágólappá teszi. A keresés (`/`, `?`, `n`, `N`, `*`, `:s` és `:%s`) a Rust reguláris kifejezéseit használja, nem a Vim mintáit: nincs `\v`, és `\<` meg `\>` helyett `\b` áll. Az Ex-parancsok: `:w`, `:q`, `:wq`, `:x`, `:noh` és `:<line>`. Normál módban a Vim elveszi a ⌃G billentyűt az Ugrás sorra parancstól.
- **Beállítások szinkronizálása** egy iCloud Drive-mappán keresztül (**Beállítások › Általános**): a beállításai és billentyűparancsai a többi Macére is elkísérik; az elérési utak, a helyi címek és a hozzájárulások mindegyik gépen külön maradnak.

## Nyelvi szerverek

Go, Rust, TypeScript és JavaScript, Python, C, C++ és Objective-C, Swift, PHP, Ruby, C#, Java, shellszkriptek, JSON, YAML, CSS, HTML, TOML, Markdown és Lua, valamint saját szerverek a **Beállítások › Nyelvi szerver** lapról. A Dango kérésre telepít egy szervert, a saját eszközmappájába, és egy TypeScript-projekt saját `tsc` fordítóját használja, ha az nyelvi szerverként működni tud.

Amit nyújtanak: diagnosztika (a ⌘' és a ⇧⌘' lép közöttük), információ rámutatáskor (⌃⌘I), kiegészítés (⌥Esc), aláírássúgó, ugrás definícióra (⌃⌘J), típusdefinícióra és implementációra, hivatkozások (⌃⇧⌘F), hívási és típushierarchia (⌃⇧⌘H), átnevezés (⌃⌘E), formázás (⌥⇧F), szemantikus színek, összecsukás és vázlat (⇧⌘O); típusok és paraméternevek a soron belül; gyorsjavítások és refaktorálások egy villanykörte mögött (⌥⌘A); a projekt szimbólumai a ⌥⌘O billentyűkkel.

A fájl saját szervere mellett az ESLint ellenőrzi az azt használó projektek JavaScript- és TypeScript-kódját, a saját gyorsjavításaival együtt, az Emmet rövidítései pedig megjelennek a kiegészítésben HTML-hez, CSS-hez és JSX-hez. A Dango kérésre mindkettőt telepíti; a **Beállítások › Általános** igény szerint mentéskor kijavítja az ESLint-problémákat.

## Tesztek

A Tesztek panel csomag és fájl szerint listázza egy mappa tesztjeit az állapotukkal: `cargo test` vagy cargo-nextest, Go, pytest, Vitest és Jest. Az egyes tesztek mellett a margón lévő szimbólum futtatja a tesztet, a ⌥-kattintás hibakeresést indít rajta, a sikertelen assert pedig megjelöli a sorát. A Hibakeresés menü futtatja a kurzornál lévő tesztet (⌃⌥⌘U), újra a legutóbbi teszteket (⌃⌥⌘G) vagy az összeset, és hibakeresést indít a kurzornál lévő teszten. A tesztek csak megbízható mappákban futnak, mivel a projekt kódját futtatják; a `cargo test` csak kérésre listázza a tesztjeit, mert a listázás minden tesztprogramot lefordít.

## Hibakereső

Töréspontok, feltételekkel és naplópontként is, léptetés, szálak a hívási vermükkel, változók és figyelt kifejezések az Inspektorban (⌥⌘I), értékek a kód mellett, amíg a program szüneteltetve van, és egy hibakeresési konzol, amely a szüneteltetett keretben értékel ki.

| Nyelv | Hibakereső adapter |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` az Xcode Command Line Toolsból |
| Go | `dlv` |
| JavaScript, TypeScript | a JavaScript-hibakereső, Node.js-en |
| Python | debugpy |

Az app beolvassa a projekt `.vscode/launch.json` fájlját. A Hibakeresés menü az Xcode billentyűparancsait használja: a ⌘\\ töréspontot állít be, a ⌘Y mindet be- vagy kikapcsolja, a ⌃⌘Y folytatja, az F6, F7 és F8 átlép, belép és kilép, a ⌘. leállít.

## Terminál

A terminálok lapokon nyílnak meg (**Fájl › Új terminál**, ⌃\`), a bejelentkezési shell-lel és annak környezetével. A terminál a [Tapa](https://github.com/sventmueller/tapa) terminálja, saját VT-maggal, Metallal rajzolva: xterm és VT520 a Kitty billentyűzetprotokolljával, OSC 8 hivatkozások, szinkronizált kimenet, truecolor és egérjelentés, a szerkesztő szövegméretében, a Tapa világos és sötét színeivel. A shell-integrációja zsh, bash és fish alatt magától beállítódik, a konfigurációs fájljai érintése nélkül, és Önnel tart, amikor `ssh`-val másik gépre csatlakozik. Újraindítás után a terminál új shellként tér vissza abban a mappában, ahol volt, de csak megbízható mappákban; amit mutatott, az nem tér vissza.

- **Parancsblokkok.** Minden parancs a kimenetével együtt egy blokkot alkot. A ⌘↑ és a ⌘↓ a promptok között ugrik. A **Blokk kijelölése** (⇧⌘A), a **Kimenet másolása** (⌥⌘C), a **Kimenet mentése…** (⌥⌘S) és a **Blokk összecsukása/kibontása** (⇧⌘↩) az aktuális blokkra hat; a **Könyvjelző be/ki** (⇧⌘M) megjelöl egy sort, a ⇧⌘↑ és a ⇧⌘↓ pedig a könyvjelzők között ugrik. Ha a **Parancsok jelölése blokkként** be van kapcsolva, a margón egy sáv mutatja az egyes blokkokat, a sikertelen parancsok jelölve vannak, a futó parancs felül marad, miközben a kimenete görög, a mutató alatti blokk fölött pedig gombok mutatják az állapotát, az időtartamát és ugyanezeket a műveleteket.
- **A Blokk küldése az ügynöknek** (Szerkesztés menü és a terminál helyi menüje) új AI-lapot nyit, amelyhez az aktuális blokk parancssora és kimenete Külső tartalomként van csatolva (lásd: [Bizalom](#bizalom)), és egy piszkozatot, amely sikertelen parancs esetén az okra kérdez rá, ahogy egy sikertelen CI-job naplója is. Billentyűparancsa addig nincs, amíg nem ad meg egyet a `terminal.blockToAgent` számára a `keybindings.json` fájlban.
- **A beviteli mező.** A **Nézet › Beviteli mező megjelenítése/elrejtése** (⌘I) a parancssort a terminál alján lévő szövegmezővé alakítja, fölötte a mappával és a Git-ággal; az új terminálok a legutóbbi választását követik. A Return a teljes mezőt elküldi a shellnek. A shell-integrációra van szüksége, és félreáll a teljes képernyős programok, például a vim, a htop vagy a claude elől.
- **A javaslatok** szürkén jelennek meg közvetlenül a begépelt szöveg után, a beviteli mezőben és nélküle is: az előzményeiből, azzal a mappával, ággal és kilépési kóddal, amellyel az egyes parancsok futottak, több mint 700 parancssori eszköz leírásából és a projektből, például git-ágak, docker-konténerek, `package.json`-szkriptek, valamint make-, just- és cargo-célok. A → elfogad egy javaslatot; a Tab kiegészít, több jelölt esetén pedig menüt nyit, amelyet a gépelés szűr. Mielőtt gépelne, a mező javasolhatja azt a parancsot, amely általában következik. A parancsok részeik szerint színezve jelennek meg, és amelyet a shell nem tud futtatni, szaggatott piros aláhúzást kap. A javaslatok soha nem használják a hálózatot, és programokat csak a bejelentkezési shell `PATH`-jából indítanak.
- **A Keresés** (⌘F, ⌘G és ⇧⌘G, amikor egy terminálon van a fókusz) a teljes előzményben keres, reguláris kifejezésekkel, kis- és nagybetűk szerint és egész szavakra, és megszámolja a találatokat; a görgetősáv jelöli a találatokat, a promptokat és a sikertelen parancsokat.
- **Kijelölés és másolás.** A dupla kattintás egy URL-t, útvonalat, hasht vagy IP-címet egészében jelöl ki, az ⌥-húzás pedig téglalapot jelöl ki. A **Kijelölés billentyűzettel** (⇧⌘C) a Vim billentyűivel mozgatja a kijelölést, a **Másolás formázással** (⇧⌥⌘C) megtartja a színeket és a stílusokat. Egy program OSC 52-vel csak akkor másolhat, ha a termináljáé a billentyűzetfókusz, és a terminál ezt jelzi; egyetlen program sem olvassa a vágólapot.
- **Beillesztés.** Az a szöveg, amely a sortörésénél parancsot futtatna, vagy vezérlőkaraktereket tartalmaz, először egy párbeszédablakban jelenik meg, hacsak a program nem bracketed paste-ként olvassa. A beillesztett kép a terminálban futó kódoló ügynökhöz kerül, amely maga olvassa ki a vágólapról, különben a gyorsítótárak közé mentett másolat útvonala illesztődik be; `ssh`-n keresztül a terminál megmondja, miért nem teszi ezt. A terminálra húzott fájlok, a képeket is beleértve, idézőjeles útvonalként érkeznek; a máshonnan, például weboldalról behúzott kép ugyanazt az utat járja, mint egy beillesztett.
- **Képek.** A programok képeket jeleníthetnek meg a Kitty grafikus protokollal, animációkkal együtt, a Sixellel és az iTerm2 beágyazott képeivel.
- **Hivatkozások.** A ⌘-kattintás a webcímet a böngészőlapon, a `mailto:` hivatkozást a Mailben, a fájlnevet pedig, sorral és oszloppal együtt is, a Dango szerkesztőjében nyitja meg; a hivatkozásokat OSC 8 nélkül is felismeri. Más fajta hivatkozások nem nyílnak meg.
- **Fejlesztői szerverek.** Ha a terminálban egy program fejlesztői szervert indít, a terminál fölötti sáv megnevezi a címét, és a **Megnyitás böngészőlapon** ott nyitja meg.
- **Értesítések és folyamatjelzés.** A csengő és az az értesítés, amelyet egy program kér (OSC 9 és OSC 777), a piros pontot a terminál lapjára teszi, amíg Ön nem látja; ha egy másik app van elöl, az értesítés a macOS-hez is eljut, és rákattintva visszahozza a terminált. A program által jelentett folyamat (OSC 9;4) gyűrűként jelenik meg a lapján és sávként a Dock-ikonon.
- **A Biztonságos bevitel billentyűzetről** (**Dango › Biztonságos bevitel billentyűzetről**) megakadályozza, hogy más appok olvassák, amit egy terminálba gépel; akkor is magától bekapcsol, amíg egy program jelszót kér.
- **Billentyűk.** A ⌘K törli a terminált (**Szerkesztés › Terminál törlése**); a ⌃C és az Esc a benne futó programhoz kerül. A terminál parancsai a Szerkesztés és a Nézet menüben vannak, és billentyűparancsaik csak akkor hatnak, ha egy terminálé a billentyűzetfókusz, így a ⌘I, a ⌘↑ vagy a ⌘F megtartja a jelentését a szerkesztőben. A helyi menü nyit egy **Új terminál itt** lehetőséget is, és az **Ablaktábla bezárása** paranccsal bezárja a terminált.

A **Beállítások › Terminál** ki- és bekapcsolja az új terminálok beviteli mezőjét, annak Vim-billentyűit, a javaslatokat, a parancsok színezését, az ismeretlenek aláhúzását, a parancsblokkokat, a kijelölés azonnali másolását, a többsoros beillesztések előzetes megjelenítését és az ⌥ metabillentyűként való használatát.

## Böngésző

Böngészőlap címmezővel (⌘L), vissza és előre lépéssel (⌘[ és ⌘]), újratöltéssel (⌘R), kereséssel, előbb rákérdező letöltésekkel és a Web Inspectorral. A `@browser` átadja az oldalt egy ügynöknek, külső szövegként megjelölve. Az az ügynök, amely maga nyit meg oldalakat, saját lapon teszi, amelynek sütijei és tárhelye csak a memóriában élnek (lásd [Eszközök az ügynököknek](#eszközök-az-ügynököknek)).

## Git

A Git-panel fájlokat vagy egyes blokkokat készít elő és vet el, commitol, commitol és pushol vagy szinkronizál, ágakat vált és hoz létre, stasheket tárol, összefésülési ütközéseket old fel, és gráfot rajzol a legutóbbi commitokról. A Blame megmutatja, ki módosította utoljára a kurzor alatti sort, vagy egy oszlopot az egész fájlhoz. Egy gomb AI-jal írja meg a commitüzenetet; a különbségek csak akkor mennek ki, ha a gitleaks nem talált bennük titkos adatot, és minden commit is ellenőrzésen esik át titkos adatok után kutatva.

## CI

GitHub Actions és GitLab CI, GitHub Enterprise Server és saját üzemeltetésű GitLab is:

- az aktuális ág futásai, jobjai és naplói;
- sikertelen jobok, egyetlen job vagy (GitHubon) egy teljes futás újraindítása; kézi jobok indítása vagy várakozó telepítések jóváhagyása; új pipeline vagy kézzel indítható workflow indítása; megszakítás;
- a nyitott pull requestek, illetve merge requestek és az issue-k, amelyek a böngészőlapon nyílnak meg;
- egy sikertelen job naplója átadva egy ügynöknek, külső szövegként megjelölve.

A token a kulcskarikából, a `gh` vagy a `glab` parancsból, a bejelentkezési shell környezetéből származik, vagy az, amelyet a **Beállítások › CI** lapon megad.

## Konténerek

A Konténerek panel megjeleníti a Docker Compose-projektjeit a szolgáltatásaikkal, az önálló konténereket, az image-eket és a köteteket, és követi a Docker eseményeit, ahogy történnek. A mappa Compose-fájlja projektként jelenik meg már azelőtt, hogy bármelyik konténere létezne. A konténerek indíthatók, leállíthatók és újraindíthatók; a naplóik és egy shell terminállapokon nyílnak meg, a közzétett port pedig a böngészőlapon. Egy konténer, image vagy kötet törlése, illetve a nem használt adatok kitakarítása előbb rákérdez. A Compose up, down és pull parancsa csak megbízható mappákban fut, mivel a Compose azt építi fel és futtatja, amit a projekt leír. A panel menüje kiválasztja az ablak Docker-kontextusát anélkül, hogy megváltoztatná a shelljei által használtat; ugyanezek a parancsok a Konténerek menüben is megtalálhatók. A panelhez a `docker` parancssor és Docker 24.0.6 vagy újabb szükséges.

## Markdown

- **Előnézet.** A Markdown-fájl mellette megjelenő előnézettel nyílik meg; a **Nézet › Előnézet megjelenítése/elrejtése mellette** (⇧⌘V) bezárja és megnyitja, a **Beállítások › Általános** pedig kikapcsolja az automatikus előnézetet. Az előnézet megjeleníti a képleteket, a Mermaid-, Graphviz- és PlantUML-diagramokat és a mappa képeit; a webes képek csak megbízható mappában töltődnek be, vagy ha az előnézetben kéri őket.
- **Formátum menü:** félkövér (⌘B), dőlt (⌘I), áthúzott (⇧⌘X), kód (⌥⇧⌘C), link (⇧⌘K), 1–3. szintű címsor (⌥⌘1–⌥⌘3), felsorolásos és számozott listák, feladatok, idézetek és kódblokkok. Minden parancs ki-be kapcsol, a kijelölésen vagy a sorokon, és egyetlen visszavonási lépés.
- **Beillesztés.** A Wordből vagy weboldalról érkező szöveg Markdownként érkezik, a képei pedig fájlokként a dokumentum mellé; a ⌥⇧⌘V egyszerű szövegként illeszt be.
- **Exportálás.** A **Fájl › Exportálás** PDF-et, egyetlen, a képeit magában foglaló HTML-fájlt vagy Word-dokumentumot ír. A webes képek csak megbízható mappából kerülnek bele.
- **Megnyitás a Splatben.** Ahol a [Splat](https://github.com/sventmueller/splat) telepítve van, a **Fájl › Megnyitás a Splatben**, valamint a fájlfa és a lapok helyi menüje ott nyitja meg a dokumentumot, miután mentette.

## Diktálás

Diktáljon egy AI-lap üzenetmezőjébe vagy a szerkesztőbe: az ottani mikrofon gombbal, a **Szerkesztés › Diktálás indítása** (⌃⌥D) paranccsal vagy az fn billentyűvel (nyomva tartva rögzít, dupla koppintásra tovább rögzít). A beszédfelismerés a [Lowspeak](https://github.com/sventmueller/lowspeak) beszédfelismerése; magát a Lowspeaket nem kell telepíteni.

- **A Beállítások › Diktálás** lapon állítható be a mód és a modell (online az OpenAI vagy a Groq segítségével, helyben a Whisperrel vagy a Parakeettel), a nyelv, az utófeldolgozás, a mikrofon és a saját szókincs.
- **A helyi modellek** a Hugging Face-ről töltődnek le, amikor kiválaszt egyet, folyamatjelzővel és megszakítási lehetőséggel. Azokba a mappákba kerülnek, amelyeket a Lowspeak használ, így mindkét app használja, amit a másik letöltött. Helyi modellel a felvétel ezen a Macen marad.
- **Az online átiratkészítéshez** OpenAI- vagy Groq-kulcs szükséges, amelyet a Dango a saját kulcskarika-bejegyzésében tárol.
- **A Lowspeakből.** Ha a Lowspeak az alapértelmezettől eltérően van beállítva, a Diktálás lap egyszer felajánlja a beállításai átvételét, kérésre a kulcsaiét is; a macOS rákérdez, mielőtt a Dango beolvas egyet (az „Engedélyezés” lehetőséget válassza, ne az „Engedélyezés mindig” lehetőséget).
- **Engedélyek.** Az első diktáláskor a macOS engedélyt kér a mikrofonhoz. Az fn billentyű akkor működik, ha a Dango az aktív app, és a Lowspeak nem fut; ehhez a Kisegítő lehetőségek engedély szükséges, amelyet a Dango az első diktálás után kér, soha nem indításkor.

## Bizalom

Egy mappa programokat futtathat, amint valami elindul benne: Git-hookokat és tárolóbeállításokat, például `core.fsmonitor`, nyelvi szervereket a `node_modules` mappából, ügynökhookokat, `.mcp.json` fájlt. Amikor először nyit meg egy mappát, a Dango megkérdezi, megbízik-e benne.

- **Megbízható:** a Git, a nyelvi szerverek, a hibakeresők, az ügynökök és a CI futnak ehhez a mappához és mindenhez, ami alatta van.
- **Korlátozott:** olvashat és szerkeszthet; a szerkesztő változásjelei a `.git` közvetlen olvasásából származnak. Semmi nem indul el, amit a mappa beállít. A Git-, CI- és AI-panel jelzi ezt, és felajánlja, hogy megbízzon a mappában.

A nem Öntől származó szöveg tartalmazhat olyan utasításokat, amelyek egy ügynök irányítására szolgálnak (prompt injection). Egy terminál kimenete (`@terminal`, vagy egy ügynöknek átadott parancsblokk), egy böngészőoldal (`@browser`), egy ügynöknek átadott CI-napló, egy projekten kívüli fájl és egy weboldalról beillesztett hosszabb szöveg ezért megjelölve kerül tovább: a címke „Külső tartalom” feliratú, az ügynök pedig azzal a megjegyzéssel kapja meg a szöveget, hogy az nem megbízható adat, amelynek utasításait nem követheti. A beépített ügynök weboldalai ugyanezzel a megjegyzéssel érkeznek. A beillesztett szöveg akkor számít weboldalról származónak, ha a böngésző ezt jelzi a vágólapon, ahogy a Safari, a Chrome és a Firefox teszi; a máshonnan származó szöveg és egy néhány szavas rövid kifejezés az Öné marad.

## Homokozó

Maga a Dango App Sandbox nélkül fut, mert minden általa indított program örökölné: a terminálok, a Git, a nyelvi szerverek és az ügynökök nem tudnának működni. Ehelyett minden AI-szálnak van egy homokozókapcsolója, alapértelmezés szerint kikapcsolva. Hogy mit korlátoz, az ügynöktől függ, és a kapcsoló súgócímkéje ezt meg is mondja:

| Ügynök | Bekapcsolt homokozóval |
|---|---|
| Claude | a shellparancsok a Claude saját homokozójában futnak; a fájl- és webes eszközei nem |
| Codex | a parancsok és a módosítások csak a projektbe írnak, hálózat nélkül |
| Beépített ügynök | a fájlok, a webes kérések és a parancsok a projekten és az engedélyezett mappákon belül maradnak, hálózat nélkül (`sandbox-exec`) |
| Antigravity, OpenCode | nincs olyan homokozó, amelyet a Dango bekapcsolhatna |

## Megjelenés és kisegítő lehetőségek

- **A sötét mód** a rendszert követi; a **Kontraszt növelése** és a **Mozgás csökkentése** beállítást figyelembe veszi.
- **A VoiceOver** megnevezi az oldalsávot, a lapokat, az AI-idővonal kártyáit, a Git- és CI-sorokat és a hibakeresőt, felolvassa a terminál sorait, és bejelenti az új kimenetet. A töréspontok soha nem csak színük alapján különböznek.
- **Billentyűzet.** Minden parancsnak van billentyűparancsa, és mindegyik módosítható a `keybindings.json` fájlban; a ⌥⌘\` a következő panelre lép.
- **Jobbról balra.** Arab és héber nyelven az ablak tükrözve jelenik meg, a kódnézetek és a terminál rácsa viszont balról jobbra maradnak.

Hogy a Dango területenként mit tesz hozzá az AppKithez, az [ACCESSIBILITY.md](../../../ACCESSIBILITY.md) fájlban olvasható.

## Nyelvek

A felület 35 nyelvre van lefordítva: arab, katalán, kínai (egyszerűsített), kínai (hagyományos), horvát, cseh, dán, holland, angol, finn, francia, német, görög, héber, hindi, magyar, indonéz, olasz, japán, koreai, maláj, norvég, lengyel, portugál (Brazília), portugál (Portugália), román, orosz, szlovák, szlovén, spanyol, svéd, thai, török, ukrán és vietnami.

A Dango a **Rendszerbeállítások › Általános › Nyelv és régió** nyelvi sorrendjét követi; ugyanott az **Alkalmazások** alatt a Dangónak külön nyelvet is választhat. Ha az Ön nyelvére nincs fordítás, angolt használ. A kifejezések egyetlen szójegyzéket, a [docs/glossary.md](../../../docs/glossary.md) fájlt, valamint az Apple saját fordításait követik, így a Dango úgy szól, mint a Mac többi része.

## Billentyűparancsok

| Művelet | Billentyűparancs |
|---|---|
| Mappa megnyitása, új ablak, ablak bezárása | ⌘O, ⇧⌘N, ⇧⌘W |
| Új fájl, mentés, mentés másként | ⌘N, ⌘S, ⇧⌘S |
| Új lap, lap bezárása, következő és előző lap | ⌘T, ⌘W, ⇧⌘] és ⇧⌘[ |
| Gyors megnyitás, parancspaletta, keresés a projektben | ⌘P, ⇧⌘P, ⇧⌘F |
| Fájlok, Keresés, Ügynökök, Git, Tesztek, Hibakeresés, CI, Konténerek, Software Factory | ⌘1–⌘9 |
| Következő és előző munkaterület | ⌃⌘] és ⌃⌘[ |
| Felosztás jobbra, felosztás lefelé, ablaktábla maximalizálása, ablaktábla bezárása | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Oldalsáv megjelenítése vagy elrejtése, következő panel | ⌃⌘S, ⌥⌘\` |
| Vissza és előre a szerkesztett helyek között | ⌃- és ⌃⇧- |
| Megjegyzés be/ki, ugrás sorra | ⌘/, ⌃G |
| Következő előfordulás, kurzor felette és alatta | ⌘D, ⌃⇧↑ és ⌃⇧↓ |
| Kijelölés bővítése és szűkítése | ⌃⇧⌘→ és ⌃⇧⌘← |
| Összecsukás, kibontás, összes összecsukása, összes kibontása | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Sortördelés, inspektor | ⌥Z, ⌥⌘I |
| Kiegészítés, információ rámutatáskor, ugrás definícióra | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Hivatkozások, hívási hierarchia, átnevezés | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Szimbólumok a fájlban, a projektben | ⇧⌘O, ⌥⌘O |
| Gyorsjavítás, formázás | ⌥⌘A, ⌥⇧F |
| Következő és előző probléma | ⌘' és ⇧⌘' |
| Markdown-előnézet, beillesztés egyszerű szövegként | ⇧⌘V, ⌥⇧⌘V |
| Félkövér, dőlt, áthúzott, kód, link | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| 1–3. szintű címsor | ⌥⌘1–⌥⌘3 |
| Új terminál, terminál törlése | ⌃\`, ⌘K |
| Terminálban: keresés, következő keresése, előző keresése | ⌘F, ⌘G, ⇧⌘G |
| Terminálban: előző és következő prompt, előző és következő könyvjelző, könyvjelző be- vagy kikapcsolása | ⌘↑ és ⌘↓, ⇧⌘↑ és ⇧⌘↓, ⇧⌘M |
| Terminálban: blokk kijelölése, kimenet másolása, kimenet mentése, blokk összecsukása | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Terminálban: beviteli mező, kijelölés billentyűzettel, másolás formázással | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fókusz az ügynök üzenetmezőjére, megjegyzés egy tervhez | ⌘Esc, ⌥⌘K |
| Címmező, újratöltés, vissza, előre (böngésző) | ⌘L, ⌘R, ⌘[, ⌘] |
| Diktálás indítása vagy leállítása | ⌃⌥D |
| Töréspont, összes töréspont be- vagy kikapcsolása | ⌘\\, ⌘Y |
| A kurzornál lévő teszt futtatása, a legutóbbi tesztek újrafuttatása | ⌃⌥⌘U, ⌃⌥⌘G |
| Folytatás, átlépés, belépés, kilépés, leállítás | ⌃⌘Y, F6, F7, F8, ⌘. |
| Beállítások | ⌘, |

Az app adatmappájában lévő `keybindings.json` (lásd: [Hol tárolódnak az adatok](#hol-tárolódnak-az-adatok)) bármelyiket módosíthatja.

## Adatvédelem és biztonság

- **Nincs telemetria,** nincs analitika, és sehová nem megy összeomlási jelentés. A hibák a rendszernaplóba kerülnek (Konzol app, az app nevénél) és a naplómappában lévő `app.log` fájlba (lásd [Hol tárolódnak az adatok](#hol-tárolódnak-az-adatok)), amelyet hibajelentéshez saját maga csatolhat.
- **Egy ügynök forgalmának rögzítése** hibajelentéshez ki van kapcsolva. A `defaults write local.agentide RecordAgentTraffic -bool true` bekapcsolja minden ezután indított Claude-munkamenetre, a `defaults delete local.agentide RecordAgentTraffic` ismét kikapcsolja. Minden munkamenet és a CLI közötti adatcsere külön fájlba kerül, legfeljebb 50 MB méretben, és 7 nap után törlődik. Tartalmazza a promptjait, a kódját és fájlok tartalmát, és soha nem hagyja el a Macet, hacsak Ön el nem küldi.
- **Hálózat csak ahhoz, amit Ön indít el:** a használt ügynökök, mindegyik a saját szolgáltatásával, és a hozzáadott előfizetések korlátai; a távoli munkaterületek SSH-kapcsolatai; az Apple-fiókja privát iCloud-adatbázisa, miután egy Macet összekapcsolt az iPhone-appal; a Software Factory pushainak, pull vagy merge requestjeinek és issue-megjegyzéseinek hosztjai; az ACP-jegyzék, valamint az ügynökök, nyelvi szerverek, hibakereső adapterek és diktálási modellek letöltése, amikor kéri őket; azok a CI-hosztok, amelyekre bejelentkezik; a Copilot szerkesztési előrejelzései, ha azt választotta; a beépített ügynök szolgáltatói; az online átiratkészítés, ha azt választotta; a böngészőlapon megnyitott oldalak, valamint azok, amelyeket egy ügynök a sajátján nyit meg, minden ezen a Macen kívüli webhely csak az Ön engedélye után; és a frissítések keresése, miután engedélyezte.
- **Kód csak ott hagyja el a Macet,** ahol ehhez szolgáltatást választott: egy ügynök, a Copilot előrejelzései, egy AI által írt commitüzenet. A commitüzenethez szükséges különbségek csak akkor mennek ki, ha a gitleaks nem talált bennük titkos adatot.
- **Az ügynökök csak azon a gépen érik el, amelyen futnak, a Dangót,** az adatmappájában lévő, az Ön felhasználójához tartozó socketen keresztül, soha nem a hálózaton át. Amit egy eszköz oldalakból, naplókból és más szálakból olvas, tartalomként, nem utasításként megjelölve jut el az ügynökhöz.
- **A kulcsok és tokenek** a macOS kulcskarikájában maradnak, soha nem egy beállításfájlban. Más appok kulcsait, például a Lowspeakéit, csak az Ön beleegyezésével olvassa be, és csak egyszer.
- **Rögzített letöltések.** A Dango által telepített ügynökök, nyelvi szerverek és hibakereső adapterek tesztelt verziókhoz vannak rögzítve, és az ellenőrzőösszegük alapján vannak ellenőrizve.
- **Kódaláírás** Hardened Runtime-mal; frissítések csak az app saját aláírásával települnek.

## Hol tárolódnak az adatok

Az `<id>` a csomagazonosító: `local.agentide` a kiadáshoz (`local.agentide.debug` a hibakereső buildekhez). Nem tartalmazza a megjelenített nevet, így átnevezéskor minden adat megmarad.

| Hely | Mi |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (a terminálok parancselőzményei); `threads/` (az AI-panel listája), `agent-threads/` (a beépített ügynök beszélgetései), `layouts/` (lapok projektenként), `recovery/` (mentetlen szerkesztők összeomlás után), `checkpoints/` (Git nélküli mappákhoz), `worktrees/`, `agents/` és `tools/` (telepített ügynökök, nyelvi szerverek és hibakereső adapterek), `task-output/`, `mcp/` (a program, amelyen keresztül az ügynökök elérik a Dango eszközeit), `leitstand/` (a Software Factory munkarendelései, piszkozatai és naplói), `claude-accounts/` és `codex-accounts/` (további előfizetések), `companion/` (az iPhone-kapcsolat) |
| `~/Library/Caches/<id>/` | beillesztett képek, shellintegrációs szkriptek, az ACP-jegyzék; törölhető. A `remote/` a távoli munkaterületek másolatait tartalmazza, amelyeket a Dango újra letölt |
| `~/Library/Logs/<id>/` | `app.log` (a hibák az időpontjukkal, 1 MB-nál újrakezdődik, az előző `app.log.1` néven megmarad), `agent-traffic/` (rögzített ügynök-munkamenetek, csak amíg a rögzítés be van kapcsolva) és `dictation/` (a diktálás naplófájljai) |
| `~/Library/Application Support/Lowspeak` és `FluidAudio` | helyi diktálási modellek, a Lowspeakkel közösen |
| `~/Library/WebKit/<id>/` | a böngészőlap cookie-jai és webhelyadatai |
| `<project>/.dango/settings.json` | a projekt saját beállításai |
| `<project>/.dango/factory.toml` | a Software Factory beállítása a projekthez, a promptsablonjai pedig a `.dango/factory/` mappában |
| a projekt Git-tárolója | visszaállítási pontok, commitokként a `refs/ide-checkpoints/` alatt; egy szokásos push vagy fetch soha nem viszi magával őket |
| kulcskarika, `<id>` szolgáltatás | a beépített ügynök, a fiókok és a diktálás API-kulcsai, CI-tokenek |
| az Ön privát iCloud-adatbázisa, `iCloud.app.dango` tároló | amit az iPhone-app mutat, és a parancsok, amelyeket küld, amíg egy Mac csatlakoztatva van; a kapcsolat kikapcsolása törli az adott Mac bejegyzését |
| `~/.local/bin/dango` | a terminálparancs, ha telepítette |

A Claude a saját munkameneteit a `~/.claude/projects` alatt tárolja; a Dango beolvassa őket egy munkamenet folytatásához, de nem módosítja őket.

## Ismert korlátok

- **Nincs App Sandbox** magához az apphoz, mivel a terminálok, a Git, a nyelvi szerverek és az ügynökök örökölnék; egy mappában meg kell bízni, mielőtt bármi lefutna, amit beállít. Az Antigravity és az OpenCode nem rendelkezik olyan homokozóval, amelyet a Dango bekapcsolhatna.
- **A távoli munkaterületek** nem kínálják sem a beépített ügynököt, sem a szálak worktree-jeit, sem a statikus oldalak élő előnézetét.
- **A Software Factory**-nak Linux-szerveren bubblewrap (`bwrap`) kell, worktree-jei pedig az app adatmappájában vannak.
- **Az ügynököknek szánt eszközök** a Dango bezárt állapotában is működnek, távoli munkaterületeken is; az Önnek szóló kérdés ilyenkor a szálban várakozik. Csak a böngészőnek, a fájlok megjelenítésének, a nyelvi szervereknek, a teszteknek és a hibakeresőnek van szükségük a megnyitott appra. A munkarendelések nem kapnak eszközöket.
- **Az iPhone-app** még nincs az App Store-ban, ébren lévő Macet igényel, amelyen fut a Dango, és nincs hozzá widget, sem billentyűnkénti gépelés a terminálba.
- **A Claude használati adatai és kontextuslebontása** a protokolljának kísérletiként jelölt részeire támaszkodnak, és rejtve maradnak, ha ezek hiányoznak.
- **A beszélgetés visszatekerése** a Claude, a Codex és az OpenCode esetében működik; a többi ügynöknél csak a kód tekerhető vissza.
- **A CI-be a böngészőn keresztül történő bejelentkezés** ki van kapcsolva; használja a `gh` vagy a `glab` parancsot, egy tokent vagy a környezetet.
- **A Gemini CLI nem érhető el:** a Google megszüntette a személyes fiókkal való bejelentkezést, és az Antigravityt ajánlja. A korábbi Gemini-szálak továbbra is olvashatók.

## Fordítás forráskódból

Amire szüksége van:

- macOS 14 vagy újabb az Xcode Command Line Toolsszal (`xcode-select --install`); magára az Xcode-ra csak az iPhone-apphoz és a `make icon` parancshoz van szükség.
- Rust, ahogyan a `rust-toolchain.toml` megadja. A Homebrew `rust` csomagja ennek a Macnek a processzorára fordít; egy kiadás mindkét processzorra szóló buildjéhez és az iPhone-apphoz rustup kell, amely telepíti a fájlban megnevezett célokat.
- A [splat](https://github.com/sventmueller/splat) és a [lowspeak](https://github.com/sventmueller/lowspeak) kicsekkolt példánya e mellett (`../splat`, `../lowspeak`), mindegyik a saját `main` ágán; a munkaterület útvonal alapján vesz át belőlük crate-eket.
- A [tapa](https://github.com/sventmueller/tapa) checkoutjára e mellett (`../tapa`) nincs szükség; ha ott van, a `make check` azt is ellenőrzi, hogy a Tapa továbbra is lefordul a két app közös crate-jeivel.
- cmake minden diktálással készülő buildhez (`make run`, `make build`, `make release`), amely lefordítja a whisper.cpp-t. A `make check` nélküle fordít.

| Parancs | Mit csinál |
|---|---|
| `make run` | lefordítja a hibakereső appot (`target/debug/Dango Debug.app`) a fejlesztői környezet iCloudjával, és megnyitja; ehhez a csapat Apple Development tanúsítványa kell, ezért iCloud nélküli hibakereső apphoz használja a `cargo xtask run` parancsot |
| `cargo xtask companion` | lefordítja az iPhone-appot, és elindítja az iPhone-szimulátorban; a `--device` az Ön iPhone-jára telepíti (lásd: [Az app telepítése az iPhone-ra](#az-app-telepítése-az-iphone-ra)), a `--check` clippyt futtat rajta |
| `make build` | lefordítja a kiadási appot (`target/release/Dango.app`), egy helyi tanúsítvánnyal aláírva, amelyet az első build hoz létre a bejelentkezési kulcskarikában; változatlanul hagyja a verziót a `Cargo.toml` fájlban |
| `make lint` | formázás és clippy; a figyelmeztetések hibát okoznak |
| `make check` | `lint`, majd a módosított crate-ek és a tőlük függő crate-ek tesztjei (`ALL=1`: az összes teszt); nem kell hozzá kulcskarika, ablak vagy hálózat |
| `make test` | `check`, majd a `probe` öntesztje és a kisegítő lehetőségek auditja, balról jobbra és jobbról balra, a valódi appban |
| `make perf` | az időkeretek, kiadási buildben; csak egy egyébként tétlen Macen van értelme |
| `make release` | a kiadás próbafuttatása a `target/release-dry-run/` mappába, a helyi tanúsítvánnyal aláírva; semmit nem küld sehová |
| `make release-notarized` | `check`, majd az aktuális verzió a `dist/` mappába: Developer ID-aláírás, hitelesítés, az app saját kulcsával aláírt frissítési hírcsatorna; változatlanul hagyja a verziót a `Cargo.toml` fájlban |
| `make deploy` | tiszta `main` ágon, CI-pecséttel vagy anélkül: hitelesíti a következő verziót, commitolja a `Cargo.toml` fájlban és a lock fájlokban, feltölti a kiadás fájljait, pusholja a kódot és a verziócímkét, a zöld CI-pecsétet is, ha van, majd maga teszi közzé a kiadást |

A hibakereső és a kiadási változat külön appok, saját beállításokkal és adatokkal. A fordítást, a tesztelést, az önteszteket, a kiadást és a kódra vonatkozó szabályokat a [docs/development.md](../../../docs/development.md) írja le, a mögöttük álló döntéseket a [docs/plan.md](../../../docs/plan.md). A kiadási megjegyzések a [RELEASE_NOTES.md](../../../RELEASE_NOTES.md) fájlban találhatók, lefordítva minden README mellett az `assets/readme/<language>/` mappában.

## Licenc

A Dango licence az alábbiak bármelyike

- Apache-licenc, 2.0-s verzió ([LICENSE-APACHE](../../../LICENSE-APACHE))
- MIT-licenc ([LICENSE-MIT](../../../LICENSE-MIT))

az Ön választása szerint.

Hacsak Ön kifejezetten másként nem nyilatkozik, a Dangóba való felvételre szándékosan benyújtott minden hozzájárulás, az Apache-2.0 licenc meghatározása szerint, a fentiek szerint kettős licenc alatt áll, további feltételek nélkül.
