## Edytor
- Prettier zmienia tekst tylko wtedy, gdy przeczytał cały plik i odpowiedział w całości; w przeciwnym razie tekst zostaje bez zmian, a Dango podaje powód. Formatowanie jest obliczane w tle i stosowane jako jeden krok cofania, a to, co w międzyczasie wpiszesz, nigdy nie zostaje nadpisane.
- Formatowanie dużego pliku i cofanie zmiany nazwy w wielu plikach zajmują znacznie mniej pamięci: formatowanie pliku o rozmiarze 6 MB wymaga w szczycie mniej więcej o jedną trzecią mniej.
- Diagnostyka, kolory semantyczne i konspekt nadążają za pisaniem na początku dużego pliku bez przesuwania każdego znacznika z osobna.
- Zastępowanie w projekcie i zmiany serwerów języka w wielu plikach wyszukują swoje pliki poza wątkiem głównym i przed zastosowaniem ponownie sprawdzają, czy każdy plik jest niezmieniony, a jego folder nadal zaufany, dzięki czemu możesz dalej pisać, a niezachowane zmiany zostają zachowane.

## Agenty i terminale
- Gdy agent przesyła strumieniowo odpowiedź, terminal wypisuje dane i napływa diagnostyka, pisanie i kliknięcia mają pierwszeństwo; aktualizacje w tle czekają najwyżej kilka klatek i nadal posuwają się naprzód.
- Zamknięte edytory, karty AI i terminale od razu zwalniają pamięć, a osie czasu agentów i tryb kopiowania terminala nie przechowują już drugiej kopii tego, co pokazują.

## Docker, Git i Prettier
- Ucięte wyjście lub wyjście większe niż jego limit liczy się jako błąd, a nie częściowy sukces, a program, który trzyma swoje wyjście otwarte, zostaje zatrzymany po upływie swojego terminu.

## Ustawienia
- Zmienione ustawienie obowiązuje, gdy tylko zostanie zachowane; jeśli zachowanie się nie powiedzie, wszędzie pozostaje poprzednia wartość.

## Dango Server
- Wiadomości między Dango a serwerem oraz wyjście terminali są ograniczone nie tylko liczbą, ale i rozmiarem, więc wolne połączenie nie może zapełnić pamięci, a zatrzymanie sesji zawsze dociera.
- Dla każdego rodzaju zapytania wyraźnie ustalono, czy może ono przyjść przez sieć.

## iPhone
- Na prośby o uprawnienia z sesji Claude można odpowiadać na iPhonie każdą opcją, którą oferuje karta, na przykład pozwolić na polecenie przez całą sesję, także zanim agent nada swojej sesji nazwę.
