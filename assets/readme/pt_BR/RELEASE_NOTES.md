## Terminal
- Redimensionar uma janela enquanto um terminal está rolado para trás no histórico não faz mais o Dango fechar inesperadamente.
- Um programa que envia mais de 64 KB para a área de transferência não deixa mais uma parte cortada ali; o Dango ignora a solicitação inteira.
- Foi corrigido um caso raro em que um terminal mostrava brevemente uma tela anterior depois de rolar ou redimensionar.

## Aba de IA
- Iniciar sessão no Codex, ou em um servidor MCP pelo Codex, agora informa se deu certo, e um diálogo aberto mostra o novo estado.

## Git
- O Dango lê o arquivo `.git` de um repositório exatamente como o Git, no máximo 1 MiB e nunca por meio de um link, então um repositório preparado não consegue mais fazer o Dango ler gigabytes ou o arquivo para o qual o link aponta.
