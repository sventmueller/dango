## Terminal
- Redimensionar uma janela enquanto um terminal está deslocado para trás no histórico já não faz o Dango fechar inesperadamente.
- Um programa que envia mais de 64 KB para o clipboard já não deixa lá uma parte cortada; o Dango ignora o pedido inteiro.
- Foi corrigido um caso raro em que um terminal mostrava brevemente um ecrã anterior depois de deslocar ou redimensionar.

## Separador de IA
- Iniciar sessão no Codex, ou num servidor MCP através do Codex, indica agora se resultou, e uma caixa de diálogo aberta mostra o novo estado.

## Git
- O Dango lê o ficheiro `.git` de um repositório exatamente como o Git, no máximo 1 MiB e nunca através de uma ligação, pelo que um repositório preparado já não consegue fazer o Dango ler gigabytes nem o ficheiro para o qual a ligação aponta.
