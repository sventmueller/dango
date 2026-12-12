## Dango Server
- Terminale, sesje agentów, Software Factory i połączenie z iPhone’em działają teraz w Dango Server, aplikacji w tle z własną ikoną na pasku menu. Zamknięcie Dango już ich nie kończy: otwórz Dango ponownie, a te same terminale i wątki działają dalej. Serwer zamykasz z jego ikony na pasku menu, a on najpierw pyta, dopóki działają agenty, terminale z agentami lub zlecenia.
- Nowa strona ustawień „Serwer” pokazuje, od kiedy działa serwer, jego wersję oraz połączone Maki i iPhone’y, i oferuje uruchamianie przy logowaniu, ponowne uruchomienie, zamknięcie i log.
- Inne urządzenia łączą się bezpośrednio przez sieć, na przykład przez Tailscale lub tunel ssh, po tym jak raz sparujesz je sześciocyfrowym kodem; każde połączenie jest szyfrowane, a każde sparowane urządzenie można usunąć.
- Programy w terminalu działają teraz pod „Dango Server”, więc macOS ponownie pyta o uprawnienia, które przyznałeś Dango.

## Zdalne obszary robocze
- Na hoście z zainstalowanym serwerem Dango terminale i agenty działają na samym hoście: działają dalej, gdy połączenie zostanie zerwane, i są znowu dostępne, gdy połączysz się ponownie. Dango łączy się bezpośrednio przez sieć, gdy to możliwe, a w przeciwnym razie przez ssh.
- Serwer z Linuksem pojawia się na iPhonie przez iCloud, nawet gdy Twój Mac jest wyłączony; Mac sam go sparuje przy następnym połączeniu.
- Na hoście z Linuksem bez serwera Dango proponuje zainstalowanie go jednym kliknięciem: dostarcza serwer dla x86_64 i arm64, uruchamia go przez systemd przy logowaniu i utrzymuje go w wersji Dango. „Serwer Dango…” w menu obszaru roboczego instaluje go lub usuwa.

## iPhone
- Agenty i terminale pozostają widoczne i można na nie odpowiadać, gdy Dango jest zamknięte na Macu, a „Nowy wątek AI” uruchamia sesję na serwerze.
- Serwery bezpośrednie konfigurujesz teraz w ustawieniach aplikacji zamiast osobnym przyciskiem na liście.

## Mac
- Okno ustawień rośnie i maleje wraz z rozmiarem tekstu interfejsu, a jego wiersz nazywa się teraz „Interfejs”.
- Uaktualnienia pobierają tylko to, co zmieniło się od jednej z trzech ostatnich wersji, a obraz dysku jest mniejszy.
- Przełączanie obszarów roboczych w trybie pełnoekranowym nie pozostawia już okna zamrożonego za nieruchomym obrazem.
- Element kont na pasku narzędzi pokazuje postać zamiast wskaźnika pięciu godzin.
- Folder logów zachowuje każdy raport diagnostyczny w app.log.
