<p><img src="../../readme-icon.png" alt="Icona del Dango" width="147" height="147"></p>

# Dango

**L’editor natiu de macOS per treballar amb agents de programació.**

El Dango reuneix el codi, els agents que el canvien i tot el que els envolta en una sola finestra, amb cada projecte com a espai de treball a la seva barra lateral, en aquest Mac o en un servidor per SSH: un editor amb servidors de llenguatge i prediccions mentre escrius, terminals, un navegador, Git, CI, un depurador i fils d’IA amb Claude, Codex, Antigravity, OpenCode o un agent integrat a l’app. La Software Factory converteix un objectiu en una ordre de treball que els agents planifiquen, construeixen i revisen mentre tu n’aproves el pla i n’acceptes el resultat, i l’app per a l’iPhone vigila els teus agents quan no ets davant del Mac. Cada agent treballa a la mateixa línia de temps, pregunta abans de canviar fitxers o executar ordres i deixa un punt de control abans de cada prompt, perquè puguis revisar i retrocedir el que ha fet, missatge a missatge. Res del que configura una carpeta s’executa abans que hi confiïs, i el text de fora arriba a un agent marcat com a no fiable. Dicta a l’editor i al camp del missatge; el reconeixement de veu es pot quedar al teu Mac. El Dango està escrit en Rust sobre controls reals d’AppKit, sense Electron, parla 35 idiomes i no té telemetria.

