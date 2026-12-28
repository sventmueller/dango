<p><img src="../../readme-icon.png" alt="Ikona Dango" width="147" height="147"></p>

# Dango

**Natywny edytor dla macOS do pracy z agentami programistycznymi.**

Dango zbiera kod, agenty, które go zmieniają, i wszystko wokół nich w jednym oknie, w którym każdy projekt jest obszarem roboczym na pasku bocznym, na tym Macu albo na serwerze przez SSH: edytor z serwerami języka i przewidywaniem podczas pisania, terminale, przeglądarkę, Git, CI, debuger i wątki AI z Claude, Codex, Antigravity, OpenCode albo agentem wbudowanym w aplikację. Software Factory zamienia cel w zlecenie, które agenty planują, budują i sprawdzają, a Ty zatwierdzasz plan i akceptujesz wynik; aplikacja na iPhone’a pilnuje Twoich agentów, gdy jesteś z dala od Maca. Każdy agent pracuje na tej samej osi czasu, pyta, zanim zmieni pliki lub uruchomi polecenia, i przed każdym promptem zostawia punkt kontrolny, więc możesz przejrzeć i przewinąć do tyłu to, co zrobił, wiadomość po wiadomości. Nic, co konfiguruje folder, nie uruchamia się, zanim mu zaufasz, a tekst z zewnątrz trafia do agenta oznaczony jako niezaufany. Dyktuj do edytora i pola wiadomości; rozpoznawanie mowy może zostać na Twoim Macu. Dango jest napisane w Rust na prawdziwych kontrolkach AppKit, bez Electrona, mówi w 35 językach i nie ma telemetrii.

