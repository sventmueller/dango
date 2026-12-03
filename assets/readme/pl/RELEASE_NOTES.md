## Zdalne obszary robocze
- „Zdalny komputer…” pod „+” w panelu Obszary robocze otwiera obszar roboczy na innej maszynie przez SSH, obok twoich folderów. Terminale i agenci AI działają tam; jego wiersz pokazuje konto, folder i połączenie, a menu kontekstowe oferuje „Połącz ponownie”, „Odłącz” i „Edytuj połączenie…”. Po ponownym uruchomieniu łączy się znowu.
- Lista plików, wyszukiwanie, „Szybko otwórz” i podgląd działają na kopii plików tylko do odczytu, która podąża za serwerem. Zachowywanie, tworzenie, zmiana nazwy i usuwanie odbywają się na serwerze.
- Git działa na serwerze: stan, przygotowanie, commit, odrzucanie, stash i push, ze znacznikami zmian w edytorze.
- Serwery języka działają na tym Macu na kopii, nie uruchamiając niczego, co konfiguruje projekt. Testy, Prettier, Docker, przekierowane porty, CI i punkty kontrolne działają na serwerze, gdy tylko wybierzesz „Uruchom na serwerze”.
- Debuger uruchamia swój adapter na serwerze dla Go, Node.js, Pythona i Rusta (Rust potrzebuje tam LLDB); punkty przerwania ustawia się i osiąga w plikach kopii.

## Obszary robocze
- Kropka obszaru roboczego w panelu Obszary robocze od razu podąża za jego agentami.
