## Terminal
- Os programas podem mostrar imagens: o protocolo gráfico do kitty com animações e marcadores Unicode, Sixel e imagens em linha do iTerm2. Ferramentas como `kitten icat`, `timg`, `chafa` e `img2sixel` funcionam sem configuração. Os ficheiros de imagem são descodificados no descodificador isolado.
- Os programas podem registar os seus próprios ícones com o Glyph Protocol e colocar modelos 3D (OBJ, STL, glTF) no terminal com o Ratty Graphics Protocol.
- As notificações que os programas enviam com OSC 99, como faz o `kitten notify`, podem ter botões e chegar em silêncio. Um clique, o botão escolhido e o fecho voltam ao programa, pelo que o `kitten notify -w` termina.
- A saída com muitas cores é muito mais rápida, um histórico longo mantém todas as cores, a apresentação evita trabalho repetido e a escrita tem prioridade quando há muita saída.

## Separador de IA
- Instalar um agente a partir do Registo ACP já não torna o separador de IA lento durante a descarga: o progresso é agora atualizado cinco vezes por segundo em vez de a cada fragmento lido.
