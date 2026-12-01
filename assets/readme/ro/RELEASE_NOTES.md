## Terminal
- Redimensionarea unei ferestre în timp ce un terminal este derulat înapoi în istoric nu mai face ca Dango să se închidă neașteptat.
- Un program care trimite mai mult de 64 KB în clipboard nu mai lasă acolo o parte trunchiată; Dango ignoră întreaga cerere.
- A fost remediat un caz rar în care un terminal afișa pentru scurt timp un ecran mai vechi după derulare sau redimensionare.

## Filă IA
- Conectarea la Codex sau, prin Codex, la un server MCP spune acum dacă a reușit, iar un dialog deschis arată noua stare.

## Git
- Dango citește fișierul `.git` al unui depozit exact ca Git, cel mult 1 MiB din el și niciodată printr-o legătură, astfel încât un depozit pregătit nu mai poate face Dango să citească gigaocteți sau fișierul spre care indică legătura.
