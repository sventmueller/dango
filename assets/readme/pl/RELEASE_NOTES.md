## Software Factory
- „Nowe zlecenie…” otwiera kartę wersji roboczej zamiast małego arkusza. Cel opisujesz w tym samym polu tekstowym co w karcie AI, z Markdownem, i możesz przeciągać lub wklejać pliki, obrazy i tekst; aplikacja przechowuje ich kopie razem ze zleceniem i przed startem sprawdza załączniki tekstowe pod kątem sekretów.
- Przebieg wybierasz sam: przy „Z planowaniem” planista najpierw pisze specyfikację, „Bezpośrednio” od razu zaczyna budowanie.
- Z planowaniem planista może zadawać ci pytania, na które odpowiadasz w karcie, albo podzielić duży cel na dwa do ośmiu zleceń częściowych. Przed ich utworzeniem możesz je scalić, odrzucić lub skomentować; zlecenie częściowe zależne od innego czeka, aż tamto zostanie przejęte, a potem startuje od nowego stanu.
- Karta zlecenia pokazuje, co dzieje się teraz: turę, czas, koszt i ostatnie wywołania narzędzi. Pytania wykonawcy pokazują swój tekst z polem odpowiedzi, prośby o uprawnienia pokazują polecenie z „Pozwól” i „Nie pozwalaj”.
- Diff przeglądasz w samej karcie: akceptujesz lub odrzucasz każdy fragment, oznaczasz pliki jako przejrzane i widzisz ustalenia recenzenta obok ich fragmentu.
- Raport z kontroli ma dwa poziomy: najpierw kryteria, zaliczone kontrole i koszt, wszystko inne pod „Szczegóły”.
- Projekt bez potwierdzonych poleceń kontrolnych zaczyna się od przygotowania, które je wykrywa, pozwala wybrać, co ma być także skopiowane, i wykonuje przebieg próbny we własnym worktree; dopiero zielony przebieg próbny potwierdza przygotowanie.
- Jaśniejsze nazwy: „Raport z kontroli”, „Kontrole”, „Dozwolone ścieżki” i „Pomocnik”. Pusty przegląd objaśnia cztery kroki zlecenia.

## Karta AI
- W kartach Claude subagent lub polecenie powłoki działające dłużej niż 10 sekund przechodzi w tło, więc rozmowa toczy się dalej, gdy pracuje.
- Odnośnik do pracy w tle pojawia się tylko w kartach Claude, jedynych, w których coś robi.
- Polecenie Codex odrzucone przez piaskownicę jest teraz pokazywane jako osobna karta polecenia, także gdy Codex uruchomił je ze skryptu.
- Przy subskrypcji Claude wyczyszczona rozmowa nie pokazuje już kosztów w dolarach.

## Obszary robocze
- Karta powitalna obszaru roboczego to strona startowa projektu: jego nazwa, ścieżka, gałąź, zmienione pliki i stan CI, „Rozpocznij” z nowym wątkiem AI, terminalem, Szybko otwórz i zleceniem oraz „Kontynuuj” z najnowszymi sesjami agentów z folderu.
- Okno pojawia się po pół sekundy od uruchomienia, także przy wielu obszarach roboczych: obszary poza ekranem wracają zaraz potem.
- Zaznaczenie na liście obszarów roboczych pozostaje szare, gdy lista ma fokus klawiatury.

## Edytor
- Wskazówki w tekście z rust-analyzera pojawiają się, gdy tylko wczyta projekt, bez wcześniejszego przewijania czy pisania.
