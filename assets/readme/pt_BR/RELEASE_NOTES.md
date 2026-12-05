## Editor
- Arquivos muito grandes abrem com bem menos memória: um arquivo de 100 MB agora ocupa cerca de 300 MB em vez de mais de 540 MB.
- Arquivos com mais de cerca de 600.000 linhas mostram todas as suas linhas; até agora o editor ficava em branco mais abaixo e um salto para o fim não mostrava nada.
- Digitar em um arquivo longo com um servidor de linguagem não engasga mais: o editor só volta a colorir a tela quando os diagnósticos do servidor realmente mudam, e não a cada tecla pressionada.
- Cada tecla pressionada custa menos, também com muitos diagnósticos no fim das linhas.
- Em um arquivo Python, recolher blocos funciona logo após abrir, pelo recuo, até que a estrutura do arquivo seja lida.

## Agentes
- Parar uma sessão do Claude que não está trabalhando em nada não relata mais um erro.
