<p><img src="../../readme-icon.png" alt="Dangon sovelluskuvake" width="147" height="147"></p>

# Dango

**Natiivi macOS-editori koodausagenttien kanssa työskentelyyn.**

Dango kokoaa koodin, sitä muuttavat agentit ja kaiken niiden ympärillä olevan yhteen ikkunaan, jonka sivupalkissa jokainen projekti on työtila, tässä Macissa tai palvelimella SSH:n kautta: editori kielipalvelimineen ja muokkausennusteineen, päätteet, selain, Git, CI, virheenjäljitin ja AI-ketjut, joissa toimii Claude, Codex, Antigravity, OpenCode tai sovellukseen sisäänrakennettu agentti. Software Factory muuttaa tavoitteen työtilaukseksi, jonka agentit suunnittelevat, rakentavat ja tarkistavat, kun sinä hyväksyt suunnitelman ja otat tuloksen vastaan, ja iPhone-appi pitää silmällä agenttejasi, kun olet poissa Macin äärestä. Jokainen agentti työskentelee samalla aikajanalla, kysyy ennen kuin muuttaa tiedostoja tai ajaa komentoja ja jättää tarkistuspisteen ennen jokaista kehotetta, joten voit tarkistaa ja kelata taaksepäin sen tekemiset viesti kerrallaan. Mitään kansion määrittämää ei ajeta, ennen kuin luotat kansioon, ja ulkopuolinen teksti saapuu agentille epäluotettavaksi merkittynä. Sanele editoriin ja viestikenttään; puheentunnistus voi pysyä Macissasi. Dango on kirjoitettu Rust-kielellä aitojen AppKit-säädinten päälle ilman Electronia, se puhuu 35 kieltä, eikä siinä ole telemetriaa.

