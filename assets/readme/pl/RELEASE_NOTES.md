## Edytor
- Shift-Tab zmniejsza o jeden poziom wcięcie wierszy, których dotyczy, zachowuje zaznaczenie całych wierszy i jest jednym krokiem cofania, tak jak Tab; puste wiersze w zaznaczeniu pozostają bez zmian, więc Shift-Tab odwraca działanie Tab.
- Enter dodaje wcięcie po słowach otwierających blok, a słowa, które go zamykają, wracają do głębokości jego początku; w Pythonie wiersz po `return`, `pass`, `raise`, `break` lub `continue` cofa się o jeden poziom.
- CSS, SCSS i Less są kolorowane w pełni: selektory, właściwości, wartości, jednostki i reguły @, takie jak `@font-face`. Lua bierze kolory od swojego serwera języka tam, gdzie nie koloruje go żaden lekser.
- Formatowanie serwerem języka lub Prettierem projektu pozostawia kursor i zaznaczenie przy znakach, których nie zmienia, i zachowuje znak końca wiersza na końcu pliku; „Formatuj dokument” i „Zmień nazwę” są dostępne tylko tam, gdzie potrafi to serwer lub Prettier.
- Plik otwiera się z kursorem na początku; plik Latin-1 informuje, dlaczego otwiera się tylko do odczytu; pasek pliku zmienionego lub usuniętego poza Dango trzyma swoje przyciski przy prawej krawędzi.
- Pisanie przy kilku kursorach cofa się tak jak pisanie przy jednym, podwójna spacja w kodzie nie zamienia się już w kropkę, a ⌥⇧F formatuje dokument zamiast wpisywać „Ï”.
- Blame na końcu wiersza pojawia się, gdy tylko kursor tam trafi, a nie dopiero po edycji wiersza, a w trybie ograniczonym kolory składni pojawiają się od razu.
- Podgląd Markdown pokazuje cały dokument po „Idź do definicji”, a nie tylko jego nagłówek.

## Serwery języka
- Informacje po najechaniu pokazują kod, nagłówki, wyróżnienia i znaki HTML jako takie, bez grawisów, gwiazdek czy `&lt;`; kliknięcie słowa pod otwartym dymkiem umieszcza kursor, a dymek znika, gdy cofnięcie zmienia jego tekst.
- Komunikat o błędzie pojawia się, gdy wskaźnik zatrzyma się na problemie, a nie dopiero po przejściu do niego.
- Pomoc dla sygnatur otwiera się, gdy uzupełnienie zostawia kursor wewnątrz wywołania, podąża za kursorem, gdy wskazówka w tekście przed nim zmienia szerokość, pokazuje dokumentację jako sformatowany tekst, nadąża, gdy piszesz szybciej, niż serwer odpowiada, i działa w Javie.
- Listy uzupełnień zamykają się, gdy kursor przesunie się gdzie indziej, a plik z dwoma serwerami, taki jak CSS z Emmetem, pokazuje wpisy drugiego serwera, gdy pierwszy nie ma żadnych. Uzupełnienia Lua wstawiają swoje nawiasy i symbole zastępcze, a Lua pokazuje wskazówki w tekście.
- Szybkie poprawki pomijają refaktoryzacje, które serwer wyłącza; poprawki serwera CSS dają się zastosować; zmiana nazwy z gopls i clangd dociera do plików, których nie ma otwartych żaden edytor, także za drugim razem.
- „Szybko otwórz” znajduje symbole z `#`, gdy działa serwer edytora, przechodzi do `file:line`, znajduje pliki śledzone przez Git, choć obejmuje je reguła ignorowania, i otwiera wybrany symbol z zaznaczoną nazwą; „Wstecz” po „Idź do definicji” do nowo otwartego pliku zajmuje jeden krok.
- Pasek stanu proponuje instalację brakującego głównego serwera HTML i CSS zamiast drugiego.

## Uruchamianie, testy i debugowanie
- Wyjście testów z go test i nextest czyta się jako tekst, a „Wyjście przebiegu testów” otwiera się na początku; test zatrzymany przez użytkownika nie liczy się już jako nieudany.
- „Znajdź testy” z nextest wyświetla testy; folder bez narzędzia testowego lub z narzędziem, które nie potrafi utworzyć listy (Python bez pytest), mówi dlaczego, zamiast pokazywać pusty panel; po samym utworzeniu listy panel mówi „Nie uruchomiono jeszcze testów”.
- „Debuguj test” buduje program testowy Rust z pakietu, w którym jest test, i zatrzymuje nieudany test Pythona raz, a nie ponownie przy wyjściu z pytest.
- Debuger zatrzymuje się przy panic w Rust z aktualnymi toolchainami, pokazuje wyjście programów Go, oddziela komunikaty adaptera od wyjścia programu i pozostaje responsywny przy 200 000 wierszach wyjścia.
- Dwie zmienne o tej samej nazwie mają każda własny wiersz; brakujący adapter debugowania podaje język; zmieniony `launch.json` od razu pojawia się w menu, a wybrana konfiguracja jest widoczna w swoim menu.
- Ikona testu na marginesie nie jest już przycięta, a kliknięcie jej uruchamia test zamiast ustawiać punkt przerwania.

