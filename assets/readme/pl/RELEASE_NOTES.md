## Edytor
- Paleta poleceń (⇧⌘P) wyświetla każde polecenie z paska menu wraz ze skrótem i ścieżką w menu i wykonuje je tak samo jak menu.
- „Rozszerz zaznaczenie” (⌃⇧⌘→) i „Zmniejsz zaznaczenie” (⌃⇧⌘←) krok po kroku rozszerzają zaznaczenie na otaczający kod i ponownie je zmniejszają. Zwijanie, konspekt, ścieżka nawigacji i przyklejone przewijanie działają teraz także bez serwera języka dla Rust, Go, TypeScript, JavaScript, Python i JSON.
- Przy kilku kursorach akcent wpisany klawiszem martwym lub wybrany z menu przytrzymanego klawisza trafia do każdego kursora, a kursor dodany powyżej lub poniżej ląduje tam, gdzie przeniósłby go klawisz strzałki, także obok emoji i w zawiniętych wierszach.
- Pliki o rozmiarze 20 MB i większe oraz pliki z wierszem dłuższym niż 10 000 znaków, takie jak zminifikowane bundle, otwierają się tylko do odczytu, bez kolorów, zwijania i serwera języka, z komunikatem nad tekstem.
- Pisanie w bardzo dużych plikach jest szybsze: w pliku o rozmiarze 10 MB każdy klawisz pojawia się w ciągu około 11 ms.
- TypeScript i JavaScript pokazują wskazówki w tekście dla nazw i typów parametrów.
- Tagi kompilacji Go ustawione jako `goBuildTags` w pliku `.dango/settings.json` projektu docierają do gopls, dzięki czemu pliki z ograniczeniami kompilacji dostają swoje błędy i uzupełnienia.

## Zmiany z zewnątrz
- Checkout w Git lub agent, który zmienia wiele plików naraz, nie blokuje już aplikacji.
- Otwarte pliki w folderach, których lista plików nigdy nie rozwinęła, od razu nadążają za zmianą na dysku, a nie dopiero wtedy, gdy Dango przejdzie na pierwszy plan.
- Edytor bez niezachowanych zmian zachowuje kursor, wiersz na górze ekranu i historię cofania, gdy agent przepisuje jego plik.
- Zmianę nazwy w kilku plikach cofa się we wszystkich jednym ⌘Z, także w plikach, których nie pokazuje żaden edytor, o ile żaden z nich od tego czasu się nie zmienił.

## Pasek narzędzi
- Przycisk gałęzi ma stałą szerokość, więc przełączanie gałęzi nie powoduje już szarpania paska narzędzi; długie nazwy gałęzi są skracane.
