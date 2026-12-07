## Editor
- Shift-Tab remove um nível de recuo das linhas que toca, mantém uma seleção de linhas inteiras e é um único passo de desfazer, como Tab; linhas em branco em uma seleção ficam como estão, de modo que Shift-Tab desfaz o Tab.
- Enter adiciona recuo após as palavras que abrem um bloco, e as palavras que fecham um voltam à profundidade do seu início; em Python, a linha após `return`, `pass`, `raise`, `break` ou `continue` volta um nível.
- CSS, SCSS e Less são coloridos por completo: seletores, propriedades, valores, unidades e at-rules como `@font-face`. Lua recebe suas cores do servidor de linguagem onde nenhum lexer o colore.
- Formatar com um servidor de linguagem ou com o Prettier do projeto mantém o cursor e a seleção nos caracteres que não muda e mantém a quebra de linha no fim do arquivo; “Formatar Documento” e “Renomear” só são oferecidos onde um servidor ou o Prettier consegue executá-los.
- Um arquivo abre com o cursor no início; um arquivo Latin-1 diz por que abre somente para leitura; a barra de um arquivo alterado ou apagado fora do Dango mantém seus botões na borda direita.
- Digitar em vários cursores é desfeito como digitar em um só, um espaço duplo no código não vira mais ponto final, e ⌥⇧F formata o documento em vez de digitar “Ï”.
- O blame no fim da linha aparece assim que o cursor chega lá, não só depois que a linha é editada, e no modo restrito as cores de sintaxe aparecem de imediato.
- A pré-visualização de Markdown mostra o documento inteiro após “Ir para Definição”, não só o título.

## Servidores de linguagem
- As informações do símbolo mostram código, títulos, ênfase e caracteres HTML como tais, sem crases, asteriscos ou `&lt;`; um clique na palavra sob uma janela de informações aberta posiciona o cursor, e a janela some quando desfazer altera seu texto.
- A mensagem de erro aparece quando o ponteiro repousa sobre o problema, não só quando você salta até ele.
- A ajuda de assinaturas abre depois que um preenchimento deixa o cursor dentro de uma chamada, acompanha o cursor quando uma dica embutida antes dele muda de largura, mostra sua documentação como texto formatado, não fica para trás quando você digita mais rápido do que o servidor responde e funciona em Java.
- As listas de preenchimento fecham quando o cursor vai para outro lugar, e um arquivo com dois servidores, como CSS com Emmet, lista as entradas do segundo servidor quando o primeiro não tem nenhuma. Os preenchimentos de Lua inserem seus parênteses e marcadores de posição, e Lua mostra dicas embutidas.
- As correções rápidas deixam de fora as refatorações que o servidor desativa; as correções do servidor de CSS são aplicadas; renomear com gopls e clangd alcança arquivos que nenhum editor tem abertos, também na segunda vez.
- “Abrir Rapidamente” encontra símbolos com `#` enquanto o servidor de um editor está em execução, vai para `file:line`, encontra os arquivos que o Git rastreia mesmo que uma regra de ignorar os cubra, e abre um símbolo escolhido com o nome selecionado; “Voltar” após “Ir para Definição” para um arquivo recém-aberto leva um passo.
- A barra de status oferece instalar o servidor principal de HTML e CSS que falta, em vez de um segundo.

## Executar, testar e depurar
- A saída de testes do go test e do nextest é lida como texto, e “Saída da Execução dos Testes” abre no início; um teste que o usuário interrompe não conta mais como falha.
- “Buscar Testes” com nextest lista os testes; uma pasta sem ferramenta de testes, ou uma cuja ferramenta não consegue listar (Python sem pytest), diz o motivo em vez de mostrar um painel vazio; depois de só listar, o painel diz “Nenhum teste executado ainda”.
- “Depurar Teste” compila o programa de teste Rust do próprio pacote do teste e para um teste Python com falha uma vez, não de novo na saída do pytest.
- O depurador para em um panic do Rust com as toolchains atuais, mostra a saída de programas Go, mantém as mensagens do adaptador separadas da saída do programa e continua responsivo com 200.000 linhas de saída.
- Duas variáveis de mesmo nome aparecem cada uma em sua própria linha; um adaptador de depuração ausente indica a linguagem; um `launch.json` alterado aparece no menu na hora, e a configuração escolhida aparece no seu menu.
- O ícone de teste na margem não é mais cortado, e um clique nele executa o teste em vez de definir um ponto de interrupção.