## Agenty
- Panel agentów mówi „Brak jeszcze sesji” i proponuje sposób jej rozpoczęcia, dopóki folder nie ma żadnej.
- Po przewinięciu do tyłu pojedynczy plik jest opisany jako „Przywrócono 1 plik”, rozmowa pojawia się raz pod „Kontynuuj”, błąd OpenCode pojawia się raz, a przewinięta do tyłu karta Codex lub OpenCode wraca po ponownym uruchomieniu z własnym agentem.
- Wznowiona sesja Claude zachowuje własny czas każdego wpisu; sesja Claude ze zmienioną nazwą i zarchiwizowana, ale otwarta karta AI wracają po ponownych uruchomieniach; nieudany start Claude pokazuje swój błąd raz.
- Pole wprowadzania AI przejmuje po zmianie karty bieżące zaznaczenie edytora, a błąd OpenCode nie proponuje już zalogowania się do Claude.
- W karcie Claude /mcp otwiera nakładkę MCP, a samo /config otwiera ustawienia; długie nazwy w nakładkach agentów są zawijane, zamiast być ucinane.

## Software Factory
- Pasek stacji zlecenia jest tak szeroki jak jego stacje, liczy stację „Akceptacja” jako osiągniętą po zaakceptowaniu, a jego „9 min temu” liczy dalej, gdy żadne zlecenie nie działa.
- Formularz „Nowe zlecenie” mieści się w oknie bez jego poszerzania, pokazuje na szaro, czego jeszcze brakuje, dopóki czegoś nie wpiszesz, a jego puste pole „Polecenie kontrolne” zachowuje to, co wpisujesz.
- Przyciski rankingu są aktywne tylko tam, gdzie coś robią, a przycisk potwierdzenia przygotowania wygląda jak główna akcja dopiero wtedy, gdy coś robi.

## Pliki, karty i okna
- Panel Pliki mówi „Nie znaleziono folderu”, gdy nazwa otwartego folderu zostanie zmieniona lub folder zostanie usunięty, i wyświetla go ponownie, gdy wróci; folder bez prawa odczytu to zgłasza; podwójne kliknięcie zostawia plik w jego własnej karcie.
- Kliknięcia na pasku kart trafiają w kartę pod wskaźnikiem po ponownym uruchomieniu z przywróconymi obszarami roboczymi lub po otwarciu pliku w obszarze roboczym w tle, a karty zachowują swoje ikony; karta w tle pokazuje niezachowane zmiany.
- Nowa karta z „+” otwiera się tam, gdzie okno stoi teraz; „Złącz wszystkie okna” łączy każde okno z jego zawartością; ⌘W zamyka ustawienia i okno rejestru ACP.
- Obszary robocze przywrócone przy uruchomieniu zachowują kolejność kart i przywracają karty obrazów, PDF i rysunków; pytanie o zaufanie obszaru roboczego w tle czeka, aż ten przejdzie na pierwszy plan.
- Zastępowanie w projekcie dociera do plików, których przywrócona karta nie była jeszcze pokazana, a paleta poleceń otwiera się w bieżącej karcie przed paskiem bocznym i inspektorem.

## Terminal i Git
- „⋯ ukryte wiersze: 3” zwiniętego bloku rozwija się po kliknięciu, a pasek bloku polecenia nie zasłania już polecenia.
- Po odrzuconej zmianie gałęzi panel Git pokazuje bieżącą gałąź; cofnięcie komunikatu commitu napisanego przez AI usuwa także jego notatkę.

## Ustawienia
- Ceny i budżety pokazują się z przecinkiem dziesiętnym tam, gdzie używa go ustawiony region; otwarte okno ustawień od razu pokazuje zmiany wprowadzone na innym Macu, w menu lub na pasku bocznym.
- „Zachowane reguły Claude” pokazuje kolumnę „Dotyczy” w całości.

## Aplikacja
- Ponowne otwarcie Dango tuż po jego zakończeniu uruchamia aplikację, zamiast pokazywać okno, które natychmiast znika; zakończenie nie zgłasza już końca połączenia zdalnego obszaru roboczego, a okno dialogowe niezachowanych zmian podaje nazwę pojedynczego pliku i mówi „Zachowaj”.
- Po zaufaniu folderowi pasek stanu nie mówi już, że propozycje działają tylko w zaufanych folderach.
- Okno połączenia zdalnego mówi, że Git, testy, kontenery i debuger działają na serwerze, gdy tylko na to pozwolisz, a panel Kontenery na bieżąco aktualizuje wiek kontenera.
- Teksty angielskie piszą „…” bez spacji przed nim, tak jak macOS, a w językach pisanych od prawej do lewej strzałki drzewa plików i wyszukiwania wskazują właściwy kierunek.
- JSON jest odczytywany przez serde_json 1.0.157, który usuwa dwie opublikowane luki w zabezpieczeniach przy parsowaniu niezaufanych danych wejściowych.
