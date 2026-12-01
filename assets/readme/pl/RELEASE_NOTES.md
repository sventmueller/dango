## Terminal
- Zmiana rozmiaru okna, gdy terminal jest przewinięty wstecz w historii, nie powoduje już awarii Dango.
- Program, który wysyła do schowka ponad 64 KB, nie zostawia w nim już uciętego fragmentu; Dango ignoruje całe żądanie.
- Naprawiono rzadki przypadek, w którym terminal po przewinięciu lub zmianie rozmiaru przez chwilę pokazywał starszy ekran.

## Karta AI
- Logowanie do Codex lub przez Codex do serwera MCP informuje teraz, czy się powiodło, a otwarte okno dialogowe pokazuje nowy stan.

## Git
- Dango odczytuje plik `.git` repozytorium dokładnie tak jak Git, najwyżej 1 MiB i nigdy przez dowiązanie, więc przygotowane repozytorium nie może już zmusić Dango do odczytu gigabajtów ani pliku, na który wskazuje dowiązanie.
