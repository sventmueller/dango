## Editor
- Shift-Tab retira um nível de indentação às linhas em que toca, mantém uma seleção de linhas inteiras e é um único passo de desfazer, tal como Tab; as linhas em branco numa seleção ficam como estão, pelo que Shift-Tab desfaz o Tab.
- Enter indenta depois das palavras que abrem um bloco, e as palavras que o fecham voltam à profundidade do seu início; em Python, a linha a seguir a `return`, `pass`, `raise`, `break` ou `continue` recua um nível.
- CSS, SCSS e Less são coloridos por completo: seletores, propriedades, valores, unidades e at-rules como `@font-face`. O Lua recebe as cores do respetivo servidor de linguagem onde nenhum lexer o colore.
- Formatar com um servidor de linguagem ou com o Prettier do projeto mantém o cursor e a seleção nos carateres que não altera e mantém a quebra de linha no fim do ficheiro; “Formatar documento” e “Alterar nome” só são oferecidos onde um servidor ou o Prettier os consegue executar.
- Um ficheiro abre com o cursor no início; um ficheiro Latin-1 explica por que razão abre apenas para leitura; a barra de um ficheiro alterado ou apagado fora do Dango mantém os botões na margem direita.
- Escrever em vários cursores é desfeito tal como escrever num só, um espaço duplo no código já não se transforma em ponto final, e ⌥⇧F formata o documento em vez de escrever “Ï”.
- O blame no fim da linha aparece assim que o cursor lá chega, não apenas depois de a linha ser editada, e no modo restrito as cores da sintaxe aparecem de imediato.
- A pré-visualização de Markdown mostra o documento inteiro depois de “Ir para definição”, não apenas o título.

## Servidores de linguagem
- A informação ao passar o ponteiro mostra código, títulos, ênfase e carateres HTML como tal, sem acentos graves, asteriscos ou `&lt;`; um clique na palavra sob uma informação aberta coloca o cursor, e a informação desaparece quando desfazer altera o respetivo texto.
- A mensagem de erro aparece quando o ponteiro repousa sobre o problema, não apenas quando salta para ele.
- A ajuda de assinaturas abre depois de um preenchimento deixar o cursor dentro de uma chamada, segue o cursor quando uma sugestão incorporada antes dele muda de largura, mostra a documentação como texto formatado, acompanha quando escreve mais depressa do que o servidor responde, e funciona em Java.
- As listas de preenchimento fecham-se quando o cursor se desloca para outro sítio, e um ficheiro com dois servidores, como CSS com Emmet, lista as entradas do segundo servidor quando o primeiro não tem nenhuma. Os preenchimentos de Lua inserem os respetivos parênteses e marcadores de posição, e o Lua mostra sugestões incorporadas.
- As correções rápidas deixam de fora as refatorizações que o servidor desativa; as correções do servidor de CSS são aplicadas; alterar o nome com gopls e clangd chega a ficheiros que nenhum editor tem abertos, também da segunda vez.
- “Abrir rapidamente” encontra símbolos com `#` enquanto o servidor de um editor está em execução, vai para `file:line`, encontra os ficheiros que o Git segue embora uma regra de ignorar os abranja, e abre um símbolo escolhido com o nome selecionado; “Retroceder” depois de “Ir para definição” para um ficheiro acabado de abrir demora um passo.
- A barra de estado oferece-se para instalar o servidor principal de HTML e CSS em falta, em vez de um segundo.

## Executar, testar e depurar
- A saída de testes do go test e do nextest lê-se como texto, e “Saída da execução dos testes” abre no início; um teste que o utilizador interrompe já não conta como falhado.
- “Procurar testes” com nextest lista os testes; uma pasta sem ferramenta de testes, ou cuja ferramenta não consegue listar (Python sem pytest), indica o motivo em vez de mostrar um painel vazio; depois de apenas listar, o painel diz “Ainda não foram executados testes”.
- “Depurar teste” compila o programa de teste Rust do próprio pacote do teste e para um teste Python falhado uma vez, e não de novo na saída do pytest.
- O depurador para num panic do Rust com as toolchains atuais, mostra a saída de programas Go, mantém as mensagens do adaptador separadas da saída do programa e continua a responder com 200 000 linhas de saída.
- Duas variáveis com o mesmo nome aparecem cada uma na sua própria linha; um adaptador de depuração em falta indica a linguagem; um `launch.json` alterado aparece de imediato no menu, e a configuração escolhida aparece no respetivo menu.
- O ícone de teste na margem já não fica cortado, e um clique nele executa o teste em vez de definir um ponto de interrupção.

