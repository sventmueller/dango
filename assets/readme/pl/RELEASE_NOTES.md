## Serwer z Linuksem
- Serwer z Linuksem oferuje teraz iPhone’owi wszystko, co Mac, także gdy Twój Mac jest wyłączony: stan Gita, diffy, commit i push, przeglądanie, podgląd, tworzenie i zapisywanie plików, uruchomienia CI z ich logami, ponowne uruchamianie i naprawianie, każdego agenta zainstalowanego na hoście zamiast trzech stałych oraz Software Factory.
- iPhone informuje Cię, gdy agent na serwerze z Linuksem skończy, zlecenie czeka na Ciebie lub pipeline się nie powiedzie, i pyta Cię tam o uprawnienia agenta.
- Git, CI i Software Factory na serwerze z Linuksem korzystają z własnych danych logowania hosta (gh, glab lub zmienne środowiskowe); nic nie jest przejmowane z Twojego Maca.
- Software Factory na serwerze z Linuksem uruchamia swoje kontrole i polecenia agentów w piaskownicy bubblewrap. Bez działającego bubblewrap pozostaje wyłączona, a iPhone podaje powód.
- Od Linuksa 6.12 piaskownica blokuje też połączenia z abstrakcyjnymi gniazdami i sygnały do procesów poza nią oraz ukrywa pliki z danymi logowania, które powstają dopiero po uruchomieniu.

## iPhone
- Obszary robocze serwera z Linuksem nie pojawiają się już podwójnie, gdy Twój Mac ma je otwarte.