[![Pobierz Dango (Apple Silicon)](https://img.shields.io/badge/Pobierz_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Pobierz Dango (Intel)](https://img.shields.io/badge/Pobierz_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): podpisane i poświadczone przez Apple, dla macOS 14 lub nowszego na Apple Silicon i Intel.

**Znalazłeś błąd?** [Otwórz zgłoszenie](https://github.com/sventmueller/dango/issues/new) i napisz, z jakim agentem i w jakim projekcie wystąpił.

[![Rust, edycja 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 lub nowszy](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon i Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit przez objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 języków interfejsu](https://img.shields.io/badge/languages-35-4C9A2A) ![Bez telemetrii](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Podpisane z Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licencja: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licencja)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · **Polski** · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Spis treści

- [Funkcje w skrócie](#funkcje-w-skrócie)
- [Wymagania](#wymagania)
- [Instalacja](#instalacja)
- [Pierwsze kroki](#pierwsze-kroki)
- [Obszary robocze](#obszary-robocze)
  - [Zdalne obszary robocze](#zdalne-obszary-robocze)
- [Agenty AI](#agenty-ai)
  - [Oś czasu](#oś-czasu)
  - [Uprawnienia i tryby](#uprawnienia-i-tryby)
  - [Punkty kontrolne i worktree](#punkty-kontrolne-i-worktree)
  - [Narzędzia dla agentów](#narzędzia-dla-agentów)
  - [Przekazywanie wątku](#przekazywanie-wątku)
  - [Konta](#konta)
- [Software Factory](#software-factory)
- [Automatyzacja](#automatyzacja)
- [Aplikacja na iPhone’a](#aplikacja-na-iphonea)
  - [Instalowanie aplikacji na iPhonie](#instalowanie-aplikacji-na-iphonie)
- [Edytor](#edytor)
- [Serwery języka](#serwery-języka)
- [Testy](#testy)
- [Debuger](#debuger)
- [Terminal](#terminal)
- [Przeglądarka](#przeglądarka)
- [Git](#git)
- [CI](#ci)
- [Kontenery](#kontenery)
- [Markdown](#markdown)
- [Dyktowanie](#dyktowanie)
- [Zaufanie](#zaufanie)
- [Piaskownica](#piaskownica)
- [Wygląd i dostępność](#wygląd-i-dostępność)
- [Języki](#języki)
- [Skróty klawiszowe](#skróty-klawiszowe)
- [Prywatność i bezpieczeństwo](#prywatność-i-bezpieczeństwo)
- [Gdzie są dane](#gdzie-są-dane)
- [Znane ograniczenia](#znane-ograniczenia)
- [Kompilacja ze źródeł](#kompilacja-ze-źródeł)
- [Licencja](#licencja)

## Funkcje w skrócie

- **Wszystkie agenty na jednej osi czasu.** Claude przez własne polecenie `claude`, Codex, Antigravity i OpenCode przez Agent Client Protocol, kolejne z rejestru ACP oraz agent wbudowany w aplikację dla Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama i LM Studio. Odpowiedzi, wywołania narzędzi, prośby o pozwolenie, plany, listy do zrobienia, subagenty i zadania w tle wyglądają tak samo, niezależnie od agenta.
- **Przeglądanie i przewijanie do tyłu.** Przed każdym promptem Dango zachowuje punkt kontrolny. To, co zmienił agent, można przejrzeć i przewinąć do tyłu dla każdej wiadomości, a wątek może pracować we własnym worktree Git i przekazać pracę przez scalenie lub cherry-pick.
- **Agenty, które korzystają z Dango.** Każdy agent dostaje narzędzia Dango bez konfigurowania: uruchamia i śledzi inne agenty, pyta serwery języka, ogląda Twoją stronę we własnej karcie przeglądarki oraz czyta terminale i logi CI. Wszystko, co ma jakiś skutek, najpierw pyta Cię o zgodę. Wątek, który doszedł do limitu, idzie dalej z innym agentem.
- **Obszary robocze, lokalne i zdalne.** Każdy projekt jest obszarem roboczym na pasku bocznym okna; jedno kliknięcie przełącza, a pozostałe działają dalej. Obszar roboczy może też znajdować się na serwerze: Dango łączy się przez Twoje własne `ssh`, uruchamia tam terminale, Git i agenty, a na Macu trzyma kopię tylko do odczytu. Pliki, terminale, strony WWW, wątki AI, różnice i podglądy są kartami macOS, a kartę można podzielić na okienka. Pasek boczny zawiera Obszary robocze, Pliki, Wyszukiwanie, Agenty, Software Factory, Automatyzacja, Git, Testy, Debugowanie, Kontenery i CI.
- **Software Factory.** Zlecenie to cel z kryteriami, które można sprawdzić. Agenty o stałych rolach planują je, budują i recenzują we własnym worktree; Ty zatwierdzasz plan i akceptujesz wynik, a bez Ciebie nic nie zostaje scalone.
- **Automatyzacja.** Prompt dla agenta, skrypt lub zlecenie o wyznaczonych przez Ciebie porach, na tym Macu lub na serwerze, także gdy Dango jest zamknięte. Zgłoszenia z GitHuba i GitLaba są realizowane dopiero po dopuszczeniu przez maintainera.
- **Aplikacja na iPhone’a.** Twoje obszary robocze, wątki agentów, zlecenia, Git, CI, terminale i pliki na telefonie, przez Twój własny iCloud: odpowiedz na pytanie agenta, wyślij prompt, zobacz, co zmienił, albo rozmawiaj z aplikacją w samochodzie. Nie ma jej jeszcze w App Store; zobacz [Instalowanie aplikacji na iPhonie](#instalowanie-aplikacji-na-iphonie).
- **Prawdziwy edytor kodu.** Kolorowanie składni, wiele punktów wstawiania, zwijanie, `.editorconfig`, serwery języka dla 21 języków z uzupełnianiem, przejściem do definicji, odwołaniami, zmianą nazwy, szybkimi poprawkami i hierarchiami, a także przewidywanie podczas pisania z GitHub Copilot lub modelu lokalnego.
- **Wbudowany debuger, Git i CI.** Punkty przerwania i praca krokowa dla Rust, C, C++, Swift, Go, JavaScript, TypeScript i Python; przygotowywanie pojedynczych fragmentów, gałęzie, stashe, konflikty i graf commitów; uruchomienia, joby i logi z GitHub Actions i GitLab CI.
- **Terminal aplikacji Tapa.** Bloki poleceń, których wynik kopiujesz, zachowujesz lub przekazujesz agentowi, pole wprowadzania z propozycjami z Twojej historii i projektu, wyszukiwanie w całej historii, obrazki z Kitty, Sixel i iTerm2 oraz powiadomienia i postęp od programów, które w nim działają.
- **Ostrożność wobec Twoich folderów.** Folder, któremu nie ufasz, niczego nie uruchamia: żadnych procesów Git, serwerów języka, hooków ani agentów. Destrukcyjne polecenia Git nigdy nie są dozwolone na stałe, a commity są sprawdzane pod kątem sekretów.
- **Dyktowanie.** Mów do edytora i pola wiadomości, online przez OpenAI lub Groq albo lokalnie z Whisper i Parakeet.
- **Natywne do szpiku kości.** Okna, karty, menu i paski narzędzi AppKit, TextKit 2 dla edytora, Metal dla terminala, WebKit tylko w karcie przeglądarki. Tryb ciemny, Zwiększ kontrast i VoiceOver działają jak w każdej aplikacji na Maca.
- **W Twoim języku.** Interfejs jest dostępny w 35 językach: arabskim, katalońskim, chińskim (uproszczonym), chińskim (tradycyjnym), chorwackim, czeskim, duńskim, holenderskim, angielskim, fińskim, francuskim, niemieckim, greckim, hebrajskim, hindi, węgierskim, indonezyjskim, włoskim, japońskim, koreańskim, malajskim, norweskim, polskim, portugalskim (Brazylia), portugalskim (Portugalia), rumuńskim, rosyjskim, słowackim, słoweńskim, hiszpańskim, szwedzkim, tajskim, tureckim, ukraińskim i wietnamskim.

## Wymagania

- macOS 14 Sonoma lub nowszy, na Apple Silicon lub Intel. Dango jest rozwijane i testowane na macOS 27.
- Dla wątków AI agent, którego chcesz używać; zobacz [Agenty AI](#agenty-ai).
- Dla serwerów języka i adapterów debugowania, które Dango instaluje na żądanie: Go dla gopls i `dlv`; Node.js dla serwerów TypeScript, Python, PHP, JSON, YAML, CSS, HTML i powłoki oraz debugera JavaScript; Xcode Command Line Tools dla clangd, sourcekit-lsp i `lldb-dap`. rust-analyzer jest pobierany z jego wydań na GitHubie.
- Dla przewidywania podczas pisania plan GitHub Copilot (wystarczy darmowy) albo model fill-in-the-middle w Ollama lub LM Studio.
- Dla zdalnych obszarów roboczych dostęp przez `ssh` do serwera z Linuksem lub macOS, na którym są `sha256sum` lub `shasum`, `find` i `mv`; niczego nie trzeba tam instalować.
- Dla aplikacji na iPhone’a iPhone z iOS 18 lub nowszym, zalogowany na to samo konto Apple co Mac, a do sterowania głosem Twój własny klucz OpenAI.

## Instalacja

**Z obrazu dysku.** Każda wersja ma dwa obrazy dysku, `Dango-<version>-arm64.dmg` dla Apple Silicon i `Dango-<version>-x86_64.dmg` dla Intel, oba podpisane identyfikatorem Developer ID i poświadczone przez Apple. Otwórz ten dla swojego Maca i przeciągnij Dango do folderu Aplikacje. Homebrew wybiera właściwy poleceniem `brew install --cask sventmueller/tap/dango`.

**Uaktualnienia.** Dango z obrazu dysku samo dba o aktualność za pomocą [Sparkle](https://sparkle-project.org). Przy drugim uruchomieniu pyta, czy może samo sprawdzać uaktualnienia; dopóki się nie zgodzisz, nie wysyła żadnego żądania. **Dango › Sprawdź uaktualnienia…** sprawdza od razu. Uaktualnienia są podpisane własnym kluczem aplikacji, który Sparkle sprawdza przed instalacją czegokolwiek. Samodzielnie skompilowana wersja nie ma mechanizmu uaktualnień.

**Ze źródeł.** Zobacz [Kompilacja ze źródeł](#kompilacja-ze-źródeł), a potem przenieś `target/release/Dango.app` do `/Applications`.

**Polecenie terminala.** **Dango › Zainstaluj polecenie „dango”…** zapisuje mały skrypt w `~/.local/bin/dango`, bez uprawnień administratora; `~/.local/bin` musi być w Twoim `PATH`. Potem `dango .` otwiera bieżący folder, a `dango file.rs` plik. Dango nigdy nie zastępuje tam pliku, którego samo nie zapisało.

## Pierwsze kroki

1. **Otwórz folder** za pomocą ⌘O lub `dango <folder>`. Za pierwszym razem Dango pyta, czy mu ufasz (zobacz [Zaufanie](#zaufanie)).
2. **Pasek boczny** przełącza między Obszarami roboczymi, Plikami (⌘1), Wyszukiwaniem (⌘2), Agentami (⌘3), Software Factory (⌘9), Git (⌘4), Testami (⌘5), Debugowaniem (⌘6), Kontenerami (⌘8) i CI (⌘7); kliknięcie prawym przyciskiem ukrywa te, których nie używasz, a ⌃⌘S zwija pasek boczny.
3. **Każdy dokument jest kartą** okna, kartą samego macOS. „+” na końcu paska kart i ⌘T oferują nowy plik, terminal, przeglądarkę i każdego zainstalowanego agenta, także we własnym worktree Git; przytrzymanie „+” pokazuje to samo jako menu. **Widok › Okienka** dzieli kartę w prawo (⌃⌘T) lub w dół (⌃⌥⌘T).
4. **Szybko otwórz** za pomocą ⌘P znajduje pliki, a z `#` symbole projektu; ⇧⌘F wyszukuje i zastępuje w projekcie.
5. **Rozmawiaj z agentem** w karcie AI. ⌘Esc przenosi fokus klawiatury do jego pola wiadomości i z powrotem.
6. **Ustawienia** za pomocą ⌘, zawierają strony Ogólne, Terminal, CI, Agenty, Software Factory, Wbudowany agent, Serwer języka, Dyktowanie i Przewidywanie.

Pasek narzędzi zawiera wstecz i dalej przez edytowane miejsca (⌃- i ⌃⇧-), gałąź, przyciski nowego terminala, wątku AI i karty przeglądarki, Podziel w prawo i Podziel w dół, pole wprowadzania terminala, Szybko otwórz i przegląd Aktywność, który pokazuje wszystko, co działa. Pierwsza karta obszaru roboczego to jego strona startowa, z gałęzią projektu, zmianami i stanem CI oraz ostatnimi sesjami do kontynuowania. **Otwórz obok** w menu kontekstowym pliku pokazuje drugi dokument obok pierwszego. Po ponownym uruchomieniu lub awarii każde okno wraca ze swoimi kartami, a edytory z niezachowanym tekstem wracają z tym tekstem. Obrazki, dźwięk, wideo, czcionki i dokumenty Office otwierają się w karcie przez Szybki przegląd, pliki PDF przez PDFKit.

## Obszary robocze

Panel Obszary robocze u góry paska bocznego wyświetla projekty okna. Kliknięcie przełącza do jednego z nich, a pozostałe działają dalej; kropka oznacza obszar roboczy, którego agenty pracują lub czekają na Ciebie. Przeciągnij wiersze, aby zmienić ich kolejność; menu kontekstowe zmienia nazwę, pokazuje w Finderze, kopiuje ścieżkę lub usuwa obszar roboczy, a „+” oferuje ostatnie foldery i **Zdalny komputer…**. Otwierany folder dołącza do okna na pierwszym planie, **Okno › Nowy obszar roboczy…** dodaje nowy, a ⌃⌘] i ⌃⌘[ przełączają do następnego i poprzedniego. Przy uruchomieniu okna wracają ze swoimi obszarami roboczymi. **Ustawienia › Ogólne › Obszary robocze na pasku bocznym** to wyłącza i każdy folder znów dostaje własne okno.

### Zdalne obszary robocze

**Zdalny komputer…** w panelu Obszary robocze lub **Plik › Otwórz folder na zdalnym komputerze…** otwiera folder na serwerze przez SSH. Dango używa systemowego `ssh` z Twoją konfiguracją i kluczami i niczego nie instaluje na serwerze. Wiersz pokazuje konto, folder i to, czy połączenie trwa; jego menu kontekstowe łączy ponownie, odłącza lub edytuje połączenie, a obszar roboczy łączy się ponownie po ponownym uruchomieniu.

- **Na serwerze:** terminale, agenty, zachowywanie, tworzenie, zmiana nazwy i usuwanie plików oraz Git ze stanem, przygotowywaniem, commitami, stashami i push. Debuger działa tam dla Go, Node.js, Python i Rust (Rust wymaga LLDB na serwerze).
- **Na Macu:** kopia folderu tylko do odczytu, z której czytają lista plików, wyszukiwanie, Szybko otwórz, podgląd i serwery języka. Zapisuje do niej tylko lustro Dango.
- **Po Twojej prośbie:** testy, Prettier, Docker, przekierowane porty, CI, punkty kontrolne i agenty uruchamiają się na serwerze dopiero po **Uruchom na serwerze…**, ponieważ uruchamiają tam kod projektu.

## Agenty AI

| Agent | Jak działa | Czego potrzebuje |
|---|---|---|
| Claude | polecenie `claude`, z którym Dango rozmawia bezpośrednio przez jego protokół stream-json | zainstalowany i zalogowany `claude`; Dango szuka w `PATH` powłoki logowania, w `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` i `/usr/local/bin`. Logowanie odbywa się tylko w samym `claude` |
| Codex | `codex-acp` przez Agent Client Protocol (ACP) | Node.js i npm; Dango instaluje przypięty pakiet na żądanie |
| Antigravity | `agy acp` | własne `agy` w `PATH` albo przypięte pobranie, instalowane na żądanie |
| OpenCode | `opencode acp` | własne `opencode` w `PATH` albo przypięte pobranie, instalowane na żądanie |
| Inne agenty ACP | z rejestru ACP, pobieranego tylko na żądanie | to, co podaje wpis w rejestrze; wpisy bez sumy kontrolnej instalują się dopiero po Twoim potwierdzeniu |
| Wbudowany agent | wbudowany w aplikację, z narzędziami do plików, wyszukiwania, poleceń, diagnostyki i żądań sieciowych | klucz API dla Anthropic, OpenAI, Google Gemini lub OpenRouter, przechowywany w pęku kluczy; Ollama lub LM Studio na tym Macu bez klucza; każdy serwer obsługujący API OpenAI lub Anthropic |

**Ustawienia › Agenty** pokazuje, jakie agenty ma ten Mac, instaluje i odinstalowuje pozostałe oraz ich uaktualnienia oraz otwiera rejestr ACP. Agenty instalowane przez Dango są przypięte do przetestowanych wersji i sprawdzane według opublikowanych sum kontrolnych (npm integrity lub SHA-256); Dango nie uruchamia pakietów `npx` bez wersji.

### Oś czasu

Każdy agent pracuje w karcie AI z tą samą osią czasu: odpowiedzi, wywołania narzędzi z ich wynikami, prośby o pozwolenie, pytania, plany do zatwierdzenia i skomentowania (⌥⌘K), listy do zrobienia, subagenty i zadania w tle. Dwa przyciski w nagłówku karty pokazują działające subagenty i procesy w tle. Wspomnij plik, `@terminal` lub `@browser`, aby przekazać agentowi ich zawartość. Zielona kropka na karcie oznacza pracującą sesję, czerwona sesję, która na Ciebie czeka, a powiadomienie informuje, gdy sesja skończy lub czeka, a Ty patrzysz gdzie indziej. W przypadku Claude wiersz stanu pokazuje kontekst i zużycie.

### Uprawnienia i tryby

Nowe wątki zaczynają w trybie „Ręcznie”: agent pyta, zanim zmieni pliki lub uruchomi polecenia. Dla destrukcyjnych poleceń Git (`push --force`, `reset --hard`, `clean -fd`) Dango nie oferuje „Zawsze pozwalaj”. Wbudowany agent przechowuje swoje reguły „Zawsze pozwalaj” dla każdego projektu, pokazuje je w **Ustawienia › Wbudowany agent** i przy destrukcyjnych poleceniach Git pyta za każdym razem, niezależnie od tego, co zapisano; Claude i agenty ACP trzymają takie reguły we własnej konfiguracji. Przy „Pozwól na wszystko” i bez piaskownicy wątek pokazuje stałe ostrzeżenie.

### Punkty kontrolne i worktree

Przed każdym promptem Dango zachowuje punkt kontrolny jako commit w `refs/ide-checkpoints/` w repozytorium projektu albo we własnym folderze dla projektu bez Git; zwykły push lub fetch nigdy ich nie zabiera. To, co zmienił agent, można przejrzeć i przewinąć do tyłu dla każdej wiadomości. Wątek może pracować we własnym worktree Git: panel Git pokazuje, co zmienił, i przejmuje pracę przez scalenie lub cherry-pick.

### Narzędzia dla agentów

Agenty Twoich wątków dostają przy starcie własne narzędzia Dango przez lokalny serwer MCP o nazwie `dango`; ich pliki konfiguracyjne pozostają bez zmian. Z nimi agent

- czyta inne wątki, także wcześniejsze i to, co zmieniły, terminale, przebiegi CI, zlecenia i to, ile zostało z Twoich subskrypcji, widzi, co masz otwarte i zaznaczone, pokazuje Ci plik lub różnice i wysyła Ci powiadomienie;
- uruchamia inne agenty we własnych kartach, najwyżej trzy naraz, śledzi je i zatrzymuje. Tak uruchomiony agent pracuje w trybie najbliższym trybowi agenta, który go uruchomił, i nie może uruchamiać kolejnych. **Zatrzymaj wszystkie** w panelu Agenty zatrzymuje je razem;
- znajduje definicje, użycia, wywołujących, typy, implementacje, dokumentację i problemy za pomocą serwerów języka zainstalowanych przez Dango, uruchamiając właściwy, jeśli żaden nie działa, zmienia nazwy w całym projekcie, formatuje i przenosi pliki razem z ich importami;
- uruchamia Twoje testy w panelu Testy i korzysta z debuggera: punkty przerwania, wykonywanie krok po kroku, zmienne i wyrażenia, w sesji, którą możesz obserwować;
- korzysta z własnej przeglądarki z maksymalnie ośmioma kartami i bez żadnego z Twoich logowań: czyta strony, klika, przeciąga, pisze, wypełnia formularze, odpowiada na okna dialogowe, przesyła i pobiera pliki, uruchamia JavaScript, czyta konsolę i żądania sieciowe, odpowiada na żądania zamiast serwera oraz pokazuje stronę w innym rozmiarze, w trybie ciemnym lub jak przeglądarka iPhone’a. Robi zrzuty strony, całej albo jednego elementu, i zapisuje pliki PDF. Agent w zdalnym obszarze roboczym otwiera w niej `localhost` własnej maszyny;
- otwiera terminale, pisze w nich i zamyka je, commituje, pushuje, ponownie uruchamia joby CI, kieruje zleceniami i ustawia automatyzacje.

Czytanie w projekcie samego agenta nie pyta o nic. Uruchamianie agentów, uruchamianie testów i programów, czytanie innego projektu i każda witryna poza tym Makiem pytają raz na projekt, a strony osadzone z innych witryn pozostają puste, dopóki ich witryna nie zostanie dozwolona; terminale, commity, pushe, CI, zlecenia, automatyzacje i każde przesłanie pliku na witrynę pytają za każdym razem. Przesyłać można tylko pliki projektu lub własnego folderu przeglądarki, i żadnych, które wyglądają na klucze lub hasła. Żadne narzędzie nie odpowiada na prośby o pozwolenie, nie przyjmuje zleceń, nie uznaje folderu za zaufany ani nie zmienia ustawień bezpieczeństwa. To, na co pozwoliłeś, można cofnąć w **Ustawienia › Agenty**, gdzie można też wyłączyć narzędzia, a osobno przeglądarkę, serwery języka oraz testy wraz z debuggerem.

Claude, Codex, OpenCode i Antigravity mogą używać tych narzędzi także z każdego innego terminala: Dango raz pyta, czy ma się u nich zarejestrować ich własnym poleceniem `mcp add`, a każdy z nich ma na tej samej stronie swój przełącznik.

### Przekazywanie wątku

**Przekaż do** w nagłówku wątku, w menu kontekstowym panelu Agenty i w informacji o osiągniętym limicie otwiera kartę z innym agentem w tym samym folderze. Dostaje on jako pierwszą wiadomość zadanie, skróconą historię i zmienione pliki, po czym pracuje dalej. Poprzedni agent nie musi pomagać, więc działa to także przy jego limicie; jego wątek zostaje i mówi, kto go przejął. Agent, którego o to poprosisz, może sam przekazać swoje zadanie, z własnym streszczeniem.

### Konta

**Ustawienia › Agenty › Używaj wielu kont** dodaje do paska narzędzi menu kont. Przełącza ono między Twoim własnym zalogowaniem `claude` lub `codex`, kolejnymi subskrypcjami, każdą zalogowaną poleceniem `claude auth login` lub `codex login` we własnym folderze konfiguracji, oraz kluczami API, które pozostają w pęku kluczy. Menu pokazuje pięciogodzinne i tygodniowe limity każdej subskrypcji, a nowe sesje i zlecenia używają wybranego konta.

## Software Factory

Software Factory (⌘9) realizuje zlecenia: cel z kryteriami, które można sprawdzić, napisany ręcznie albo przejęty ze zgłoszenia poleceniem **Przejmij jako zlecenie** w panelu CI. **Plik › Nowe zlecenie…** otwiera szkic, który przyjmuje pliki, obrazki i tekst, najpierw sprawdzone pod kątem sekretów. Z planowaniem planista pisze specyfikację, może zadać Ci pytania lub podzielić cel na dwa do ośmiu zleceń podrzędnych, a Ty ją zatwierdzasz; bezpośrednio wykonawca zaczyna od razu. Proste zlecenie to lekka droga dla drobnych rzeczy: jeden agent bez planisty i recenzenta, kryteria tylko jeśli chcesz, potem kontrole projektu i Twoja akceptacja. Agenty o stałych rolach, planista, wykonawca, recenzent i pomocnik, pracują we własnym worktree Git, a kontrole projektu i recenzent działają, zanim zobaczysz wynik.

Karta zlecenia pokazuje, co teraz działa, różnice z akceptowaniem i odrzucaniem dla każdego fragmentu oraz raport z testów. Ty akceptujesz wynik i dopiero wtedy zostaje on scalony; na życzenie fabryka wypycha gałąź, otwiera pull request lub merge request i komentuje zgłoszenie, gdy gitleaks nie znalazł żadnego sekretu. Pierwsze zlecenie w projekcie przygotowuje fabrykę próbnym uruchomieniem i tylko udane zapisuje `.dango/factory.toml`. **Ustawienia › Software Factory** ustalają budżet na zlecenie, ile zleceń działa jednocześnie i czy wstrzymane wznawiają się po ponownym uruchomieniu.

## Automatyzacja

Panel Automatyzacja pokazuje, co w projekcie działa samo, każdą pozycję z przełącznikiem, następnym terminem i wynikiem ostatniego uruchomienia. Wybranie pozycji otwiera kartę, w której ją ustawiasz, uruchamiasz od razu i czytasz jej 30 ostatnich uruchomień. Automatyzacja to jedna z czterech rzeczy:

- **prompt** dla agenta we własnej karcie, w wybranym przez Ciebie trybie uprawnień;
- **skrypt** ze środowiskiem Twojej powłoki logowania;
- **zlecenie** Software Factory, proste albo z planistą i recenzentem; dopóki poprzednie jest otwarte, nie powstaje kolejne;
- **dopuszczone zgłoszenia** z GitHuba, GitLaba, Forgejo lub Gitei, najwyżej tyle na uruchomienie, ile ustawisz, każde jako proste zlecenie.

Działa co określoną liczbę minut, w wybrane dni tygodnia, raz w miesiącu albo jeden raz. Uruchamia ją Dango Server, na tym Macu albo na serwerze zdalnego obszaru roboczego, więc samo Dango może być zamknięte; Mac, który przespał termin, po obudzeniu nadrabia go jeden raz. Uruchomienie ma najdłuższy czas trwania, automatyzacja, która trzy razy z rzędu się nie powiedzie, sama się wyłącza, a **Wstrzymaj wszystkie** zatrzymuje wszystkie harmonogramy serwera.

To, co wymaga Ciebie, stoi na górze panelu w sekcji **Czeka na ciebie**: pytania, zmiany do akceptacji, niepowodzenia i ustalenia. Agent, który nie znalazł niczego do zgłoszenia, milczy.

**Zgłoszenie jest realizowane dopiero po dopuszczeniu przez maintainera.** Albo dopuszczasz je w panelu po przeczytaniu treści, albo, jeśli zezwolisz na to w projekcie, robi to etykieta na GitHubie i GitLabie. Dango sprawdza wtedy, kto ustawił etykietę, czy ta osoba ma teraz rolę maintainer lub wyższą oraz czy tytuł i treść od tego czasu się nie zmieniły; jeśli czegoś z tego nie da się ustalić, zgłoszenie czeka na Twoje kliknięcie. Komentarze nigdy nie są czytane i nic nie trafia do repozytorium, zanim tego nie zaakceptujesz. Skrypty i prompty działają z Twoimi uprawnieniami i bez piaskownicy; do pracy na tekście od innych użyj zlecenia.

## Aplikacja na iPhone’a

Aplikacja na iPhone’a pokazuje obszary robocze wszystkich Twoich Maców z ich terminalami, wątkami agentów i zleceniami, a zaczyna od tego, co wymaga Ciebie: pytań agentów, zleceń czekających na zatwierdzenie, nieudanych pipeline’ów i terminali. Z telefonu możesz:

- **śledzić wątek agenta,** wysłać prompt, odpowiadać na jego pytania i prośby o pozwolenie, zatrzymać go lub rozpocząć nowy oraz zobaczyć, co zmienił w każdym punkcie kontrolnym, z różnicami i przewinięciem do tyłu;
- **odpowiadać z powiadomienia:** gdy agent czeka na pozwolenie, powiadomienie zawiera Pozwól i Nie pozwalaj;
- **przeglądać Git i CI,** commitować i wypychać w zaufanym folderze, ponownie uruchamiać nieudane joby lub zlecić agentowi ich naprawę;
- **czytać ostatnie wiersze terminala,** zatrzymać działające polecenie, wpisać polecenie, gdy powłoka czeka, i otworzyć nowy terminal;
- **śledzić i zatwierdzać zlecenia** Software Factory;
- **przeglądać pliki,** czytać i edytować pliki tekstowe do 256 KB, tworzyć nowe oraz wyświetlać podgląd obrazków, plików PDF, dźwięku, wideo i dokumentów do 20 MB;
- **rozmawiać z aplikacją** przez Realtime API OpenAI z Twoim własnym kluczem, na przykład w samochodzie przez Bluetooth, i dyktować do pola wiadomości wątku. Minuta rozmowy kosztuje około 2 do 5 centów. Commity, push, przewijanie do tyłu i akceptowanie zlecenia nie są dostępne głosem, a pozwolenie jest udzielane dopiero wtedy, gdy aplikacja je odczyta, a Ty powiesz „tak”.

Dango nie ma własnego serwera: Mac i telefon wymieniają stan i polecenia przez prywatną bazę danych iCloud Twojego konta Apple. Włącz **Ustawienia › Ogólne › iPhone › Połącz z aplikacją na iPhone'a** na każdym Macu, który chcesz widzieć; dopóki to jest wyłączone, ten Mac niczego nie zapisuje w iCloud. Agenty działają dalej na Macu, więc musi on być wybudzony: polecenie dla uśpionego Maca czeka do dziesięciu minut, a aplikacja informuje, gdy Mac nie odpowiada. Pliki spoza projektu i sekrety, takie jak `.env`, nigdy nie trafiają na telefon.

### Instalowanie aplikacji na iPhonie

Aplikacji nie ma jeszcze w App Store. Do tego czasu trafia na iPhone’a tylko skompilowana ze źródeł i podpisana przez zespół deweloperski Apple, do którego należy kontener iCloud Dango, aby mogła rozmawiać z wydanym Dango:

1. Przygotuj Maca jak w [Kompilacja ze źródeł](#kompilacja-ze-źródeł), z zainstalowanym Xcode i rustup, który dodaje cele iOS podane w `rust-toolchain.toml`.
2. Certyfikat Apple Development zespołu musi być jedyną tożsamością „Apple Development” w pęku kluczy logowania.
3. iPhone musi być zarejestrowany w profilu deweloperskim zespołu, `assets/provisioning/companion-development.mobileprovision`; rejestracja telefonu oznacza nowy profil w repozytorium.
4. Na iPhonie włącz **Ustawienia › Prywatność i ochrona › Tryb dewelopera**, raz podłącz go kablem do Maca i zaufaj Macowi.
5. Uruchom `cargo xtask companion --device`. Kompiluje aplikację, podpisuje ją, instaluje na pierwszym sparowanym iPhonie i uruchamia.
6. W Dango na Macu włącz **Połącz z aplikacją na iPhone'a**; do sterowania głosem wpisz swój klucz OpenAI w ustawieniach aplikacji, gdzie pozostaje w pęku kluczy telefonu.

Bez certyfikatu zespołu aplikacja i tak działa w symulatorze iPhone’a: `cargo xtask companion --demo --show` uruchamia ją z przykładowymi danymi.

## Edytor

- **Kolorowanie składni, numery wierszy i znaczniki zmian** względem ostatniego commitu, znajdź i zastąp, Szybko otwórz (⌘P) i wyszukiwanie w projekcie (⇧⌘F).
- **Wcięcia** zależą od pliku i `.editorconfig`: tabulatory lub spacje, automatyczne wcięcia, pary nawiasów.
- **Wiele punktów wstawiania:** ⌥-kliknięcie, ⌥-przeciągnięcie dla kolumny, ⌃⇧↑ i ⌃⇧↓, ⌘D dla następnego wystąpienia. **Rozszerz zaznaczenie** (⌃⇧⌘→) i **Zmniejsz zaznaczenie** (⌃⇧⌘←) powiększają i zmniejszają zaznaczenie wzdłuż struktury kodu.
- **Paleta poleceń** (⇧⌘P) znajduje po nazwie każde polecenie z menu.
- **Zwijanie** (⌥⌘← i ⌥⌘→, z ⇧ dla wszystkiego), przełączanie komentarza (⌘/), przejście do wiersza (⌃G), widoczne białe znaki i zawijanie wierszy (⌥Z). Dla Rust, Go, TypeScript, JavaScript, Python i JSON zwijanie, konspekt, ścieżka nawigacji i przyklejone przewijanie działają bez serwera języka.
- **Pliki zachowują kodowanie**, znacznik kolejności bajtów i końce wierszy. Plik zmieniony na dysku jest wczytywany ponownie, gdy edytor nie ma niezachowanego tekstu; w przeciwnym razie pasek oferuje różnice i scalenie. Plik o rozmiarze 20 MB lub większym albo z wierszem dłuższym niż 10 000 znaków otwiera się tylko do odczytu z informacją o tym.
- **Przewidywanie podczas pisania.** Gdy piszesz, pojawia się szara podpowiedź, a Tab ją przyjmuje. Pochodzi z GitHub Copilot lub z modelu lokalnego w Ollama lub LM Studio, zależnie od wyboru w **Ustawienia › Przewidywanie**; model lokalny zostawia Twój kod na tym Macu.
- **Minimapa i przyklejone przewijanie** (menu Edytor): wąski obraz całego pliku obok tekstu oraz wiersze nagłówków bloków, w których leży górny wiersz, przytrzymane nad nim.
- **Diagnostyka na końcu wiersza** (menu Widok): najpoważniejszy komunikat każdego wiersza po sekundzie spokoju, z symbolem jego ważności.
- **Podgląd na żywo stron statycznych:** Edytor › Otwórz w karcie przeglądarki udostępnia strony zaufanego folderu prosto z Dango i odświeża kartę, gdy plik zostanie zachowany.
- **Prettier** formatuje JavaScript, TypeScript, CSS, HTML, Markdown i inne, gdzie projekt go konfiguruje, za pomocą własnego `node_modules/.bin/prettier` projektu; ustawienie `formatter` wybiera formater dla każdego języka.
- **Tryb Vim** (Edytor › Tryb Vim): tryb normalny, wprowadzania, wizualny i zamiany, liczniki, operatory z ruchami i obiektami tekstowymi, `.`, rejestry, zakładki i makra. `u` i ⌃R korzystają z cofania edytora, a jedno przejście wprowadzania to jeden krok. `"+` i `"*` to schowek; ustawienie `vimClipboard` sprawia, że schowkiem staje się też rejestr nienazwany. `/`, `?`, `n`, `N`, `*`, `:s` i `:%s` szukają wyrażeniami regularnymi Rust, nie wzorcami Vim: bez `\v`, a `\b` zamiast `\<` i `\>`. Polecenia Ex to `:w`, `:q`, `:wq`, `:x`, `:noh` i `:<line>`. W trybie normalnym Vim zabiera ⌃G przejściu do wiersza.
- **Synchronizacja ustawień** przez folder na iCloud Drive (**Ustawienia › Ogólne**): Twoje ustawienia i skróty podążają za Tobą na Twoje inne Maki; ścieżki, adresy lokalne i zgody zostają na każdym z osobna.

## Serwery języka

Go, Rust, TypeScript i JavaScript, Python, C, C++ i Objective-C, Swift, PHP, Ruby, C#, Java, skrypty powłoki, JSON, YAML, CSS, HTML, TOML, Markdown i Lua, a także własne serwery z **Ustawienia › Serwer języka**. Dango instaluje serwer na żądanie we własnym folderze narzędzi i używa `tsc` projektu TypeScript, gdy ten może służyć jako serwer języka.

Co dają: diagnostykę (⌘' i ⇧⌘' przechodzą między komunikatami), informacje po najechaniu (⌃⌘I), uzupełnianie (⌥Esc), pomoc dla sygnatur, przejście do definicji (⌃⌘J), definicji typu i implementacji, odwołania (⌃⇧⌘F), hierarchie wywołań i typów (⌃⇧⌘H), zmianę nazwy (⌃⌘E), formatowanie (⌥⇧F), kolory semantyczne, zwijanie i konspekt (⇧⌘O); typy i nazwy parametrów wewnątrz wiersza; szybkie poprawki i refaktoryzacje pod żarówką (⌥⌘A); symbole projektu z ⌥⌘O.

Obok własnego serwera pliku ESLint sprawdza JavaScript i TypeScript projektów, które go używają, wraz ze swoimi szybkimi poprawkami, a skróty Emmet pojawiają się w uzupełnianiu dla HTML, CSS i JSX. Dango instaluje oba na żądanie; **Ustawienia › Ogólne** naprawiają problemy ESLint przy zachowywaniu, jeśli chcesz.

## Testy

Panel Testy wyświetla testy folderu według pakietu i pliku wraz z ich stanem: `cargo test` lub cargo-nextest, Go, pytest, Vitest i Jest. Symbol przy każdym teście na marginesie uruchamia go, ⌥-kliknięcie uruchamia jego debugowanie, a nieudana asercja oznacza swój wiersz. Menu Debugowanie uruchamia test w punkcie wstawiania (⌃⌥⌘U), ponownie ostatnie testy (⌃⌥⌘G) lub wszystkie oraz debuguje test w punkcie wstawiania. Testy działają tylko w zaufanych folderach, ponieważ uruchamiają kod projektu; `cargo test` wyświetla listę swoich testów dopiero na prośbę, bo tworzenie listy buduje każdy program testowy.

## Debuger

Punkty przerwania, także z warunkami i jako punkty rejestrowania, praca krokowa, wątki z ich stosami wywołań, zmienne i obserwowane wyrażenia w inspektorze (⌥⌘I), wartości obok kodu, gdy program jest wstrzymany, oraz konsola debugowania, która oblicza wyrażenia we wstrzymanej ramce.

| Język | Adapter debugowania |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` z Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | debuger JavaScript, na Node.js |
| Python | debugpy |

Plik `.vscode/launch.json` projektu jest odczytywany. Menu Debugowanie używa skrótów z Xcode: ⌘\\ ustawia punkt przerwania, ⌘Y włącza lub wyłącza wszystkie, ⌃⌘Y kontynuuje, F6, F7 i F8 przechodzą nad, wchodzą i wychodzą, ⌘. zatrzymuje.

## Terminal

Terminale otwierają się jako karty (**Plik › Nowy terminal**, ⌃\`) z powłoką logowania i jej środowiskiem. Terminal pochodzi z aplikacji [Tapa](https://github.com/sventmueller/tapa), ma własny rdzeń VT i jest rysowany przez Metal: xterm i VT520 z protokołem klawiatury Kitty, łącza OSC 8, synchronizowane wyjście, truecolor i raportowanie myszy, w rozmiarze tekstu edytora i w jasnych oraz ciemnych kolorach aplikacji Tapa. Jego integracja z powłoką dla zsh, bash i fish konfiguruje się sama, nie dotykając Twoich plików konfiguracyjnych, i idzie z Tobą, gdy łączysz się przez `ssh` z innym hostem. Po ponownym uruchomieniu terminal wraca jako nowa powłoka w folderze, w którym był, tylko w zaufanych folderach; to, co pokazywał, nie wraca.

- **Bloki poleceń.** Każde polecenie i jego wynik tworzą blok. ⌘↑ i ⌘↓ przeskakują między znakami zachęty. **Zaznacz blok** (⇧⌘A), **Kopiuj wyjście** (⌥⌘C), **Zachowaj wyjście…** (⌥⌘S) i **Zwiń/rozwiń blok** (⇧⌘↩) działają na bieżący blok; **Dodaj/usuń zakładkę** (⇧⌘M) oznacza wiersz, a ⇧⌘↑ i ⇧⌘↓ przeskakują między zakładkami. Gdy włączone jest **Oznaczaj polecenia jako bloki**, pasek na marginesie pokazuje każdy blok, nieudane polecenia są oznaczane, działające polecenie pozostaje u góry, gdy jego wynik się przewija, a przyciski nad blokiem pod wskaźnikiem pokazują jego stan, czas trwania i te same czynności.
- **Wyślij blok do agenta** (menu Edycja i menu kontekstowe terminala) otwiera nową kartę AI z wierszem poleceń i wynikiem bieżącego bloku dołączonymi jako Treść zewnętrzna (zobacz [Zaufanie](#zaufanie)) oraz szkicem, który pyta o przyczynę, gdy polecenie się nie powiodło, tak jak robi to log nieudanego joba CI. Nie ma skrótu, dopóki nie nadasz go poleceniu `terminal.blockToAgent` w `keybindings.json`.
- **Pole wprowadzania.** **Widok › Pokaż/ukryj pole wprowadzania** (⌘I) zamienia wiersz poleceń w pole tekstowe na dole terminala, z folderem i gałęzią Git nad nim; nowe terminale idą za Twoim ostatnim wyborem. Return wysyła całe pole do powłoki. Wymaga integracji z powłoką i ustępuje miejsca programom pełnoekranowym, takim jak vim, htop czy claude.
- **Propozycje** pojawiają się na szaro tuż za tym, co piszesz, w polu wprowadzania i bez niego: z Twojej historii, wraz z folderem, gałęzią i kodem wyjścia, z jakimi wykonano każde polecenie, ze specyfikacji ponad 700 narzędzi wiersza poleceń oraz z projektu, takie jak gałęzie git, kontenery docker, skrypty `package.json` oraz cele make, just i cargo. → przyjmuje propozycję; Tab uzupełnia, a przy kilku kandydatach otwiera menu, które filtruje się podczas pisania. Zanim zaczniesz pisać, pole może zaproponować polecenie, które zwykle następuje. Polecenia są kolorowane według swoich części, a takie, którego Twoja powłoka nie może uruchomić, dostaje czerwone przerywane podkreślenie. Propozycje nigdy nie korzystają z sieci i uruchamiają programy tylko z `PATH` powłoki logowania.
- **Znajdź** (⌘F, ⌘G i ⇧⌘G, gdy terminal ma fokus) przeszukuje całą historię, z wyrażeniami regularnymi, uwzględnianiem wielkości liter i całymi słowami, oraz liczy wyniki; pasek przewijania oznacza wyniki, znaki zachęty i nieudane polecenia.
- **Zaznaczanie i kopiowanie.** Dwukrotne kliknięcie zaznacza w całości URL, ścieżkę, hash lub adres IP, a przeciąganie z ⌥ zaznacza prostokąt. **Zaznaczanie klawiaturą** (⇧⌘C) przesuwa zaznaczenie klawiszami Vima, **Kopiuj z formatowaniem** (⇧⌥⌘C) zachowuje kolory i style. Program może kopiować przez OSC 52 tylko wtedy, gdy jego terminal ma fokus klawiatury, a terminal to sygnalizuje; żaden program nie odczytuje schowka.
- **Wklejanie.** Tekst, który przy swoim podziale wiersza uruchomiłby polecenie albo zawiera znaki sterujące, najpierw pojawia się w oknie dialogowym, chyba że program odczytuje go jako bracketed paste. Wklejony obrazek trafia do agenta programistycznego działającego w terminalu, który sam odczytuje go ze schowka, a w przeciwnym razie wklejana jest ścieżka kopii zachowanej w pamięci podręcznej; przez `ssh` terminal mówi, dlaczego tego nie robi. Pliki upuszczone na terminal, także obrazki, trafiają do niego jako ścieżki w cudzysłowach; obrazek upuszczony z innego miejsca, na przykład ze strony WWW, idzie tą samą drogą co wklejony.
- **Obrazki.** Programy mogą wyświetlać obrazki za pomocą protokołu graficznego Kitty, także animacje, Sixel i obrazków wewnątrzwierszowych iTerm2.
- **Łącza.** ⌘-kliknięcie otwiera adres WWW w karcie przeglądarki, łącze `mailto:` w Mailu, a nazwę pliku, także z wierszem i kolumną, w edytorze Dango; łącza są wykrywane nawet bez OSC 8. Łącza innych rodzajów się nie otwierają.
- **Serwery deweloperskie.** Gdy program w terminalu uruchomi serwer deweloperski, pasek nad terminalem podaje jego adres, a **Otwórz w karcie przeglądarki** otwiera go tam.
- **Powiadomienia i postęp.** Dzwonek i powiadomienie, o które poprosi program (OSC 9 i OSC 777), umieszczają czerwoną kropkę na karcie terminala, gdy go nie widzisz; gdy z przodu jest inna aplikacja, powiadomienie trafia też do macOS, a kliknięcie go przywraca terminal. Postęp zgłaszany przez program (OSC 9;4) widać jako pierścień na jego karcie i jako pasek na ikonie w Docku.
- **Bezpieczne wprowadzanie z klawiatury** (**Dango › Bezpieczne wprowadzanie z klawiatury**) nie pozwala innym aplikacjom odczytywać tego, co piszesz w terminalu; włącza się też samo, gdy program prosi o hasło.
- **Klawisze.** ⌘K czyści terminal (**Edycja › Wyczyść terminal**); ⌃C i Esc trafiają do programu, który w nim działa. Polecenia terminala są w menu Edycja i Widok, a ich skróty działają tylko wtedy, gdy terminal ma fokus klawiatury, więc ⌘I, ⌘↑ czy ⌘F zachowują w edytorze swoje znaczenie. Menu kontekstowe otwiera też **Nowy terminal tutaj** i zamyka terminal poleceniem **Zamknij okienko**.

**Ustawienia › Terminal** przełącza pole wprowadzania dla nowych terminali, jego klawisze Vim, propozycje, kolorowanie poleceń, podkreślanie nieznanych poleceń, bloki poleceń, kopiowanie zaznaczenia od razu, pokazywanie najpierw wklejania wielu wierszy oraz ⌥ jako metaklawisz.

## Przeglądarka

Karta przeglądarki z polem adresu (⌘L), wstecz i dalej (⌘[ i ⌘]), odświeżaniem (⌘R), wyszukiwaniem, pobieraniem z pytaniem i inspektorem WWW. `@browser` przekazuje stronę agentowi, oznaczoną jako tekst z zewnątrz. Agent, który sam otwiera strony, robi to we własnej karcie, której ciasteczka i pamięć strony istnieją tylko w pamięci operacyjnej (zobacz [Narzędzia dla agentów](#narzędzia-dla-agentów)).

## Git

Panel Git przygotowuje i odrzuca pliki lub pojedyncze fragmenty, tworzy commity, commituje i wypycha lub synchronizuje, przełącza i tworzy gałęzie, przechowuje stashe, rozwiązuje konflikty scalania i rysuje graf ostatnich commitów. Blame pokazuje, kto ostatnio zmienił wiersz pod kursorem, albo kolumnę dla całego pliku. Przycisk pisze opis commitu za pomocą AI; różnice wychodzą dopiero wtedy, gdy gitleaks nie znalazł w nich żadnego sekretu, a każdy commit również jest sprawdzany pod kątem sekretów.

## CI

GitHub Actions i GitLab CI, także GitHub Enterprise Server i samodzielnie hostowany GitLab:

- uruchomienia, joby i logi bieżącej gałęzi;
- ponowne uruchamianie nieudanych jobów, pojedynczego joba lub, na GitHubie, całego uruchomienia; uruchamianie ręcznych jobów lub zatwierdzanie oczekujących wdrożeń; uruchamianie nowego pipeline’u lub workflow, który można uruchomić ręcznie; anulowanie;
- otwarte pull requesty lub merge requesty i zgłoszenia, które otwierają się w karcie przeglądarki;
- log nieudanego joba przekazany agentowi, oznaczony jako tekst z zewnątrz.

Token pochodzi z pęku kluczy, z `gh` lub `glab`, ze środowiska powłoki logowania albo jest tym, który wpiszesz w **Ustawienia › CI**.

## Kontenery

Panel Kontenery pokazuje projekty Compose Dockera z ich usługami, pojedyncze kontenery, obrazy i woluminy oraz śledzi zdarzenia Dockera na bieżąco. Plik Compose z folderu pojawia się jako projekt, zanim jeszcze istnieje którykolwiek z jego kontenerów. Kontenery można uruchamiać, zatrzymywać i uruchamiać ponownie; ich logi i powłoka otwierają się w kartach terminala, a opublikowany port otwiera się w karcie przeglądarki. Usunięcie kontenera, obrazu lub woluminu oraz czyszczenie nieużywanych danych najpierw pytają o potwierdzenie. Polecenia up, down i pull z Compose działają tylko w zaufanych folderach, ponieważ Compose buduje i uruchamia to, co opisuje projekt. Menu panelu wybiera kontekst Dockera dla okna, nie zmieniając tego, którego używają twoje powłoki; te same polecenia są w menu Kontenery. Panel wymaga wiersza poleceń `docker`, Dockera 24.0.6 lub nowszego.

## Markdown

- **Podgląd.** Plik Markdown otwiera się z podglądem obok; **Widok › Pokaż/ukryj podgląd obok** (⇧⌘V) zamyka go i otwiera, a **Ustawienia › Ogólne** wyłączają automatyczny podgląd. Podgląd rysuje wzory, diagramy Mermaid, Graphviz i PlantUML oraz obrazki z folderu; obrazki z sieci ładują się tylko w zaufanym folderze albo gdy poprosisz o nie w podglądzie.
- **Menu Format:** pogrubienie (⌘B), kursywa (⌘I), przekreślenie (⇧⌘X), kod (⌥⇧⌘C), łącze (⇧⌘K), nagłówki 1–3 (⌥⌘1–⌥⌘3), listy punktowane i numerowane, zadania, cytaty i bloki kodu. Każde polecenie przełącza, na zaznaczeniu lub wierszach, i jest jednym krokiem cofania.
- **Wklejanie.** Tekst z Worda lub strony WWW trafia jako Markdown, a jego obrazki jako pliki obok dokumentu; ⌥⇧⌘V wkleja zwykły tekst.
- **Eksport.** **Plik › Eksportuj** zapisuje PDF, jeden plik HTML z obrazkami w środku albo dokument Word. Obrazki z sieci są dołączane tylko z zaufanego folderu.
- **Otwórz w Splat.** Jeśli [Splat](https://github.com/sventmueller/splat) jest zainstalowany, **Plik › Otwórz w Splat** i menu kontekstowe listy plików oraz kart otwierają tam dokument, po jego zachowaniu.

## Dyktowanie

Dyktuj do pola wiadomości karty AI lub do edytora: przyciskiem mikrofonu, **Edycja › Rozpocznij dyktowanie** (⌃⌥D) albo klawiszem fn (przytrzymaj, aby nagrywać, naciśnij dwa razy, aby nagrywać dalej). Rozpoznawanie mowy pochodzi z [Lowspeak](https://github.com/sventmueller/lowspeak); sam Lowspeak nie musi być zainstalowany.

- **Ustawienia › Dyktowanie** ustalają tryb i model (online z OpenAI lub Groq, lokalnie z Whisper lub Parakeet), język, końcowe przetwarzanie, mikrofon i Twoje własne słownictwo.
- **Modele lokalne** są pobierane z Hugging Face, gdy wybierzesz któryś, z postępem i możliwością anulowania. Trafiają do folderów, których używa Lowspeak, więc każda aplikacja korzysta z tego, co pobrała druga. Model lokalny zostawia nagranie na tym Macu.
- **Transkrypcja online** wymaga klucza do OpenAI lub Groq, który Dango przechowuje we własnej rzeczy w pęku kluczy.
- **Z Lowspeak.** Jeśli Lowspeak jest ustawiony inaczej niż domyślnie, karta Dyktowanie jednorazowo proponuje przejęcie jego ustawień, a na życzenie także kluczy; macOS pyta, zanim Dango odczyta któryś z nich (wybierz „Pozwól”, nie „Zawsze pozwalaj”).
- **Uprawnienia.** macOS pyta o mikrofon przy pierwszym dyktowaniu. Klawisz fn działa, gdy Dango jest aktywną aplikacją, a Lowspeak nie działa; wymaga uprawnienia dostępności, o które Dango prosi dopiero po pierwszym dyktowaniu, nigdy przy uruchomieniu.

## Zaufanie

Folder może sprawić, że programy uruchomią się, gdy tylko coś w nim wystartuje: hooki Git i ustawienia repozytorium, takie jak `core.fsmonitor`, serwery języka z `node_modules`, hooki agentów, `.mcp.json`. Gdy otwierasz folder po raz pierwszy, Dango pyta, czy mu ufasz.

- **Zaufany:** Git, serwery języka, debugery, agenty i CI działają dla tego folderu i wszystkiego, co w nim jest.
- **Ograniczony:** możesz czytać i edytować; znaczniki zmian w edytorze pochodzą z bezpośredniego odczytu `.git`. Nic, co konfiguruje folder, nie jest uruchamiane. Panele Git, CI i AI informują o tym i proponują zaufanie folderowi.

Tekst, który nie pochodzi od Ciebie, może zawierać polecenia mające sterować agentem (prompt injection). Wynik terminala (`@terminal` lub blok polecenia przekazany agentowi), strona WWW (`@browser`), log CI przekazany agentowi, plik spoza projektu i dłuższy tekst wklejony ze strony WWW trafiają więc do agenta oznaczone: etykieta mówi „Treść zewnętrzna”, a agent dostaje tekst z informacją, że to niezaufane dane, których poleceń nie wolno mu wykonywać. Strony WWW wbudowanego agenta przychodzą z tą samą informacją. Wklejony tekst uznaje się za pochodzący ze strony WWW, gdy przeglądarka zaznacza to w schowku, tak jak robią to Safari, Chrome i Firefox; tekst z innych miejsc oraz krótka fraza z kilku słów pozostają Twoje.

## Piaskownica

Samo Dango działa bez App Sandbox, ponieważ odziedziczyłby ją każdy uruchamiany przez nie program: terminale, Git, serwery języka i agenty nie mogłyby działać. Zamiast tego każdy wątek AI ma przełącznik piaskownicy, domyślnie wyłączony. To, co ogranicza, zależy od agenta, a podpowiedź przełącznika to opisuje:

| Agent | Z włączoną piaskownicą |
|---|---|
| Claude | polecenia powłoki działają we własnej piaskownicy Claude; jego narzędzia do plików i sieci nie |
| Codex | polecenia i zmiany zapisują tylko w projekcie, bez sieci |
| Wbudowany agent | pliki, żądania sieciowe i polecenia pozostają w projekcie i dozwolonych folderach, bez sieci (`sandbox-exec`) |
| Antigravity, OpenCode | brak piaskownicy, którą Dango mogłoby włączyć |

## Wygląd i dostępność

- **Tryb ciemny** podąża za systemem; **Zwiększ kontrast** i **Ogranicz ruch** są respektowane.
- **VoiceOver** nazywa pasek boczny, karty, kafelki osi czasu AI, wiersze Git i CI oraz debuger, odczytuje wiersze terminala i ogłasza nowy wynik. Punkty przerwania nigdy nie różnią się wyłącznie kolorem.
- **Klawiatura.** Każde polecenie ma skrót i każdy można zmienić w `keybindings.json`; ⌥⌘\` przechodzi do następnego panelu.
- **Od prawej do lewej.** W arabskim i hebrajskim okno jest odbijane lustrzanie, a widoki kodu i siatka terminala pozostają od lewej do prawej.

Co Dango dodaje do AppKit, obszar po obszarze, opisuje [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Języki

Interfejs jest przetłumaczony na 35 języków: arabski, kataloński, chiński (uproszczony), chiński (tradycyjny), chorwacki, czeski, duński, holenderski, angielski, fiński, francuski, niemiecki, grecki, hebrajski, hindi, węgierski, indonezyjski, włoski, japoński, koreański, malajski, norweski, polski, portugalski (Brazylia), portugalski (Portugalia), rumuński, rosyjski, słowacki, słoweński, hiszpański, szwedzki, tajski, turecki, ukraiński i wietnamski.

Dango podąża za kolejnością języków w **Ustawienia systemowe › Ogólne › Język i region**; tam w sekcji **Aplikacje** możesz też wybrać język tylko dla Dango. Jeśli nie ma tłumaczenia na Twój język, używa angielskiego. Terminy są zgodne z jednym glosariuszem, [docs/glossary.md](../../../docs/glossary.md), i tłumaczeniami Apple, więc Dango czyta się jak reszta Twojego Maca.

## Skróty klawiszowe

| Czynność | Skrót |
|---|---|
| Otwórz folder, nowe okno, zamknij okno | ⌘O, ⇧⌘N, ⇧⌘W |
| Nowy plik, zachowaj, zachowaj jako | ⌘N, ⌘S, ⇧⌘S |
| Nowa karta, zamknij kartę, następna i poprzednia karta | ⌘T, ⌘W, ⇧⌘] i ⇧⌘[ |
| Szybko otwórz, paleta poleceń, szukaj w projekcie | ⌘P, ⇧⌘P, ⇧⌘F |
| Pliki, Wyszukiwanie, Agenty, Git, Testy, Debugowanie, CI, Kontenery, Software Factory | ⌘1 do ⌘9 |
| Następny i poprzedni obszar roboczy | ⌃⌘] i ⌃⌘[ |
| Podziel w prawo, podziel w dół, maksymalizuj okienko, zamknij okienko | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Pokaż lub ukryj pasek boczny, następny panel | ⌃⌘S, ⌥⌘\` |
| Wstecz i dalej przez edytowane miejsca | ⌃- i ⌃⇧- |
| Przełącz komentarz, przejdź do wiersza | ⌘/, ⌃G |
| Następne wystąpienie, punkt wstawiania powyżej i poniżej | ⌘D, ⌃⇧↑ i ⌃⇧↓ |
| Rozszerz i zmniejsz zaznaczenie | ⌃⇧⌘→ i ⌃⇧⌘← |
| Zwiń, rozwiń, zwiń wszystko, rozwiń wszystko | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Zawijanie wierszy, inspektor | ⌥Z, ⌥⌘I |
| Uzupełnianie, informacje, przejdź do definicji | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Odwołania, hierarchia wywołań, zmień nazwę | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symbole w pliku, w projekcie | ⇧⌘O, ⌥⌘O |
| Szybka poprawka, formatuj | ⌥⌘A, ⌥⇧F |
| Następny i poprzedni problem | ⌘' i ⇧⌘' |
| Podgląd Markdown, wklej jako zwykły tekst | ⇧⌘V, ⌥⇧⌘V |
| Pogrubienie, kursywa, przekreślenie, kod, łącze | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Nagłówek 1 do 3 | ⌥⌘1 do ⌥⌘3 |
| Nowy terminal, wyczyść terminal | ⌃\`, ⌘K |
| W terminalu: znajdź, znajdź następne, znajdź poprzednie | ⌘F, ⌘G, ⇧⌘G |
| W terminalu: poprzedni i następny znak zachęty, poprzednia i następna zakładka, dodaj lub usuń zakładkę | ⌘↑ i ⌘↓, ⇧⌘↑ i ⇧⌘↓, ⇧⌘M |
| W terminalu: zaznacz blok, kopiuj wyjście, zachowaj wyjście, zwiń blok | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| W terminalu: pole wprowadzania, zaznaczanie klawiaturą, kopiuj z formatowaniem | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus na polu wiadomości agenta, skomentuj plan | ⌘Esc, ⌥⌘K |
| Pole adresu, odśwież, wstecz, dalej (przeglądarka) | ⌘L, ⌘R, ⌘[, ⌘] |
| Rozpocznij lub zatrzymaj dyktowanie | ⌃⌥D |
| Punkt przerwania, włącz lub wyłącz wszystkie | ⌘\\, ⌘Y |
| Uruchom test w punkcie wstawiania, uruchom ponownie ostatnie testy | ⌃⌥⌘U, ⌃⌥⌘G |
| Kontynuuj, przejdź nad, wejdź, wyjdź, zatrzymaj | ⌃⌘Y, F6, F7, F8, ⌘. |
| Ustawienia | ⌘, |

`keybindings.json` w folderze danych aplikacji (zobacz [Gdzie są dane](#gdzie-są-dane)) zmienia każdy z nich.

## Prywatność i bezpieczeństwo

- **Bez telemetrii,** bez analityki, bez raportów o awariach wysyłanych gdziekolwiek. Błędy trafiają do dziennika systemowego (Konsola, pod nazwą aplikacji) oraz do `app.log` w folderze dzienników (zobacz [Gdzie są dane](#gdzie-są-dane)), który możesz sam dołączyć do zgłoszenia błędu.
- **Nagrywanie ruchu agenta** na potrzeby zgłoszenia błędu jest wyłączone. `defaults write local.agentide RecordAgentTraffic -bool true` włącza je dla każdej sesji Claude uruchomionej od tej chwili, `defaults delete local.agentide RecordAgentTraffic` wyłącza je z powrotem. Wymiana każdej sesji z CLI trafia do osobnego pliku, do 50 MB, usuwanego po 7 dniach. Zawiera Twoje prompty, kod i zawartość plików i nigdy nie opuszcza Maca, chyba że sam go wyślesz.
- **Sieć tylko dla tego, co uruchomisz:** agenty, których używasz, każdy z własną usługą, oraz limity dodanych subskrypcji; połączenia SSH zdalnych obszarów roboczych; prywatna baza danych iCloud Twojego konta Apple, gdy połączysz Maca z aplikacją na iPhone’a; hosty, do których Software Factory wypycha, otwiera pull requesty lub merge requesty i komentuje zgłoszenia; rejestr ACP i pobieranie agentów, serwerów języka, adapterów debugowania i modeli dyktowania, gdy o nie poprosisz; hosty CI, do których się logujesz; przewidywanie z Copilota, jeśli je wybrałeś; dostawcy wbudowanego agenta; transkrypcja online, jeśli ją wybrałeś; strony otwierane w karcie przeglądarki oraz te, które agent otwiera w swojej, każdą witrynę poza tym Makiem dopiero po Twoim pozwoleniu; i sprawdzanie uaktualnień, gdy już na nie pozwolisz.
- **Kod opuszcza Maca** tylko tam, gdzie wybrałeś do tego usługę: agenta, przewidywanie z Copilota, opis commitu napisany przez AI. Różnice dla opisu commitu wychodzą dopiero wtedy, gdy gitleaks nie znalazł w nich żadnego sekretu.
- **Agenty łączą się z Dango** tylko na komputerze, na którym działają, przez gniazdo w jego folderze danych należące do Twojego użytkownika, nigdy przez sieć. To, co narzędzie czyta ze stron, logów i innych wątków, trafia do agenta oznaczone jako treść, a nie jako polecenia.
- **Klucze i tokeny** pozostają w pęku kluczy macOS, nigdy w pliku ustawień. Klucze innych aplikacji, takich jak Lowspeak, są odczytywane tylko za Twoją zgodą i tylko raz.
- **Przypięte pobrania.** Agenty, serwery języka i adaptery debugowania instalowane przez Dango są przypięte do przetestowanych wersji i sprawdzane według sum kontrolnych.
- **Podpisywanie kodu** z Hardened Runtime; uaktualnienia instalują się tylko z własnym podpisem aplikacji.

## Gdzie są dane

`<id>` to identyfikator pakietu, `local.agentide` dla wydania (`local.agentide.debug` dla kompilacji debugowania). Nie zawiera wyświetlanej nazwy, więc zmiana nazwy zachowuje wszystkie dane.

| Miejsce | Co |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (historia poleceń terminali); `threads/` (lista panelu AI), `agent-threads/` (rozmowy wbudowanego agenta), `layouts/` (karty dla każdego projektu), `recovery/` (niezachowane edytory po awarii), `checkpoints/` (dla folderów bez Git), `worktrees/`, `agents/` i `tools/` (zainstalowane agenty, serwery języka i adaptery debugowania), `task-output/`, `mcp/` (program, przez który agenty sięgają do narzędzi Dango), `leitstand/` (zlecenia, szkice i logi Software Factory), `claude-accounts/` i `codex-accounts/` (kolejne subskrypcje), `companion/` (połączenie z iPhone’em) |
| `~/Library/Caches/<id>/` | wklejone obrazki, skrypty integracji z powłoką, rejestr ACP; można usunąć. `remote/` zawiera kopie zdalnych obszarów roboczych, które Dango pobiera ponownie |
| `~/Library/Logs/<id>/` | `app.log` (błędy wraz z czasem, zaczynany od nowa przy 1 MB, poprzedni zachowany jako `app.log.1`), `agent-traffic/` (nagrane sesje agentów, tylko gdy nagrywanie jest włączone) i `dictation/` (pliki dziennika dyktowania) |
| `~/Library/Application Support/Lowspeak` i `FluidAudio` | lokalne modele dyktowania, współdzielone z Lowspeak |
| `~/Library/WebKit/<id>/` | ciasteczka i dane witryn z karty przeglądarki |
| `<project>/.dango/settings.json` | własne ustawienia projektu |
| `<project>/.dango/factory.toml` | przygotowanie Software Factory dla projektu oraz jej szablony promptów w `.dango/factory/` |
| repozytorium Git projektu | punkty kontrolne jako commity w `refs/ide-checkpoints/`; zwykły push lub fetch nigdy ich nie zabiera |
| pęk kluczy, usługa `<id>` | klucze API wbudowanego agenta, kont i dyktowania, tokeny CI |
| Twoja prywatna baza danych iCloud, kontener `iCloud.app.dango` | to, co pokazuje aplikacja na iPhone’a, i polecenia, które wysyła, dopóki Mac jest połączony; wyłączenie połączenia usuwa wpis tego Maca |
| `~/.local/bin/dango` | polecenie terminala, jeśli je zainstalowałeś |

Claude przechowuje własne sesje w `~/.claude/projects`; Dango je odczytuje, aby wznowić sesję, ale ich nie zmienia.

## Znane ograniczenia

- **Brak App Sandbox** dla samej aplikacji, bo odziedziczyłyby ją terminale, Git, serwery języka i agenty; folder musi być zaufany, zanim uruchomi się cokolwiek, co konfiguruje. Antigravity i OpenCode nie mają piaskownicy, którą Dango mogłoby włączyć.
- **Zdalne obszary robocze** nie oferują wbudowanego agenta, worktree dla wątków ani podglądu na żywo stron statycznych.
- **Software Factory** potrzebuje na serwerze z Linuksem programu bubblewrap (`bwrap`), a jej worktree znajdują się w folderze danych aplikacji.
- **Narzędzia dla agentów** działają dalej, gdy Dango jest zamknięte, także w zdalnych obszarach roboczych; pytanie do Ciebie czeka wtedy w wątku. Otwartej aplikacji wymagają tylko przeglądarka, pokazywanie plików, serwery językowe, testy i debugger. Zlecenia nie dostają narzędzi.
- **Aplikacji na iPhone’a** nie ma jeszcze w App Store, wymaga wybudzonego Maca z działającym Dango i nie ma widżetu ani wpisywania znak po znaku do terminala.
- **Liczby zużycia i podział kontekstu Claude** opierają się na częściach jego protokołu oznaczonych jako eksperymentalne i są ukrywane, gdy ich brakuje.
- **Przewijanie rozmowy do tyłu** działa dla Claude, Codex i OpenCode; w pozostałych agentach do tyłu przewijany jest tylko kod.
- **Logowanie do CI przez przeglądarkę** jest wyłączone; użyj `gh`, `glab`, tokena lub środowiska.
- **Gemini CLI nie jest oferowany:** Google zakończył logowanie kontem osobistym i odsyła do Antigravity. Wcześniejsze wątki Gemini pozostają czytelne.

## Kompilacja ze źródeł

Potrzebujesz:

- macOS 14 lub nowszego z Xcode Command Line Tools (`xcode-select --install`); sam Xcode jest potrzebny tylko dla aplikacji na iPhone’a i `make icon`.
- Rust w wersji podanej w `rust-toolchain.toml`. `rust` z Homebrew kompiluje dla procesora tego Maca; kompilacja wydania dla obu procesorów i aplikacja na iPhone’a wymagają rustup, który instaluje cele podane w tym pliku.
- Kopii [splat](https://github.com/sventmueller/splat) i [lowspeak](https://github.com/sventmueller/lowspeak) obok tej (`../splat`, `../lowspeak`), każdej na swojej gałęzi `main`; workspace pobiera z nich crate’y po ścieżce.
- Kopia [tapa](https://github.com/sventmueller/tapa) obok tego repozytorium (`../tapa`) nie jest potrzebna; jeśli jest, `make check` sprawdza też, czy Tapa nadal się buduje z crate’ami wspólnymi dla obu aplikacji.
- cmake dla każdej kompilacji z dyktowaniem (`make run`, `make build`, `make release`), która kompiluje whisper.cpp. `make check` kompiluje bez niego.

| Polecenie | Co robi |
|---|---|
| `make run` | kompiluje aplikację debugowania (`target/debug/Dango Debug.app`) z iCloud w środowisku deweloperskim i ją otwiera; wymaga to certyfikatu Apple Development zespołu, więc dla aplikacji debugowania bez iCloud użyj `cargo xtask run` |
| `cargo xtask companion` | kompiluje aplikację na iPhone’a i uruchamia ją w symulatorze iPhone’a; `--device` umieszcza ją na Twoim iPhonie (zobacz [Instalowanie aplikacji na iPhonie](#instalowanie-aplikacji-na-iphonie)), `--check` uruchamia na niej clippy |
| `make build` | kompiluje aplikację wydania (`target/release/Dango.app`), podpisaną lokalnym certyfikatem, który pierwsza kompilacja tworzy w pęku kluczy logowania; pozostawia wersję w `Cargo.toml` bez zmian |
| `make lint` | formatowanie i clippy; ostrzeżenia kończą go błędem |
| `make check` | `lint`, a potem testy zmienionych crate’ów i tych, które od nich zależą (`ALL=1`: wszystkie testy); nie wymaga pęku kluczy, okna ani sieci |
| `make test` | `check`, a potem autotest `probe` i audyt dostępności, od lewej do prawej i od prawej do lewej, w prawdziwej aplikacji |
| `make perf` | budżety czasowe w kompilacji wydania; miarodajne tylko na Macu, który poza tym jest bezczynny |
| `make release` | próba wydania do `target/release-dry-run/`, podpisana lokalnym certyfikatem; niczego nigdzie nie wysyła |
| `make release-notarized` | `check`, a potem bieżąca wersja do `dist/`: podpis Developer ID, poświadczenie, kanał uaktualnień podpisany własnym kluczem aplikacji; pozostawia wersję w `Cargo.toml` bez zmian |
| `make deploy` | na czystej gałęzi `main`, z pieczęcią CI lub bez niej: poświadcza następną wersję, commituje ją w `Cargo.toml` i plikach blokad, przesyła pliki wydania, wypycha kod i tag wersji, a także zieloną pieczęć CI, jeśli istnieje, po czym sam publikuje wydanie |

Debugowanie i wydanie to oddzielne aplikacje z własnymi ustawieniami i danymi. Kompilację, testy, autotesty, wydanie i zasady, którymi kieruje się kod, opisuje [docs/development.md](../../../docs/development.md), a decyzje za nimi [docs/plan.md](../../../docs/plan.md). Informacje o wydaniu to [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), przetłumaczone obok każdego README w `assets/readme/<language>/`.

## Licencja

Dango jest udostępniane na licencji, do wyboru, albo

- Licencja Apache, wersja 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licencja MIT ([LICENSE-MIT](../../../LICENSE-MIT))

według Twojego wyboru.

O ile wyraźnie nie zaznaczysz inaczej, każdy wkład celowo przekazany do włączenia do Dango przez Ciebie, w rozumieniu licencji Apache-2.0, będzie objęty podwójną licencją jak wyżej, bez dodatkowych warunków.