[![Lataa Dango (Apple Silicon)](https://img.shields.io/badge/Lataa_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Lataa Dango (Intel)](https://img.shields.io/badge/Lataa_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): allekirjoitetut ja Applen notarisoimat, macOS 14:lle tai uudemmalle Apple Silicon- ja Intel-Maceissa.

**Löysitkö bugin?** [Avaa issue](https://github.com/sventmueller/dango/issues/new) ja kerro, minkä agentin kanssa ja millaisessa projektissa se tapahtui.

[![Rust, editio 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 tai uudempi](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon ja Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit objc2:n kautta](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Pääte: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 käyttöliittymän kieltä](https://img.shields.io/badge/languages-35-4C9A2A) ![Ei telemetriaa](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Allekirjoitettu, Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Lisenssi: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#lisenssi)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · **Suomi** · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Sisältö

- [Ominaisuudet lyhyesti](#ominaisuudet-lyhyesti)
- [Vaatimukset](#vaatimukset)
- [Asennus](#asennus)
- [Aloittaminen](#aloittaminen)
- [Työtilat](#työtilat)
  - [Etätyötilat](#etätyötilat)
- [AI-agentit](#ai-agentit)
  - [Aikajana](#aikajana)
  - [Luvat ja tilat](#luvat-ja-tilat)
  - [Tarkistuspisteet ja worktreet](#tarkistuspisteet-ja-worktreet)
  - [Työkalut agenteille](#työkalut-agenteille)
  - [Ketjun luovuttaminen](#ketjun-luovuttaminen)
  - [Tilit](#tilit)
- [Software Factory](#software-factory)
- [Automaatio](#automaatio)
- [iPhone-appi](#iphone-appi)
  - [Appin asentaminen iPhoneen](#appin-asentaminen-iphoneen)
- [Editori](#editori)
- [Kielipalvelimet](#kielipalvelimet)
- [Testit](#testit)
- [Virheenjäljitin](#virheenjäljitin)
- [Pääte](#pääte)
- [Selain](#selain)
- [Git](#git)
- [CI](#ci)
- [Kontit](#kontit)
- [Markdown](#markdown)
- [Sanelu](#sanelu)
- [Luottamus](#luottamus)
- [Hiekkalaatikko](#hiekkalaatikko)
- [Ulkoasu ja käyttöapu](#ulkoasu-ja-käyttöapu)
- [Kielet](#kielet)
- [Pikanäppäimet](#pikanäppäimet)
- [Yksityisyys ja turvallisuus](#yksityisyys-ja-turvallisuus)
- [Missä tiedot ovat](#missä-tiedot-ovat)
- [Tunnetut rajoitukset](#tunnetut-rajoitukset)
- [Kääntäminen lähdekoodista](#kääntäminen-lähdekoodista)
- [Lisenssi](#lisenssi)

## Ominaisuudet lyhyesti

- **Kaikki agentit yhdellä aikajanalla.** Claude oman `claude`-komentonsa kautta, Codex, Antigravity ja OpenCode Agent Client Protocolin kautta, lisää ACP-rekisteristä sekä sovellukseen sisäänrakennettu agentti, joka käyttää palveluja Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama ja LM Studio. Vastaukset, työkalukutsut, lupapyynnöt, suunnitelmat, tehtävälistat, aliagentit ja taustatehtävät näyttävät samalta, toimipa mikä agentti tahansa.
- **Tarkista ja kelaa taaksepäin.** Ennen jokaista kehotetta Dango tallentaa tarkistuspisteen. Agentin muutokset voi tarkistaa ja kelata taaksepäin viesti kerrallaan, ja ketju voi työskennellä omassa Git-worktreessaan ja luovuttaa työnsä yhdistämällä tai cherry-pickillä.
- **Agentit, jotka käyttävät Dangoa.** Jokainen agentti saa Dangon työkalut ilman asetuksia: se käynnistää ja seuraa muita agentteja, kysyy kielipalvelimilta, katsoo sivuasi omassa selainvälilehdessään ja lukee päätteitä ja CI-lokeja. Kaikki, millä on vaikutusta, kysyy sinulta ensin. Rajansa saavuttanut ketju jatkaa toisen agentin kanssa.
- **Työtilat, paikalliset ja etätyötilat.** Jokainen projekti on työtila ikkunan sivupalkissa; yksi osoitus vaihtaa, ja muut jatkavat toimintaansa. Työtila voi olla myös palvelimella: Dango yhdistää omalla `ssh`-komennollasi, ajaa päätteet, Gitin ja agentit siellä ja pitää Macissa vain luettavaa kopiota. Tiedostot, päätteet, selainsivut, AI-ketjut, eronäkymät ja esikatselut ovat macOS-välilehtiä, ja välilehden voi jakaa ruutuihin. Sivupalkissa ovat Työtilat, Tiedostot, Haku, Agentit, Software Factory, Automaatio, Git, Testit, Virheenjäljitys, Kontit ja CI.
- **Software Factory.** Työtilaus on tavoite, jolla on tarkistettavat kriteerit. Kiinteissä rooleissa toimivat agentit suunnittelevat, rakentavat ja katselmoivat sen omassa worktreessaan; sinä hyväksyt suunnitelman ja otat tuloksen vastaan, eikä mitään yhdistetä ilman sinua.
- **Automaatio.** Agentin kehote, skripti tai työtilaus asettamiinasi aikoina, tässä Macissa tai palvelimella, myös Dangon ollessa suljettuna. GitHubin ja GitLabin issuet toteutetaan vasta, kun maintainer on vapauttanut ne.
- **iPhone-appi.** Työtilasi, agenttiketjusi, työtilauksesi, Git, CI, päätteet ja tiedostot puhelimessa oman iCloudisi kautta: vastaa agentin kysymykseen, lähetä kehote, katso, mitä se muutti, tai puhu appille autossa. Se ei ole vielä App Storessa; katso [Appin asentaminen iPhoneen](#appin-asentaminen-iphoneen).
- **Oikea koodieditori.** Syntaksivärit, useita kohdistimia, laskostus, `.editorconfig`, kielipalvelimet 21 kielelle, joissa on täydennys, siirtyminen määrittelyyn, viittaukset, uudelleennimeäminen, pikakorjaukset ja hierarkiat, sekä muokkausennusteet GitHub Copilotilta tai paikalliselta mallilta.
- **Virheenjäljitin, Git ja CI sisäänrakennettuina.** Keskeytyskohdat ja askellus kielille Rust, C, C++, Swift, Go, JavaScript, TypeScript ja Python; yksittäisten lohkojen valmistelu, haarat, stashit, ristiriidat ja commit-kaavio; ajot, työt ja lokit GitHub Actionsista ja GitLab CI:stä.
- **Tapan pääte.** Komentolohkot, joiden tulosteen kopioit, tallennat tai annat agentille, syötekenttä, jossa on ehdotuksia historiastasi ja projektista, haku koko historiasta, kuvat Kittyn, Sixelin ja iTerm2:n kautta sekä ilmoitukset ja edistyminen päätteessä toimivilta ohjelmilta.
- **Varovainen kansioidesi kanssa.** Kansio, johon et ole luottanut, ei käynnistä mitään: ei Git-prosesseja, kielipalvelimia, hookeja eikä agentteja. Tuhoavia Git-komentoja ei koskaan sallita pysyvästi, ja commitit tarkistetaan salaisuuksien varalta.
- **Sanelu.** Puhu editoriin ja viestikenttään verkon kautta OpenAI:lla tai Groqilla tai paikallisesti Whisperillä ja Parakeetilla.
- **Natiivi läpikotaisin.** AppKitin ikkunat, välilehdet, valikot ja työkalupalkit, TextKit 2 editorille, Metal päätteelle, WebKit vain selainvälilehdessä. Tumma tila, Lisää kontrastia ja VoiceOver toimivat kuten kaikissa Mac-sovelluksissa.
- **Omalla kielelläsi.** Käyttöliittymä on saatavilla 35 kielellä: arabia, englanti, espanja, heprea, hindi, hollanti, indonesia, italia, japani, katalaani, kiina (yksinkertaistettu), kiina (perinteinen), korea, kreikka, kroatia, malaiji, norja, portugali (Brasilia), portugali (Portugali), puola, ranska, romania, ruotsi, saksa, slovakki, sloveeni, suomi, tanska, thai, turkki, tšekki, ukraina, unkari, venäjä ja vietnam.

## Vaatimukset

- macOS 14 Sonoma tai uudempi, Apple Silicon- tai Intel-Macissa. Dangoa kehitetään ja testataan macOS 27:ssä.
- AI-ketjuja varten agentti, jota haluat käyttää; katso [AI-agentit](#ai-agentit).
- Kielipalvelimet ja virheenjäljityssovittimet, jotka Dango asentaa pyynnöstäsi: gopls ja `dlv` tarvitsevat Go-kielen; TypeScript-, Python-, PHP-, JSON-, YAML-, CSS-, HTML- ja shell-palvelimet sekä JavaScript-virheenjäljitin tarvitsevat Node.js-ympäristön; clangd, sourcekit-lsp ja `lldb-dap` tarvitsevat Xcode Command Line Tools -paketin. rust-analyzer ladataan sen GitHub-julkaisuista.
- Muokkausennusteet tarvitsevat GitHub Copilot -tilauksen (ilmainen riittää) tai fill-in-the-middle-mallin Ollamassa tai LM Studiossa.
- Etätyötilat tarvitsevat `ssh`-pääsyn Linux- tai macOS-palvelimelle, jossa on `sha256sum` tai `shasum`, `find` ja `mv`; sinne ei tarvitse asentaa mitään.
- iPhone-appi tarvitsee iPhonen, jossa on iOS 18 tai uudempi ja joka on kirjautunut samalle Apple-tilille kuin Mac, sekä ääniohjausta varten oman OpenAI-avaimesi.

## Asennus

**Levykuvasta.** Jokaisessa julkaisussa on kaksi levykuvaa, `Dango-<version>-arm64.dmg` Apple Siliconille ja `Dango-<version>-x86_64.dmg` Intelille, molemmat allekirjoitettu Developer ID:llä ja Applen notarisoimia. Avaa omalle Macillesi sopiva ja vedä Dango Apit-kansioon. Homebrew valitsee oikean komennolla `brew install --cask sventmueller/tap/dango`.

**Päivitykset.** Levykuvasta asennettu Dango pitää itsensä ajan tasalla [Sparkle](https://sparkle-project.org)-kehyksellä. Toisella käynnistyskerralla se kysyy, saako se etsiä päivityksiä itse; ennen kuin hyväksyt, se ei tee yhtään pyyntöä. **Dango › Etsi päivityksiä…** etsii heti. Päivitykset on allekirjoitettu sovelluksen omalla avaimella, jonka Sparkle tarkistaa ennen kuin asentaa mitään. Itse käännetyssä versiossa ei ole päivittäjää.

**Lähdekoodista.** Katso [Kääntäminen lähdekoodista](#kääntäminen-lähdekoodista) ja siirrä sitten `target/release/Dango.app` kansioon `/Applications`.

**Päätekomento.** **Dango › Asenna komento ”dango”…** kirjoittaa pienen skriptin polkuun `~/.local/bin/dango` ilman ylläpitäjän oikeuksia; `~/.local/bin` täytyy olla `PATH`-muuttujassasi. Sen jälkeen `dango .` avaa nykyisen kansion ja `dango file.rs` tiedoston. Dango ei koskaan korvaa siellä tiedostoa, jota se ei ole itse kirjoittanut.

## Aloittaminen

1. **Avaa kansio** näppäimillä ⌘O tai komennolla `dango <folder>`. Ensimmäisellä kerralla Dango kysyy, luotatko kansioon (katso [Luottamus](#luottamus)).
2. **Sivupalkki** vaihtaa näkymien Työtilat, Tiedostot (⌘1), Haku (⌘2), Agentit (⌘3), Software Factory (⌘9), Git (⌘4), Testit (⌘5), Virheenjäljitys (⌘6), Kontit (⌘8) ja CI (⌘7) välillä; oikean painikkeen osoituksella piilotat ne, joita et käytä, ja ⌃⌘S laskostaa sivupalkin piiloon.
3. **Jokainen dokumentti on välilehti** ikkunassa, macOS:n omia välilehtiä. Välilehtipalkin lopussa oleva ”+” ja ⌘T tarjoavat uuden tiedoston, päätteen, selaimen ja jokaisen asennetun agentin, myös omassa Git-worktreessaan; kun pidät ”+”-painiketta painettuna, samat vaihtoehdot näkyvät valikkona. **Näytä › Ruudut** jakaa välilehden oikealle (⌃⌘T) tai alas (⌃⌥⌘T).
4. **Avaa nopeasti** (⌘P) löytää tiedostot ja `#`-merkillä projektin symbolit; ⇧⌘F etsii ja korvaa projektissa.
5. **Keskustele agentin kanssa** AI-välilehdessä. ⌘Esc siirtää näppäimistön kohdistuksen sen viestikenttään ja takaisin.
6. **Asetukset** (⌘,) sisältävät sivut Yleiset, Pääte, CI, Agentit, Software Factory, Oma agentti, Kielipalvelin, Sanelu ja Ennustus.

Työkalupalkissa ovat siirtyminen taakse- ja eteenpäin muokkaamiesi kohtien läpi (⌃- ja ⌃⇧-), haara, painikkeet uudelle päätteelle, AI-ketjulle ja selainvälilehdelle, Jaa oikealle ja Jaa alas, päätteen syötekenttä, Avaa nopeasti ja Toiminta-yleiskatsaus, joka luettelee kaiken käynnissä olevan. Työtilan ensimmäinen välilehti on sen aloitussivu, jossa näkyvät projektin haara, muutokset ja CI-tila sekä viimeisimmät jatkettavat istunnot. Tiedoston kontekstivalikon **Avaa viereen** näyttää toisen dokumentin ensimmäisen vieressä. Uudelleenkäynnistyksen tai kaatumisen jälkeen jokainen ikkuna palaa välilehtineen, ja editorit, joissa on tallentamatonta tekstiä, palaavat tekstin kanssa. Kuvat, ääni, video, fontit ja Office-dokumentit avautuvat välilehteen Quick Look -toiminnolla, PDF-tiedostot PDFKit-kehyksellä.

## Työtilat

Sivupalkin yläosan Työtilat-paneeli luettelee ikkunan projektit. Osoitus vaihtaa työtilaan, kun muut jatkavat toimintaansa, ja piste näyttää työtilan, jonka agentit työskentelevät tai odottavat sinua. Vedä rivejä järjestääksesi ne uudelleen; kontekstivalikko nimeää uudelleen, näyttää Finderissa, kopioi polun tai poistaa työtilan, ja ”+” tarjoaa viimeisimmät kansiot ja kohdan **Etätietokone…**. Avaamasi kansio liittyy etummaiseen ikkunaan, **Ikkuna › Uusi työtila…** lisää työtilan, ja ⌃⌘] ja ⌃⌘[ vaihtavat seuraavaan ja edelliseen. Ikkunat palaavat työtiloineen käynnistettäessä. **Asetukset › Yleiset › Työtilat sivupalkissa** kytkee tämän pois, jolloin jokainen kansio saa taas oman ikkunansa.

### Etätyötilat

**Etätietokone…** Työtilat-paneelissa tai **Tiedosto › Avaa kansio etätietokoneella…** avaa kansion palvelimella SSH:n kautta. Dango käyttää järjestelmän `ssh`-komentoa määrityksinesi ja avaimiesi kanssa eikä asenna palvelimelle mitään. Rivi näyttää tilin, kansion ja sen, onko yhteys muodostettu; sen kontekstivalikko yhdistää uudelleen, irrottaa tai muokkaa yhteyttä, ja työtila yhdistää uudelleen uudelleenkäynnistyksen jälkeen.

- **Palvelimella:** päätteet, agentit, tiedostojen tallentaminen, luominen, uudelleennimeäminen ja poistaminen sekä Git tiloineen, valmisteluineen, commiteineen, stasheineen ja pusheineen. Virheenjäljitin toimii siellä Go:lle, Node.js:lle, Pythonille ja Rustille (Rust tarvitsee palvelimelle LLDB:n).
- **Macissa:** kansion vain luettava kopio, jota tiedostoluettelo, haku, Avaa nopeasti, esikatselu ja kielipalvelimet lukevat. Vain Dangon peilaus kirjoittaa siihen.
- **Kun pyydät:** testit, Prettier, Docker, välitetyt portit, CI, tarkistuspisteet ja agentit käynnistyvät palvelimella vasta valinnan **Suorita palvelimella…** jälkeen, koska ne ajavat siellä projektin koodia.

## AI-agentit

| Agentti | Miten se toimii | Mitä se tarvitsee |
|---|---|---|
| Claude | `claude`-komento, jota ohjataan suoraan sen stream-json-protokollalla | `claude` asennettuna ja sisäänkirjautuneena; Dango etsii kirjautumiskomentotulkin `PATH`-muuttujasta sekä kansioista `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` ja `/usr/local/bin`. Sisäänkirjautuminen tapahtuu vain `claude`-komennossa itsessään |
| Codex | `codex-acp` Agent Client Protocolin (ACP) kautta | Node.js ja npm; Dango asentaa paketin kiinnitettynä versiona pyynnöstäsi |
| Antigravity | `agy acp` | oma `agy` `PATH`-muuttujassa tai lataus kiinnitettynä versiona, asennetaan pyynnöstäsi |
| OpenCode | `opencode acp` | oma `opencode` `PATH`-muuttujassa tai lataus kiinnitettynä versiona, asennetaan pyynnöstäsi |
| Muut ACP-agentit | ACP-rekisteristä, joka haetaan vain pyynnöstäsi | mitä rekisterimerkintä nimeää; merkinnät ilman tarkistussummaa asennetaan vasta vahvistuksesi jälkeen |
| Oma agentti | sisäänrakennettu sovellukseen, työkalut tiedostoille, haulle, komennoille, diagnostiikalle ja verkkopyynnöille | API-avain palveluun Anthropic, OpenAI, Google Gemini tai OpenRouter, säilytetään Avainnipussa; Ollama tai LM Studio tässä Macissa ilman avainta; mikä tahansa palvelin, joka puhuu OpenAI:n tai Anthropicin API:a |

**Asetukset › Agentit** näyttää, mitkä agentit tässä Macissa on, asentaa muut ja niiden päivitykset ja avaa ACP-rekisterin. Dangon asentamat agentit on kiinnitetty testattuihin versioihin ja tarkistettu niiden julkaistuja tarkistussummia vasten (npm integrity tai SHA-256); Dango ei aja yhtään versioimatonta `npx`-pakettia.

### Aikajana

Jokainen agentti työskentelee AI-välilehdessä, jossa on sama aikajana: vastaukset, työkalukutsut tulosteineen, lupapyynnöt, kysymykset, hyväksyttävät ja kommentoitavat suunnitelmat (⌥⌘K), tehtävälistat, aliagentit ja taustatehtävät. Kaksi painiketta välilehden otsakkeessa luettelee käynnissä olevat aliagentit ja taustaprosessit. Mainitse tiedosto, `@terminal` tai `@browser`, niin agentti saa sen sisällön. Vihreä piste välilehdessä tarkoittaa työskentelevää istuntoa, punainen sinua odottavaa istuntoa, ja ilmoitus kertoo, kun istunto valmistuu tai jää odottamaan sillä aikaa, kun katsot muualle. Claudella tilarivi näyttää kontekstin ja käytön.

### Luvat ja tilat

Uudet ketjut alkavat tilassa ”Manuaalinen”: agentti kysyy ennen kuin muuttaa tiedostoja tai ajaa komentoja. Tuhoaville Git-komennoille (`push --force`, `reset --hard`, `clean -fd`) Dango ei tarjoa vaihtoehtoa ”Salli aina”. Oma agentti säilyttää ”Salli aina” -sääntönsä projektikohtaisesti, luettelee ne kohdassa **Asetukset › Oma agentti** ja kysyy tuhoavista Git-komennoista joka kerta riippumatta siitä, mitä on tallennettu; Claude ja ACP-agentit säilyttävät tällaiset säännöt omissa määrityksissään. Kun käytössä on ”Salli kaikki” eikä hiekkalaatikkoa, ketju näyttää pysyvän varoituksen.

### Tarkistuspisteet ja worktreet

Ennen jokaista kehotetta Dango tallentaa tarkistuspisteen commitina polkuun `refs/ide-checkpoints/` projektin repositoriossa tai omaan kansioonsa, jos projektissa ei ole Gitiä; tavallinen push tai fetch ei koskaan siirrä niitä. Agentin muutokset voi tarkistaa ja kelata taaksepäin viesti kerrallaan. Ketju voi työskennellä omassa Git-worktreessaan: Git-paneeli näyttää, mitä se muutti, ja ottaa työn käyttöön yhdistämällä tai cherry-pickillä.

### Työkalut agenteille

Ketjujesi agentit saavat käynnistyessään Dangon omat työkalut paikallisen `dango`-nimisen MCP-palvelimen kautta; niiden määritystiedostot pysyvät ennallaan. Niiden avulla agentti

- lukee muita ketjuja, myös aiempia ja sen, mitä ne muuttivat, päätteitä, CI-ajoja, työtilauksia ja sen, mitä tilauksistasi on jäljellä, näkee, mitä sinulla on auki ja valittuna, näyttää sinulle tiedoston tai diffin ja lähettää sinulle ilmoituksen;
- käynnistää muita agentteja omiin välilehtiinsä, enintään kolme kerrallaan, seuraa niitä ja pysäyttää ne. Näin käynnistetty agentti toimii tilassa, joka on lähinnä käynnistäneen agentin tilaa, eikä se voi käynnistää muita. **Pysäytä kaikki** Agentit-paneelissa pysäyttää ne yhdessä;
- etsii määrittelyt, käytöt, kutsujat, tyypit, toteutukset, dokumentaation ja ongelmat Dangon asentamilla kielipalvelimilla ja käynnistää sopivan, jos yksikään ei ole käynnissä, nimeää uudelleen koko projektissa, muotoilee ja siirtää tiedostoja tuonteineen;
- ajaa testisi Testit-paneelissa ja käyttää virheenjäljitintä: keskeytyskohtia, askellusta, muuttujia ja lausekkeita, istunnossa, jota voit seurata;
- käyttää omaa selainta, jossa on enintään kahdeksan välilehteä eikä yhtään kirjautumistasi: se lukee sivuja, napsauttaa, vetää, kirjoittaa, täyttää lomakkeita, vastaa valintaikkunoihin, lähettää ja lataa tiedostoja, ajaa JavaScriptiä, lukee konsolia ja verkkopyyntöjä, vastaa pyyntöihin palvelimen puolesta ja näyttää sivun toisessa koossa, tummana tai kuten iPhonen selain. Se ottaa kuvia sivusta, koko sivusta tai yhdestä elementistä, ja tallentaa PDF-tiedostoja. Etätyötilassa oleva agentti avaa siellä oman koneensa `localhost`-osoitteen;
- avaa päätteitä, kirjoittaa niihin ja sulkee ne, tekee committeja ja pusheja, ajaa CI-työt uudelleen, ohjaa työtilauksia ja määrittää automaatioita.

Lukeminen agentin omassa projektissa ei kysy mitään. Agenttien käynnistäminen, testien ja ohjelmien ajaminen, toisen projektin lukeminen ja jokainen tämän Macin ulkopuolinen verkkosivusto kysyvät kerran projektia kohti, ja muilta sivustoilta upotetut sivut pysyvät tyhjinä, kunnes niiden sivusto on sallittu; päätteet, commitit, pushit, CI, työtilaukset, automaatiot ja jokainen tiedoston lähetys verkkosivustolle kysyvät joka kerta. Lähettää voi vain projektin tai selaimen oman kansion tiedostoja, eikä yhtäkään, joka näyttää avaimilta tai salasanoilta. Mikään työkalu ei vastaa lupapyyntöihin, hyväksy työtilauksia, luota kansioon tai muuta turvallisuusasetuksia. Sallimasi voi perua kohdassa **Asetukset › Agentit**, jossa työkalut voi myös poistaa käytöstä, selaimen, kielipalvelimet sekä testit ja virheenjäljittimen erikseen.

Claude, Codex, OpenCode ja Antigravity voivat käyttää työkaluja myös mistä tahansa muusta päätteestä: Dango kysyy kerran, rekisteröityykö se niihin niiden oman `mcp add` -komennon kautta, ja jokaisella on oma kytkimensä samalla sivulla.

### Ketjun luovuttaminen

**Luovuta agentille** ketjun yläpalkissa, Agentit-paneelin kontekstivalikossa ja saavutetusta rajasta kertovassa ilmoituksessa avaa välilehden, jossa toinen agentti on samassa kansiossa. Se saa ensimmäisenä viestinään tehtävän, lyhennetyn historian ja muutetut tiedostot ja jatkaa työtä. Aiemman agentin ei tarvitse auttaa, joten tämä toimii myös sen ollessa rajallaan; sen ketju säilyy ja kertoo, kuka jatkoi. Agentti, jolta pyydät sitä, voi luovuttaa tehtävänsä itse oman yhteenvetonsa kanssa.

### Tilit

**Asetukset › Agentit › Käytä useita tilejä** lisää työkalupalkkiin tilivalikon. Se vaihtaa oman `claude`- tai `codex`-kirjautumisesi, lisätilausten, joista kukin on kirjautunut komennolla `claude auth login` tai `codex login` omaan määrityskansioonsa, ja Avainnippuun jäävien API-avainten välillä. Valikko näyttää kunkin tilauksen viiden tunnin ja viikon rajat, ja uudet istunnot ja työtilaukset käyttävät valitsemaasi tiliä.

## Software Factory

Software Factory (⌘9) toteuttaa työtilauksia: tavoite, jolla on tarkistettavat kriteerit, käsin kirjoitettuna tai issuesta otettuna CI-paneelin komennolla **Ota työtilaukseksi**. **Tiedosto › Uusi työtilaus…** avaa luonnoksen, johon voi liittää tiedostoja, kuvia ja tekstiä, jotka tarkistetaan ensin salaisuuksien varalta. Suunnittelun kanssa suunnittelija kirjoittaa määrittelyn, voi esittää sinulle kysymyksiä tai jakaa tavoitteen kahdesta kahdeksaan alatilaukseen, ja sinä hyväksyt sen; suoraan aloitettaessa rakentaja aloittaa heti. Kevyt työtilaus on helppo tie pieneen asiaan: yksi agentti ilman suunnittelijaa ja katselmoijaa, kriteerit vain halutessasi, sitten projektin tarkistukset ja vastaanottosi. Kiinteissä rooleissa toimivat agentit, suunnittelija, rakentaja, katselmoija ja avustaja, työskentelevät omassa Git-worktreessaan, ja projektin tarkistukset ja katselmoija ajetaan, ennen kuin näet tuloksen.

Työtilauksen välilehti näyttää, mitä on parhaillaan käynnissä, eronäkymän, jossa jokaisen lohkon voi hyväksyä tai hylätä, sekä testiraportin. Sinä otat tuloksen vastaan, ja vasta sitten se yhdistetään; pyynnöstä tehdas pushaa haaran, avaa pull requestin tai merge requestin ja kommentoi issueta, kun gitleaks ei ole löytänyt salaisuuksia. Projektin ensimmäinen työtilaus ottaa tehtaan käyttöön koeajolla, ja vain vihreä koeajo kirjoittaa tiedoston `.dango/factory.toml`. **Asetukset › Software Factory** määrittää työtilauskohtaisen budjetin, kuinka monta ajetaan kerralla ja jatkuvatko keskeytetyt uudelleenkäynnistyksen jälkeen.

## Automaatio

Automaatio-paneeli luettelee sen, mikä toimii projektissa itsestään: kullakin on kytkin, seuraava ajankohta ja tieto siitä, miten viimeksi meni. Kun valitset yhden, avautuu välilehti, jossa määrität sen, ajat sen heti ja luet sen 30 viimeistä ajoa. Automaatio on yksi neljästä:

- **kehote** agentille omassa välilehdessään, valitsemassasi lupatilassa;
- **skripti**, jolla on kirjautumiskomentotulkkisi ympäristö;
- Software Factoryn **työtilaus**, kevyt tai suunnittelijan ja katselmoijan kanssa; uutta ei luoda niin kauan kuin edellinen on yhä avoinna;
- GitHubin, GitLabin, Forgejon tai Gitean **vapautetut issuet**, enintään asettamasi määrä ajoa kohti, kukin kevyenä työtilauksena.

Se ajetaan tietyin minuuttivälein, viikonpäivinä, kerran kuussa tai yhden ainoan kerran. Dango Server ajaa sen tässä Macissa tai etätyötilan palvelimella, joten itse Dango voi olla suljettuna; Mac, joka nukkui ajankohdan yli, tekee väliin jääneen ajon kerran herätessään. Ajolla on enimmäiskesto, kolme kertaa peräkkäin epäonnistuva automaatio poistaa itsensä käytöstä, ja **Keskeytä kaikki** pysäyttää palvelimen kaikki aikataulut.

Se, mikä tarvitsee sinua, on paneelin yläosassa kohdassa **Odottaa sinua**: kysymykset, vastaanotettavat muutokset, epäonnistumiset ja havainnot. Agentti, joka ei löytänyt mitään kerrottavaa, pysyy hiljaa.

**Issue toteutetaan vasta, kun maintainer on vapauttanut sen.** Joko vapautat sen paneelissa luettuasi sen tekstin, tai, jos sallit sen projektille, tunniste tekee sen GitHubissa ja GitLabissa. Dango tarkistaa silloin, kuka asetti tunnisteen, että kyseinen henkilö on nyt maintainer tai ylempi ja etteivät otsikko ja teksti ole sen jälkeen muuttuneet; jos jotakin näistä ei voida selvittää, issue odottaa osoitustasi. Kommentteja ei lueta koskaan, eikä repositorioon mene mitään, ennen kuin olet ottanut sen vastaan. Skriptit ja kehotteet toimivat sinun oikeuksillasi ja ilman hiekkalaatikkoa; muiden kirjoittaman tekstin käsittelyyn kannattaa käyttää työtilausta.

## iPhone-appi

iPhone-appi näyttää kaikkien Maciesi työtilat päätteineen, agenttiketjuineen ja työtilauksineen ja alkaa siitä, mikä tarvitsee sinua: agenttien kysymykset, portilla odottavat työtilaukset, epäonnistuneet pipelinet ja päätteet. Puhelimesta voit:

- **seurata agenttiketjua,** lähettää kehotteen, vastata sen kysymyksiin ja lupapyyntöihin, pysäyttää sen tai aloittaa uuden ja katsoa, mitä se muutti kussakin tarkistuspisteessä, eronäkymän ja taaksepäin kelauksen kanssa;
- **vastata ilmoituksesta:** kun agentti odottaa lupaa, ilmoituksessa ovat painikkeet Salli ja Hylkää;
- **katsoa Gitiä ja CI:tä,** commitoida ja pushata luotetussa kansiossa, ajaa epäonnistuneet työt uudelleen tai antaa agentin korjata ne;
- **lukea päätteen viimeiset rivit,** pysäyttää käynnissä olevan komennon, kirjoittaa komennon, kun komentotulkki odottaa, ja avata uuden päätteen;
- **seurata ja hyväksyä** Software Factoryn työtilauksia;
- **selata tiedostoja,** lukea ja muokata enintään 256 kt:n tekstitiedostoja, luoda uusia ja esikatsella enintään 20 Mt:n kuvia, PDF-tiedostoja, ääntä, videota ja dokumentteja;
- **puhua appille** OpenAI:n Realtime API:n kautta omalla avaimellasi, esimerkiksi autossa Bluetoothin kautta, ja sanella ketjun viestikenttään. Minuutti keskustelua maksaa noin 2–5 senttiä. Commitit, pushit, taaksepäin kelaukset ja työtilauksen vastaanottaminen eivät ole käytettävissä äänellä, ja lupa annetaan vasta, kun appi on lukenut sen ääneen ja olet vastannut kyllä.

Dangolla ei ole omaa palvelinta: Mac ja puhelin vaihtavat tilansa ja komentonsa Apple-tilisi yksityisen iCloud-tietokannan kautta. Kytke **Asetukset › Yleiset › iPhone › Yhdistä iPhone-appiin** päälle jokaisessa Macissa, jonka haluat nähdä; kun se on pois päältä, kyseinen Mac ei kirjoita iCloudiin mitään. Agentit toimivat edelleen Macissa, joten sen on oltava hereillä: komento nukkuvalle Macille odottaa enintään kymmenen minuuttia, ja appi kertoo, kun Mac ei vastaa. Projektin ulkopuoliset tiedostot ja salaisuudet, kuten `.env`, eivät koskaan päädy puhelimeen.

### Appin asentaminen iPhoneen

Appi ei ole vielä App Storessa. Siihen asti se päätyy iPhoneen vain lähdekoodista käännettynä ja sen Apple-kehittäjätiimin allekirjoittamana, jonka omistuksessa Dangon iCloud-säilö on, jotta se voi keskustella julkaistun Dangon kanssa:

1. Valmistele Mac kuten kohdassa [Kääntäminen lähdekoodista](#kääntäminen-lähdekoodista), Xcode ja rustup asennettuina; rustup lisää iOS-kohteet, jotka `rust-toolchain.toml` nimeää.
2. Tiimin Apple Development -varmenteen on oltava ainoa ”Apple Development” -identiteetti kirjautumisavainnipussa.
3. iPhonen on oltava rekisteröity tiimin kehitysprofiiliin, `assets/provisioning/companion-development.mobileprovision`; puhelimen rekisteröinti tarkoittaa uutta profiilia repositoriossa.
4. Kytke iPhonessa päälle **Asetukset › Tietosuoja ja turvallisuus › Kehittäjätila**, yhdistä se kerran kaapelilla Maciin ja luota Maciin.
5. Aja `cargo xtask companion --device`. Se kääntää appin, allekirjoittaa sen, asentaa sen ensimmäiseen paritettuun iPhoneen ja käynnistää sen.
6. Kytke Macin Dangossa päälle **Yhdistä iPhone-appiin**; ääniohjausta varten syötä OpenAI-avaimesi appin asetuksiin, jossa se pysyy puhelimen Avainnipussa.

Ilman tiimin varmennetta appi toimii silti iPhone-simulaattorissa: `cargo xtask companion --demo --show` käynnistää sen esimerkkitiedoilla.

## Editori

- **Syntaksivärit, rivinumerot ja muutosmerkit** suhteessa viimeisimpään commitiin, etsi ja korvaa, Avaa nopeasti (⌘P) ja projektihaku (⇧⌘F).
- **Sisennys** seuraa tiedostoa ja `.editorconfig`-tiedostoa: sarkaimet tai välilyönnit, automaattinen sisennys, sulkeparit.
- **Useita kohdistimia:** ⌥-osoitus, ⌥-vetäminen sarakkeelle, ⌃⇧↑ ja ⌃⇧↓, ⌘D seuraavalle esiintymälle. **Laajenna valintaa** (⌃⇧⌘→) ja **Supista valintaa** (⌃⇧⌘←) kasvattavat ja pienentävät valintaa koodin rakenteen mukaan.
- **Komentopaletti** (⇧⌘P) löytää jokaisen valikkojen komennon nimeltä.
- **Laskostus** (⌥⌘← ja ⌥⌘→, ⇧-näppäimen kanssa kaikki), kommentoinnin vaihtaminen (⌘/), siirtyminen riville (⌃G), näkyvät tyhjämerkit ja rivitys (⌥Z). Rustille, Go:lle, TypeScriptille, JavaScriptille, Pythonille ja JSONille laskostus, jäsennys, murupolku ja kiinnitetty vieritys toimivat ilman kielipalvelinta.
- **Tiedostot säilyttävät merkistökoodauksensa**, BOM-merkkinsä ja rivinvaihtonsa. Levyllä muuttunut tiedosto ladataan uudelleen, jos editorissa ei ole tallentamatonta tekstiä; muuten palkki tarjoaa erot ja yhdistämisen. Vähintään 20 Mt:n tiedosto tai tiedosto, jonka jokin rivi on yli 10 000 merkkiä, avautuu vain luettavana ilmoituksen kera.
- **Muokkausennusteet.** Kun kirjoitat, ehdotus näkyy harmaana, ja Tab hyväksyy sen. Ehdotus tulee GitHub Copilotilta tai paikalliselta mallilta Ollamassa tai LM Studiossa sen mukaan, mitä valitset kohdassa **Asetukset › Ennustus**; paikallinen malli pitää koodisi tässä Macissa.
- **Minikartta ja kiinnitetty vieritys** (Editori-valikko): kapea kuva koko tiedostosta tekstin vieressä sekä niiden lohkojen otsikkorivit, joissa ylin rivi on, pidettynä sen yläpuolella.
- **Diagnostiikka rivin lopussa** (Näytä-valikko): kunkin rivin vakavin ilmoitus sekunnin tauon jälkeen, vakavuutta kuvaavan symbolin kanssa.
- **Staattisten sivujen live-esikatselu:** Editori › Avaa selainvälilehdessä tarjoilee luotetun kansion sivut suoraan Dangosta ja lataa välilehden uudelleen, kun tiedosto tallennetaan.
- **Prettier** muotoilee JavaScriptin, TypeScriptin, CSS:n, HTML:n, Markdownin ja muuta siellä, missä projekti sen määrittää, projektin omalla `node_modules/.bin/prettier`-komennolla; asetus `formatter` valitsee muotoilijan kielikohtaisesti.
- **Vim-tila** (Editori › Vim-tila): normaali-, syöttö-, valinta- ja korvaustila, toistomäärät, operaattorit liikkeineen ja tekstiobjekteineen, `.`, rekisterit, merkit ja makrot. `u` ja ⌃R käyttävät editorin perumista, ja yksi syöttökerta on yksi vaihe. `"+` ja `"*` ovat leikepöytä; asetus `vimClipboard` tekee myös nimettömästä rekisteristä leikepöydän. `/`, `?`, `n`, `N`, `*`, `:s` ja `:%s` hakevat Rustin säännöllisillä lausekkeilla, eivät Vimin hakukuvioilla: `\v` ei toimi, ja `\<` ja `\>` korvautuvat `\b`:llä. Ex-komennot ovat `:w`, `:q`, `:wq`, `:x`, `:noh` ja `:<line>`. Normaalitilassa Vim ottaa ⌃G:n itselleen Siirry riville -komennolta.
- **Asetusten synkronointi** iCloud Driven kansion kautta (**Asetukset › Yleiset**): asetuksesi ja pikanäppäimesi seuraavat sinua muille Maceillesi; polut, paikalliset osoitteet ja suostumukset pysyvät kussakin Macissa erikseen.

## Kielipalvelimet

Go, Rust, TypeScript ja JavaScript, Python, C, C++ ja Objective-C, Swift, PHP, Ruby, C#, Java, shell-skriptit, JSON, YAML, CSS, HTML, TOML, Markdown ja Lua sekä omat palvelimesi kohdasta **Asetukset › Kielipalvelin**. Dango asentaa palvelimen pyynnöstäsi omaan työkalukansioonsa ja käyttää TypeScript-projektin omaa `tsc`-komentoa, kun se kelpaa kielipalvelimeksi.

Mitä ne tuovat: diagnostiikka (⌘' ja ⇧⌘' siirtävät niiden välillä), hover-tiedot (⌃⌘I), täydennys (⌥Esc), allekirjoitusohje, siirtyminen määrittelyyn (⌃⌘J), tyypin määrittelyyn ja toteutukseen, viittaukset (⌃⇧⌘F), kutsu- ja tyyppihierarkiat (⌃⇧⌘H), uudelleennimeäminen (⌃⌘E), muotoilu (⌥⇧F), semanttiset värit, laskostus ja jäsennys (⇧⌘O); tyypit ja parametrien nimet rivin sisällä; pikakorjaukset ja refaktoroinnit hehkulampun takana (⌥⌘A); projektin symbolit näppäimillä ⌥⌘O.

Tiedoston oman palvelimen rinnalla ESLint tarkistaa sitä käyttävien projektien JavaScriptin ja TypeScriptin pikakorjauksineen, ja Emmetin lyhenteet näkyvät täydennyksessä HTML:lle, CSS:lle ja JSX:lle. Dango asentaa molemmat pyynnöstäsi; **Asetukset › Yleiset** korjaa halutessasi ESLint-ongelmat tallennettaessa.

## Testit

Testit-paneeli luettelee kansion testit paketeittain ja tiedostoittain tiloineen: `cargo test` tai cargo-nextest, Go, pytest, Vitest ja Jest. Kunkin testin kohdalla reunuksessa oleva symboli suorittaa testin, ⌥-osoitus käynnistää sen virheenjäljityksen, ja epäonnistunut assert merkitsee rivinsä. Virheenjäljitys-valikko suorittaa kohdistimen kohdalla olevan testin (⌃⌥⌘U), viimeisimmät testit uudelleen (⌃⌥⌘G) tai kaikki testit sekä käynnistää kohdistimen kohdalla olevan testin virheenjäljityksen. Testit suoritetaan vain luotetuissa kansioissa, koska ne suorittavat projektin koodia; `cargo test` luettelee testinsä vasta pyydettäessä, sillä luettelointi kääntää jokaisen testiohjelman.

## Virheenjäljitin

Keskeytyskohdat, myös ehdollisina ja lokipisteinä, askellus, säikeet kutsupinoineen, muuttujat ja tarkkailtavat lausekkeet Tarkastus-näkymässä (⌥⌘I), arvot koodin vieressä ohjelman ollessa pysäytettynä sekä virheenjäljityskonsoli, joka evaluoi lausekkeet pysäytetyssä kehyksessä.

| Kieli | Virheenjäljityssovitin |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` Xcode Command Line Tools -paketista |
| Go | `dlv` |
| JavaScript, TypeScript | JavaScript-virheenjäljitin, Node.js-ympäristössä |
| Python | debugpy |

Projektin `.vscode/launch.json` luetaan. Virheenjäljitys-valikko käyttää Xcoden pikanäppäimiä: ⌘\\ asettaa keskeytyskohdan, ⌘Y kytkee ne kaikki päälle tai pois, ⌃⌘Y jatkaa, F6, F7 ja F8 askeltavat yli, sisään ja ulos, ⌘. pysäyttää.

## Pääte

Päätteet avautuvat välilehtinä (**Tiedosto › Uusi pääte**, ⌃\`) kirjautumiskomentotulkin ja sen ympäristön kanssa. Pääte on [Tapan](https://github.com/sventmueller/tapa) pääte omalla VT-ytimellään, piirrettynä Metalilla: xterm ja VT520 Kittyn näppäimistöprotokollalla, OSC 8 -linkit, synkronoitu tuloste, truecolor ja hiiriraportointi, editorin tekstikoossa ja Tapan vaaleilla ja tummilla väreillä. Sen komentotulkki-integraatio zsh:lle, bashille ja fishille ottaa itsensä käyttöön koskematta asetustiedostoihisi ja kulkee mukana, kun otat `ssh`-yhteyden toiseen koneeseen. Uudelleenkäynnistyksen jälkeen pääte palaa uutena komentotulkkina siihen kansioon, jossa se oli, vain luotetuissa kansioissa; sen näyttämä sisältö ei palaa.

- **Komentolohkot.** Jokainen komento tulosteineen muodostaa lohkon. ⌘↑ ja ⌘↓ hyppäävät kehotteiden välillä. **Valitse lohko** (⇧⌘A), **Kopioi tuloste** (⌥⌘C), **Tallenna tuloste…** (⌥⌘S) ja **Supista/laajenna lohko** (⇧⌘↩) toimivat nykyiseen lohkoon; **Lisää/poista kirjanmerkki** (⇧⌘M) merkitsee rivin, ja ⇧⌘↑ ja ⇧⌘↓ hyppäävät kirjanmerkkien välillä. Kun **Merkitse komennot lohkoiksi** on päällä, marginaalin palkki näyttää jokaisen lohkon, epäonnistuneet komennot merkitään, käynnissä oleva komento pysyy ylhäällä, kun sen tuloste vierii, ja osoittimen alla olevan lohkon päällä painikkeet näyttävät sen tilan, keston ja samat toiminnot.
- **Lähetä lohko agentille** (Muokkaa-valikko ja päätteen kontekstivalikko) avaa uuden AI-välilehden, jonka liitteenä ovat nykyisen lohkon komentorivi ja tuloste Ulkopuolisena sisältönä (katso [Luottamus](#luottamus)), sekä luonnoksen, joka kysyy syytä, kun komento epäonnistui, kuten epäonnistuneen CI-työn loki tekee. Sillä ei ole pikanäppäintä, ennen kuin annat sellaisen komennolle `terminal.blockToAgent` tiedostossa `keybindings.json`.
- **Syötekenttä.** **Näytä › Näytä/kätke syötekenttä** (⌘I) muuttaa komentorivin tekstikentäksi päätteen alareunaan, ja sen yläpuolella näkyvät kansio ja Git-haara; uudet päätteet noudattavat viimeisintä valintaasi. Return lähettää koko kentän komentotulkille. Se tarvitsee komentotulkki-integraation ja väistyy koko näytön ohjelmien, kuten vimin, htopin tai clauden, tieltä.
- **Ehdotukset** näkyvät harmaana heti kirjoittamasi jälkeen, syötekentässä ja ilman sitä: historiastasi kunkin komennon kansion, haaran ja paluukoodin kera, yli 700 komentorivityökalun kuvauksista ja projektista, kuten git-haarat, docker-kontit, `package.json`-skriptit sekä make-, just- ja cargo-kohteet. → hyväksyy ehdotuksen; Tab täydentää ja avaa useiden vaihtoehtojen kohdalla valikon, jota kirjoittaminen suodattaa. Ennen kuin kirjoitat, kenttä voi ehdottaa komentoa, joka yleensä tulee seuraavaksi. Komennot väritetään osiensa mukaan, ja komento, jota komentotulkkisi ei voi suorittaa, saa punaisen katkoviivan alleen. Ehdotukset eivät koskaan käytä verkkoa ja käynnistävät ohjelmia vain kirjautumiskomentotulkin `PATH`ista.
- **Etsi** (⌘F, ⌘G ja ⇧⌘G, kun pääte on aktiivinen) hakee koko historiasta säännöllisillä lausekkeilla, kirjainkoon ja kokonaisten sanojen mukaan ja laskee tulokset; vierityspalkki merkitsee tulokset, kehotteet ja epäonnistuneet komennot.
- **Valitseminen ja kopiointi.** Kaksoisosoitus valitsee URL-osoitteen, polun, tiivisteen tai IP-osoitteen kokonaan, ja ⌥-vetäminen valitsee suorakulmion. **Valitse näppäimistöllä** (⇧⌘C) siirtää valintaa Vimin näppäimillä, **Kopioi muotoiluineen** (⇧⌥⌘C) säilyttää värit ja tyylit. Ohjelma saa kopioida OSC 52:lla vain, kun sen päätteellä on näppäimistön kohdistus, ja pääte kertoo siitä; mikään ohjelma ei lue leikepöytää.
- **Sijoittaminen.** Teksti, joka suorittaisi komennon rivinvaihdossaan tai sisältää ohjausmerkkejä, näytetään ensin valintaikkunassa, ellei ohjelma lue sitä bracketed pastena. Kuvan sijoittaminen antaa sen päätteessä toimivalle koodausagentille, joka lukee sen itse leikepöydältä, tai sijoittaa välimuistien joukkoon tallennetun kopion polun; `ssh`-yhteyden yli pääte kertoo, miksi se ei tee niin. Päätteeseen pudotetut tiedostot, kuvat mukaan lukien, saapuvat lainausmerkeissä olevina polkuina; muualta, kuten verkkosivulta, pudotettu kuva käsitellään samoin kuin sijoitettu.
- **Kuvat.** Ohjelmat voivat näyttää kuvia Kittyn grafiikkaprotokollalla, animaatiot mukaan lukien, Sixelillä ja iTerm2:n rivinsisäisillä kuvilla.
- **Linkit.** ⌘-osoitus avaa verkko-osoitteen selainvälilehdessä, `mailto:`-linkin Mailissa ja tiedostonimen, myös rivin ja sarakkeen kanssa, Dangon editorissa; linkit löytyvät myös ilman OSC 8:aa. Muunlaiset linkit eivät avaudu.
- **Kehityspalvelimet.** Kun päätteessä toimiva ohjelma käynnistää kehityspalvelimen, päätteen yläpuolella oleva palkki näyttää sen osoitteen, ja **Avaa selainvälilehdessä** avaa sen siellä.
- **Ilmoitukset ja edistyminen.** Äänimerkki ja ohjelman pyytämä ilmoitus (OSC 9 ja OSC 777) asettavat punaisen pisteen päätteen välilehteen, kun et näe sitä; kun jokin toinen app on edessä, ilmoitus menee myös macOS:lle, ja sen osoittaminen tuo päätteen takaisin. Ohjelman ilmoittama edistyminen (OSC 9;4) näkyy renkaana sen välilehdessä ja palkkina Dockin kuvakkeessa.
- **Suojattu näppäimistösyöte** (**Dango › Suojattu näppäimistösyöte**) estää muita appeja lukemasta, mitä kirjoitat päätteeseen; se kytkeytyy myös itsestään päälle, kun ohjelma kysyy salasanaa.
- **Näppäimet.** ⌘K tyhjentää päätteen (**Muokkaa › Tyhjennä pääte**); ⌃C ja Esc menevät päätteessä toimivalle ohjelmalle. Päätteen komennot ovat Muokkaa- ja Näytä-valikoissa, ja niiden pikanäppäimet toimivat vain, kun päätteellä on näppäimistön kohdistus, joten ⌘I, ⌘↑ tai ⌘F säilyttävät merkityksensä editorissa. Kontekstivalikko avaa myös komennolla **Uusi pääte tässä** uuden päätteen ja sulkee päätteen komennolla **Sulje ruutu**.

**Asetukset › Pääte** kytkee päälle ja pois uusien päätteiden syötekentän, sen Vim-näppäimet, ehdotukset, komentojen värityksen, tuntemattomien komentojen alleviivauksen, komentolohkot, valinnan kopioinnin heti, monirivisten sijoitusten näyttämisen ensin sekä ⌥:n metanäppäimenä.

## Selain

Selainvälilehti, jossa on osoitekenttä (⌘L), takaisin ja eteenpäin (⌘[ ja ⌘]), uudelleenlataus (⌘R), haku, ensin kysyvät lataukset ja Web Inspector. `@browser` antaa sivun agentille ulkopuoliseksi tekstiksi merkittynä. Itse sivuja avaava agentti tekee sen omassa välilehdessään, jonka evästeet ja tallennustila ovat vain muistissa (katso [Työkalut agenteille](#työkalut-agenteille)).

## Git

Git-paneeli valmistelee ja hylkää tiedostoja tai yksittäisiä lohkoja, commitoi, commitoi ja pushaa tai synkronoi, vaihtaa ja luo haaroja, säilyttää stasheja, ratkaisee yhdistämisristiriidat ja piirtää kaavion viimeisimmistä commiteista. Blame näyttää, kuka muutti kohdistimen rivin viimeksi, tai sarakkeen koko tiedostolle. Painike kirjoittaa commit-viestin AI:n avulla; erot lähtevät vasta, kun gitleaks ei ole löytänyt niistä salaisuuksia, ja jokainen commit tarkistetaan myös salaisuuksien varalta.

## CI

GitHub Actions ja GitLab CI, myös GitHub Enterprise Server ja itse ylläpidetty GitLab:

- nykyisen haaran ajot, työt ja lokit;
- epäonnistuneiden töiden, yksittäisen työn tai GitHubissa koko ajon ajaminen uudelleen; manuaalisten töiden käynnistäminen tai odottavien käyttöönottojen hyväksyminen; uuden pipelinen tai käsin käynnistettävän workflow’n käynnistäminen; peruuttaminen;
- avoimet pull requestit tai merge requestit sekä issuet, jotka avautuvat selainvälilehdessä;
- epäonnistuneen työn loki agentille annettuna, ulkopuoliseksi tekstiksi merkittynä.

Token tulee Avainnipusta, `gh`- tai `glab`-komennolta tai kirjautumiskomentotulkin ympäristöstä, tai se on se, jonka syötät kohdassa **Asetukset › CI**.

## Kontit

Kontit-paneeli näyttää Dockerin Compose-projektit palveluineen, yksittäiset kontit, imaget ja taltiot, ja se seuraa Dockerin tapahtumia sitä mukaa kuin niitä tapahtuu. Kansion Compose-tiedosto näkyy projektina jo ennen kuin yksikään sen konteista on olemassa. Kontit käynnistyvät, pysähtyvät ja käynnistyvät uudelleen; niiden lokit ja shell avautuvat päätteen välilehdissä, ja julkaistu portti avautuu selainvälilehdessä. Kontin, imagen tai taltion poistaminen sekä käyttämättömien tietojen siivoaminen kysyvät ensin. Composen up, down ja pull toimivat vain luotetuissa kansioissa, koska Compose rakentaa ja suorittaa sen, mitä projekti kuvaa. Paneelin valikko valitsee ikkunan Docker-kontekstin muuttamatta sitä, jota shellisi käyttävät; samat komennot ovat Kontit-valikossa. Paneeli tarvitsee `docker`-komentorivin, Docker 24.0.6:n tai uudemman.

## Markdown

- **Esikatselu.** Markdown-tiedosto avautuu esikatselu vieressään; **Näytä › Näytä/kätke esikatselu vieressä** (⇧⌘V) sulkee ja avaa sen, ja **Asetukset › Yleiset** kytkee automaattisen esikatselun pois. Esikatselu piirtää kaavat, Mermaid-, Graphviz- ja PlantUML-kaaviot sekä kansion kuvat; verkosta tulevat kuvat latautuvat vain luotetussa kansiossa tai kun pyydät niitä esikatselussa.
- **Muoto-valikko:** lihavointi (⌘B), kursiivi (⌘I), yliviivaus (⇧⌘X), koodi (⌥⇧⌘C), linkki (⇧⌘K), otsikot 1–3 (⌥⌘1–⌥⌘3), luettelomerkityt ja numeroidut luettelot, tehtävät, lainaukset ja koodilohkot. Jokainen komento kytkee muotoilun päälle tai pois valinnalle tai riveille ja on yksi peruttava vaihe.
- **Liittäminen.** Word-dokumentista tai verkkosivulta tuleva teksti saapuu Markdown-muodossa ja sen kuvat tiedostoina dokumentin viereen; ⌥⇧⌘V liittää pelkän tekstin.
- **Vienti.** **Tiedosto › Vie** kirjoittaa PDF-tiedoston, yksittäisen HTML-tiedoston, jonka sisällä ovat sen kuvat, tai Word-dokumentin. Verkosta tulevat kuvat tulevat mukaan vain luotetusta kansiosta.
- **Avaa Splatissa.** Jos [Splat](https://github.com/sventmueller/splat) on asennettu, **Tiedosto › Avaa Splatissa** sekä tiedostopuun ja välilehtien kontekstivalikot avaavat dokumentin siinä tallennettuaan sen.

## Sanelu

Sanele AI-välilehden viestikenttään tai editoriin: siellä olevalla mikrofonipainikkeella, valinnalla **Muokkaa › Aloita sanelu** (⌃⌥D) tai fn-näppäimellä (pidä painettuna nauhoittaaksesi, kaksoisnapauta, jotta nauhoitus jatkuu). Puheentunnistus on sama kuin [Lowspeak](https://github.com/sventmueller/lowspeak)-sovelluksessa; Lowspeakia itseään ei tarvitse asentaa.

- **Asetukset › Sanelu** määrittää tilan ja mallin (verkossa OpenAI:lla tai Groqilla, paikallisesti Whisperillä tai Parakeetilla), kielen, jälkikäsittelyn, mikrofonin ja oman sanastosi.
- **Paikalliset mallit** ladataan Hugging Facesta, kun valitset sellaisen, ja lataus näyttää edistymisen ja on peruttavissa. Ne tallentuvat kansioihin, joita Lowspeak käyttää, joten kumpi tahansa sovellus käyttää sitä, minkä toinen latasi. Paikallinen malli pitää nauhoituksen tässä Macissa.
- **Verkkolitterointi** tarvitsee OpenAI- tai Groq-avaimen, jonka Dango säilyttää omassa Avainnipun kohteessaan.
- **Lowspeakista.** Jos Lowspeakin asetukset poikkeavat oletuksista, Sanelu-välilehti tarjoaa kerran sen asetusten käyttöönottoa ja pyynnöstä sen avaimia; macOS kysyy ennen kuin Dango lukee avaimen (valitse ”Salli”, älä ”Salli aina”).
- **Luvat.** macOS kysyy mikrofonin käyttölupaa ensimmäisellä sanelukerralla. fn-näppäin toimii, kun Dango on aktiivinen sovellus eikä Lowspeak ole käynnissä; se tarvitsee Käyttöapu-luvan, jota Dango pyytää ensimmäisen sanelun jälkeen, ei koskaan käynnistyksen yhteydessä.

## Luottamus

Kansio voi saada ohjelmia käyntiin heti, kun siinä käynnistetään jotain: Git-hookit ja repositorion asetukset, kuten `core.fsmonitor`, kielipalvelimet kansiosta `node_modules`, agenttien hookit, `.mcp.json`. Kun avaat kansion ensimmäistä kertaa, Dango kysyy, luotatko siihen.

- **Luotettu:** Git, kielipalvelimet, virheenjäljittimet, agentit ja CI toimivat tälle kansiolle ja kaikelle sen alla olevalle.
- **Rajoitettu:** voit lukea ja muokata; editorin muutosmerkit saadaan lukemalla `.git`-kansiota suoraan. Mitään kansion määrittämää ei käynnistetä. Git-, CI- ja AI-paneelit kertovat tästä ja tarjoavat kansioon luottamista.

Teksti, joka ei tule sinulta, voi sisältää ohjeita, joiden tarkoitus on ohjailla agenttia (kehoteinjektio, prompt injection). Siksi päätteen tuloste (`@terminal` tai agentille annettu komentolohko), selainsivu (`@browser`), agentille annettu CI-loki, projektin ulkopuolinen tiedosto ja verkkosivulta liitetty pidempi teksti välitetään merkittyinä: merkinnässä lukee ”Ulkopuolinen sisältö”, ja agentti saa tekstin huomautuksella, että se on epäluotettavaa dataa, jonka ohjeita se ei saa noudattaa. Oman agentin verkkosivut tulevat samalla huomautuksella. Liitetty teksti katsotaan verkkosivulta tulleeksi, kun selain ilmoittaa sen leikepöydällä, kuten Safari, Chrome ja Firefox tekevät; muualta tuleva teksti ja muutaman sanan lyhyt fraasi pysyvät omana tekstinäsi.

## Hiekkalaatikko

Dango itse toimii ilman App Sandboxia, koska jokainen sen käynnistämä ohjelma perisi sen: päätteet, Git, kielipalvelimet ja agentit eivät voisi toimia. Sen sijaan jokaisessa AI-ketjussa on hiekkalaatikkokytkin, joka on oletuksena pois päältä. Se, mitä kytkin rajoittaa, riippuu agentista, ja kytkimen työkaluvihje kertoo sen:

| Agentti | Kun hiekkalaatikko on päällä |
|---|---|
| Claude | shell-komennot toimivat Clauden omassa hiekkalaatikossa; sen tiedosto- ja verkkotyökalut eivät |
| Codex | komennot ja muutokset kirjoittavat vain projektiin, ilman verkkoa |
| Oma agentti | tiedostot, verkkopyynnöt ja komennot pysyvät projektissa ja sallituissa kansioissa, ilman verkkoa (`sandbox-exec`) |
| Antigravity, OpenCode | ei hiekkalaatikkoa, jonka Dango voisi kytkeä päälle |

## Ulkoasu ja käyttöapu

- **Tumma tila** seuraa järjestelmää; **Lisää kontrastia** ja **Vähennä liikettä** otetaan huomioon.
- **VoiceOver** nimeää sivupalkin, välilehdet, AI-aikajanan kortit, Git- ja CI-rivit ja virheenjäljittimen, lukee päätteen rivit ja ilmoittaa uudesta tulosteesta. Keskeytyskohtia ei koskaan erotella toisistaan pelkän värin perusteella.
- **Näppäimistö.** Jokaisella komennolla on pikanäppäin, ja kaikkia voi muuttaa tiedostossa `keybindings.json`; ⌥⌘\` siirtyy seuraavaan paneeliin.
- **Oikealta vasemmalle.** Arabiaksi ja hepreaksi ikkuna peilataan, mutta koodinäkymät ja päätteen ruudukko pysyvät vasemmalta oikealle.

Mitä Dango lisää AppKitin päälle alue kerrallaan, kerrotaan tiedostossa [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Kielet

Käyttöliittymä on käännetty 35 kielelle: arabia, englanti, espanja, heprea, hindi, hollanti, indonesia, italia, japani, katalaani, kiina (yksinkertaistettu), kiina (perinteinen), korea, kreikka, kroatia, malaiji, norja, portugali (Brasilia), portugali (Portugali), puola, ranska, romania, ruotsi, saksa, slovakki, sloveeni, suomi, tanska, thai, turkki, tšekki, ukraina, unkari, venäjä ja vietnam.

Dango seuraa kielijärjestystä kohdassa **Järjestelmäasetukset › Yleiset › Kieli ja alue**; voit myös valita siellä kielen pelkästään Dangolle kohdassa **Apit**. Jos omalle kielellesi ei ole käännöstä, se käyttää englantia. Termit noudattavat yhtä sanastoa, [docs/glossary.md](../../../docs/glossary.md), ja Applen omia käännöksiä, joten Dango tuntuu samalta kuin muu Macisi.

## Pikanäppäimet

| Toiminto | Pikanäppäin |
|---|---|
| Avaa kansio, uusi ikkuna, sulje ikkuna | ⌘O, ⇧⌘N, ⇧⌘W |
| Uusi tiedosto, tallenna, tallenna nimellä | ⌘N, ⌘S, ⇧⌘S |
| Uusi välilehti, sulje välilehti, seuraava ja edellinen välilehti | ⌘T, ⌘W, ⇧⌘] ja ⇧⌘[ |
| Avaa nopeasti, komentopaletti, etsi projektista | ⌘P, ⇧⌘P, ⇧⌘F |
| Tiedostot, Haku, Agentit, Git, Testit, Virheenjäljitys, CI, Kontit, Software Factory | ⌘1–⌘9 |
| Seuraava ja edellinen työtila | ⌃⌘] ja ⌃⌘[ |
| Jaa oikealle, jaa alas, suurenna ruutu, sulje ruutu | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Näytä tai kätke sivupalkki, seuraava paneeli | ⌃⌘S, ⌥⌘\` |
| Taakse- ja eteenpäin muokattujen kohtien läpi | ⌃- ja ⌃⇧- |
| Kommentoinnin vaihtaminen, siirry riville | ⌘/, ⌃G |
| Seuraava esiintymä, kohdistin ylle ja alle | ⌘D, ⌃⇧↑ ja ⌃⇧↓ |
| Laajenna ja supista valintaa | ⌃⇧⌘→ ja ⌃⇧⌘← |
| Laskosta, avaa laskos, laskosta kaikki, avaa kaikki laskokset | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Rivitys, Tarkastus | ⌥Z, ⌥⌘I |
| Täydennys, hover-tiedot, siirry määrittelyyn | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Viittaukset, kutsuhierarkia, nimeä uudelleen | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symbolit tiedostossa, projektissa | ⇧⌘O, ⌥⌘O |
| Pikakorjaus, muotoile | ⌥⌘A, ⌥⇧F |
| Seuraava ja edellinen ongelma | ⌘' ja ⇧⌘' |
| Markdown-esikatselu, liitä pelkkänä tekstinä | ⇧⌘V, ⌥⇧⌘V |
| Lihavointi, kursiivi, yliviivaus, koodi, linkki | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Otsikko 1–3 | ⌥⌘1–⌥⌘3 |
| Uusi pääte, tyhjennä pääte | ⌃\`, ⌘K |
| Päätteessä: etsi, etsi seuraava, etsi edellinen | ⌘F, ⌘G, ⇧⌘G |
| Päätteessä: edellinen ja seuraava kehote, edellinen ja seuraava kirjanmerkki, lisää tai poista kirjanmerkki | ⌘↑ ja ⌘↓, ⇧⌘↑ ja ⇧⌘↓, ⇧⌘M |
| Päätteessä: valitse lohko, kopioi tuloste, tallenna tuloste, supista lohko | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Päätteessä: syötekenttä, valitse näppäimistöllä, kopioi muotoiluineen | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Kohdistus agentin viestikenttään, kommentoi suunnitelmaa | ⌘Esc, ⌥⌘K |
| Osoitekenttä, lataa uudelleen, takaisin, eteenpäin (selain) | ⌘L, ⌘R, ⌘[, ⌘] |
| Aloita tai lopeta sanelu | ⌃⌥D |
| Keskeytyskohta, kaikki keskeytyskohdat päälle tai pois | ⌘\\, ⌘Y |
| Suorita kohdistimen kohdalla oleva testi, suorita viimeisimmät testit uudelleen | ⌃⌥⌘U, ⌃⌥⌘G |
| Jatka, askella yli, sisään, ulos, pysäytä | ⌃⌘Y, F6, F7, F8, ⌘. |
| Asetukset | ⌘, |

`keybindings.json` sovelluksen datakansiossa (katso [Missä tiedot ovat](#missä-tiedot-ovat)) muuttaa mitä tahansa niistä.

## Yksityisyys ja turvallisuus

- **Ei telemetriaa,** ei analytiikkaa eikä kaatumisraportteja minnekään. Virheet menevät järjestelmälokiin (Console.app, sovelluksen nimellä) ja lokikansion tiedostoon `app.log` (katso [Missä tiedot ovat](#missä-tiedot-ovat)), jonka voit itse liittää virheraporttiin.
- **Agentin liikenteen tallennus** virheraporttia varten on pois päältä. `defaults write local.agentide RecordAgentTraffic -bool true` ottaa sen käyttöön jokaiselle sen jälkeen aloitetulle Claude-istunnolle, `defaults delete local.agentide RecordAgentTraffic` poistaa sen taas käytöstä. Kunkin istunnon viestintä CLI:n kanssa menee omaan tiedostoonsa, enintään 50 MB, joka poistetaan 7 päivän kuluttua. Se sisältää kehotteesi, koodisi ja tiedostojen sisältöä eikä koskaan poistu Macilta, ellet itse lähetä sitä.
- **Verkkoa vain siihen, minkä itse käynnistät:** käyttämäsi agentit, kukin yhteydessä omaan palveluunsa, ja lisäämiesi tilausten rajat; etätyötilojen SSH-yhteydet; Apple-tilisi yksityinen iCloud-tietokanta, kun olet yhdistänyt Macin iPhone-appiin; Software Factoryn pushien, pull- tai merge requestien ja issue-kommenttien palvelimet; ACP-rekisteri sekä agenttien, kielipalvelimien, virheenjäljityssovittimien ja sanelumallien lataukset, kun pyydät niitä; CI-palvelimet, joille kirjaudut; Copilotin muokkausennusteet, jos valitsit sen; oman agentin palveluntarjoajat; verkkolitterointi, jos valitsit sen; selainvälilehdessä avaamasi sivut ja ne, jotka agentti avaa omassaan, jokainen tämän Macin ulkopuolinen sivusto vasta, kun olet sallinut sen; sekä päivitysten etsintä, kun olet sallinut sen.
- **Koodi lähtee Macista** vain sinne, mihin olet valinnut sille palvelun: agentille, Copilotin ennusteisiin, AI:n kirjoittamaan commit-viestiin. Commit-viestiä varten erot lähtevät vasta, kun gitleaks ei ole löytänyt niistä salaisuuksia.
- **Agentit tavoittavat Dangon** vain sillä koneella, jolla ne toimivat, sen datakansiossa olevan, käyttäjällesi kuuluvan socketin kautta, eivät koskaan verkon yli. Se, mitä työkalu lukee sivuilta, lokeista ja muista ketjuista, menee agentille sisällöksi merkittynä, ei ohjeina.
- **Avaimet ja tokenit** pysyvät macOS:n Avainnipussa, eivät koskaan asetustiedostossa. Muiden sovellusten avaimia, kuten Lowspeakin, luetaan vain suostumuksellasi ja vain kerran.
- **Kiinnitetyt lataukset.** Dangon asentamat agentit, kielipalvelimet ja virheenjäljityssovittimet on kiinnitetty testattuihin versioihin ja tarkistettu tarkistussummiaan vasten.
- **Koodin allekirjoitus** Hardened Runtimella; päivitykset asentuvat vain sovelluksen omalla allekirjoituksella.

## Missä tiedot ovat

`<id>` on paketin tunniste (bundle identifier), julkaisussa `local.agentide` (debug-käännöksissä `local.agentide.debug`). Se ei sisällä näyttönimeä, joten nimen muuttaminen säilyttää kaikki tiedot.

| Paikka | Mitä |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (päätteiden komentohistoria); `threads/` (AI-paneelin luettelo), `agent-threads/` (oman agentin keskustelut), `layouts/` (välilehdet projekteittain), `recovery/` (tallentamattomat editorit kaatumisen jälkeen), `checkpoints/` (kansioille ilman Gitiä), `worktrees/`, `agents/` ja `tools/` (asennetut agentit, kielipalvelimet ja virheenjäljityssovittimet), `task-output/`, `mcp/` (ohjelma, jonka kautta agentit tavoittavat Dangon työkalut), `leitstand/` (Software Factoryn työtilaukset, luonnokset ja lokit), `claude-accounts/` ja `codex-accounts/` (lisätilaukset), `companion/` (iPhone-yhteys) |
| `~/Library/Caches/<id>/` | liitetyt kuvat, komentotulkin integrointiskriptit, ACP-rekisteri; voi poistaa. `remote/` sisältää etätyötilojen kopiot, jotka Dango hakee uudelleen |
| `~/Library/Logs/<id>/` | `app.log` (virheet kellonaikoineen, aloitetaan alusta 1 MB:n kohdalla, edellinen säilytetään nimellä `app.log.1`), `agent-traffic/` (tallennetut agentti-istunnot, vain kun tallennus on päällä) ja `dictation/` (sanelun lokitiedostot) |
| `~/Library/Application Support/Lowspeak` ja `FluidAudio` | paikalliset sanelumallit, yhteiset Lowspeakin kanssa |
| `~/Library/WebKit/<id>/` | selainvälilehden evästeet ja verkkosivustojen tiedot |
| `<project>/.dango/settings.json` | projektin omat asetukset |
| `<project>/.dango/factory.toml` | Software Factoryn määritys projektille ja sen kehotemallit kansiossa `.dango/factory/` |
| projektin Git-repositorio | tarkistuspisteet commiteina polussa `refs/ide-checkpoints/`; tavallinen push tai fetch ei koskaan siirrä niitä |
| Avainnippu, palvelu `<id>` | oman agentin, tilien ja sanelun API-avaimet, CI-tokenit |
| yksityinen iCloud-tietokantasi, säilö `iCloud.app.dango` | mitä iPhone-appi näyttää ja sen lähettämät komennot, kun Mac on yhdistetty; yhteyden kytkeminen pois poistaa kyseisen Macin merkinnän |
| `~/.local/bin/dango` | päätekomento, jos asensit sen |

Claude säilyttää omat istuntonsa kansiossa `~/.claude/projects`; Dango lukee niitä jatkaakseen istuntoa mutta ei muuta niitä.

## Tunnetut rajoitukset

- **Ei App Sandboxia** itse sovellukselle, koska päätteet, Git, kielipalvelimet ja agentit perisivät sen; kansioon on luotettava, ennen kuin mitään sen määrittämää ajetaan. Antigravityllä ja OpenCodella ei ole hiekkalaatikkoa, jonka Dango voisi kytkeä päälle.
- **Etätyötiloissa** ei ole omaa agenttia, worktreeitä ketjuille eikä staattisten sivujen live-esikatselua.
- **Software Factory** tarvitsee Linux-palvelimella bubblewrapin (`bwrap`), ja sen worktreet ovat sovelluksen datakansiossa.
- **Agenttien työkalut** toimivat myös Dangon ollessa suljettuna ja etätyötiloissa; kysymys sinulle odottaa silloin ketjussa. Vain selain, tiedostojen näyttäminen, kielipalvelimet, testit ja virheenjäljitin tarvitsevat avoimen apin. Työtilaukset eivät saa työkaluja.
- **iPhone-appi** ei ole vielä App Storessa, tarvitsee hereillä olevan Macin, jossa Dango on käynnissä, eikä siinä ole widgetiä eikä näppäin kerrallaan kirjoittamista päätteeseen.
- **Clauden käyttöluvut ja kontekstin erittely** perustuvat sen protokollan kokeellisiksi merkittyihin osiin, ja ne piilotetaan, kun niitä ei ole.
- **Keskustelun kelaus taaksepäin** toimii Claudella, Codexilla ja OpenCodella; muilla agenteilla kelataan taaksepäin vain koodi.
- **CI-kirjautuminen selaimen kautta** on pois päältä; käytä `gh`- tai `glab`-komentoa, tokenia tai ympäristöä.
- **Gemini CLI:tä ei tarjota:** Google lopetti sen kirjautumisen henkilökohtaisella tilillä ja ohjaa käyttämään Antigravityä. Aiemmat Gemini-ketjut pysyvät luettavina.

## Kääntäminen lähdekoodista

Tarvitset:

- macOS 14:n tai uudemman ja Xcode Command Line Tools -paketin (`xcode-select --install`); itse Xcodea tarvitaan vain iPhone-appiin ja komentoon `make icon`.
- Rustin siinä versiossa, jonka `rust-toolchain.toml` nimeää. Homebrew’n `rust` kääntää tämän Macin suorittimelle; julkaisun käännös molemmille suorittimille ja iPhone-appi tarvitsevat rustupin, joka asentaa tiedoston nimeämät kohteet.
- Kloonit repositorioista [splat](https://github.com/sventmueller/splat) ja [lowspeak](https://github.com/sventmueller/lowspeak) tämän viereen (`../splat`, `../lowspeak`), kukin `main`-haarassaan; työtila ottaa niistä crateja polun kautta.
- Checkoutia repositoriosta [tapa](https://github.com/sventmueller/tapa) tämän vieressä (`../tapa`) ei tarvita; jos sellainen on, `make check` tarkistaa myös, että Tapa kääntyy yhä niillä crateilla, jotka molemmat sovellukset jakavat.
- cmaken jokaiseen käännökseen, jossa on sanelu (`make run`, `make build`, `make release`); se kääntää whisper.cpp:n. `make check` kääntää ilman sitä.

| Komento | Mitä se tekee |
|---|---|
| `make run` | kääntää debug-sovelluksen (`target/debug/Dango Debug.app`) iCloudin kehitysympäristön kanssa ja avaa sen; se tarvitsee tiimin Apple Development -varmenteen, joten käytä komentoa `cargo xtask run` debug-sovellukseen ilman iCloudia |
| `cargo xtask companion` | kääntää iPhone-appin ja käynnistää sen iPhone-simulaattorissa; `--device` asentaa sen iPhoneesi (katso [Appin asentaminen iPhoneen](#appin-asentaminen-iphoneen)), `--check` ajaa sille clippyn |
| `make build` | kääntää julkaisusovelluksen (`target/release/Dango.app`), allekirjoitettuna paikallisella varmenteella, jonka ensimmäinen käännös luo kirjautumisavainnippuun; jättää version `Cargo.toml`-tiedostossa ennalleen |
| `make lint` | muotoilu ja clippy; varoitukset kaatavat sen |
| `make check` | `lint`, sitten muuttuneiden cratejen ja niistä riippuvien cratejen testit (`ALL=1`: kaikki testit); ei tarvitse avainnippua, ikkunaa eikä verkkoa |
| `make test` | `check`, sitten itsetesti `probe` ja saavutettavuustarkastus, vasemmalta oikealle ja oikealta vasemmalle, oikeassa sovelluksessa |
| `make perf` | ajoitusbudjetit julkaisukäännöksessä; mielekäs vain muuten joutilaassa Macissa |
| `make release` | julkaisun kuivaharjoitus kansioon `target/release-dry-run/`, allekirjoitettuna paikallisella varmenteella; ei lähetä mitään minnekään |
| `make release-notarized` | `check`, sitten nykyinen versio kansioon `dist/`: Developer ID -allekirjoitus, notarisointi, sovelluksen omalla avaimella allekirjoitettu päivityssyöte; jättää version `Cargo.toml`-tiedostossa ennalleen |
| `make deploy` | puhtaalla `main`-haaralla, CI-sinetin kanssa tai ilman: notarisoi seuraavan version, commitoi sen `Cargo.toml`-tiedostoon ja lukitustiedostoihin, lataa julkaisun tiedostot, pushaa koodin ja versiotunnisteen sekä vihreän CI-sinetin, jos sellainen on, ja julkaisee sitten version itse |

Debug- ja julkaisuversio ovat erillisiä sovelluksia omine asetuksineen ja tietoineen. Kääntäminen, testaus, itsetestit, julkaisu ja koodin noudattamat säännöt kuvataan tiedostossa [docs/development.md](../../../docs/development.md), niiden taustalla olevat päätökset tiedostossa [docs/plan.md](../../../docs/plan.md). Julkaisutiedot ovat tiedostossa [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), käännettyinä kunkin README-tiedoston viereen kansioon `assets/readme/<language>/`.

## Lisenssi

Dangon lisenssi on jompikumpi seuraavista

- Apache-lisenssi, versio 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- MIT-lisenssi ([LICENSE-MIT](../../../LICENSE-MIT))

valintasi mukaan.

Ellet nimenomaisesti toisin ilmoita, jokainen Dangoon sisällytettäväksi tarkoituksella toimittamasi lahjoitus, sellaisena kuin se on määritelty Apache-2.0-lisenssissä, lisensoidaan kaksoislisenssillä kuten yllä ilman lisäehtoja.
