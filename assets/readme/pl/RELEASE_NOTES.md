## Ustawienia
- Okno ustawień jest zbudowane jak w samym macOS: strony na pasku bocznym z ich symbolami, nazwa strony jako tytuł okna, a każda strona w sekcjach z zaokrąglonych ramek, z tytułem wiersza po lewej, jego przełącznikiem lub elementem sterującym po prawej i objaśnieniem na szaro poniżej. Strona „Ogólne” jest podzielona na okna, rozmiary czcionki, edytor, przeglądarkę i synchronizację.

## Obszary robocze i Git
- Git ma własny symbol na pasku działań, dwie scalające się gałęzie, z liczbą zmian w rogu.
- Lista obszarów roboczych jest spokojniejsza: każdy wiersz pokazuje nazwę nad wybranym przez Ciebie folderem i tym, co na Ciebie czeka, bez symbolu folderu.

## Agenty
- Uprawnienia Codexa zostają przy Tobie: o ile nie wskaże mu się inaczej, Codex 0.175 przekazuje uprawnienia niektórych sesji OpenAI własnemu agentowi recenzentowi, dlatego Dango teraz zawsze prosi, by trafiały do Ciebie.
- Wątek Claude znów można kontynuować na innym koncie w Claude Code 2.1.341, który w przeciwnym razie odmawia wznowienia sesji rozpoczętej przez inne konto.
- Menu kont znów pokazuje swój pierwszy nagłówek, a konta obywają się bez iskry agenta; grupują je nagłówki.

## Naprawiono
- Przełączenie obszaru roboczego mogło sprawić, że okno przestawało się rysować i odrzucało każdy alert, łącznie z potwierdzeniem zakończenia, gdy AppKit zgłosił błąd podczas przegrupowywania kart. Przełączenie zawsze się teraz kończy, a okno odzyskuje swoje karty.
- Wszystkie zależności zostały zaktualizowane do najnowszych wersji.
