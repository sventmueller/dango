## Edytor
- Tekst wpisany podczas zachowywania pliku nie może już przepaść po awarii: kopia przywracania jest usuwana dopiero wtedy, gdy dokument jest naprawdę zachowany, a starsze zadanie kopiowania nie może ani usunąć nowszej kopii, ani przywrócić usuniętej.
- Zachowywanie zawsze dobiega końca: gdy dysk jest zajęty lub niedostępny, Dango ponawia próbę przez ograniczony czas bez zawieszania się, potem podaje przyczynę i zostawia niezachowane zmiany w edytorze, zamiast się zawiesić albo zgłosić powodzenie.
- Otwieranie i zachowywanie plików ma pierwszeństwo przed podglądami i pracami porządkowymi w tle, więc wolny podgląd Markdown ani zajęty folder nie wstrzymują już ⌘S; ustawienia i układy okien nie są już zapisywane w wątku głównym, gdy dysk jest zajęty.
- Idź do definicji, Znajdź użycia i lista symboli przygotowują wyniki poza wątkiem głównym, odczytują każdy wiersz bezpośrednio zamiast ponownie czytać plik i pomijają odpowiedzi, które przychodzą po tym, jak coś wpiszesz lub przełączysz kartę.
- Po zaakceptowaniu propozycji przewidywania zastępowana jest tylko zmieniona część dokumentu, a sprawdzanie sekretów przed wysłaniem tekstu do zewnętrznego dostawcy dotyczy teraz dokładnie wysyłanego tekstu, nawet gdy plik zostanie ponownie otwarty z inną zawartością.

## Agenty
- Dołączanie plików do wiadomości nie odczytuje ich już w wątku głównym; duże pliki i fragmenty wierszy są czytane tylko w potrzebnym zakresie, a załączniki zachowują kolejność bez względu na to, ile trwa każdy z nich.
- Klucze API są odczytywane z pęku kluczy w chwili użycia, zamiast pozostawać w pamięci przez całą sesję, potem są usuwane z pamięci i pomijane w danych diagnostycznych.
- Dango śledzi, ile pamięci zajmują jego terminale, edytory, przebiegi agentów i obrazy, a przy braku pamięci zwalnia dane kart, których od jakiegoś czasu nie widać, nie ruszając historii, przewijania wstecz, zaznaczeń ani niezachowanego tekstu.

## Bezpieczeństwo
- Zaufanie do projektu podąża teraz za folderem, na który wskazuje łącze: łącze przeniesione do innego folderu jest sprawdzane ponownie, a nieczytelny plik zaufania blokuje zmiany, zamiast zostać nadpisany.

## Dango Server
- Zapytania do agentów zawsze dostają odpowiedź: nieudane uruchomienie, awaria w trakcie zapytania lub utrata połączenia kończą oczekujące zapytania z jasną przyczyną, nowy proces przejmuje pracę i żadne polecenie nie wykonuje się dwa razy; kolejka ma ograniczony rozmiar i zawsze zostawia miejsce na zatrzymanie sesji.

## iPhone
- Wątek uznawany jest za pracujący, dopóki działają jego agenty w tle, również po zakończeniu jego własnej odpowiedzi.
- Uruchomienia i joby CI, które pominięto, anulowano lub zakończono bez wyniku, są pokazywane jako takie na szaro, a nie jako udane, a pominięty job informuje, że nie ma logu, zamiast twierdzić, że repozytorium nie istnieje.
- Wersje robocze Software Factory można wyświetlać, edytować, uruchamiać i odrzucać na iPhonie; otwarta karta wersji roboczej przejmuje zmiany z iPhone’a, a iPhone łączy się z ponownie uruchomionym serwerem zamiast z nieaktualnym.
