## Terminal
- Programy mogą wyświetlać obrazy: protokół graficzny kitty z animacjami i symbolami zastępczymi Unicode, Sixel oraz obrazy osadzone iTerm2. Narzędzia takie jak `kitten icat`, `timg`, `chafa` i `img2sixel` działają bez konfiguracji. Pliki obrazów są dekodowane w odizolowanym dekoderze.
- Programy mogą rejestrować własne ikony za pomocą Glyph Protocol i umieszczać modele 3D (OBJ, STL, glTF) w terminalu za pomocą Ratty Graphics Protocol.
- Powiadomienia, które programy wysyłają przez OSC 99, tak jak `kitten notify`, mogą mieć przyciski i przychodzić bez dźwięku. Kliknięcie, wybrany przycisk i zamknięcie wracają do programu, więc `kitten notify -w` się kończy.
- Wyjście z wieloma kolorami jest znacznie szybsze, długa historia zachowuje wszystkie kolory, renderowanie ogranicza powtórną pracę, a przy dużej ilości danych wyjściowych pierwszeństwo ma pisanie.

## Karta AI
- Instalowanie agenta z Rejestru ACP nie spowalnia już karty AI podczas pobierania: postęp odświeża się teraz pięć razy na sekundę zamiast przy każdym odczytanym fragmencie.