## Agentes
- O painel de agentes diz “Nenhuma sessão ainda”, com uma forma de iniciar uma, enquanto a pasta não tem nenhuma.
- Depois de retroceder, um único arquivo é informado como “1 arquivo restaurado”, uma conversa aparece uma vez em “Continuar”, um erro do OpenCode aparece uma vez, e uma aba do Codex ou do OpenCode retrocedida volta após reiniciar com seu próprio agente.
- Uma sessão do Claude retomada mantém o horário de cada entrada; uma sessão do Claude renomeada e uma aba de IA arquivada, mas aberta, voltam após reinícios; uma falha ao iniciar o Claude mostra seu erro uma vez.
- O campo de entrada de IA usa a seleção atual do editor após uma troca de aba, e um erro do OpenCode não oferece mais iniciar sessão no Claude.
- Em uma aba do Claude, /mcp abre a sobreposição de MCP e um /config sozinho abre os ajustes; nomes longos nas sobreposições dos agentes quebram linha em vez de serem cortados.

## Software Factory
- A faixa de estações de uma ordem de serviço tem a largura das suas estações, conta “Aceitação” como alcançada assim que há aceitação, e seu “há 9 min” continua contando enquanto nenhuma ordem de serviço está em execução.
- O formulário “Nova Ordem de Serviço” cabe na janela sem alargá-la, mostra em cinza o que ainda falta até você digitar algo, e seu campo vazio “Comando de verificação” mantém o que você digita.
- Os botões da lista de prioridade só ficam ativos onde fazem algo, e o botão de confirmação da configuração só parece a ação principal quando faz algo.

## Arquivos, abas e janelas
- O painel Arquivos diz “Pasta não encontrada” quando a pasta aberta é renomeada ou apagada e volta a listá-la assim que ela retorna; uma pasta sem acesso de leitura avisa isso; um clique duplo mantém um arquivo em sua própria aba.
- Cliques na barra de abas atingem a aba sob o ponteiro após reiniciar com espaços de trabalho restaurados ou depois que um arquivo é aberto em um espaço de trabalho em segundo plano, e as abas mantêm seus ícones; uma aba em segundo plano mostra alterações não salvas.
- Uma nova aba criada com “+” abre onde a janela está agora; “Combinar Todas as Janelas” combina todas as janelas com seu conteúdo; ⌘W fecha os ajustes e a janela do registro ACP.
- Os espaços de trabalho restaurados ao abrir o app mantêm a ordem das abas e trazem de volta as abas de imagem, PDF e desenho; a pergunta de confiança de um espaço de trabalho em segundo plano espera até ele vir para a frente.
- Substituir no projeto alcança arquivos cuja aba restaurada ainda não foi mostrada, e a paleta de comandos abre na aba atual na frente da barra lateral e do inspetor.

## Terminal e Git
- “⋯ linhas ocultas: 3” de um bloco recolhido expande com um clique, e a barra de um bloco de comando não cobre mais o comando.
- Após uma troca de branch recusada, o painel Git mostra a branch atual; desfazer uma mensagem de commit escrita pela IA também remove sua nota.

## Ajustes
- Preços e orçamentos aparecem com vírgula decimal onde a sua região a usa; a janela de ajustes aberta mostra na hora alterações feitas em outro Mac, nos menus ou na barra lateral.
- “Regras Salvas do Claude” mostra a coluna “Vale Para” por inteiro.

## App
- Abrir o Dango de novo logo depois de encerrá-lo o inicia, em vez de mostrar uma janela que some na hora; encerrar não avisa mais o fim da conexão de um espaço de trabalho remoto, e o diálogo de alterações não salvas cita um único arquivo pelo nome e diz “Salvar”.
- Depois que você confia em uma pasta, a barra de status não diz mais que as sugestões só funcionam em pastas confiáveis.
- O diálogo de conexão remota diz que Git, testes, contêineres e o depurador são executados no servidor assim que você permitir, e o painel Contêineres mantém a idade de um contêiner atualizada.
- Os textos em inglês escrevem “…” sem espaço antes, como o macOS, e os idiomas da direita para a esquerda apontam as setas da árvore de arquivos e da busca para o lado certo.
- O JSON é lido com serde_json 1.0.157, que corrige duas vulnerabilidades publicadas na análise de entradas não confiáveis.
