## Terminal
- Os programas podem mostrar imagens: o protocolo gráfico do kitty com animações e marcadores Unicode, Sixel e imagens em linha do iTerm2. Ferramentas como `kitten icat`, `timg`, `chafa` e `img2sixel` funcionam sem configuração. Os arquivos de imagem são decodificados no decodificador isolado.
- Os programas podem registrar seus próprios ícones com o Glyph Protocol e posicionar modelos 3D (OBJ, STL, glTF) no terminal com o Ratty Graphics Protocol.
- As notificações que os programas enviam com OSC 99, como faz o `kitten notify`, podem ter botões e chegar em silêncio. Um clique, o botão escolhido e o fechamento voltam para o programa, então o `kitten notify -w` termina.
- A saída com muitas cores ficou bem mais rápida, um histórico longo mantém todas as cores, a renderização evita trabalho repetido e a digitação tem prioridade quando há muita saída.

## Aba de IA
- Instalar um agente pelo Registro ACP não deixa mais a aba de IA lenta durante o download: o progresso agora é atualizado cinco vezes por segundo em vez de a cada trecho lido.
