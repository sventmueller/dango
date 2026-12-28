<p><img src="../../readme-icon.png" alt="Ikona aplikacije Dango" width="147" height="147"></p>

# Dango

**Nativni macOS urednik za rad s agentima za kodiranje.**

Dango okuplja kôd, agente koji ga mijenjaju i sve oko njih u jednom prozoru, u kojem je svaki projekt radni prostor u rubnom stupcu, na ovom Macu ili na poslužitelju putem SSH-a: urednik s jezičnim poslužiteljima i predviđanjima pri uređivanju, terminali, preglednik, Git, CI, program za otklanjanje pogrešaka i AI niti s Claudeom, Codexom, Antigravityjem, OpenCodeom ili agentom ugrađenim u aplikaciju. Software Factory pretvara cilj u radni nalog koji agenti planiraju, izrađuju i provjeravaju dok vi odobravate plan i prihvaćate rezultat, a aplikacija za iPhone pazi na vaše agente dok niste za Macom. Svaki agent radi na istoj vremenskoj crti, pita prije nego što promijeni datoteke ili pokrene naredbe i prije svakog prompta ostavlja kontrolnu točku, tako da ono što je napravio možete pregledati i premotati poruku po poruku. Ništa što mapa konfigurira ne pokreće se prije nego što joj vjerujete, a tekst izvana stiže do agenta označen kao nepouzdan. Diktirajte u urednik i u polje za poruku; prepoznavanje govora može ostati na vašem Macu. Dango je napisan u Rustu na pravim AppKit kontrolama, bez Electrona, govori 35 jezika i nema telemetriju.

