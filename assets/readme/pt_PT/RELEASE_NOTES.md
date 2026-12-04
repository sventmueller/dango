## Software Factory
- «Nova ordem de trabalho…» abre um separador de rascunho em vez de uma pequena folha. Descreve o objetivo no mesmo campo de escrita do separador de IA, com Markdown, e pode arrastar ou colar ficheiros, imagens e texto; a app guarda cópias deles com a ordem de trabalho e verifica os anexos de texto quanto a segredos antes de começar.
- Escolha o fluxo: com «Com planeamento», um planeador escreve primeiro a especificação; «Direto» começa a construir de imediato.
- Com planeamento, o planeador pode fazer-lhe perguntas, às quais responde no separador, ou dividir um objetivo grande em duas a oito subordens. Pode juntá-las, descartá-las ou comentá-las antes de serem criadas; uma subordem que depende de outra espera até essa ter sido incorporada e começa então sobre o novo estado.
- O separador da ordem de trabalho mostra o que está a acontecer agora: o turno, o tempo, o custo e as últimas chamadas de ferramentas. As perguntas do construtor mostram o seu texto com um campo de resposta, os pedidos de permissão mostram o comando com «Permitir» e «Recusar».
- Revê o diff no próprio separador: aceite ou descarte cada bloco, marque ficheiros como vistos e veja as constatações do revisor junto ao respetivo bloco.
- O relatório de verificação tem dois níveis: primeiro os critérios, as verificações aprovadas e o custo, e tudo o resto em «Detalhes».
- Um projeto sem comandos de verificação confirmados começa com uma configuração que os deteta, permite escolher o que é copiado também e faz uma execução de teste numa worktree própria; só uma execução de teste bem-sucedida confirma a configuração.
- Nomes mais claros: «Relatório de verificação», «Verificações», «Caminhos permitidos» e «Ajudante». A vista geral vazia explica os quatro passos de uma ordem de trabalho.

## Separador de IA
- Nos separadores do Claude, um subagente ou comando de shell que demore mais de 10 segundos passa para segundo plano, para que a conversa continue enquanto ele trabalha.
- A ligação para o trabalho em segundo plano só aparece nos separadores do Claude, os únicos onde tem efeito.
- Um comando do Codex recusado pela sandbox aparece agora como um cartão de comando próprio, também quando o Codex o executou a partir de um script.
- Com uma subscrição do Claude, uma conversa limpa já não mostra custos em dólares.

## Espaços de trabalho
- O separador de boas-vindas de um espaço de trabalho é a página inicial do projeto: o nome, o caminho, o branch, os ficheiros alterados e o estado da CI, «Começar» com nova thread de IA, terminal, «Abrir rapidamente…» e ordem de trabalho, e «Continuar» com as sessões de agentes mais recentes da pasta.
- No arranque, a janela aparece ao fim de meio segundo, também com muitos espaços de trabalho: os espaços de trabalho fora do ecrã regressam logo a seguir.
- A seleção na lista de espaços de trabalho mantém-se cinzenta quando a lista tem o foco do teclado.

## Editor
- As sugestões incorporadas do rust-analyzer aparecem assim que este carrega o projeto, sem ser preciso deslocar ou escrever primeiro.
