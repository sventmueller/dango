## Terminale
- I programmi possono mostrare immagini: il protocollo grafico di kitty con animazioni e segnaposto Unicode, Sixel e le immagini in linea di iTerm2. Strumenti come `kitten icat`, `timg`, `chafa` e `img2sixel` funzionano senza configurazione. I file immagine vengono decodificati nel decodificatore isolato.
- I programmi possono registrare icone proprie con il Glyph Protocol e posizionare modelli 3D (OBJ, STL, glTF) nel terminale con il Ratty Graphics Protocol.
- Le notifiche che i programmi inviano con OSC 99, come fa `kitten notify`, possono avere pulsanti e arrivare in silenzio. Un clic, il pulsante scelto e la chiusura tornano al programma, così `kitten notify -w` termina.
- L’output con molti colori è molto più veloce, una cronologia lunga conserva tutti i colori, il rendering ripete meno lavoro e la digitazione ha la precedenza quando l’output è abbondante.

## Pannello AI
- Installare un agente dal Registro ACP non rallenta più il pannello AI durante il download: ora l’avanzamento si aggiorna cinque volte al secondo invece che a ogni frammento letto.