[![Descarrega Dango (Apple Silicon)](https://img.shields.io/badge/Descarrega_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Descarrega Dango (Intel)](https://img.shields.io/badge/Descarrega_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): signats i notaritzats per Apple, per a macOS 14 o posterior en Apple Silicon i Intel.

**Has trobat un error?** [Obre un issue](https://github.com/sventmueller/dango/issues/new) i indica amb quin agent i en quin tipus de projecte s’ha produït.

[![Rust, edició 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 o posterior](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon i Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit mitjançant objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 idiomes d’interfície](https://img.shields.io/badge/languages-35-4C9A2A) ![Sense telemetria](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Signat amb Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Llicència: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#llicència)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · **Català** · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Contingut

- [Funcions en resum](#funcions-en-resum)
- [Requisits](#requisits)
- [Instal·lació](#installació)
- [Primers passos](#primers-passos)
- [Espais de treball](#espais-de-treball)
  - [Espais de treball remots](#espais-de-treball-remots)
- [Agents IA](#agents-ia)
  - [La línia de temps](#la-línia-de-temps)
  - [Permisos i modes](#permisos-i-modes)
  - [Punts de control i worktrees](#punts-de-control-i-worktrees)
  - [Eines per als agents](#eines-per-als-agents)
  - [Traspassar un fil](#traspassar-un-fil)
  - [Comptes](#comptes)
- [Software Factory](#software-factory)
- [Automatització](#automatització)
- [App per a l’iPhone](#app-per-a-liphone)
  - [Instal·lar l’app a l’iPhone](#installar-lapp-a-liphone)
- [Editor](#editor)
- [Servidors de llenguatge](#servidors-de-llenguatge)
- [Proves](#proves)
- [Depurador](#depurador)
- [Terminal](#terminal)
- [Navegador](#navegador)
- [Git](#git)
- [CI](#ci)
- [Contenidors](#contenidors)
- [Markdown](#markdown)
- [Dictat](#dictat)
- [Confiança](#confiança)
- [Sandbox](#sandbox)
- [Aparença i accessibilitat](#aparença-i-accessibilitat)
- [Idiomes](#idiomes)
- [Dreceres de teclat](#dreceres-de-teclat)
- [Privadesa i seguretat](#privadesa-i-seguretat)
- [On són les dades](#on-són-les-dades)
- [Limitacions conegudes](#limitacions-conegudes)
- [Compilar des del codi font](#compilar-des-del-codi-font)
- [Llicència](#llicència)

## Funcions en resum

- **Tots els agents en una línia de temps.** Claude amb la seva pròpia ordre `claude`, Codex, Antigravity i OpenCode amb l’Agent Client Protocol, més des del registre ACP, i un agent integrat a l’app per a Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama i LM Studio. Respostes, crides a eines, sol·licituds de permís, plans, tasques, subagents i tasques en segon pla tenen el mateix aspecte, sigui quin sigui l’agent.
- **Revisar i retrocedir.** Abans de cada prompt, el Dango desa un punt de control. El que ha canviat un agent es pot revisar i retrocedir per missatge, i un fil pot treballar en el seu propi worktree de Git i lliurar la feina fusionant o amb cherry-pick.
- **Agents que fan servir el Dango.** Cada agent rep les eines del Dango sense configurar res: engega altres agents i els segueix, consulta els servidors de llenguatge, mira la teva pàgina en una pestanya de navegador pròpia i llegeix terminals i logs de CI. Tot el que té algun efecte t’ho pregunta primer. Un fil que arriba al límit continua amb un altre agent.
- **Espais de treball, locals i remots.** Cada projecte és un espai de treball a la barra lateral de la finestra; un clic hi canvia, i els altres continuen funcionant. Un espai de treball també pot ser en un servidor: el Dango s’hi connecta amb el teu propi `ssh`, hi executa terminals, Git i agents, i en manté una còpia de només lectura al Mac. Fitxers, terminals, pàgines web, fils d’IA, diffs i previsualitzacions són pestanyes de macOS, i una pestanya es divideix en àrees. La barra lateral conté Espais de treball, Fitxers, Cerca, Agents, Software Factory, Automatització, Git, Proves, Depura, Contenidors i CI.
- **La Software Factory.** Una ordre de treball és un objectiu amb criteris que es poden comprovar. Agents amb rols fixos la planifiquen, la construeixen i la revisen en el seu propi worktree; tu n’aproves el pla i n’acceptes el resultat, i no es fusiona res sense tu.
- **L’automatització.** El prompt d’un agent, un script o una ordre de treball a les hores que fixis, en aquest Mac o en un servidor, també amb el Dango tancat. Les issues de GitHub i GitLab només es duen a terme després que un mantenidor hi hagi donat el vistiplau.
- **L’app per a l’iPhone.** Els teus espais de treball, fils d’agents, ordres de treball, Git, CI, terminals i fitxers al telèfon, a través del teu propi iCloud: respon la pregunta d’un agent, envia un prompt, mira què ha canviat o parla amb l’app al cotxe. Encara no és a l’App Store; consulta [Instal·lar l’app a l’iPhone](#installar-lapp-a-liphone).
- **Un editor de codi de debò.** Colors de sintaxi, diversos punts d’inserció, plegat, `.editorconfig`, servidors de llenguatge per a 21 llenguatges amb compleció, anar a la definició, referències, canvi de nom, correccions ràpides i jerarquies, i prediccions mentre escrius de GitHub Copilot o d’un model local.
- **Depurador, Git i CI integrats.** Punts d’interrupció i execució pas a pas per a Rust, C, C++, Swift, Go, JavaScript, TypeScript i Python; preparar fragments solts, branques, stashes, conflictes i un graf de commits; execucions, jobs i logs de GitHub Actions i GitLab CI.
- **El terminal del Tapa.** Blocs d’ordres la sortida dels quals copies, desas o lliures a un agent, un camp d’entrada amb suggeriments del teu historial i del projecte, cerca a tot l’historial, imatges del Kitty, Sixel i l’iTerm2, i notificacions i progrés dels programes que s’hi executen.
- **Curós amb les teves carpetes.** Una carpeta en què no confies no inicia res: ni processos de Git, ni servidors de llenguatge, ni hooks, ni agents. Les ordres destructives de Git mai no es permeten per sempre, i els commits es revisen per buscar-hi secrets.
- **Dictat.** Parla a l’editor i al camp del missatge, en línia amb OpenAI o Groq o en local amb Whisper i Parakeet.
- **Natiu fins al moll de l’os.** Finestres, pestanyes, menús i barres d’eines d’AppKit, TextKit 2 per a l’editor, Metal per al terminal, WebKit només a la pestanya del navegador. El mode fosc, Augmenta el contrast i el VoiceOver funcionen com en qualsevol app del Mac.
- **En el teu idioma.** La interfície està en 35 idiomes: àrab, català, xinès (simplificat), xinès (tradicional), croat, txec, danès, neerlandès, anglès, finès, francès, alemany, grec, hebreu, hindi, hongarès, indonesi, italià, japonès, coreà, malai, noruec, polonès, portuguès (Brasil), portuguès (Portugal), romanès, rus, eslovac, eslovè, castellà, suec, tailandès, turc, ucraïnès i vietnamita.

## Requisits

- macOS 14 Sonoma o posterior, en Apple Silicon o Intel. El Dango es desenvolupa i es prova a macOS 27.
- Per als fils d’IA, l’agent que vulguis fer servir; consulta [Agents IA](#agents-ia).
- Per als servidors de llenguatge i els adaptadors de depuració, que el Dango instal·la quan l’hi demanes: Go per a gopls i `dlv`; Node.js per als servidors de TypeScript, Python, PHP, JSON, YAML, CSS, HTML i shell i per al depurador de JavaScript; les Xcode Command Line Tools per a clangd, sourcekit-lsp i `lldb-dap`. rust-analyzer es baixa de les seves versions de GitHub.
- Per a les prediccions mentre escrius, un pla de GitHub Copilot (el gratuït ja va bé) o un model fill-in-the-middle a Ollama o LM Studio.
- Per als espais de treball remots, accés per `ssh` a un servidor Linux o macOS amb `sha256sum` o `shasum`, `find` i `mv`; no cal instal·lar-hi res.
- Per a l’app per a l’iPhone, un iPhone amb iOS 18 o posterior, amb la sessió iniciada al mateix compte d’Apple que el Mac, i per al control per veu, la teva pròpia clau d’OpenAI.

## Instal·lació

**Des de la imatge de disc.** Cada versió té dues imatges de disc, `Dango-<version>-arm64.dmg` per a Apple Silicon i `Dango-<version>-x86_64.dmg` per a Intel, totes dues signades amb un Developer ID i notaritzades per Apple. Obre la del teu Mac i arrossega el Dango a la carpeta Aplicacions. Homebrew tria la correcta amb `brew install --cask sventmueller/tap/dango`.

**Actualitzacions.** El Dango de la imatge de disc es manté al dia amb [Sparkle](https://sparkle-project.org). En el segon inici pregunta si pot cercar actualitzacions pel seu compte; fins que no hi estiguis d’acord, no fa cap sol·licitud. **Dango › Cerca actualitzacions…** cerca immediatament. Les actualitzacions estan signades amb la clau pròpia de l’app, que Sparkle comprova abans d’instal·lar res. Una versió compilada per tu no té actualitzador.

**Des del codi font.** Consulta [Compilar des del codi font](#compilar-des-del-codi-font) i després mou `target/release/Dango.app` a `/Applications`.

**L’ordre de terminal.** **Dango › Instal·la l’ordre “dango”…** escriu un petit script a `~/.local/bin/dango`, sense permisos d’administrador; `~/.local/bin` ha de ser al teu `PATH`. Després, `dango .` obre la carpeta actual i `dango file.rs` un fitxer. El Dango mai no substitueix allà un fitxer que no hagi escrit ell mateix.

## Primers passos

1. **Obre una carpeta** amb ⌘O o `dango <folder>`. La primera vegada, el Dango et pregunta si hi confies (consulta [Confiança](#confiança)).
2. **La barra lateral** canvia entre Espais de treball, Fitxers (⌘1), Cerca (⌘2), Agents (⌘3), Software Factory (⌘9), Git (⌘4), Proves (⌘5), Depura (⌘6), Contenidors (⌘8) i CI (⌘7); amb un clic dret amagues els que no fas servir, i ⌃⌘S plega la barra lateral.
3. **Cada document és una pestanya** de la finestra, les pestanyes pròpies de macOS. El “+” al final de la barra de pestanyes i ⌘T ofereixen un fitxer nou, un terminal, el navegador i cada agent instal·lat, també en el seu propi worktree de Git; si mantens premut el “+”, apareix el mateix com a menú. **Mostra › Àrees** divideix una pestanya a la dreta (⌃⌘T) o a sota (⌃⌥⌘T).
4. **Obertura ràpida** amb ⌘P troba fitxers, i amb `#` els símbols del projecte; ⇧⌘F cerca i substitueix al projecte.
5. **Parla amb un agent** en una pestanya d’IA. ⌘Esc porta el focus del teclat al seu camp del missatge i de tornada.
6. **Configuració** amb ⌘, conté les pàgines General, Terminal, CI, Agents, Software Factory, Agent propi, Servidor de llenguatge, Dictat i Predicció.

La barra d’eines conté enrere i endavant pels llocs que has editat (⌃- i ⌃⇧-), la branca, botons per a un terminal nou, un fil d’IA nou i una pestanya de navegador nova, Divideix a la dreta i Divideix cap avall, el camp d’entrada del terminal, Obertura ràpida i el resum d’Activitat, que llista tot el que s’executa. La primera pestanya d’un espai de treball és la seva pàgina d’inici, amb la branca, els canvis i l’estat de la CI del projecte i les sessions recents per continuar. **Obre al costat** al menú contextual d’un fitxer mostra un segon document al costat del primer. Després d’un reinici o d’una fallada, cada finestra torna amb les seves pestanyes, i els editors amb text sense desar tornen amb aquest text. Imatges, àudio, vídeo, tipus de lletra i documents d’Office s’obren en una pestanya amb Quick Look, els PDF amb PDFKit.

## Espais de treball

El tauler Espais de treball, a la part superior de la barra lateral, llista els projectes d’una finestra. Un clic canvia a un d’ells mentre els altres continuen funcionant, i un punt indica un espai de treball amb agents que treballen o t’esperen. Arrossega les files per reordenar-les; el menú contextual canvia el nom d’un espai de treball, el mostra, en copia el camí o l’elimina, i el “+” ofereix les carpetes recents i **Ordinador remot…**. Una carpeta que obres s’afegeix a la finestra del davant, **Finestra › Espai de treball nou…** n’afegeix un, i ⌃⌘] i ⌃⌘[ canvien al següent i a l’anterior. Les finestres tornen amb els seus espais de treball en iniciar l’app. **Configuració › General › Espais de treball a la barra lateral** ho desactiva, i cada carpeta torna a tenir la seva pròpia finestra.

### Espais de treball remots

**Ordinador remot…** al tauler Espais de treball, o **Arxiu › Obre una carpeta en un ordinador remot…**, obre una carpeta en un servidor per SSH. El Dango fa servir l’`ssh` del sistema amb la teva configuració i les teves claus, i no instal·la res al servidor. La fila mostra el compte, la carpeta i si la connexió està establerta; el seu menú contextual torna a connectar, desconnecta o edita la connexió, i l’espai de treball es torna a connectar després d’un reinici.

- **Al servidor:** terminals, agents, desar, crear, canviar el nom i eliminar fitxers, i Git amb estat, preparació, commits, stashes i push. El depurador s’hi executa per a Go, Node.js, Python i Rust (Rust necessita LLDB al servidor).
- **Al Mac:** una còpia de només lectura de la carpeta, que llegeixen la llista de fitxers, la cerca, Obertura ràpida, la previsualització i els servidors de llenguatge. Només el mirall del Dango hi escriu.
- **Quan ho demanes:** les proves, el Prettier, Docker, els ports reenviats, la CI, els punts de control i els agents només s’inicien al servidor després de **Executa al servidor…**, perquè hi executen el codi del projecte.

## Agents IA

| Agent | Com funciona | Què necessita |
|---|---|---|
| Claude | l’ordre `claude`, a la qual es parla directament amb el seu protocol stream-json | `claude` instal·lat i amb la sessió iniciada; el Dango busca al `PATH` del shell d’inici de sessió, a `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` i `/usr/local/bin`. La sessió només s’inicia al mateix `claude` |
| Codex | `codex-acp` amb l’Agent Client Protocol (ACP) | Node.js i npm; el Dango instal·la el paquet de versió fixada quan l’hi demanes |
| Antigravity | `agy acp` | el teu propi `agy` al `PATH`, o la baixada de versió fixada, instal·lada quan ho demanes |
| OpenCode | `opencode acp` | el teu propi `opencode` al `PATH`, o la baixada de versió fixada, instal·lada quan ho demanes |
| Altres agents ACP | del registre ACP, que només es baixa quan ho demanes | el que indiqui l’entrada del registre; les entrades sense suma de verificació només s’instal·len després que ho confirmis |
| Agent propi | integrat a l’app, amb eines per a fitxers, cerca, ordres, diagnòstics i sol·licituds web | una clau d’API per a Anthropic, OpenAI, Google Gemini o OpenRouter, desada al clauer; Ollama o LM Studio en aquest Mac sense clau; qualsevol servidor que parli l’API d’OpenAI o d’Anthropic |

**Configuració › Agents** mostra quins agents té aquest Mac, instal·la els altres i les seves actualitzacions, i obre el registre ACP. Els agents que instal·la el Dango estan fixats a versions provades i es comproven amb les seves sumes de verificació publicades (npm integrity o SHA-256); el Dango no executa paquets `npx` sense versió.

### La línia de temps

Cada agent treballa en una pestanya d’IA amb la mateixa línia de temps: respostes, crides a eines amb la seva sortida, sol·licituds de permís, preguntes, plans per aprovar i comentar (⌥⌘K), tasques, subagents i tasques en segon pla. Dos botons a la capçalera de la pestanya llisten els subagents i processos en segon pla en curs. Esmenta un fitxer, `@terminal` o `@browser` per donar-ne el contingut a l’agent. Un punt verd a la pestanya indica una sessió que treballa, un de vermell una sessió que t’espera, i una notificació avisa quan acaba o espera mentre mires una altra cosa. Amb Claude, la línia d’estat mostra el context i l’ús.

### Permisos i modes

Els fils nous comencen en el mode “Manual”: l’agent pregunta abans de canviar fitxers o executar ordres. Per a les ordres destructives de Git (`push --force`, `reset --hard`, `clean -fd`), el Dango no ofereix “Permet sempre”. L’agent propi desa les seves regles de “Permet sempre” per projecte, les llista a **Configuració › Agent propi** i pregunta cada vegada per les ordres destructives de Git, tingui el que tingui desat; Claude i els agents ACP desen aquestes regles a la seva pròpia configuració. Amb “Permet‑ho tot” i sense sandbox, el fil mostra un avís permanent.

### Punts de control i worktrees

Abans de cada prompt, el Dango desa un punt de control, com a commit sota `refs/ide-checkpoints/` al repositori del projecte, o a la seva pròpia carpeta per a un projecte sense Git; un push o un fetch normal mai no se’ls emporta. El que ha canviat un agent es pot revisar i retrocedir per missatge. Un fil pot treballar en el seu propi worktree de Git: el tauler de Git mostra el que ha canviat i n’incorpora la feina fusionant o amb cherry-pick.

### Eines per als agents

Els agents dels teus fils reben les eines pròpies del Dango en engegar-se, a través d’un servidor MCP local anomenat `dango`; els seus fitxers de configuració es queden tal com són. Amb aquestes eines, un agent

- llegeix altres fils, també els anteriors i el que van canviar, terminals, execucions de CI, ordres de treball i el que queda de les teves subscripcions, veu el que tens obert i seleccionat, et mostra un fitxer o un diff i t’envia una notificació;
- engega altres agents en pestanyes pròpies, com a màxim tres alhora, els segueix i els atura. Un agent engegat així treballa en el mode més semblant al de l’agent que l’ha engegat i no en pot engegar d’altres. **Atura-ho tot** al tauler Agents els atura tots alhora;
- troba definicions, usos, cridadors, tipus, implementacions, documentació i problemes amb els servidors de llenguatge que ha instal·lat el Dango, engegant el que cal si no n’hi ha cap en marxa, canvia noms a tot el projecte, formata i mou fitxers juntament amb les seves importacions;
- executa les teves proves al tauler Proves i fa servir el depurador: punts d’interrupció, execució pas a pas, variables i expressions, en una sessió que tu veus;
- fa servir un navegador propi amb fins a vuit pestanyes i cap dels teus inicis de sessió: llegeix pàgines, hi fa clic, arrossega, escriu, emplena formularis, respon als diàlegs, puja i baixa fitxers, executa JavaScript, llegeix la consola i les sol·licituds de xarxa, respon les sol·licituds en lloc del servidor i mostra una pàgina en una altra mida, en mode fosc o com el navegador d’un iPhone. Fa imatges de la pàgina, sencera o d’un sol element, i desa PDF. Un agent en un espai de treball remot hi obre el `localhost` de la seva pròpia màquina;
- obre terminals, hi escriu i els tanca, fa commits i push, torna a executar jobs de CI, dirigeix les ordres de treball i configura automatitzacions.

Llegir al projecte propi de l’agent no pregunta res. Engegar agents, executar proves i programes, llegir un altre projecte i cada lloc web fora d’aquest Mac es pregunten una vegada per projecte, i les pàgines incrustades d’altres llocs es queden buides fins que se’n permet el lloc; els terminals, els commits, els push, la CI, les ordres de treball, les automatitzacions i cada pujada a un lloc web es pregunten cada vegada. Només es poden pujar fitxers del projecte o de la carpeta pròpia del navegador, i cap que sembli contenir claus o contrasenyes. Cap eina no respon sol·licituds de permís, no accepta ordres de treball, no confia en una carpeta ni canvia la configuració de seguretat. El que has permès es pot retirar a **Configuració › Agents**, on també es poden desactivar les eines, el navegador, els servidors de llenguatge i les proves amb el depurador per separat.

Claude, Codex, OpenCode i Antigravity també poden fer servir les eines des de qualsevol altre terminal: el Dango pregunta una vegada si s’hi ha de registrar, mitjançant la seva pròpia ordre `mcp add`, i cadascun té el seu interruptor a la mateixa pàgina.

### Traspassar un fil

**Traspassa a**, a la capçalera d’un fil, al menú contextual del tauler Agents i a l’avís que s’ha arribat a un límit, obre una pestanya amb un altre agent a la mateixa carpeta. Aquest rep com a primer missatge la tasca, un historial abreujat i els fitxers canviats, i continua. L’agent anterior no ha d’ajudar, de manera que això funciona quan és al límit; el seu fil es conserva i diu qui l’ha agafat. Un agent a qui ho demanis pot traspassar la seva tasca ell mateix, amb un resum propi.

### Comptes

**Configuració › Agents › Utilitza diversos comptes** afegeix un menú de comptes a la barra d’eines. Canvia entre la teva pròpia sessió de `claude` o `codex`, altres subscripcions, cadascuna amb la sessió iniciada amb `claude auth login` o `codex login` en una carpeta de configuració pròpia, i claus d’API, que es queden al clauer. El menú mostra els límits de cinc hores i setmanals de cada subscripció, i les sessions i ordres de treball noves fan servir el compte que has triat.

## Software Factory

La Software Factory (⌘9) executa ordres de treball: un objectiu amb criteris que es poden comprovar, escrit a mà o pres d’un issue amb **Converteix en ordre de treball** al tauler de CI. **Arxiu › Nova ordre de treball…** obre un esborrany, que admet fitxers, imatges i text, revisats abans per buscar-hi secrets. Amb planificació, un planificador escriu l’especificació, et pot fer preguntes o dividir l’objectiu en dues a vuit subordres, i tu l’aproves; directament, el constructor comença tot seguit. Una ordre simple és la via lleugera per a coses petites: un sol agent sense planificador ni revisor, criteris només si vols, i després les comprovacions del projecte i la teva acceptació. Agents amb rols fixos, planificador, constructor, revisor i ajudant, treballen en el seu propi worktree de Git, i les comprovacions del projecte i el revisor s’executen abans que vegis el resultat.

La pestanya de l’ordre de treball mostra el que s’executa ara, el diff amb acceptar i descartar per fragment, i l’informe de proves. Tu acceptes el resultat, i només llavors es fusiona; si ho demanes, la factory envia la branca, obre una pull request o merge request i comenta l’issue, després que gitleaks no hi hagi trobat cap secret. La primera ordre de treball d’un projecte configura la factory amb una execució de prova, i només una de verda escriu `.dango/factory.toml`. **Configuració › Software Factory** estableix el pressupost per ordre de treball, quantes se n’executen alhora i si les pausades es reprenen després d’un reinici.

## Automatització

El tauler Automatització llista el que s’executa sol al projecte, cada entrada amb un interruptor, la pròxima hora i com va anar l’última vegada. En seleccionar‑ne una s’obre una pestanya on la configures, l’executes ara i llegeixes les seves últimes 30 execucions. Una automatització és una d’aquestes quatre coses:

- **un prompt** per a un agent en una pestanya pròpia, en el mode de permisos que triïs;
- **un script** amb l’entorn del teu shell d’inici de sessió;
- **una ordre de treball** de la Software Factory, simple o amb planificador i revisor; no se’n crea cap mentre l’anterior encara estigui oberta;
- **issues amb vistiplau** de GitHub, GitLab, Forgejo o Gitea, fins al nombre per execució que fixis, cadascuna com a ordre simple.

S’executa cada tants minuts, en dies de la setmana, un cop al mes o una sola vegada. L’executa Dango Server, en aquest Mac o al servidor d’un espai de treball remot, de manera que el Dango pot estar tancat; un Mac que estava en repòs a l’hora prevista recupera l’execució una vegada en reactivar‑se. Cada execució té una durada màxima, una automatització que falla tres vegades seguides es desactiva, i **Posa‑ho tot en pausa** atura totes les planificacions del servidor.

El que et necessita és a dalt del tauler, sota **T’està esperant**: preguntes, canvis per acceptar, errors i troballes. Un agent que no ha trobat res a comunicar es queda callat.

**Una issue només es duu a terme després que un mantenidor hi hagi donat el vistiplau.** O el dones tu al tauler després de llegir‑ne el text, o bé, si ho permets per al projecte, el dona una etiqueta a GitHub i GitLab. El Dango comprova llavors qui ha posat l’etiqueta, que aquesta persona sigui ara mantenidor o superior i que el títol i el text no hagin canviat des de llavors; si alguna d’aquestes coses no es pot saber, la issue espera el teu clic. Els comentaris no es llegeixen mai, i res no va al repositori abans que ho acceptis. Els scripts i els prompts s’executen amb els teus permisos i sense sandbox; per treballar amb text d’altres persones, fes servir una ordre de treball.

## App per a l’iPhone

L’app per a l’iPhone mostra els espais de treball de tots els teus Mac amb els seus terminals, fils d’agents i ordres de treball, i comença pel que et necessita: preguntes dels agents, ordres de treball que esperen en una validació, pipelines fallits i terminals. Des del telèfon pots:

- **seguir un fil d’agent,** enviar un prompt, respondre les seves preguntes i sol·licituds de permís, aturar-lo o iniciar-ne un de nou, i mirar què ha canviat per punt de control, amb el diff i l’opció de retrocedir;
- **respondre des d’una notificació:** quan un agent espera un permís, la notificació porta Permet i Denega;
- **consultar Git i la CI,** fer commit i push en una carpeta de confiança, tornar a executar jobs fallits o fer que un agent els arregli;
- **llegir les últimes línies d’un terminal,** aturar l’ordre en curs, escriure una ordre quan el shell espera i obrir un terminal nou;
- **seguir i aprovar ordres de treball** de la Software Factory;
- **explorar els fitxers,** llegir i editar fitxers de text de fins a 256 KB, crear-ne de nous i previsualitzar imatges, PDF, àudio, vídeo i documents de fins a 20 MB;
- **parlar amb l’app** a través de la Realtime API d’OpenAI amb la teva pròpia clau, per exemple al cotxe per Bluetooth, i dictar al camp del missatge d’un fil. Un minut de conversa costa uns 2 a 5 cèntims. Els commits, els push, retrocedir i acceptar una ordre de treball no estan disponibles per veu, i un permís només es dona després que l’app te l’hagi llegit i hagis dit que sí.

El Dango no té cap servidor propi: el Mac i el telèfon intercanvien el seu estat i les ordres a través de la base de dades privada d’iCloud del teu compte d’Apple. Activa **Configuració › General › iPhone › Connecta amb l'app de l'iPhone** a cada Mac que vulguis veure; mentre està desactivat, aquest Mac no escriu res a iCloud. Els agents continuen funcionant al Mac, de manera que ha d’estar despert: una ordre per a un Mac que dorm espera fins a deu minuts, i l’app avisa quan un Mac no respon. Els fitxers de fora del projecte i els secrets com ara `.env` mai no arriben al telèfon.

### Instal·lar l’app a l’iPhone

L’app encara no és a l’App Store. Fins que hi sigui, només arriba a un iPhone compilada des del codi font i signada per l’equip de desenvolupadors d’Apple propietari del contenidor d’iCloud del Dango, perquè pugui parlar amb el Dango publicat:

1. Prepara el Mac com a [Compilar des del codi font](#compilar-des-del-codi-font), amb l’Xcode instal·lat i rustup, que afegeix els destins d’iOS que indica `rust-toolchain.toml`.
2. El certificat Apple Development de l’equip ha de ser l’única identitat “Apple Development” al clauer d’inici de sessió.
3. L’iPhone ha d’estar registrat al perfil de desenvolupament de l’equip, `assets/provisioning/companion-development.mobileprovision`; registrar un telèfon vol dir un perfil nou al repositori.
4. A l’iPhone, activa **Configuració › Privacitat i seguretat › Mode de desenvolupador**, connecta’l al Mac amb un cable una vegada i confia en el Mac.
5. Executa `cargo xtask companion --device`. Compila l’app, la signa, la instal·la al primer iPhone emparellat i l’inicia.
6. Al Dango del Mac, activa **Connecta amb l'app de l'iPhone**; per al control per veu, introdueix la teva clau d’OpenAI a la configuració de l’app, on es queda al clauer del telèfon.

Sense el certificat de l’equip, l’app igualment s’executa al Simulador d’iPhone: `cargo xtask companion --demo --show` l’inicia amb dades d’exemple.

## Editor

- **Colors de sintaxi, números de línia i marques de canvis** respecte de l’últim commit, cerca i substitueix, Obertura ràpida (⌘P) i cerca al projecte (⇧⌘F).
- **El sagnat** segueix el fitxer i `.editorconfig`: tabulacions o espais, sagnat automàtic, parelles de parèntesis.
- **Diversos punts d’inserció:** ⌥-clic, ⌥-arrossegar per a una columna, ⌃⇧↑ i ⌃⇧↓, ⌘D per a la següent aparició. **Amplia la selecció** (⌃⇧⌘→) i **Redueix la selecció** (⌃⇧⌘←) fan créixer i encongir la selecció seguint l’estructura del codi.
- **Paleta d’ordres** (⇧⌘P) troba per nom qualsevol ordre dels menús.
- **Plegat** (⌥⌘← i ⌥⌘→, amb ⇧ per a tot), comentar o descomentar (⌘/), anar a la línia (⌃G), espais visibles i ajustar les línies (⌥Z). Per a Rust, Go, TypeScript, JavaScript, Python i JSON, el plegat, l’esquema, les rutes de navegació i el Desplaçament fix funcionen sense servidor de llenguatge.
- **Els fitxers conserven la codificació**, la marca d’ordre de bytes i els finals de línia. Un fitxer que canvia al disc es torna a carregar si l’editor no té text sense desar; si no, una barra n’ofereix les diferències i una fusió. Un fitxer de 20 MB o més, o amb una línia de més de 10.000 caràcters, s’obre només per llegir amb un avís.
- **Prediccions mentre escrius.** Mentre escrius apareix un suggeriment en gris, i Tab l’accepta. Ve de GitHub Copilot o d’un model local a Ollama o LM Studio, segons el que hagis triat a **Configuració › Predicció**; un model local manté el teu codi en aquest Mac.
- **Minimapa i Desplaçament fix** (menú Editor): una imatge estreta de tot el fitxer al costat del text, i les línies de capçalera dels blocs on es troba la línia superior, fixades a sobre seu.
- **Diagnòstics al final de la línia** (menú Mostra): el missatge més greu de cada línia després d’un segon de repòs, amb un símbol per a la seva gravetat.
- **Previsualització en directe de pàgines estàtiques:** Editor › Obre a la pestanya del navegador serveix les pàgines d’una carpeta de confiança des del mateix Dango i torna a carregar la pestanya quan es desa un fitxer.
- **El Prettier** dona format a JavaScript, TypeScript, CSS, HTML, Markdown i més allà on el projecte el configura, amb el `node_modules/.bin/prettier` propi del projecte; l’opció `formatter` tria el formatador per a cada llenguatge.
- **Mode Vim** (Editor › Mode Vim): modes Normal, Inserir, Visual i Substituir, comptadors, operadors amb moviments i objectes de text, `.`, registres, marques i macros. `u` i ⌃R fan servir el desfer de l’editor, i una passada d’inserció és un sol pas. `"+` i `"*` són el porta-retalls; l’opció `vimClipboard` fa que el registre sense nom també sigui el porta-retalls. `/`, `?`, `n`, `N`, `*`, `:s` i `:%s` cerquen amb les expressions regulars de Rust, no amb els patrons del Vim: sense `\v`, i `\b` en lloc de `\<` i `\>`. Les ordres Ex són `:w`, `:q`, `:wq`, `:x`, `:noh` i `:<line>`. En mode Normal, ⌃G és del Vim en lloc d’anar a la línia.
- **Sincronització de la configuració** a través d’una carpeta de l’iCloud Drive (**Configuració › General**): la teva configuració i les teves dreceres et segueixen als teus altres Mac; els camins, les adreces locals i els consentiments es queden a cada un.

## Servidors de llenguatge

Go, Rust, TypeScript i JavaScript, Python, C, C++ i Objective-C, Swift, PHP, Ruby, C#, Java, scripts de shell, JSON, YAML, CSS, HTML, TOML, Markdown i Lua, i servidors propis des de **Configuració › Servidor de llenguatge**. El Dango instal·la un servidor quan ho demanes, a la seva pròpia carpeta d’eines, i fa servir el `tsc` d’un projecte de TypeScript quan pot fer de servidor de llenguatge.

El que aporten: diagnòstics (⌘' i ⇧⌘' passen de l’un a l’altre), informació del símbol (⌃⌘I), compleció (⌥Esc), ajuda de signatures, anar a la definició (⌃⌘J), a la definició de tipus i a la implementació, referències (⌃⇧⌘F), jerarquies de crides i de tipus (⌃⇧⌘H), canvi de nom (⌃⌘E), format (⌥⇧F), colors semàntics, plegat i l’esquema (⇧⌘O); tipus i noms de paràmetres dins de la línia; correccions ràpides i refactoritzacions darrere d’una bombeta (⌥⌘A); els símbols del projecte amb ⌥⌘O.

A més del servidor propi d’un fitxer, l’ESLint revisa el JavaScript i el TypeScript dels projectes que el fan servir, amb les seves correccions ràpides, i les abreviatures d’Emmet apareixen a la compleció per a HTML, CSS i JSX. El Dango els instal·la tots dos quan ho demanes; **Configuració › General** corregeix els problemes d’ESLint en desar, si vols.

## Proves

El tauler de Proves llista les proves d’una carpeta per paquet i fitxer amb el seu estat: `cargo test` o cargo-nextest, Go, pytest, Vitest i Jest. Un símbol al costat de cada prova al marge l’executa, ⌥-clic la depura, i una asserció fallida en marca la línia. El menú Depura executa la prova al punt d’inserció (⌃⌥⌘U), les últimes proves una altra vegada (⌃⌥⌘G) o totes, i depura la prova al punt d’inserció. Les proves només s’executen en carpetes de confiança, perquè executen el codi del projecte; `cargo test` llista les seves proves quan ho demanes, ja que llistar-les compila tots els programes de prova.

## Depurador

Punts d’interrupció, també amb condicions i com a logpoints, execució pas a pas, fils d’execució amb les seves piles de crides, variables i expressions vigilades a l’Inspector (⌥⌘I), valors al costat del codi mentre el programa està en pausa, i una consola de depuració que avalua en el frame en pausa.

| Llenguatge | Adaptador de depuració |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` de les Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | el depurador de JavaScript, sobre Node.js |
| Python | debugpy |

Es llegeix el `.vscode/launch.json` d’un projecte. El menú Depura fa servir les dreceres de l’Xcode: ⌘\\ posa un punt d’interrupció, ⌘Y els activa o desactiva tots, ⌃⌘Y continua, F6, F7 i F8 passen per sobre, entren i surten, ⌘. atura.

## Terminal

Els terminals s’obren com a pestanyes (**Arxiu › Nou terminal**, ⌃\`) amb el shell d’inici de sessió i el seu entorn. El terminal és el del [Tapa](https://github.com/sventmueller/tapa), amb un nucli VT propi, dibuixat amb Metal: xterm i VT520 amb el protocol de teclat del Kitty, enllaços OSC 8, sortida sincronitzada, truecolor i informes del ratolí, amb la mida de text de l’editor i els colors clars i foscos del Tapa. La seva integració amb el shell per a zsh, bash i fish es configura sola sense tocar els teus fitxers de configuració i t’acompanya quan et connectes a un altre amfitrió amb `ssh`. Després d’un reinici, un terminal torna com un shell nou a la carpeta on era, només en carpetes de confiança; el que mostrava no torna.

- **Blocs d’ordres.** Cada ordre i la seva sortida formen un bloc. ⌘↑ i ⌘↓ salten d’un prompt a un altre. **Seleccionar el bloc** (⇧⌘A), **Copia la sortida** (⌥⌘C), **Desa la sortida…** (⌥⌘S) i **Plegar/desplegar el bloc** (⇧⌘↩) actuen sobre el bloc actual; **Afegir/treure el marcador** (⇧⌘M) marca una línia, i ⇧⌘↑ i ⇧⌘↓ salten d’un marcador a un altre. Amb **Marca les ordres com a blocs** activat, una barra al marge mostra cada bloc, les ordres fallides es marquen, l’ordre en curs es queda a dalt mentre la seva sortida es desplaça, i uns botons sobre el bloc que hi ha sota el punter en mostren l’estat, la durada i les mateixes accions.
- **Envia el bloc a l’agent** (menú Edita i menú contextual del terminal) obre una pestanya d’IA nova amb la línia d’ordres i la sortida del bloc actual adjuntes com a Contingut extern (consulta [Confiança](#confiança)), i un esborrany que demana la causa quan l’ordre ha fallat, com fa el log d’un job de CI fallit. No té drecera fins que no n’assignes una a `terminal.blockToAgent` a `keybindings.json`.
- **El camp d’entrada.** **Mostra › Mostrar/ocultar el camp d’entrada** (⌘I) converteix la línia d’ordres en un camp de text a la part inferior del terminal, amb la carpeta i la branca de Git a sobre; els terminals nous segueixen la teva última elecció. Retorn envia tot el camp al shell. Necessita la integració amb el shell i s’aparta davant dels programes a pantalla completa com ara vim, htop o claude.
- **Els suggeriments** es mostren en gris just després del que escrius, amb el camp d’entrada i sense: del teu historial, amb la carpeta, la branca i el codi de sortida amb què es va executar cada ordre, d’especificacions per a més de 700 eines de línia d’ordres, i del projecte, com ara branques de git, contenidors de docker, scripts de `package.json` i objectius de make, just i cargo. → accepta un suggeriment; Tab completa i, amb diversos candidats, obre un menú que es filtra en escriure. Abans que escriguis, el camp pot suggerir l’ordre que sol venir després. Les ordres es pinten segons les seves parts, i la que el teu shell no pot executar rep un subratllat vermell discontinu. Els suggeriments no fan servir mai la xarxa i només inicien programes del `PATH` del shell d’inici de sessió.
- **Cerca** (⌘F, ⌘G i ⇧⌘G quan un terminal té el focus) cerca a tot l’historial, amb expressions regulars, distinció de majúscules i paraules senceres, i compta els resultats; la barra de desplaçament marca els resultats, els prompts i les ordres fallides.
- **Seleccionar i copiar.** Un doble clic selecciona sencera una URL, un camí, un hash o una adreça IP, i arrossegar amb ⌥ selecciona un rectangle. **Seleccionar amb el teclat** (⇧⌘C) mou una selecció amb les tecles del Vim, **Copia amb format** (⇧⌥⌘C) conserva els colors i els estils. Un programa només pot copiar amb OSC 52 mentre el seu terminal té el focus del teclat, i el terminal ho indica; cap programa no llegeix el porta-retalls.
- **Enganxar.** Un text que executaria una ordre al seu salt de línia, o que conté caràcters de control, es mostra primer en un quadre de diàleg, tret que el programa el llegeixi com a enganxament entre claudàtors (bracketed paste). Enganxar una imatge la lliura a un agent de programació que s’executi al terminal, que la llegeix ell mateix del porta-retalls, o enganxa el camí d’una còpia desada entre les memòries cau; per `ssh` el terminal diu per què no ho fa. Els fitxers deixats anar sobre un terminal, imatges incloses, arriben com a camins entre cometes; una imatge deixada anar des d’un altre lloc, com ara una pàgina web, segueix el mateix camí que una imatge enganxada.
- **Imatges.** Els programes poden mostrar imatges amb el protocol de gràfics del Kitty, animacions incloses, Sixel i les imatges en línia de l’iTerm2.
- **Enllaços.** ⌘-clic obre una adreça web a la pestanya del navegador, un enllaç `mailto:` al Mail, i un nom de fitxer, també amb la seva línia i columna, a l’editor del Dango; els enllaços es detecten fins i tot sense OSC 8. Els enllaços d’altres tipus no s’obren.
- **Servidors de desenvolupament.** Quan un programa del terminal inicia un servidor de desenvolupament, una barra sobre el terminal n’indica l’adreça, i **Obre a la pestanya del navegador** l’hi obre.
- **Notificacions i progrés.** La campana i una notificació que demana un programa (OSC 9 i OSC 777) posen el punt vermell a la pestanya del terminal mentre no el veus; mentre una altra app és al davant, la notificació també va a macOS, i fer-hi clic torna al terminal. El progrés que indica un programa (OSC 9;4) es mostra com un anell a la seva pestanya i com una barra a la icona del Dock.
- **Entrada de teclat segura** (**Dango › Entrada de teclat segura**) impedeix que altres apps llegeixin el que escrius en un terminal; també s’activa sola mentre un programa demana una contrasenya.
- **Tecles.** ⌘K esborra el terminal (**Edita › Esborra el terminal**); ⌃C i Esc van al programa que s’hi executa. Les ordres del terminal són als menús Edita i Mostra, i les seves dreceres només actuen mentre un terminal té el focus del teclat, de manera que ⌘I, ⌘↑ o ⌘F mantenen el seu significat a l’editor. El menú contextual també obre un **Nou terminal aquí** i tanca el terminal amb **Tanca l’àrea**.

**Configuració › Terminal** activa o desactiva el camp d’entrada per als terminals nous, les seves tecles del Vim, els suggeriments, els colors de les ordres, el subratllat de les desconegudes, els blocs d’ordres, copiar la selecció immediatament, mostrar primer els enganxaments de diverses línies i ⌥ com a tecla Meta.

## Navegador

Una pestanya de navegador amb camp d’adreça (⌘L), enrere i endavant (⌘[ i ⌘]), torna a carregar (⌘R), cerca, baixades que pregunten primer i l’inspector web. `@browser` dona la pàgina a un agent, marcada com a text de fora. Un agent que obre pàgines pel seu compte ho fa en una pestanya pròpia, les galetes i l’emmagatzematge de la qual només viuen a la memòria (consulta [Eines per als agents](#eines-per-als-agents)).

## Git

El tauler de Git prepara i descarta fitxers o fragments solts, fa commits, fa commit i push o sincronitza, canvia i crea branques, desa stashes, resol conflictes de fusió i dibuixa un graf dels commits recents. Blame mostra qui va canviar per última vegada la línia sota el cursor, o una columna per a tot el fitxer. Un botó escriu el missatge de commit amb IA; el diff només surt quan gitleaks no hi ha trobat cap secret, i cada commit també es revisa per buscar-hi secrets.

## CI

GitHub Actions i GitLab CI, també GitHub Enterprise Server i GitLab autogestionat:

- execucions, jobs i logs de la branca actual;
- tornar a executar jobs fallits, un sol job o, a GitHub, una execució sencera; iniciar jobs manuals o aprovar desplegaments en espera; iniciar un pipeline nou o un workflow que es pot iniciar a mà; cancel·lar;
- les pull requests o merge requests obertes i els issues, que s’obren a la pestanya del navegador;
- el log d’un job fallit lliurat a un agent, marcat com a text de fora.

El token ve del clauer, de `gh` o `glab`, de l’entorn del shell d’inici de sessió, o és un que introdueixes a **Configuració › CI**.

## Contenidors

El tauler de Contenidors mostra els projectes Compose de Docker amb els seus serveis, els contenidors solts, les imatges i els volums, i segueix els esdeveniments de Docker a mesura que passen. Un fitxer Compose de la carpeta apareix com a projecte fins i tot abans que existeixi cap dels seus contenidors. Els contenidors s’inicien, s’aturen i es reinicien; els seus logs i un shell s’obren en pestanyes de terminal, i un port publicat s’obre a la pestanya del navegador. Eliminar un contenidor, una imatge o un volum, i netejar les dades no utilitzades, demanen confirmació abans. Les ordres up, down i pull de Compose només s’executen en carpetes de confiança, perquè Compose construeix i executa el que descriu el projecte. El menú del tauler tria el context de Docker de la finestra sense canviar el que fan servir els teus shells; les mateixes ordres són al menú Contenidors. Cal la línia d’ordres `docker`, Docker 24.0.6 o posterior.

## Markdown

- **Previsualització.** Un fitxer Markdown s’obre amb la previsualització al costat; **Mostra › Mostra/amaga la previsualització al costat** (⇧⌘V) la tanca i l’obre, i **Configuració › General** desactiva la previsualització automàtica. La previsualització dibuixa fórmules, diagrames de Mermaid, Graphviz i PlantUML i les imatges de la carpeta; les imatges del web només es carreguen en una carpeta de confiança o quan les demanes a la previsualització.
- **Menú Format:** negreta (⌘B), cursiva (⌘I), ratllat (⇧⌘X), codi (⌥⇧⌘C), enllaç (⇧⌘K), capçaleres 1–3 (⌥⌘1–⌥⌘3), llistes amb vinyetes i numerades, tasques, citacions i blocs de codi. Cada ordre activa o desactiva, sobre la selecció o les línies, i és un sol pas de desfer.
- **Enganxar.** El text de Word o d’una pàgina web arriba com a Markdown, i les seves imatges com a fitxers al costat del document; ⌥⇧⌘V enganxa text sense format.
- **Exportar.** **Arxiu › Exporta** escriu un PDF, un sol fitxer HTML amb les imatges a dins o un document de Word. Les imatges del web només s’hi inclouen des d’una carpeta de confiança.
- **Obre a Splat.** Si [Splat](https://github.com/sventmueller/splat) està instal·lat, **Arxiu › Obre a Splat** i els menús contextuals de la llista de fitxers i de les pestanyes hi obren el document, després de desar-lo.

## Dictat

Dicta al camp del missatge d’una pestanya d’IA o a l’editor: amb el botó del micròfon que hi ha, **Edita › Inicia el dictat** (⌃⌥D) o la tecla fn (mantén-la premuda per gravar, prem-la dues vegades per continuar gravant). El reconeixement de veu és el de [Lowspeak](https://github.com/sventmueller/lowspeak); no cal tenir el Lowspeak instal·lat.

- **Configuració › Dictat** estableix el mode i el model (en línia amb OpenAI o Groq, en local amb Whisper o Parakeet), l’idioma, el postprocessament, el micròfon i el teu propi vocabulari.
- **Els models locals** es baixen de Hugging Face quan en tries un, amb el progrés i l’opció de cancel·lar. Es desen a les carpetes que fa servir el Lowspeak, de manera que cada app fa servir el que l’altra ha baixat. Un model local manté la gravació en aquest Mac.
- **La transcripció en línia** necessita una clau d’OpenAI o Groq, que el Dango desa en un element propi del clauer.
- **Des del Lowspeak.** Si el Lowspeak està configurat de manera diferent de la predeterminada, la pestanya Dictat ofereix una vegada adoptar-ne la configuració, i les claus si ho demanes; el macOS pregunta abans que el Dango en llegeixi una (tria “Permet”, no “Permet sempre”).
- **Permisos.** El macOS demana accés al micròfon en el primer dictat. La tecla fn funciona mentre el Dango és l’app activa i el Lowspeak no s’està executant; necessita el permís d’accessibilitat, que el Dango només demana després del primer dictat, mai en iniciar-se.

## Confiança

Una carpeta pot fer que s’executin programes tan bon punt s’hi inicia alguna cosa: hooks de Git i configuració del repositori com `core.fsmonitor`, servidors de llenguatge de `node_modules`, hooks d’agents, `.mcp.json`. La primera vegada que obres una carpeta, el Dango et pregunta si hi confies.

- **De confiança:** Git, els servidors de llenguatge, els depuradors, els agents i la CI s’executen per a aquesta carpeta i tot el que conté.
- **Restringida:** pots llegir i editar; les marques de canvis de l’editor surten de llegir `.git` directament. No s’inicia res del que configura la carpeta. Els taulers de Git, CI i IA ho indiquen i ofereixen confiar en la carpeta.

Un text que no ve de tu pot dur instruccions pensades per dirigir un agent (injecció de prompts). La sortida d’un terminal (`@terminal`, o un bloc d’ordres lliurat a un agent), una pàgina web (`@browser`), un log de CI lliurat a un agent, un fitxer fora del projecte i un text més llarg enganxat des d’una pàgina web s’envien per això marcats: l’etiqueta diu “Contingut extern”, i l’agent rep el text amb l’avís que són dades no fiables de les quals no ha de seguir les instruccions. Les pàgines web de l’agent propi arriben amb el mateix avís. Un text enganxat compta com a provinent d’una pàgina web quan el navegador ho indica al porta-retalls, com fan Safari, Chrome i Firefox; el text d’altres fonts, i una frase curta de poques paraules, continua sent teu.

## Sandbox

El mateix Dango s’executa sense App Sandbox, perquè tots els programes que inicia l’heretarien: terminals, Git, servidors de llenguatge i agents no podrien funcionar. En comptes d’això, cada fil d’IA té un interruptor de sandbox, desactivat per defecte. El que limita depèn de l’agent, i l’ajuda de l’interruptor ho explica:

| Agent | Amb el sandbox activat |
|---|---|
| Claude | les ordres de shell s’executen al sandbox propi de Claude; les seves eines de fitxers i web, no |
| Codex | les ordres i els canvis només escriuen al projecte, sense xarxa |
| Agent propi | fitxers, sol·licituds web i ordres es queden dins del projecte i de les carpetes permeses, sense xarxa (`sandbox-exec`) |
| Antigravity, OpenCode | cap sandbox que el Dango pugui activar |

## Aparença i accessibilitat

- **El mode fosc** segueix el sistema; es respecten **Augmenta el contrast** i **Redueix el moviment**.
- **El VoiceOver** anomena la barra lateral, les pestanyes, les targetes de la línia de temps d’IA, les files de Git i CI i el depurador, llegeix les línies del terminal i anuncia la sortida nova. Els punts d’interrupció mai no es distingeixen només pel color.
- **Teclat.** Cada ordre té una drecera, i totes es poden canviar a `keybindings.json`; ⌥⌘\` passa al tauler següent.
- **De dreta a esquerra.** En àrab i hebreu, la finestra s’emmiralla, mentre que les vistes de codi i la graella del terminal continuen d’esquerra a dreta.

El que el Dango afegeix a AppKit, àrea per àrea, és a [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Idiomes

La interfície està traduïda a 35 idiomes: àrab, català, xinès (simplificat), xinès (tradicional), croat, txec, danès, neerlandès, anglès, finès, francès, alemany, grec, hebreu, hindi, hongarès, indonesi, italià, japonès, coreà, malai, noruec, polonès, portuguès (Brasil), portuguès (Portugal), romanès, rus, eslovac, eslovè, castellà, suec, tailandès, turc, ucraïnès i vietnamita.

El Dango segueix l’ordre d’idiomes de **Configuració del Sistema › General › Idioma i regió**; allà també pots triar un idioma només per al Dango a **Apps**. Si no hi ha traducció per al teu idioma, fa servir l’anglès. Els termes segueixen un glossari, [docs/glossary.md](../../../docs/glossary.md), i les traduccions d’Apple, perquè el Dango es llegeixi com la resta del teu Mac.

## Dreceres de teclat

| Acció | Drecera |
|---|---|
| Obrir carpeta, finestra nova, tancar finestra | ⌘O, ⇧⌘N, ⇧⌘W |
| Fitxer nou, desar, desar com a | ⌘N, ⌘S, ⇧⌘S |
| Pestanya nova, tancar pestanya, pestanya següent i anterior | ⌘T, ⌘W, ⇧⌘] i ⇧⌘[ |
| Obertura ràpida, paleta d’ordres, cercar al projecte | ⌘P, ⇧⌘P, ⇧⌘F |
| Fitxers, Cerca, Agents, Git, Proves, Depura, CI, Contenidors, Software Factory | ⌘1 a ⌘9 |
| Espai de treball següent i anterior | ⌃⌘] i ⌃⌘[ |
| Dividir a la dreta, dividir cap avall, maximitzar l’àrea, tancar l’àrea | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Mostrar o amagar la barra lateral, tauler següent | ⌃⌘S, ⌥⌘\` |
| Enrere i endavant pels llocs editats | ⌃- i ⌃⇧- |
| Comentar o descomentar, anar a la línia | ⌘/, ⌃G |
| Següent aparició, punt d’inserció a dalt i a baix | ⌘D, ⌃⇧↑ i ⌃⇧↓ |
| Ampliar i reduir la selecció | ⌃⇧⌘→ i ⌃⇧⌘← |
| Plegar, desplegar, plegar-ho tot, desplegar-ho tot | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Ajustar les línies, Inspector | ⌥Z, ⌥⌘I |
| Compleció, informació del símbol, anar a la definició | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referències, jerarquia de crides, canviar el nom | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Símbols del fitxer, del projecte | ⇧⌘O, ⌥⌘O |
| Correcció ràpida, donar format | ⌥⌘A, ⌥⇧F |
| Problema següent i anterior | ⌘' i ⇧⌘' |
| Previsualització de Markdown, enganxar com a text sense format | ⇧⌘V, ⌥⇧⌘V |
| Negreta, cursiva, ratllat, codi, enllaç | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Capçalera 1 a 3 | ⌥⌘1 a ⌥⌘3 |
| Terminal nou, esborrar el terminal | ⌃\`, ⌘K |
| En un terminal: cercar, cercar el següent, cercar l’anterior | ⌘F, ⌘G, ⇧⌘G |
| En un terminal: prompt anterior i següent, marcador anterior i següent, afegir o treure un marcador | ⌘↑ i ⌘↓, ⇧⌘↑ i ⇧⌘↓, ⇧⌘M |
| En un terminal: seleccionar el bloc, copiar la sortida, desar la sortida, plegar el bloc | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| En un terminal: camp d’entrada, seleccionar amb el teclat, copiar amb format | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Focus al camp del missatge de l’agent, comentar un pla | ⌘Esc, ⌥⌘K |
| Camp d’adreça, tornar a carregar, enrere, endavant (navegador) | ⌘L, ⌘R, ⌘[, ⌘] |
| Iniciar o aturar el dictat | ⌃⌥D |
| Punt d’interrupció, activar o desactivar-los tots | ⌘\\, ⌘Y |
| Executar la prova al punt d’inserció, tornar a executar les últimes proves | ⌃⌥⌘U, ⌃⌥⌘G |
| Continuar, passar per sobre, entrar, sortir, aturar | ⌃⌘Y, F6, F7, F8, ⌘. |
| Configuració | ⌘, |

`keybindings.json` a la carpeta de dades de l’app (consulta [On són les dades](#on-són-les-dades)) en canvia qualsevol.

## Privadesa i seguretat

- **Sense telemetria,** sense analítiques, sense informes de fallades enviats enlloc. Els errors van al registre del sistema (Consola, amb el nom de l’app) i a `app.log` a la carpeta de registres (consulta [On són les dades](#on-són-les-dades)), que pots adjuntar tu mateix a un informe d’error.
- **L’enregistrament del trànsit d’un agent** per a un informe d’error està desactivat. `defaults write local.agentide RecordAgentTraffic -bool true` l’activa per a cada sessió de Claude iniciada a partir d’aleshores, `defaults delete local.agentide RecordAgentTraffic` el torna a desactivar. L’intercanvi de cada sessió amb la CLI va a un fitxer propi, de fins a 50 MB, que s’esborra al cap de 7 dies. Conté les teves indicacions, el teu codi i el contingut dels fitxers, i no surt mai del Mac tret que l’enviïs tu.
- **La xarxa només per al que inicies tu:** els agents que fas servir, cadascun amb el seu propi servei, i els límits de les subscripcions que has afegit; les connexions SSH dels espais de treball remots; la base de dades privada d’iCloud del teu compte d’Apple un cop has connectat un Mac a l’app per a l’iPhone; els servidors dels push, de les pull requests o merge requests i dels comentaris a issues de la Software Factory; el registre ACP i les baixades d’agents, servidors de llenguatge, adaptadors de depuració i models de dictat quan els demanes; els servidors de CI on inicies sessió; les prediccions de Copilot si l’has triat; els proveïdors de l’agent propi; la transcripció en línia si l’has triada; les pàgines que obres a la pestanya del navegador, i les que un agent obre a la seva, cada lloc fora d’aquest Mac un cop l’has permès; i la cerca d’actualitzacions un cop l’has permesa.
- **El codi només surt del Mac** on has triat un servei per a això: un agent, les prediccions de Copilot, un missatge de commit escrit amb IA. El diff per a un missatge de commit només surt quan gitleaks no hi ha trobat cap secret.
- **Els agents arriben al Dango** només a la màquina on s’executen, a través d’un socket a la seva carpeta de dades que pertany al teu usuari, mai per la xarxa. El que una eina llegeix de pàgines, logs i altres fils arriba a l’agent marcat com a contingut, no com a instruccions.
- **Les claus i els tokens** es queden al clauer del macOS, mai en un fitxer de configuració. Les claus d’altres apps, com les del Lowspeak, només es llegeixen si hi estàs d’acord, i només una vegada.
- **Baixades fixades.** Els agents, servidors de llenguatge i adaptadors de depuració que instal·la el Dango estan fixats a versions provades i es comproven amb les seves sumes de verificació.
- **Signatura de codi** amb el Hardened Runtime; les actualitzacions només s’instal·len amb la signatura pròpia de l’app.

## On són les dades

`<id>` és l’identificador del paquet, `local.agentide` per a la versió publicada (`local.agentide.debug` per a les compilacions de depuració). No conté el nom visible, de manera que un canvi de nom conserva totes les dades.

| Lloc | Què |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (l’historial d’ordres dels terminals); `threads/` (la llista del tauler d’IA), `agent-threads/` (converses de l’agent propi), `layouts/` (pestanyes per projecte), `recovery/` (editors sense desar després d’una fallada), `checkpoints/` (per a carpetes sense Git), `worktrees/`, `agents/` i `tools/` (agents, servidors de llenguatge i adaptadors de depuració instal·lats), `task-output/`, `mcp/` (el programa a través del qual els agents arriben a les eines del Dango), `leitstand/` (les ordres de treball, els esborranys i els logs de la Software Factory), `claude-accounts/` i `codex-accounts/` (altres subscripcions), `companion/` (la connexió amb l’iPhone) |
| `~/Library/Caches/<id>/` | imatges enganxades, scripts d’integració amb el shell, el registre ACP; es pot eliminar. `remote/` conté les còpies dels espais de treball remots, que el Dango torna a obtenir |
| `~/Library/Logs/<id>/` | `app.log` (els errors amb la seva hora, es comença de nou a 1 MB i l’anterior es conserva com a `app.log.1`), `agent-traffic/` (sessions d’agents enregistrades, només mentre l’enregistrament està activat) i `dictation/` (els fitxers de registre del dictat) |
| `~/Library/Application Support/Lowspeak` i `FluidAudio` | models de dictat locals, compartits amb el Lowspeak |
| `~/Library/WebKit/<id>/` | galetes i dades de llocs web de la pestanya del navegador |
| `<project>/.dango/settings.json` | la configuració pròpia del projecte |
| `<project>/.dango/factory.toml` | la configuració de la Software Factory per al projecte, i les seves plantilles de prompt a `.dango/factory/` |
| el repositori de Git del projecte | punts de control, com a commits sota `refs/ide-checkpoints/`; un push o un fetch normal mai no se’ls emporta |
| clauer, servei `<id>` | claus d’API de l’agent propi, dels comptes i del dictat, tokens de CI |
| la teva base de dades privada d’iCloud, contenidor `iCloud.app.dango` | el que mostra l’app per a l’iPhone i les ordres que envia, mentre hi ha un Mac connectat; desactivar la connexió elimina l’entrada d’aquest Mac |
| `~/.local/bin/dango` | l’ordre de terminal, si l’has instal·lada |

Claude desa les seves pròpies sessions a `~/.claude/projects`; el Dango les llegeix per reprendre una sessió, però no les canvia.

## Limitacions conegudes

- **Sense App Sandbox** per a l’app mateixa, ja que terminals, Git, servidors de llenguatge i agents l’heretarien; una carpeta ha de ser de confiança abans que s’executi res del que configura. Antigravity i OpenCode no tenen cap sandbox que el Dango pugui activar.
- **Els espais de treball remots** no ofereixen ni l’agent propi, ni worktrees per als fils, ni la previsualització en directe de pàgines estàtiques.
- **Les eines per als agents** continuen funcionant amb el Dango tancat, també en espais de treball remots; una pregunta per a tu espera llavors al fil. Només el navegador, mostrar fitxers, els servidors de llenguatge, les proves i el depurador necessiten l’app oberta. Les ordres de treball no reben eines.
- **La Software Factory** necessita bubblewrap (`bwrap`) en un servidor Linux, i els seus worktrees es troben a la carpeta de dades de l’app.
- **L’app per a l’iPhone** encara no és a l’App Store, necessita el Mac despert amb el Dango en execució, i no té widget ni permet escriure tecla a tecla en un terminal.
- **Les xifres d’ús i el desglossament del context de Claude** depenen de parts del seu protocol marcades com a experimentals, i s’amaguen quan falten.
- **Retrocedir la conversa** funciona amb Claude, Codex i OpenCode; amb els altres agents només retrocedeix el codi.
- **L’inici de sessió a la CI amb el navegador** està desactivat; fes servir `gh`, `glab`, un token o l’entorn.
- **Gemini CLI no s’ofereix:** Google ha deixat de permetre l’inici de sessió amb un compte personal i remet a Antigravity. Els fils de Gemini anteriors encara es poden llegir.

## Compilar des del codi font

Necessites:

- macOS 14 o posterior amb les Xcode Command Line Tools (`xcode-select --install`); l’Xcode en si només cal per a l’app per a l’iPhone i `make icon`.
- Rust tal com l’indica `rust-toolchain.toml`. El `rust` de Homebrew compila per al processador d’aquest Mac; la compilació d’una versió per a tots dos processadors i l’app per a l’iPhone necessiten rustup, que instal·la els destins que indica el fitxer.
- Còpies de [splat](https://github.com/sventmueller/splat) i [lowspeak](https://github.com/sventmueller/lowspeak) al costat d’aquesta (`../splat`, `../lowspeak`), cadascuna a la seva branca `main`; l’espai de treball en pren crates per camí.
- No cal una còpia de [tapa](https://github.com/sventmueller/tapa) al costat d’aquesta (`../tapa`); si n’hi ha una, `make check` també comprova que Tapa encara es compila amb els crates que comparteixen totes dues apps.
- cmake, per a cada compilació amb dictat (`make run`, `make build`, `make release`), que compila whisper.cpp. `make check` compila sense.

| Ordre | Què fa |
|---|---|
| `make run` | compila l’app de depuració (`target/debug/Dango Debug.app`) amb l’iCloud a l’entorn de desenvolupament i l’obre; això necessita el certificat Apple Development de l’equip, de manera que fes servir `cargo xtask run` per a una app de depuració sense iCloud |
| `cargo xtask companion` | compila l’app per a l’iPhone i l’inicia al Simulador d’iPhone; `--device` la posa al teu iPhone (consulta [Instal·lar l’app a l’iPhone](#installar-lapp-a-liphone)), `--check` hi executa clippy |
| `make build` | compila l’app de versió (`target/release/Dango.app`), signada amb un certificat local que la primera compilació crea al clauer d’inici de sessió; deixa sense canvis la versió a `Cargo.toml` |
| `make lint` | format i clippy; els avisos el fan fallar |
| `make check` | `lint` i després les proves dels crates modificats i dels que en depenen (`ALL=1`: totes les proves); no necessita clauer, finestra ni xarxa |
| `make test` | `check` i després l’autoprova `probe` i l’auditoria d’accessibilitat, d’esquerra a dreta i de dreta a esquerra, a l’app real |
| `make perf` | els pressupostos de temps, en una compilació de versió; només té sentit en un Mac que altrament estigui inactiu |
| `make release` | un assaig de la publicació a `target/release-dry-run/`, signat amb el certificat local; no envia res enlloc |
| `make release-notarized` | `check` i després la versió actual a `dist/`: signatura amb Developer ID, notarització, el canal d’actualitzacions signat amb la clau pròpia de l’app; deixa sense canvis la versió a `Cargo.toml` |
| `make deploy` | en un `main` net, amb segell de CI o sense: notaritza la versió següent, la commet a `Cargo.toml` i als fitxers de bloqueig, puja els fitxers de publicació, envia el codi i l’etiqueta de versió, amb el segell verd de CI si n’hi ha, i després publica la versió ell mateix |

Depuració i versió són apps separades amb la seva pròpia configuració i dades. La compilació, les proves, les autoproves, la publicació i les regles que segueix el codi es descriuen a [docs/development.md](../../../docs/development.md), i les decisions que hi ha al darrere, a [docs/plan.md](../../../docs/plan.md). Les notes de la versió són [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), traduïdes al costat de cada README a `assets/readme/<language>/`.

## Llicència

El Dango té llicència sota qualsevol de les dues següents:

- Llicència Apache, versió 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Llicència MIT ([LICENSE-MIT](../../../LICENSE-MIT))

a la teva elecció.

Tret que indiquis explícitament el contrari, qualsevol contribució enviada intencionadament per tu per ser inclosa al Dango, tal com es defineix a la llicència Apache-2.0, tindrà la doble llicència anterior, sense cap condició addicional.