[![Preuzmi Dango (Apple Silicon)](https://img.shields.io/badge/Preuzmi_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Preuzmi Dango (Intel)](https://img.shields.io/badge/Preuzmi_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): potpisani i ovjereni kod Applea (notarizacija), za macOS 14 ili noviji na Apple siliconu i Intelu.

**Pronašli ste pogrešku?** [Otvorite issue](https://github.com/sventmueller/dango/issues/new) i navedite s kojim se agentom i u kakvom projektu pojavila.

[![Rust, izdanje 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 ili noviji](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple silicon i Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit putem objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 jezika sučelja](https://img.shields.io/badge/languages-35-4C9A2A) ![Bez telemetrije](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Potpisano s Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licenca: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licenca)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · **Hrvatski** · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Sadržaj

- [Značajke ukratko](#značajke-ukratko)
- [Zahtjevi](#zahtjevi)
- [Instalacija](#instalacija)
- [Prvi koraci](#prvi-koraci)
- [Radni prostori](#radni-prostori)
  - [Udaljeni radni prostori](#udaljeni-radni-prostori)
- [AI agenti](#ai-agenti)
  - [Vremenska crta](#vremenska-crta)
  - [Dozvole i načini rada](#dozvole-i-načini-rada)
  - [Kontrolne točke i worktreeji](#kontrolne-točke-i-worktreeji)
  - [Alati za agente](#alati-za-agente)
  - [Predaja niti](#predaja-niti)
  - [Računi](#računi)
- [Software Factory](#software-factory)
- [Automatizacija](#automatizacija)
- [Aplikacija za iPhone](#aplikacija-za-iphone)
  - [Instaliranje aplikacije na iPhone](#instaliranje-aplikacije-na-iphone)
- [Urednik](#urednik)
- [Jezični poslužitelji](#jezični-poslužitelji)
- [Testovi](#testovi)
- [Program za otklanjanje pogrešaka](#program-za-otklanjanje-pogrešaka)
- [Terminal](#terminal)
- [Preglednik](#preglednik)
- [Git](#git)
- [CI](#ci)
- [Kontejneri](#kontejneri)
- [Markdown](#markdown)
- [Diktat](#diktat)
- [Povjerenje](#povjerenje)
- [Sandbox](#sandbox)
- [Izgled i pristupačnost](#izgled-i-pristupačnost)
- [Jezici](#jezici)
- [Tipkovnički prečaci](#tipkovnički-prečaci)
- [Privatnost i sigurnost](#privatnost-i-sigurnost)
- [Gdje se nalaze podaci](#gdje-se-nalaze-podaci)
- [Poznata ograničenja](#poznata-ograničenja)
- [Izgradnja iz izvornog koda](#izgradnja-iz-izvornog-koda)
- [Licenca](#licenca)

## Značajke ukratko

- **Svi agenti na jednoj vremenskoj crti.** Claude putem vlastite naredbe `claude`, Codex, Antigravity i OpenCode putem protokola Agent Client Protocol, drugi iz ACP registra te agent ugrađen u aplikaciju za Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama i LM Studio. Odgovori, pozivi alata, zahtjevi za dozvolu, planovi, obaveze, podagenti i pozadinski zadaci izgledaju jednako, koji god agent radio.
- **Pregled i premotavanje.** Prije svakog prompta Dango sprema kontrolnu točku. Ono što je agent promijenio može se pregledati i premotati po poruci, a nit može raditi u vlastitom Git worktreeju i predati svoj rad spajanjem ili cherry-pickom.
- **Agenti koji koriste Dango.** Svaki agent dobiva Dangove alate bez postavljanja: pokreće i prati druge agente, pita jezične poslužitelje, gleda vašu stranicu u vlastitoj kartici preglednika te čita terminale i CI zapisnike. Za sve što ima učinak najprije pita vas. Nit koja dođe do svojeg ograničenja nastavlja s drugim agentom.
- **Radni prostori, lokalni i udaljeni.** Svaki projekt je radni prostor u rubnom stupcu prozora; jedan klik prebacuje, a ostali nastavljaju raditi. Radni prostor može biti i na poslužitelju: Dango se povezuje vašim vlastitim `ssh`-om, ondje pokreće terminale, Git i agente, a na Macu čuva kopiju samo za čitanje. Datoteke, terminali, stranice preglednika, AI niti, prikazi razlika i pregledi macOS su kartice, a kartica se dijeli na područja. Rubni stupac sadrži Radni prostori, Datoteke, Pretraga, Agenti, Software Factory, Automatizacija, Git, Testovi, Otklanjanje pogrešaka, Kontejneri i CI.
- **Software Factory.** Radni nalog je cilj s kriterijima koje možete provjeriti. Agenti u stalnim ulogama planiraju ga, izrađuju i pregledavaju u vlastitom worktreeju; vi odobravate plan i prihvaćate rezultat, a bez vas se ništa ne spaja.
- **Automatizacija.** Prompt za agenta, skripta ili radni nalog u vrijeme koje odredite, na ovom Macu ili na poslužitelju, i dok je Dango zatvoren. Issuei s GitHuba i GitLaba provode se tek kad ih maintainer pusti u izradu.
- **Aplikacija za iPhone.** Vaši radni prostori, niti agenata, radni nalozi, Git, CI, terminali i datoteke na telefonu, putem vašeg vlastitog iClouda: odgovorite na pitanje agenta, pošaljite prompt, pogledajte što je promijenio ili razgovarajte s aplikacijom u automobilu. Još nije u App Storeu; pogledajte [Instaliranje aplikacije na iPhone](#instaliranje-aplikacije-na-iphone).
- **Pravi urednik koda.** Isticanje sintakse, više kursora, sažimanje blokova, `.editorconfig`, jezični poslužitelji za 21 jezik s dovršavanjem, odlaskom na definiciju, referencama, preimenovanjem, brzim popravcima i hijerarhijama te predviđanja pri uređivanju od GitHub Copilota ili lokalnog modela.
- **Ugrađeni program za otklanjanje pogrešaka, Git i CI.** Prekidne točke i izvršavanje korak po korak za Rust, C, C++, Swift, Go, JavaScript, TypeScript i Python; priprema pojedinačnih blokova, grane, stashevi, konflikti i graf commitova; pokretanja, poslovi i zapisnici iz GitHub Actions i GitLab CI.
- **Terminal aplikacije Tapa.** Blokovi naredbi čiji izlaz kopirate, spremate ili predajete agentu, polje za unos s prijedlozima iz vaše povijesti i projekta, pretraživanje cijele povijesti, slike iz Kittyja, Sixela i iTerm2 te obavijesti i napredak programa koji rade u njemu.
- **Pažljiv s vašim mapama.** Mapa kojoj niste ukazali povjerenje ne pokreće ništa: nikakve Git procese, jezične poslužitelje, hookove ni agente. Destruktivne Git naredbe nikad se ne dozvoljavaju trajno, a commitovi se provjeravaju na tajne podatke.
- **Diktat.** Govorite u urednik i u polje za poruku, mrežno putem OpenAI-ja ili Groqa ili lokalno s Whisperom i Parakeetom.
- **Nativno do srži.** AppKit prozori, kartice, izbornici i alatne trake, TextKit 2 za urednik, Metal za terminal, WebKit samo u kartici preglednika. Tamni način, Povećaj kontrast i VoiceOver rade kao u svakoj aplikaciji za Mac.
- **Na vašem jeziku.** Sučelje je dostupno na 35 jezika: arapski, katalonski, kineski (pojednostavljeni), kineski (tradicionalni), hrvatski, češki, danski, nizozemski, engleski, finski, francuski, njemački, grčki, hebrejski, hindski, mađarski, indonezijski, talijanski, japanski, korejski, malajski, norveški, poljski, portugalski (Brazil), portugalski (Portugal), rumunjski, ruski, slovački, slovenski, španjolski, švedski, tajlandski, turski, ukrajinski i vijetnamski.

## Zahtjevi

- macOS 14 Sonoma ili noviji, na Apple siliconu ili Intelu. Dango se razvija i testira na macOS-u 27.
- Za AI niti agent koji želite koristiti; pogledajte [AI agenti](#ai-agenti).
- Za jezične poslužitelje i adaptere za otklanjanje pogrešaka, koje Dango instalira na vaš zahtjev: Go za gopls i `dlv`; Node.js za poslužitelje za TypeScript, Python, PHP, JSON, YAML, CSS, HTML i shell te za JavaScript program za otklanjanje pogrešaka; Xcode Command Line Tools za clangd, sourcekit-lsp i `lldb-dap`. rust-analyzer preuzima se iz njegovih izdanja na GitHubu.
- Za predviđanja pri uređivanju pretplata na GitHub Copilot (dovoljna je i besplatna) ili model tipa fill-in-the-middle u aplikaciji Ollama ili LM Studio.
- Za udaljene radne prostore pristup putem `ssh`-a Linux ili macOS poslužitelju sa `sha256sum` ili `shasum`, `find` i `mv`; ondje ništa ne treba instalirati.
- Za aplikaciju za iPhone iPhone s iOS-om 18 ili novijim, prijavljen na isti Apple račun kao Mac, a za glasovno upravljanje vlastiti OpenAI ključ.

## Instalacija

**Sa slike diska.** Svako izdanje ima dvije slike diska, `Dango-<version>-arm64.dmg` za Apple silicon i `Dango-<version>-x86_64.dmg` za Intel, obje potpisane s Developer ID i ovjerene kod Applea. Otvorite onu za svoj Mac i povucite Dango u mapu Aplikacije. Homebrew odabire pravu naredbom `brew install --cask sventmueller/tap/dango`.

**Ažuriranja.** Dango sa slike diska sam se ažurira putem [Sparkle](https://sparkle-project.org). Pri drugom pokretanju pita smije li sam provjeravati ažuriranja; dok ne pristanete, ne šalje nikakav zahtjev. **Dango › Potraži ažuriranja…** odmah provjerava. Ažuriranja su potpisana vlastitim ključem aplikacije, koji Sparkle provjerava prije nego što išta instalira. Vlastita izgradnja nema mehanizam ažuriranja.

**Iz izvornog koda.** Pogledajte [Izgradnja iz izvornog koda](#izgradnja-iz-izvornog-koda), zatim premjestite `target/release/Dango.app` u `/Applications`.

**Naredba za terminal.** **Dango › Instaliraj naredbu “dango”…** zapisuje malu skriptu u `~/.local/bin/dango`, bez administratorskih prava; `~/.local/bin` mora biti u vašem `PATH`-u. Nakon toga `dango .` otvara trenutačnu mapu, a `dango file.rs` datoteku. Dango ondje nikad ne zamjenjuje datoteku koju nije sam zapisao.

## Prvi koraci

1. **Otvorite mapu** pomoću ⌘O ili `dango <folder>`. Prvi put Dango pita vjerujete li joj (pogledajte [Povjerenje](#povjerenje)).
2. **Rubni stupac** prebacuje između prikaza Radni prostori, Datoteke (⌘1), Pretraga (⌘2), Agenti (⌘3), Software Factory (⌘9), Git (⌘4), Testovi (⌘5), Otklanjanje pogrešaka (⌘6), Kontejneri (⌘8) i CI (⌘7); desnim klikom skrivate one koje ne koristite, a ⌃⌘S sklapa rubni stupac.
3. **Svaki dokument je kartica** prozora, i to vlastite macOS kartice. Znak “+” na kraju trake kartica i ⌘T nude novu datoteku, terminal, preglednik i svaki instalirani agent, i u vlastitom Git worktreeju; držanjem znaka “+” isto se prikazuje kao izbornik. **Prikaz › Područja** dijeli karticu udesno (⌃⌘T) ili prema dolje (⌃⌥⌘T).
4. **Brzo otvaranje** pomoću ⌘P pronalazi datoteke, a s `#` simbole projekta; ⇧⌘F traži i zamjenjuje u projektu.
5. **Razgovarajte s agentom** u AI kartici. ⌘Esc premješta fokus tipkovnice u njegovo polje za poruku i natrag.
6. **Postavke** pomoću ⌘, sadrže stranice Općenito, Terminal, CI, Agenti, Software Factory, Vlastiti agent, Jezični poslužitelj, Diktat i Predviđanje.

Alatna traka sadrži Natrag i Naprijed kroz mjesta koja ste uređivali (⌃- i ⌃⇧-), granu, tipke za novi terminal, AI nit i karticu preglednika, Podijeli desno i Podijeli dolje, polje za unos terminala, Brzo otvaranje i pregled Aktivnost, koji navodi sve što radi. Prva kartica radnog prostora njegova je početna stranica, s granom projekta, promjenama i stanjem CI-ja te nedavnim sesijama za nastavak. **Otvori sa strane** u kontekstnom izborniku datoteke prikazuje drugi dokument pokraj prvog. Nakon ponovnog pokretanja ili rušenja svaki se prozor vraća sa svojim karticama, a urednici s nespremljenim tekstom vraćaju se s tim tekstom. Slike, audio, video, fontovi i Office dokumenti otvaraju se u kartici putem značajke Quick Look, a PDF datoteke putem PDFKita.

## Radni prostori

Okno Radni prostori na vrhu rubnog stupca navodi projekte prozora. Klik prebacuje na jedan, dok ostali nastavljaju raditi, a točka označava radni prostor čiji agenti rade ili čekaju vas. Povlačenjem redaka mijenjate im redoslijed; kontekstni izbornik preimenuje radni prostor, prikazuje ga, kopira njegovu putanju ili ga uklanja, a “+” nudi nedavne mape i **Udaljeno računalo…**. Mapa koju otvorite pridružuje se prednjem prozoru, **Prozor › Novi radni prostor…** dodaje novi, a ⌃⌘] i ⌃⌘[ prebacuju na sljedeći i prethodni. Prozori se pri pokretanju vraćaju sa svojim radnim prostorima. **Postavke › Općenito › Radni prostori u rubnom stupcu** to isključuje, pa svaka mapa ponovno dobiva vlastiti prozor.

### Udaljeni radni prostori

**Udaljeno računalo…** u oknu Radni prostori ili **Datoteka › Otvori mapu na udaljenom računalu…** otvara mapu na poslužitelju putem SSH-a. Dango koristi sistemski `ssh` s vašom konfiguracijom i ključevima i na poslužitelj ništa ne instalira. Redak prikazuje račun, mapu i postoji li veza; njegov kontekstni izbornik ponovno uspostavlja vezu, odspaja je ili uređuje, a radni prostor se nakon ponovnog pokretanja ponovno povezuje.

- **Na poslužitelju:** terminali, agenti, spremanje, stvaranje, preimenovanje i brisanje datoteka te Git sa stanjem, pripremom, commitovima, stashevima i pushom. Program za otklanjanje pogrešaka ondje radi za Go, Node.js, Python i Rust (Rust treba LLDB na poslužitelju).
- **Na Macu:** kopija mape samo za čitanje koju čitaju popis datoteka, pretraga, Brzo otvaranje, pregled i jezični poslužitelji. U nju piše samo Dangovo zrcaljenje.
- **Nakon što zatražite:** testovi, Prettier, Docker, proslijeđeni portovi, CI, kontrolne točke i agenti pokreću se na poslužitelju tek nakon **Pokreni na poslužitelju…**, jer ondje izvršavaju kôd projekta.

## AI agenti

| Agent | Kako radi | Što treba |
|---|---|---|
| Claude | naredba `claude`, s kojom Dango komunicira izravno putem njezina protokola stream-json | instaliran `claude` s prijavom; Dango ga traži u `PATH`-u prijavne ljuske, u `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` i `/usr/local/bin`. Prijava se obavlja samo u samom `claude` |
| Codex | `codex-acp` putem protokola Agent Client Protocol (ACP) | Node.js i npm; Dango na vaš zahtjev instalira paket u fiksnoj verziji |
| Antigravity | `agy acp` | vaš vlastiti `agy` u `PATH`-u ili preuzimanje u fiksnoj verziji, instalirano na vaš zahtjev |
| OpenCode | `opencode acp` | vaš vlastiti `opencode` u `PATH`-u ili preuzimanje u fiksnoj verziji, instalirano na vaš zahtjev |
| Ostali ACP agenti | iz ACP registra, koji se dohvaća samo na vaš zahtjev | ono što navodi unos u registru; unosi bez kontrolnog zbroja instaliraju se tek nakon vaše potvrde |
| Vlastiti agent | ugrađen u aplikaciju, s alatima za datoteke, pretragu, naredbe, dijagnostiku i web zahtjeve | API ključ za Anthropic, OpenAI, Google Gemini ili OpenRouter, spremljen u privjesku ključeva; Ollama ili LM Studio na ovom Macu bez ključa; bilo koji poslužitelj koji govori API tvrtke OpenAI ili Anthropic |

**Postavke › Agenti** prikazuje koje agente ovaj Mac ima, instalira i deinstalira ostale i njihova ažuriranja te otvara ACP registar. Agenti koje Dango instalira vezani su uz provjerene verzije i provjeravaju se prema objavljenim kontrolnim zbrojevima (npm integrity ili SHA-256); Dango ne pokreće nijedan `npx` paket bez verzije.

### Vremenska crta

Svaki agent radi u AI kartici s istom vremenskom crtom: odgovori, pozivi alata s njihovim izlazom, zahtjevi za dozvolu, pitanja, planovi za odobravanje i komentiranje (⌥⌘K), obaveze, podagenti i pozadinski zadaci. Dva gumba u zaglavlju kartice navode podagente i pozadinske procese koji su u tijeku. Spomenite datoteku, `@terminal` ili `@browser` kako biste agentu predali njihov sadržaj. Zelena točka na kartici označava sesiju koja radi, crvena sesiju koja čeka vas, a obavijest javlja kad sesija završi ili čeka dok ste drugdje. Za Claude statusni redak prikazuje kontekst i potrošnju.

### Dozvole i načini rada

Nove niti počinju u načinu “Ručno”: agent pita prije nego što promijeni datoteke ili pokrene naredbe. Za destruktivne Git naredbe (`push --force`, `reset --hard`, `clean -fd`) Dango ne nudi “Uvijek dozvoli”. Vlastiti agent čuva svoja pravila “Uvijek dozvoli” po projektu, navodi ih u **Postavke › Vlastiti agent** i za destruktivne Git naredbe pita svaki put, bez obzira na to što je spremljeno; Claude i ACP agenti čuvaju takva pravila u vlastitoj konfiguraciji. S “Dozvoli sve” i bez sandboxa nit prikazuje trajno upozorenje.

### Kontrolne točke i worktreeji

Prije svakog prompta Dango sprema kontrolnu točku, kao commit pod `refs/ide-checkpoints/` u repozitoriju projekta ili u vlastitoj mapi za projekt bez Gita; običan push ili fetch nikad ih ne prenosi. Ono što je agent promijenio može se pregledati i premotati po poruci. Nit može raditi u vlastitom Git worktreeju: okno Git prikazuje što je promijenila i preuzima rad spajanjem ili cherry-pickom.

### Alati za agente

Agenti vaših niti pri pokretanju dobivaju Dangove vlastite alate preko lokalnog MCP poslužitelja pod imenom `dango`; njihove konfiguracijske datoteke ostaju kakve jesu. S njima agent

- čita druge niti, i ranije te ono što su promijenile, terminale, CI izvođenja, radne naloge i ono što je preostalo od vaših pretplata, vidi što imate otvoreno i označeno, pokazuje vam datoteku ili prikaz razlika i šalje vam obavijest;
- pokreće druge agente u vlastitim karticama, najviše tri odjednom, prati ih i zaustavlja. Agent pokrenut na taj način radi u načinu rada najbližem onome agenta koji ga je pokrenuo i ne može pokretati druge. **Zaustavi sve** u oknu Agenti zaustavlja ih sve zajedno;
- s jezičnim poslužiteljima koje je instalirao Dango pronalazi definicije, upotrebe, pozivatelje, tipove, implementacije, dokumentaciju i probleme, a pravi poslužitelj pokreće ako nijedan ne radi, preimenuje u cijelom projektu, formatira i premješta datoteke zajedno s njihovim importima;
- pokreće vaše testove u oknu Testovi i koristi debugger: prekidne točke, izvođenje korak po korak, varijable i izraze, u sesiji koju pratite;
- koristi vlastiti preglednik s najviše osam kartica i bez ijedne od vaših prijava: čita stranice, klikće, povlači, tipka, ispunjava obrasce, odgovara na dijaloge, prenosi i preuzima datoteke, izvodi JavaScript, čita konzolu i mrežne zahtjeve, odgovara na zahtjeve umjesto poslužitelja i prikazuje stranicu u drugoj veličini, u tamnom izgledu ili kao preglednik na iPhoneu. Snima slike stranice, cijele ili jednog elementa, i sprema PDF-ove. Agent u udaljenom radnom prostoru ondje otvara `localhost` vlastitog računala;
- otvara terminale, tipka u njih i zatvara ih, radi commit i push, ponovno pokreće CI jobove, usmjerava radne naloge i postavlja automatizacije.

Čitanje u vlastitom projektu agenta ne pita ništa. Pokretanje agenata, pokretanje testova i programa, čitanje drugog projekta i svako web-mjesto izvan ovog Maca pitaju jednom po projektu, a stranice ugrađene s drugih web-mjesta ostaju prazne dok njihovo mjesto ne dozvolite; terminali, commitovi, pushevi, CI, radni nalozi, automatizacije i svaki prijenos datoteke na web-mjesto pitaju svaki put. Prenijeti se mogu samo datoteke projekta ili vlastite mape preglednika, i nijedna koja izgleda kao ključevi ili lozinke. Nijedan alat ne odgovara na zahtjeve za dozvolu, ne prihvaća radne naloge, ne proglašava mapu pouzdanom i ne mijenja sigurnosne postavke. Ono što ste dozvolili može se povući u **Postavke › Agenti**, gdje se alati mogu i isključiti, preglednik, jezični poslužitelji i testovi s debuggerom zasebno.

Claude, Codex, OpenCode i Antigravity mogu te alate koristiti i iz bilo kojeg drugog terminala: Dango jednom pita treba li se kod njih registrirati njihovom vlastitom naredbom `mcp add`, a svaki od njih ima svoj prekidač na istoj stranici.

### Predaja niti

**Predaj agentu** u zaglavlju niti, u kontekstnom izborniku okna Agenti i u obavijesti o dosegnutom ograničenju otvara karticu s drugim agentom u istoj mapi. On kao prvu poruku dobiva zadatak, skraćenu povijest i promijenjene datoteke te nastavlja. Prethodni agent ne mora pomagati, pa to radi i kad je on na svojem ograničenju; njegova nit ostaje i kaže tko ju je preuzeo. Agent kojeg to zamolite može sam predati svoj zadatak, s vlastitim sažetkom.

### Računi

**Postavke › Agenti › Koristi više računa** dodaje izbornik računa na alatnu traku. On prebacuje između vaše vlastite prijave u `claude` ili `codex`, dodatnih pretplata, svake prijavljene naredbom `claude auth login` ili `codex login` u vlastitoj konfiguracijskoj mapi, i API ključeva, koji ostaju u privjesku ključeva. Izbornik prikazuje petosatna i tjedna ograničenja svake pretplate, a nove sesije i radni nalozi koriste račun koji ste odabrali.

## Software Factory

Software Factory (⌘9) izvršava radne naloge: cilj s kriterijima koje možete provjeriti, napisan ručno ili preuzet iz issuea naredbom **Preuzmi kao radni nalog** u oknu CI. **Datoteka › Novi radni nalog…** otvara nacrt koji prima datoteke, slike i tekst, prethodno provjerene na tajne podatke. S planiranjem planer piše specifikaciju, može vam postaviti pitanja ili podijeliti cilj na dva do osam podnaloga, a vi je odobravate; izravno, izvođač počinje odmah. Jednostavni radni nalog lagan je put za sitnice: jedan agent bez planera i recenzenta, kriteriji samo ako želite, zatim provjere projekta i vaše prihvaćanje. Agenti u stalnim ulogama, planer, izvođač, recenzent i pomoćnik, rade u vlastitom Git worktreeju, a provjere projekta i recenzent pokreću se prije nego što vidite rezultat.

Kartica radnog naloga prikazuje što se upravo izvodi, prikaz razlika s prihvaćanjem i odbacivanjem po bloku te izvješće o provjeri. Vi prihvaćate rezultat i tek se tada spaja; na zahtjev tvornica pusha granu, otvara pull request ili merge request i komentira issue, nakon što gitleaks nije pronašao nikakav tajni podatak. Prvi radni nalog u projektu postavlja tvornicu probnim pokretanjem, a samo uspješno zapisuje `.dango/factory.toml`. **Postavke › Software Factory** određuje budžet po radnom nalogu, koliko ih radi istodobno i nastavljaju li se pauzirani nakon ponovnog pokretanja.

## Automatizacija

Okno Automatizacija navodi što se u projektu pokreće samo, svaku stavku s prekidačem, sljedećim terminom i ishodom zadnjeg pokretanja. Odabirom stavke otvara se kartica u kojoj je postavljate, odmah pokrećete i čitate njezinih zadnjih 30 pokretanja. Automatizacija je jedna od četiri stvari:

- **prompt** agentu u vlastitoj kartici, u načinu dozvola koji odaberete;
- **skripta** s okruženjem vaše prijavne ljuske;
- **radni nalog** Software Factoryja, jednostavan ili s planerom i recenzentom; dok je prethodni otvoren, ne nastaje novi;
- **pušteni issuei** s GitHuba, GitLaba, Forgeja ili Gitee, najviše onoliko po pokretanju koliko postavite, svaki kao jednostavni radni nalog.

Pokreće se svakih nekoliko minuta, na odabrane dane u tjednu, jednom mjesečno ili samo jednom. Pokreće je Dango Server, na ovom Macu ili na poslužitelju udaljenog radnog prostora, pa sam Dango može biti zatvoren; Mac koji je prespavao termin nadoknađuje ga jednom nakon buđenja. Pokretanje ima najdulje trajanje, automatizacija koja triput zaredom ne uspije sama se isključuje, a **Pauziraj sve** zadržava sve rasporede poslužitelja.

Ono što treba vas stoji na vrhu okna pod **Čeka vas**: pitanja, promjene za prihvaćanje, neuspjesi i nalazi. Agent koji nije našao ništa za javiti ostaje tih.

**Issue se provodi tek kad ga maintainer pusti u izradu.** Ili ga sami pustite u oknu nakon što pročitate tekst, ili to, ako tako dozvolite za projekt, na GitHubu i GitLabu čini oznaka. Dango tada provjerava tko je postavio oznaku, ima li ta osoba sada ulogu maintainer ili višu te da se naslov i tekst otad nisu promijenili; ako se nešto od toga ne može utvrditi, issue čeka vaš klik. Komentari se nikad ne čitaju i ništa ne odlazi u repozitorij prije nego što to prihvatite. Skripte i promptovi rade s vašim pravima i bez sandboxa; za rad na tuđem tekstu upotrijebite radni nalog.

## Aplikacija za iPhone

Aplikacija za iPhone prikazuje radne prostore svih vaših Macova s njihovim terminalima, nitima agenata i radnim nalozima, a počinje s onim što traži vas: pitanja agenata, radni nalozi koji čekaju odobrenje, neuspjeli pipelineovi i terminali. S telefona možete:

- **pratiti nit agenta,** poslati prompt, odgovoriti na njegova pitanja i zahtjeve za dozvolu, zaustaviti ga ili pokrenuti novu te pogledati što je promijenio po kontrolnoj točki, s prikazom razlika i premotavanjem;
- **odgovoriti iz obavijesti:** kad agent čeka dozvolu, obavijest nosi Dozvoli i Odbij;
- **pogledati Git i CI,** napraviti commit i push u pouzdanoj mapi, ponovno pokrenuti neuspjele poslove ili ih dati agentu da ih popravi;
- **pročitati posljednje retke terminala,** zaustaviti naredbu koja se izvodi, upisati naredbu kad ljuska čeka i otvoriti novi terminal;
- **pratiti i odobravati radne naloge** iz Software Factoryja;
- **pregledavati datoteke,** čitati i uređivati tekstne datoteke do 256 KB, stvarati nove te pregledavati slike, PDF-ove, audio, video i dokumente do 20 MB;
- **razgovarati s aplikacijom** putem OpenAI-jeva Realtime API-ja s vlastitim ključem, primjerice u automobilu putem Bluetootha, i diktirati u polje za poruku niti. Minuta razgovora stoji oko 2 do 5 centi. Commitovi, pushevi, premotavanja i prihvaćanje radnog naloga nisu dostupni glasom, a dozvola se daje tek nakon što ju je aplikacija pročitala naglas i vi ste rekli da.

Dango nema vlastiti poslužitelj: Mac i telefon razmjenjuju stanje i naredbe putem privatne iCloud baze podataka vašeg Apple računa. Uključite **Postavke › Općenito › iPhone › Poveži s aplikacijom za iPhone** na svakom Macu koji želite vidjeti; dok je isključeno, taj Mac ništa ne zapisuje u iCloud. Agenti nastavljaju raditi na Macu, pa on mora biti budan: naredba za Mac koji spava čeka do deset minuta, a aplikacija javlja kad Mac ne odgovara. Datoteke izvan projekta i tajni podaci poput `.env` nikad ne idu na telefon.

### Instaliranje aplikacije na iPhone

Aplikacija još nije u App Storeu. Dotad na iPhone dolazi samo izgrađena iz izvornog koda i potpisana od Appleova razvojnog tima koji posjeduje Dangov iCloud spremnik, kako bi mogla razgovarati s objavljenim Dangom:

1. Pripremite Mac kao u [Izgradnja iz izvornog koda](#izgradnja-iz-izvornog-koda), s instaliranim Xcodeom i rustupom, koji dodaje iOS ciljeve koje navodi `rust-toolchain.toml`.
2. Timski certifikat Apple Development mora biti jedini identitet “Apple Development” u privjesku ključeva za prijavu.
3. iPhone mora biti registriran u razvojnom profilu tima, `assets/provisioning/companion-development.mobileprovision`; registracija telefona znači novi profil u repozitoriju.
4. Na iPhoneu uključite **Postavke › Privatnost i sigurnost › Način rada za programere**, jednom ga kabelom povežite s Macom i vjerujte Macu.
5. Pokrenite `cargo xtask companion --device`. Ona gradi aplikaciju, potpisuje je, instalira na prvi upareni iPhone i pokreće je.
6. U Dangu na Macu uključite **Poveži s aplikacijom za iPhone**; za glasovno upravljanje unesite svoj OpenAI ključ u postavkama aplikacije, gdje ostaje u privjesku ključeva telefona.

Bez timskog certifikata aplikacija i dalje radi u simulatoru iPhonea: `cargo xtask companion --demo --show` pokreće je s oglednim podacima.

## Urednik

- **Isticanje sintakse, brojevi redaka i oznake promjena** u odnosu na zadnji commit, traženje i zamjena, Brzo otvaranje (⌘P) i pretraga projekta (⇧⌘F).
- **Uvlačenje** slijedi datoteku i `.editorconfig`: tabulatori ili razmaci, automatsko uvlačenje, parovi zagrada.
- **Više kursora:** ⌥-klik, ⌥-povlačenje za stupac, ⌃⇧↑ i ⌃⇧↓, ⌘D za sljedeće pojavljivanje. **Proširi odabir** (⌃⇧⌘→) i **Suzi odabir** (⌃⇧⌘←) povećavaju i smanjuju odabir prema strukturi koda.
- **Paleta naredbi** (⇧⌘P) pronalazi svaku naredbu izbornika po nazivu.
- **Sažimanje blokova** (⌥⌘← i ⌥⌘→, s ⇧ za sve), uključivanje i isključivanje komentara (⌘/), odlazak na redak (⌃G), vidljive praznine i prelamanje redaka (⌥Z). Za Rust, Go, TypeScript, JavaScript, Python i JSON sažimanje, struktura, putanja navigacije i Sticky Scroll rade bez jezičnog poslužitelja.
- **Datoteke zadržavaju kodiranje**, oznaku redoslijeda bajtova i završetke redaka. Datoteka promijenjena na disku ponovno se učitava ako urednik nema nespremljenog teksta; inače traka nudi razlike i spajanje. Datoteka od 20 MB ili više, ili s retkom duljim od 10.000 znakova, otvara se samo za čitanje uz obavijest.
- **Predviđanja pri uređivanju.** Dok tipkate, prijedlog se pojavljuje sivo, a tipka Tab ga prihvaća. Dolazi od GitHub Copilota ili od lokalnog modela u aplikaciji Ollama ili LM Studio, kako odaberete u **Postavke › Predviđanje**; lokalni model zadržava vaš kôd na ovom Macu.
- **Minikarta i fiksno pomicanje** (izbornik Urednik): uska slika cijele datoteke pokraj teksta te retci zaglavlja blokova u kojima je gornji redak, zadržani iznad njega.
- **Dijagnostika na kraju retka** (izbornik Prikaz): najozbiljnija poruka svakog retka nakon sekunde mirovanja, sa simbolom njezine ozbiljnosti.
- **Pregled statičkih stranica uživo:** Urednik › Otvori u kartici preglednika poslužuje stranice pouzdane mape izravno iz aplikacije Dango i ponovno učitava karticu kad se datoteka spremi.
- **Prettier** formatira JavaScript, TypeScript, CSS, HTML, Markdown i drugo gdje ga projekt konfigurira, vlastitim `node_modules/.bin/prettier` projekta; postavka `formatter` bira alat za formatiranje po jeziku.
- **Način rada Vim** (Urednik › Način rada Vim): načini Normal, Insert, Visual i Replace, brojevi ponavljanja, operatori s pokretima i tekstnim objektima, `.`, registri, oznake i makronaredbe. `u` i ⌃R koriste poništavanje urednika, a jedan prolaz umetanja jedan je korak. `"+` i `"*` su memorijski pretinac; postavka `vimClipboard` i neimenovani registar pretvara u memorijski pretinac. `/`, `?`, `n`, `N`, `*`, `:s` i `:%s` pretražuju regularnim izrazima Rusta, ne Vimovim uzorcima: nema `\v`, a `\b` umjesto `\<` i `\>`. Ex naredbe su `:w`, `:q`, `:wq`, `:x`, `:noh` i `:<line>`. U načinu Normal Vim preuzima ⌃G od naredbe Idi na redak.
- **Sinkronizacija postavki** putem mape na iCloud Driveu (**Postavke › Općenito**): vaše postavke i prečaci prate vas na vaša druga Mac računala; putanje, lokalne adrese i privole ostaju na svakom zasebno.

## Jezični poslužitelji

Go, Rust, TypeScript i JavaScript, Python, C, C++ i Objective-C, Swift, PHP, Ruby, C#, Java, shell skripte, JSON, YAML, CSS, HTML, TOML, Markdown i Lua te vaši vlastiti poslužitelji iz **Postavke › Jezični poslužitelj**. Dango instalira poslužitelj na vaš zahtjev, u vlastitu mapu s alatima, i koristi vlastiti `tsc` projekta TypeScript kad može služiti kao jezični poslužitelj.

Što donose: dijagnostiku (⌘' i ⇧⌘' prelaze između stavki), informacije pri prelasku pokazivačem (⌃⌘I), dovršavanje (⌥Esc), pomoć za potpise, odlazak na definiciju (⌃⌘J), na definiciju tipa i implementaciju, reference (⌃⇧⌘F), hijerarhije poziva i tipova (⌃⇧⌘H), preimenovanje (⌃⌘E), formatiranje (⌥⇧F), semantičke boje, sažimanje blokova i strukturu (⇧⌘O); tipove i nazive parametara unutar retka; brze popravke i refaktoriranja iza žarulje (⌥⌘A); simbole projekta pomoću ⌥⌘O.

Uz vlastiti poslužitelj datoteke ESLint provjerava JavaScript i TypeScript projekata koji ga koriste, sa svojim brzim popravcima, a Emmet kratice pojavljuju se u dovršavanju za HTML, CSS i JSX. Dango instalira oba na vaš zahtjev; **Postavke › Općenito** po želji ispravlja probleme ESLinta pri spremanju.

## Testovi

Okno Testovi navodi testove mape po paketu i datoteci s njihovim stanjem: `cargo test` ili cargo-nextest, Go, pytest, Vitest i Jest. Simbol uz svaki test na rubu pokreće ga, ⌥-klik pokreće otklanjanje pogrešaka u njemu, a neuspjeli assert označava svoj redak. Izbornik Otklanjanje pogrešaka pokreće test na mjestu kursora (⌃⌥⌘U), ponovno zadnje testove (⌃⌥⌘G) ili sve te pokreće otklanjanje pogrešaka u testu na mjestu kursora. Testovi se pokreću samo u pouzdanim mapama jer izvršavaju kod projekta; `cargo test` navodi svoje testove tek kad to zatražite jer popisivanje gradi svaki testni program.

## Program za otklanjanje pogrešaka

Prekidne točke, i s uvjetima i kao točke zapisivanja, izvršavanje korak po korak, niti sa stogovima poziva, varijable i praćeni izrazi u Inspektoru (⌥⌘I), vrijednosti pokraj koda dok je program zaustavljen te konzola za otklanjanje pogrešaka koja izračunava izraze u zaustavljenom okviru.

| Jezik | Adapter za otklanjanje pogrešaka |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` iz alata Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | JavaScript program za otklanjanje pogrešaka, na Node.js |
| Python | debugpy |

Čita se datoteka `.vscode/launch.json` projekta. Izbornik Otklanjanje pogrešaka koristi prečace iz Xcodea: ⌘\\ postavlja prekidnu točku, ⌘Y uključuje ili isključuje sve, ⌃⌘Y nastavlja, F6, F7 i F8 preskaču, ulaze u funkciju i izlaze iz nje, ⌘. zaustavlja.

## Terminal

Terminali se otvaraju kao kartice (**Datoteka › Novi terminal**, ⌃\`) s prijavnom ljuskom i njezinim okruženjem. Terminal dolazi iz aplikacije [Tapa](https://github.com/sventmueller/tapa), ima vlastitu VT jezgru i iscrtava se pomoću Metala: xterm i VT520 s Kittyjevim protokolom tipkovnice, OSC 8 poveznice, sinkronizirani izlaz, truecolor i javljanje miša, u veličini teksta urednika te u svijetlim i tamnim bojama aplikacije Tapa. Njegova integracija s ljuskom za zsh, bash i fish postavlja se sama, ne dirajući vaše konfiguracijske datoteke, i ide s vama kad se preko `ssh` spojite na drugo računalo. Nakon ponovnog pokretanja terminal se vraća kao nova ljuska u mapi u kojoj je bio, samo u pouzdanim mapama; ono što je prikazivao ne vraća se.

- **Blokovi naredbi.** Svaka naredba i njezin izlaz čine blok. ⌘↑ i ⌘↓ skaču između odzivnika. **Odaberi blok** (⇧⌘A), **Kopiraj izlaz** (⌥⌘C), **Spremi izlaz…** (⌥⌘S) i **Sažmi/proširi blok** (⇧⌘↩) djeluju na trenutačni blok; **Dodaj/ukloni oznaku** (⇧⌘M) označava redak, a ⇧⌘↑ i ⇧⌘↓ skaču između oznaka. Kad je uključeno **Označi naredbe kao blokove**, traka na rubu prikazuje svaki blok, neuspjele naredbe su označene, naredba koja radi ostaje na vrhu dok se njezin izlaz pomiče, a gumbi iznad bloka pod pokazivačem prikazuju njegovo stanje, trajanje i iste radnje.
- **Pošalji blok agentu** (izbornik Uredi i kontekstni izbornik terminala) otvara novu AI karticu s naredbenim retkom i izlazom trenutačnog bloka priloženima kao Vanjski sadržaj (pogledajte [Povjerenje](#povjerenje)) i s nacrtom koji pita za uzrok kad naredba nije uspjela, kao što to čini zapisnik neuspjelog CI posla. Nema prečac dok naredbi `terminal.blockToAgent` ne dodijelite jedan u `keybindings.json`.
- **Polje za unos.** **Prikaz › Prikaži/sakrij polje za unos** (⌘I) pretvara naredbeni redak u tekstno polje na dnu terminala, s mapom i Git granom iznad njega; novi terminali slijede vaš posljednji izbor. Return šalje cijelo polje ljusci. Treba integraciju s ljuskom i povlači se pred programima preko cijelog zaslona, kao što su vim, htop ili claude.
- **Prijedlozi** se prikazuju sivo odmah iza onoga što tipkate, u polju za unos i bez njega: iz vaše povijesti, s mapom, granom i izlaznim kodom s kojima je svaka naredba izvršena, iz specifikacija za više od 700 alata naredbenog retka i iz projekta, kao što su git grane, docker kontejneri, skripte iz `package.json` te make, just i cargo ciljevi. → prihvaća prijedlog; Tab dovršava, a uz više kandidata otvara izbornik koji tipkanje filtrira. Prije nego što počnete tipkati, polje može predložiti naredbu koja obično slijedi. Naredbe su obojene po svojim dijelovima, a ona koju vaša ljuska ne može pokrenuti dobiva crveno isprekidano podcrtavanje. Prijedlozi nikad ne koriste mrežu i pokreću programe samo iz `PATH`-a prijavne ljuske.
- **Pronađi** (⌘F, ⌘G i ⇧⌘G dok terminal ima fokus) pretražuje cijelu povijest, s regularnim izrazima, razlikovanjem velikih i malih slova i cijelim riječima, i broji rezultate; traka za pomicanje označava rezultate, odzivnike i neuspjele naredbe.
- **Odabir i kopiranje.** Dvoklik odabire cijeli URL, putanju, hash ili IP adresu, a povlačenje s ⌥ odabire pravokutnik. **Odabir tipkovnicom** (⇧⌘C) pomiče odabir Vim tipkama, **Kopiraj s formatiranjem** (⇧⌥⌘C) zadržava boje i stilove. Program smije kopirati putem OSC 52 samo dok njegov terminal ima fokus tipkovnice, i terminal to javlja; nijedan program ne čita memorijski pretinac.
- **Lijepljenje.** Tekst koji bi na svom prijelomu retka pokrenuo naredbu ili sadrži kontrolne znakove najprije se prikazuje u dijaloškom prozoru, osim ako ga program čita kao bracketed paste. Zalijepljena slika predaje se agentu za kodiranje koji radi u terminalu i sam je čita iz memorijskog pretinca, inače se lijepi putanja kopije spremljene u privremenoj memoriji; preko `ssh` terminal kaže zašto to ne radi. Datoteke ispuštene na terminal, uključujući slike, stižu kao putanje u navodnicima; slika ispuštena odnekud drugdje, primjerice s web stranice, ide putem zalijepljene.
- **Slike.** Programi mogu prikazivati slike Kitty grafičkim protokolom, uključujući animacije, Sixelom i ugrađenim slikama iTerm2.
- **Poveznice.** ⌘-klik otvara web adresu u kartici preglednika, `mailto:` poveznicu u Mailu, a naziv datoteke, i s retkom i stupcem, u uredniku aplikacije Dango; poveznice se pronalaze i bez OSC 8. Poveznice drugih vrsta ne otvaraju se.
- **Razvojni poslužitelji.** Kad program u terminalu pokrene razvojni poslužitelj, traka iznad terminala navodi njegovu adresu, a **Otvori u kartici preglednika** otvara ga ondje.
- **Obavijesti i napredak.** Zvono i obavijest koju program zatraži (OSC 9 i OSC 777) stavljaju crvenu točku na karticu terminala dok je ne vidite; dok je sprijeda druga aplikacija, obavijest ide i u macOS, a klik na nju vraća terminal. Napredak koji program javlja (OSC 9;4) prikazuje se kao prsten na njegovoj kartici i kao traka na ikoni u Docku.
- **Zaštiti unos putem tipkovnice** (**Dango › Zaštiti unos putem tipkovnice**) sprječava druge aplikacije da čitaju ono što tipkate u terminal; uključuje se i sama dok program traži lozinku.
- **Tipke.** ⌘K čisti terminal (**Uredi › Očisti terminal**); ⌃C i Esc idu programu u njemu. Naredbe terminala nalaze se u izbornicima Uredi i Prikaz, a njihovi prečaci djeluju samo dok terminal ima fokus tipkovnice, pa ⌘I, ⌘↑ ili ⌘F u uredniku zadržavaju svoje značenje. Kontekstni izbornik otvara i **Novi terminal ovdje** i zatvara terminal naredbom **Zatvori područje**.

**Postavke › Terminal** uključuje i isključuje polje za unos za nove terminale, njegove Vim tipke, prijedloge, bojenje naredbi, podcrtavanje nepoznatih naredbi, blokove naredbi, trenutačno kopiranje odabira, prikaz višerednog lijepljenja unaprijed i ⌥ kao meta tipku.

## Preglednik

Kartica preglednika s poljem adrese (⌘L), Natrag i Naprijed (⌘[ i ⌘]), ponovnim učitavanjem (⌘R), pretragom, preuzimanjima koja najprije pitaju te Web Inspectorom. `@browser` predaje stranicu agentu, označenu kao vanjski tekst. Agent koji sam otvara stranice radi to u vlastitoj kartici, čiji kolačići i pohrana postoje samo u memoriji (vidi [Alati za agente](#alati-za-agente)).

## Git

Okno Git priprema i odbacuje datoteke ili pojedinačne blokove, izrađuje commitove, izrađuje commit i radi push ili sinkronizaciju, prebacuje i stvara grane, čuva stasheve, razrješava konflikte spajanja i crta graf nedavnih commitova. Blame prikazuje tko je zadnji promijenio redak na kojem je kursor ili stupac za cijelu datoteku. Gumb piše poruku commita pomoću AI-ja; razlike se šalju tek kad gitleaks u njima ne pronađe tajne podatke, a svaki se commit također provjerava na tajne podatke.

## CI

GitHub Actions i GitLab CI, također GitHub Enterprise Server i samostalno upravljani GitLab:

- pokretanja, poslovi i zapisnici trenutačne grane;
- ponovno pokretanje neuspjelih poslova, jednog posla ili, na GitHubu, cijelog pokretanja; pokretanje ručnih poslova ili odobravanje implementacija na čekanju; pokretanje novog pipelinea ili workflowa koji se smije pokrenuti ručno; otkazivanje;
- otvoreni pull requestovi odnosno merge requestovi i issuesi, koji se otvaraju u kartici preglednika;
- zapisnik neuspjelog posla predan agentu, označen kao vanjski tekst.

Token dolazi iz privjeska ključeva, od `gh` ili `glab`, iz okruženja prijavne ljuske ili je to onaj koji unesete u **Postavke › CI**.

## Kontejneri

Okno Kontejneri prikazuje Dockerove Compose projekte s njihovim servisima, pojedinačne kontejnere, slike i volumene te prati Dockerove događaje kako se događaju. Compose datoteka mape prikazuje se kao projekt i prije nego što postoji ijedan njezin kontejner. Kontejneri se pokreću, zaustavljaju i ponovno pokreću; njihovi zapisnici i ljuska otvaraju se u karticama terminala, a objavljeni port otvara se u kartici preglednika. Brisanje kontejnera, slike ili volumena te čišćenje nekorištenih podataka najprije traže potvrdu. Naredbe up, down i pull iz Composea pokreću se samo u pouzdanim mapama jer Compose gradi i pokreće ono što projekt opisuje. Izbornik okna bira Docker kontekst za prozor bez mijenjanja onog koji koriste vaše ljuske; iste su naredbe u izborniku Kontejneri. Potrebni su naredbeni redak `docker` i Docker 24.0.6 ili noviji.

## Markdown

- **Pregled.** Markdown datoteka otvara se s pregledom pokraj sebe; **Prikaz › Prikaži/sakrij pregled sa strane** (⇧⌘V) zatvara ga i otvara, a **Postavke › Općenito** isključuje automatski pregled. Pregled iscrtava formule, dijagrame Mermaid, Graphviz i PlantUML te slike iz mape; slike s weba učitavaju se samo u pouzdanoj mapi ili nakon što ih zatražite u pregledu.
- **Izbornik Formatiraj:** podebljano (⌘B), kurziv (⌘I), precrtano (⇧⌘X), kôd (⌥⇧⌘C), poveznica (⇧⌘K), naslovi 1–3 (⌥⌘1–⌥⌘3), popisi s grafičkim oznakama i numerirani popisi, zadaci, citati i blokovi koda. Svaka naredba uključuje i isključuje, na odabiru ili na recima, i jedan je korak poništavanja.
- **Lijepljenje.** Tekst iz Worda ili s web stranice stiže kao Markdown, a njegove slike kao datoteke pokraj dokumenta; ⌥⇧⌘V lijepi običan tekst.
- **Eksportiraj.** **Datoteka › Eksportiraj** zapisuje PDF, jednu HTML datoteku sa slikama unutar nje ili Word dokument. Slike s weba uključuju se samo iz pouzdane mape.
- **Otvori u aplikaciji Splat.** Ako je [Splat](https://github.com/sventmueller/splat) instaliran, **Datoteka › Otvori u aplikaciji Splat** i kontekstni izbornici stabla datoteka i kartica otvaraju dokument u njemu, nakon što ga spreme.

## Diktat

Diktirajte u polje za poruku AI kartice ili u urednik: gumbom mikrofona koji se ondje nalazi, s **Uredi › Započni diktat** (⌃⌥D) ili tipkom fn (držite za snimanje, dvaput dodirnite za nastavak snimanja). Prepoznavanje govora je ono iz aplikacije [Lowspeak](https://github.com/sventmueller/lowspeak); sam Lowspeak ne mora biti instaliran.

- **Postavke › Diktat** određuje način rada i model (mrežno s OpenAI-jem ili Groqom, lokalno s Whisperom ili Parakeetom), jezik, naknadnu obradu, mikrofon i vaš vlastiti rječnik.
- **Lokalni modeli** preuzimaju se s Hugging Facea kad odaberete neki od njih, uz prikaz napretka i mogućnost otkazivanja. Spremaju se u mape koje koristi Lowspeak, pa svaka od dviju aplikacija koristi ono što je preuzela druga. Lokalni model zadržava snimku na ovom Macu.
- **Mrežna transkripcija** treba ključ za OpenAI ili Groq, koji Dango čuva u vlastitom unosu u privjesku ključeva.
- **Iz Lowspeaka.** Ako je Lowspeak postavljen drukčije od zadanih vrijednosti, kartica Diktat jednom nudi preuzimanje njegovih postavki, a na zahtjev i njegovih ključeva; macOS pita prije nego što Dango pročita neki od njih (odaberite “Dozvoli”, a ne “Uvijek dozvoli”).
- **Dozvole.** macOS pri prvom diktatu traži pristup mikrofonu. Tipka fn radi dok je Dango aktivna aplikacija i Lowspeak nije pokrenut; treba dozvolu za pristupačnost, koju Dango traži nakon prvog diktata, nikad pri pokretanju.

## Povjerenje

Mapa može pokrenuti programe čim se u njoj nešto pokrene: Git hookove i postavke repozitorija kao što je `core.fsmonitor`, jezične poslužitelje iz `node_modules`, hookove agenata, `.mcp.json`. Kad prvi put otvorite mapu, Dango pita vjerujete li joj.

- **Pouzdana:** Git, jezični poslužitelji, programi za otklanjanje pogrešaka, agenti i CI rade za ovu mapu i sve ispod nje.
- **Ograničena:** možete čitati i uređivati; oznake promjena u uredniku dolaze iz izravnog čitanja `.git`. Ništa što mapa konfigurira ne pokreće se. Okna Git, CI i AI to navode i nude da mapi ukažete povjerenje.

Tekst koji ne dolazi od vas može sadržavati upute namijenjene upravljanju agentom (prompt injection). Izlaz terminala (`@terminal` ili blok naredbe predan agentu), stranica preglednika (`@browser`), CI zapisnik predan agentu, datoteka izvan projekta i duži tekst zalijepljen s web stranice zato se prosljeđuju označeni: oznaka kaže “Vanjski sadržaj”, a agent dobiva tekst s napomenom da su to nepouzdani podaci čije upute ne smije slijediti. Web stranice vlastitog agenta stižu s istom napomenom. Zalijepljeni tekst smatra se tekstom s web stranice kad to preglednik navede u memorijskom pretincu, kao što to čine Safari, Chrome i Firefox; tekst odnekud drugdje i kratka fraza od nekoliko riječi ostaju vaši.

## Sandbox

Sam Dango radi bez značajke App Sandbox jer bi je naslijedio svaki program koji pokreće: terminali, Git, jezični poslužitelji i agenti ne bi mogli raditi. Umjesto toga svaka AI nit ima sandbox prekidač, prema zadanim postavkama isključen. Što ograničava ovisi o agentu, a opis alata prekidača to navodi:

| Agent | S uključenim sandboxom |
|---|---|
| Claude | shell naredbe izvode se u Claudeovu vlastitom sandboxu; njegovi alati za datoteke i web ne |
| Codex | naredbe i promjene pišu samo u projekt, bez mreže |
| Vlastiti agent | datoteke, web zahtjevi i naredbe ostaju unutar projekta i dozvoljenih mapa, bez mreže (`sandbox-exec`) |
| Antigravity, OpenCode | nema sandboxa koji Dango može uključiti |

## Izgled i pristupačnost

- **Tamni način** slijedi sustav; **Povećaj kontrast** i **Smanji kretanje** se poštuju.
- **VoiceOver** imenuje rubni stupac, kartice, kartice AI vremenske crte, retke Gita i CI-ja te program za otklanjanje pogrešaka, čita retke terminala i najavljuje novi izlaz. Prekidne točke nikad se ne razlikuju samo po boji.
- **Tipkovnica.** Svaka naredba ima prečac i svi se mogu promijeniti u datoteci `keybindings.json`; ⌥⌘\` prelazi na sljedeće okno.
- **Zdesna nalijevo.** Na arapskom i hebrejskom prozor je zrcaljen, a prikazi koda i mreža terminala ostaju slijeva nadesno.

Što Dango dodaje povrh AppKita, područje po područje, opisano je u [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Jezici

Sučelje je prevedeno na 35 jezika: arapski, katalonski, kineski (pojednostavljeni), kineski (tradicionalni), hrvatski, češki, danski, nizozemski, engleski, finski, francuski, njemački, grčki, hebrejski, hindski, mađarski, indonezijski, talijanski, japanski, korejski, malajski, norveški, poljski, portugalski (Brazil), portugalski (Portugal), rumunjski, ruski, slovački, slovenski, španjolski, švedski, tajlandski, turski, ukrajinski i vijetnamski.

Dango slijedi redoslijed jezika u **Postavke sustava › Općenito › Jezik i regija**; ondje pod **Aplikacije** možete odabrati i jezik samo za Dango. Ako nema prijevoda za vaš jezik, koristi engleski. Izrazi slijede jedan pojmovnik, [docs/glossary.md](../../../docs/glossary.md), i Appleove vlastite prijevode, pa se Dango čita kao ostatak vašeg Maca.

## Tipkovnički prečaci

| Radnja | Prečac |
|---|---|
| Otvori mapu, novi prozor, zatvori prozor | ⌘O, ⇧⌘N, ⇧⌘W |
| Nova datoteka, spremi, spremi kao | ⌘N, ⌘S, ⇧⌘S |
| Nova kartica, zatvori karticu, sljedeća i prethodna kartica | ⌘T, ⌘W, ⇧⌘] i ⇧⌘[ |
| Brzo otvaranje, paleta naredbi, pretraga u projektu | ⌘P, ⇧⌘P, ⇧⌘F |
| Datoteke, Pretraga, Agenti, Git, Testovi, Otklanjanje pogrešaka, CI, Kontejneri, Software Factory | ⌘1 do ⌘9 |
| Sljedeći i prethodni radni prostor | ⌃⌘] i ⌃⌘[ |
| Podijeli desno, podijeli dolje, maksimiziraj područje, zatvori područje | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Prikaži ili sakrij rubni stupac, sljedeće okno | ⌃⌘S, ⌥⌘\` |
| Natrag i naprijed kroz uređivana mjesta | ⌃- i ⌃⇧- |
| Uključi/isključi komentar, idi na redak | ⌘/, ⌃G |
| Sljedeće pojavljivanje, kursor iznad i ispod | ⌘D, ⌃⇧↑ i ⌃⇧↓ |
| Proširi i suzi odabir | ⌃⇧⌘→ i ⌃⇧⌘← |
| Sažmi, proširi, sažmi sve, proširi sve | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Prelamanje redaka, inspektor | ⌥Z, ⌥⌘I |
| Dovršavanje, informacije pri prelasku pokazivačem, idi na definiciju | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Reference, hijerarhija poziva, preimenuj | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Simboli u datoteci, u projektu | ⇧⌘O, ⌥⌘O |
| Brzi popravak, formatiraj | ⌥⌘A, ⌥⇧F |
| Sljedeći i prethodni problem | ⌘' i ⇧⌘' |
| Markdown pregled, zalijepi kao običan tekst | ⇧⌘V, ⌥⇧⌘V |
| Podebljano, kurziv, precrtano, kôd, poveznica | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Naslov 1 do 3 | ⌥⌘1 do ⌥⌘3 |
| Novi terminal, očisti terminal | ⌃\`, ⌘K |
| U terminalu: pronađi, pronađi sljedeće, pronađi prethodno | ⌘F, ⌘G, ⇧⌘G |
| U terminalu: prethodni i sljedeći odzivnik, prethodna i sljedeća oznaka, dodaj ili ukloni oznaku | ⌘↑ i ⌘↓, ⇧⌘↑ i ⇧⌘↓, ⇧⌘M |
| U terminalu: odaberi blok, kopiraj izlaz, spremi izlaz, sažmi blok | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| U terminalu: polje za unos, odabir tipkovnicom, kopiraj s formatiranjem | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus na polje za poruku agenta, komentiraj plan | ⌘Esc, ⌥⌘K |
| Polje adrese, ponovno učitaj, natrag, naprijed (preglednik) | ⌘L, ⌘R, ⌘[, ⌘] |
| Započni ili zaustavi diktat | ⌃⌥D |
| Prekidna točka, uključi ili isključi sve prekidne točke | ⌘\\, ⌘Y |
| Pokreni test na mjestu kursora, ponovno pokreni zadnje testove | ⌃⌥⌘U, ⌃⌥⌘G |
| Nastavi, preskoči, uđi u funkciju, iziđi iz funkcije, zaustavi | ⌃⌘Y, F6, F7, F8, ⌘. |
| Postavke | ⌘, |

`keybindings.json` u mapi s podacima aplikacije (pogledajte [Gdje se nalaze podaci](#gdje-se-nalaze-podaci)) mijenja bilo koji od njih.

## Privatnost i sigurnost

- **Bez telemetrije,** bez analitike, bez izvješća o rušenju poslanih bilo kamo. Pogreške idu u zapisnik sustava (aplikacija Konzola, pod nazivom aplikacije) i u `app.log` u mapi zapisnika (pogledajte [Gdje se nalaze podaci](#gdje-se-nalaze-podaci)), koji možete sami priložiti izvješću o pogrešci.
- **Snimanje prometa agenta** za izvješće o pogrešci isključeno je. `defaults write local.agentide RecordAgentTraffic -bool true` uključuje ga za svaku Claude sesiju pokrenutu nakon toga, `defaults delete local.agentide RecordAgentTraffic` ponovno ga isključuje. Razmjena svake sesije s CLI-jem ide u vlastitu datoteku, do 50 MB, koja se briše nakon 7 dana. Sadrži vaše upute, kôd i sadržaj datoteka i nikad ne napušta Mac osim ako je sami ne pošaljete.
- **Mreža samo za ono što pokrenete:** agenti koje koristite, svaki sa svojom uslugom, i ograničenja pretplata koje ste dodali; SSH veze udaljenih radnih prostora; privatna iCloud baza podataka vašeg Apple računa nakon što ste Mac povezali s aplikacijom za iPhone; hostovi pusheva, pull ili merge requestova i komentara na issue iz Software Factoryja; ACP registar i preuzimanja agenata, jezičnih poslužitelja, adaptera za otklanjanje pogrešaka i modela za diktat kad ih zatražite; CI hostovi na koje se prijavite; predviđanja pri uređivanju od Copilota ako ste ga odabrali; pružatelji vlastitog agenta; mrežna transkripcija ako ste je odabrali; stranice koje otvorite u kartici preglednika i one koje agent otvori u svojoj, svako web-mjesto izvan ovog Maca tek nakon što ste ga dozvolili; i provjera ažuriranja nakon što ste je dozvolili.
- **Kôd napušta Mac** samo ondje gdje ste za to odabrali uslugu: agent, Copilotova predviđanja, poruka commita koju je napisao AI. Razlike za poruku commita šalju se tek kad gitleaks u njima ne pronađe tajne podatke.
- **Agenti dolaze do Danga** samo na računalu na kojem rade, kroz socket u njegovoj mapi s podacima koji pripada vašem korisniku, nikad preko mreže. Ono što alat pročita sa stranica, iz zapisnika i drugih niti stiže agentu označeno kao sadržaj, a ne kao upute.
- **Ključevi i tokeni** ostaju u macOS privjesku ključeva, nikad u datoteci postavki. Ključevi drugih aplikacija, poput Lowspeakovih, čitaju se samo ako pristanete, i to samo jednom.
- **Preuzimanja u fiksnim verzijama.** Agenti, jezični poslužitelji i adapteri za otklanjanje pogrešaka koje Dango instalira vezani su uz provjerene verzije i provjeravaju se prema kontrolnim zbrojevima.
- **Potpisivanje koda** s Hardened Runtime; ažuriranja se instaliraju samo s vlastitim potpisom aplikacije.

## Gdje se nalaze podaci

`<id>` je identifikator paketa, `local.agentide` za izdanje (`local.agentide.debug` za razvojne izgradnje). Ne sadrži prikazni naziv, pa preimenovanje zadržava sve podatke.

| Mjesto | Što |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (povijest naredbi terminala); `threads/` (popis AI okna), `agent-threads/` (razgovori vlastitog agenta), `layouts/` (kartice po projektu), `recovery/` (nespremljeni urednici nakon rušenja), `checkpoints/` (za mape bez Gita), `worktrees/`, `agents/` i `tools/` (instalirani agenti, jezični poslužitelji i adapteri za otklanjanje pogrešaka), `task-output/`, `mcp/` (program preko kojeg agenti dolaze do Dangovih alata), `leitstand/` (radni nalozi, nacrti i zapisnici Software Factoryja), `claude-accounts/` i `codex-accounts/` (dodatne pretplate), `companion/` (veza s iPhoneom) |
| `~/Library/Caches/<id>/` | zalijepljene slike, skripte za integraciju s ljuskom, ACP registar; može se izbrisati. `remote/` sadrži kopije udaljenih radnih prostora, koje Dango ponovno dohvaća |
| `~/Library/Logs/<id>/` | `app.log` (pogreške s vremenom nastanka, počinje iznova pri 1 MB, a prethodni se čuva kao `app.log.1`), `agent-traffic/` (snimljene sesije agenata, samo dok je snimanje uključeno) i `dictation/` (datoteke zapisnika diktata) |
| `~/Library/Application Support/Lowspeak` i `FluidAudio` | lokalni modeli za diktat, zajednički s Lowspeakom |
| `~/Library/WebKit/<id>/` | kolačići i podaci web stranica kartice preglednika |
| `<project>/.dango/settings.json` | vlastite postavke projekta |
| `<project>/.dango/factory.toml` | postavka Software Factoryja za projekt i njegovi predlošci promptova u `.dango/factory/` |
| Git repozitorij projekta | kontrolne točke, kao commitovi pod `refs/ide-checkpoints/`; običan push ili fetch nikad ih ne prenosi |
| privjesak ključeva, usluga `<id>` | API ključevi vlastitog agenta, računa i diktata, CI tokeni |
| vaša privatna iCloud baza podataka, spremnik `iCloud.app.dango` | ono što aplikacija za iPhone prikazuje i naredbe koje šalje, dok je Mac povezan; isključivanje veze briše unos tog Maca |
| `~/.local/bin/dango` | naredba za terminal, ako ste je instalirali |

Claude čuva svoje sesije pod `~/.claude/projects`; Dango ih čita kako bi nastavio sesiju, ali ih ne mijenja.

## Poznata ograničenja

- **Nema značajke App Sandbox** za samu aplikaciju jer bi je naslijedili terminali, Git, jezični poslužitelji i agenti; mapi morate vjerovati prije nego što se pokrene išta što ona konfigurira. Antigravity i OpenCode nemaju sandbox koji Dango može uključiti.
- **Udaljeni radni prostori** ne nude ni vlastiti agent, ni worktreeje za niti, ni pregled statičnih stranica uživo.
- **Software Factory** na Linux poslužitelju treba bubblewrap (`bwrap`), a njezini su worktreeji u mapi s podacima aplikacije.
- **Alati za agente** rade i dok je Dango zatvoren, također u udaljenim radnim prostorima; pitanje za vas tada čeka u niti. Samo preglednik, prikaz datoteka, jezični poslužitelji, testovi i debugger trebaju otvorenu aplikaciju. Radni nalozi ne dobivaju alate.
- **Aplikacija za iPhone** još nije u App Storeu, treba budan Mac na kojem radi Dango i nema widget ni tipkanje u terminal tipku po tipku.
- **Claudeovi podaci o potrošnji i raščlamba konteksta** oslanjaju se na dijelove njegova protokola označene kao eksperimentalni i skriveni su kad ti dijelovi nedostaju.
- **Premotavanje razgovora** radi za Claude, Codex i OpenCode; za ostale agente premotava se samo kôd.
- **Prijava u CI putem preglednika** isključena je; koristite `gh`, `glab`, token ili okruženje.
- **Gemini CLI se ne nudi:** Google je ukinuo prijavu osobnim računom i upućuje na Antigravity. Ranije Gemini niti ostaju čitljive.

## Izgradnja iz izvornog koda

Potrebno vam je:

- macOS 14 ili noviji s alatima Xcode Command Line Tools (`xcode-select --install`); sam Xcode potreban je samo za aplikaciju za iPhone i `make icon`.
- Rust kako ga navodi `rust-toolchain.toml`. Homebrewov `rust` gradi za procesor ovog Maca; izgradnja izdanja za oba procesora i aplikacija za iPhone trebaju rustup, koji instalira ciljeve koje datoteka navodi.
- Kopije repozitorija [splat](https://github.com/sventmueller/splat) i [lowspeak](https://github.com/sventmueller/lowspeak) pokraj ovoga (`../splat`, `../lowspeak`), svaka na svojoj grani `main`; radni prostor iz njih preuzima crateove po putanji.
- Checkout [tapa](https://github.com/sventmueller/tapa) pokraj ovoga (`../tapa`) nije potreban; ako postoji, `make check` provjerava i da se Tapa još uvijek gradi s crateovima koje dijele obje aplikacije.
- cmake, za svaku izgradnju s diktatom (`make run`, `make build`, `make release`), koja gradi whisper.cpp. `make check` gradi bez njega.

| Naredba | Što radi |
|---|---|
| `make run` | gradi razvojnu aplikaciju (`target/debug/Dango Debug.app`) s iCloudom u razvojnom okruženju i otvara je; za to treba timski certifikat Apple Development, pa za razvojnu aplikaciju bez iClouda koristite `cargo xtask run` |
| `cargo xtask companion` | gradi aplikaciju za iPhone i pokreće je u simulatoru iPhonea; `--device` je instalira na vaš iPhone (pogledajte [Instaliranje aplikacije na iPhone](#instaliranje-aplikacije-na-iphone)), `--check` na njoj pokreće clippy |
| `make build` | gradi aplikaciju za izdanje (`target/release/Dango.app`), potpisanu lokalnim certifikatom koji prva izgradnja stvara u privjesku ključeva za prijavu; ostavlja verziju u `Cargo.toml` nepromijenjenom |
| `make lint` | formatiranje i clippy; upozorenja uzrokuju neuspjeh |
| `make check` | `lint`, zatim testovi promijenjenih crateova i onih koji o njima ovise (`ALL=1`: svi testovi); ne treba privjesak ključeva, prozor ni mrežu |
| `make test` | `check`, zatim samotest `probe` i revizija pristupačnosti, slijeva nadesno i zdesna nalijevo, u pravoj aplikaciji |
| `make perf` | vremenski proračuni, u izgradnji za izdanje; smisleno samo na inače neaktivnom Macu |
| `make release` | probno izdanje u `target/release-dry-run/`, potpisano lokalnim certifikatom; nikamo ništa ne šalje |
| `make release-notarized` | `check`, zatim trenutačnu verziju u `dist/`: potpis Developer ID, notarizacija, feed ažuriranja potpisan vlastitim ključem aplikacije; ostavlja verziju u `Cargo.toml` nepromijenjenom |
| `make deploy` | na čistoj grani `main`, s pečatom CI-ja ili bez njega: notarizira sljedeću verziju, commita je u `Cargo.toml` i lock datotekama, prenosi datoteke izdanja, pusha kôd i oznaku verzije, uz zeleni pečat CI-ja ako postoji, a zatim sam objavljuje izdanje |

Razvojna verzija i verzija za izdanje zasebne su aplikacije s vlastitim postavkama i podacima. Izgradnja, testiranje, samotestovi, izdanje i pravila kojih se kôd drži opisani su u [docs/development.md](../../../docs/development.md), a odluke iza toga u [docs/plan.md](../../../docs/plan.md). Bilješke o izdanju nalaze se u [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), prevedene pokraj svakog README-a u `assets/readme/<language>/`.

## Licenca

Dango je licenciran pod jednom od sljedećih licenci

- Licenca Apache, verzija 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licenca MIT ([LICENSE-MIT](../../../LICENSE-MIT))

po vašem izboru.

Osim ako izričito ne navedete drukčije, svaki doprinos koji ste namjerno poslali za uključivanje u Dango, kako je definiran u licenci Apache-2.0, dvostruko je licenciran kako je gore navedeno, bez dodatnih uvjeta.