## Agentes
- O painel de agentes diz “Ainda não há sessões”, com uma forma de iniciar uma, enquanto a pasta não tiver nenhuma.
- Depois de retroceder, um único ficheiro é indicado como “1 ficheiro restaurado”, uma conversa aparece uma vez em “Continuar”, um erro do OpenCode aparece uma vez, e um separador do Codex ou do OpenCode retrocedido volta após um reinício com o seu próprio agente.
- Uma sessão do Claude retomada mantém a hora de cada entrada; uma sessão do Claude com o nome alterado e um separador de IA arquivado mas aberto voltam após reinícios; um arranque falhado do Claude mostra o erro uma vez.
- O campo de entrada de IA usa a seleção atual do editor depois de mudar de separador, e um erro do OpenCode já não se oferece para iniciar sessão no Claude.
- Num separador do Claude, /mcp abre a sobreposição de MCP e um /config sem mais nada abre as definições; os nomes longos nas sobreposições dos agentes passam para a linha seguinte em vez de serem cortados.

## Software Factory
- A faixa de estações de uma ordem de trabalho tem a largura das suas estações, conta “Aceitação” como alcançada assim que há aceitação, e o respetivo “há 9 min” continua a contar enquanto nenhuma ordem de trabalho está em execução.
- O formulário “Nova ordem de trabalho” cabe na janela sem a alargar, mostra a cinzento o que ainda falta até introduzir algo, e o respetivo campo vazio “Comando de verificação” mantém o que escreve.
- Os botões da lista de prioridade só ficam ativos onde fazem algo, e o botão de confirmação da configuração só parece a ação principal quando faz algo.

## Ficheiros, separadores e janelas
- O painel Ficheiros diz “Pasta não encontrada” quando a pasta aberta muda de nome ou é apagada e volta a listá-la assim que regressa; uma pasta sem acesso de leitura indica-o; um duplo clique mantém um ficheiro no seu próprio separador.
- Os cliques na barra de separadores chegam ao separador sob o ponteiro após um reinício com espaços de trabalho restaurados ou depois de abrir um ficheiro num espaço de trabalho em segundo plano, e os separadores mantêm os ícones; um separador em segundo plano mostra alterações por guardar.
- Um novo separador criado com “+” abre onde a janela está agora; “Agrupar todas as janelas” agrupa todas as janelas com o respetivo conteúdo; ⌘W fecha as definições e a janela do registo ACP.
- Os espaços de trabalho restaurados ao arrancar mantêm a ordem dos separadores e trazem de volta os separadores de imagem, PDF e desenho; a pergunta de confiança de um espaço de trabalho em segundo plano espera até este passar para a frente.
- Substituir no projeto chega a ficheiros cujo separador restaurado ainda não foi mostrado, e a paleta de comandos abre no separador atual à frente da barra lateral e do inspetor.

## Terminal e Git
- “⋯ linhas ocultas: 3” de um bloco recolhido expande-se com um clique, e a barra de um bloco de comando já não tapa o comando.
- Após uma mudança de branch recusada, o painel Git mostra o branch atual; desfazer uma mensagem de commit escrita pela IA também remove a respetiva nota.

## Definições
- Os preços e orçamentos aparecem com vírgula decimal onde a sua região a usa; a janela de definições aberta mostra de imediato as alterações feitas noutro Mac, nos menus ou na barra lateral.
- “Regras guardadas do Claude” mostra a coluna “Aplica-se a” por inteiro.

## Aplicação
- Abrir o Dango novamente logo depois de sair dele inicia-o, em vez de mostrar uma janela que desaparece de imediato; sair já não comunica o fim da ligação de um espaço de trabalho remoto, e o diálogo de alterações por guardar indica um único ficheiro pelo nome e diz “Guardar”.
- Depois de confiar numa pasta, a barra de estado já não diz que as propostas só funcionam em pastas de confiança.
- O diálogo de ligação remota diz que o Git, os testes, os contentores e o depurador são executados no servidor assim que o permitir, e o painel Contentores mantém atualizada a idade de um contentor.
- Os textos em inglês escrevem “…” sem espaço antes, como o macOS, e nos idiomas da direita para a esquerda as setas da árvore de ficheiros e da pesquisa apontam no sentido certo.
- O JSON é lido com o serde_json 1.0.157, que corrige duas vulnerabilidades publicadas na análise de entradas não fidedignas.
