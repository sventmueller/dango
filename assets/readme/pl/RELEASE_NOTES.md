## Edytor
- Bardzo duże pliki otwierają się przy znacznie mniejszym zużyciu pamięci: plik o rozmiarze 100 MB zajmuje teraz około 300 MB zamiast ponad 540 MB.
- Pliki mające więcej niż około 600 000 wierszy pokazują wszystkie swoje wiersze; dotąd edytor pozostawał niżej pusty, a skok na koniec nic nie pokazywał.
- Pisanie w długim pliku z serwerem języka już się nie zacina: edytor ponownie koloruje ekran tylko wtedy, gdy diagnostyka serwera faktycznie się zmienia, a nie po każdym naciśnięciu klawisza.
- Każde naciśnięcie klawisza kosztuje mniej, także przy dużej ilości diagnostyki na końcach wierszy.
- W pliku Python zwijanie działa od razu po otwarciu, według wcięć, dopóki struktura pliku nie zostanie odczytana.

## Agenty
- Zatrzymanie sesji Claude, która nad niczym nie pracuje, nie zgłasza już błędu.
