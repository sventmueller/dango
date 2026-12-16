## Obszary robocze na serwerach
- Każdy obszar roboczy znajduje się teraz na dokładnie jednym serwerze, własnym serwerze Twojego Maca lub hoście z Linuksem, a każdy klient pokazuje listę tego serwera: połącz aplikację na Maca lub aplikację na iPhone’a z serwerem, a jego obszary robocze będą tam, bez ponownego dodawania.
- Zarówno aplikacja na Maca, jak i aplikacja na iPhone’a tworzą i usuwają obszary robocze na serwerze. Usunięcie obszaru roboczego nigdy nie usuwa jego folderu; jeśli wciąż działają w nim terminale lub agenty, Dango je wymienia i pyta, zanim je zatrzyma.
- Dodanie serwera i utworzenie obszaru roboczego to teraz osobne kroki, więc serwer może zacząć pusty. Na iPhonie nowy obszar roboczy wybiera folder w folderze domowym serwera, może utworzyć nowy i prosi o Face ID lub kod, zanim uzna go za zaufany.
- Na Linuksie `ide-server workspace list|add|remove|rename|trust` robi to samo z wiersza poleceń.
- Istniejące obszary robocze, zaufane foldery i układy okien są przenoszone przy pierwszym uruchomieniu.
- Na pasku bocznym zdalny obszar roboczy zamiast przełącznika połączenia pokazuje swój adres jako `ssh://account:folder`, na pomarańczowo, gdy jest rozłączony, i na czerwono, gdy połączenie się nie powiodło; Połącz ponownie, Rozłącz i Edytuj połączenie są w jego menu kontekstowym.

## iPhone
- Pliki PDF, zdjęcia, dokumenty Office i inne pliki, których podgląd pokazuje iPhone, znów się otwierają w obszarach roboczych na serwerze, do którego iPhone dociera bezpośrednio; wcześniej docierały tylko przez iCloud, którego serwer z Linuksem nie używa.

## Agenty
- Po każdej turze wbudowanego agenta Dango karta AI pokazuje „Zmienione pliki: N · Recenzja”: zachowaj lub odrzuć każdą zmianę, cofnij odrzucenie i edytuj fragment w miejscu dwukrotnym kliknięciem.
- Agent Dango nie może już zapisywać w `.git` ani czytać zapisanych danych logowania, nawet przy wszystkich udzielonych zgodach, i odmawia poleceń, które usunęłyby Twój folder domowy, projekt lub dysk.
- Polecenie powłoki agenta Dango może poprosić o dostęp do sieci lub dodatkowe zapisywalne foldery dla tego jednego polecenia; zezwalasz raz, dla wątku albo wcale.
- Agent Dango edytuje bardziej niezawodnie: kilka zamian w jednym kroku, tolerancyjne dopasowanie wcięć i jasny błąd, gdy plik zmienił się od czasu odczytu. Znajduje też definicje i odwołania, zmienia nazwy symboli i stosuje akcje kodu za pośrednictwem serwerów języka.
- Sprawdzono z Claude Code 2.1.348 i Codex 0.178.0.

## Edytor
- Margines pokazuje przygotowane i nieprzygotowane zmiany w dwóch odcieniach, a jego okienko przygotowuje zmianę, cofa jej przygotowanie lub ją przywraca.
- Nowy panel Problemy zbiera diagnostykę serwerów języka i błędy znalezione w wyjściu terminala, według plików, z filtrowaniem według ważności i źródła.
- Wystąpienia symbolu pod kursorem są wyróżniane, odczyty i zapisy w dwóch odcieniach, a nad definicjami pojawiają się code lens.
- Zmiana nazwy pliku w drzewie plików aktualizuje importy, które się do niego odwołują, jeśli serwer języka to obsługuje.
- Kopiuj łącze do bieżącego wiersza lub do commitu dla GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps i sourcehut.
- Tryb Vim zna funkcje, klasy, komentarze i wcięcia jako obiekty tekstowe.
- Własne zadania ze zmiennymi z `tasks.json` w projekcie lub dla wszystkich projektów, z poleceniami Uruchom zadanie i Uruchom ponownie ostatnie zadanie; można zaimportować `.vscode/tasks.json`.
- Debuger zmienia zmienne podczas wstrzymania i uzupełnia dane wejściowe w swojej konsoli, jeśli adapter to obsługuje.

## Git
- Push, pull i fetch proszą o hasło lub frazę hasła w arkuszu, gdy Git ich potrzebuje, i mogą przechować hasło HTTPS w pęku kluczy.
- Gdy zmieniło się mniej niż 500 plików, Git odczytuje stan tylko tych plików, dzięki czemu duże repozytoria pozostają responsywne.

## Projekty
- W zaufanych folderach Dango wczytuje środowisko `direnv` (`.envrc`) i `mise` (`mise.toml`) dla terminali, zadań i serwerów języka.
- Gdy nie jest zainstalowany odpowiedni Node, Dango proponuje pobranie zweryfikowanej wersji LTS dla serwerów języka JavaScript i TypeScript oraz debugera.

## Niezawodność
- Dango zauważa, gdy się zawiesza lub nieoczekiwanie zakończyło działanie, zapisuje to w swoim logu i przy następnym uruchomieniu proponuje raport; wszystko zostaje na Twoim Macu.
- Zamykanie nie czeka już za komunikatem o błędzie dotyczącym obszaru roboczego, który pojawia się, gdy Dango się zamyka.
- Cofnięcie zmiany nazwy w kilku plikach zaraz po niej przywraca również pliki, które nie są otwarte.
- Terminal nie przestaje już rysować, gdy kilka okien prosi o swoją czcionkę w tym samym momencie.
- Polecenia o zmienionych nazwach we własnych skrótach klawiszowych są przenoszone automatycznie.
- Po otwarciu pliku podwójnym kliknięciem w drzewie plików następne kliknięcie już nie ginie: karty plików PDF, dokumentów Word i archiwów znów zamykają się pierwszym kliknięciem przycisku zamykania.
