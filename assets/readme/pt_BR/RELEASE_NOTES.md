## Software Factory
- “Nova Ordem de Serviço…” abre uma aba de rascunho em vez de uma pequena folha. Você descreve o objetivo no mesmo campo de escrita da aba de IA, com Markdown, e pode arrastar ou colar arquivos, imagens e texto; o app guarda cópias deles com a ordem de serviço e verifica se os anexos de texto contêm segredos antes de começar.
- Escolha o fluxo você mesmo: “Com Planejamento” faz um planejador escrever primeiro a especificação, “Direto” começa a construir imediatamente.
- Com planejamento, o planejador pode fazer perguntas, que você responde na aba, ou dividir um objetivo grande em duas a oito subordens. Você pode mesclá-las, descartá-las ou comentá-las antes de serem criadas; uma subordem que depende de outra espera até que aquela tenha sido incorporada e então começa sobre o novo estado.
- A aba da ordem de serviço mostra o que está acontecendo agora: o turno, o tempo, o custo e as últimas chamadas de ferramentas. Perguntas do construtor mostram o texto com um campo de resposta, pedidos de permissão mostram o comando com “Permitir” e “Negar”.
- Você revisa o diff na própria aba: aceite ou descarte cada bloco, marque arquivos como vistos e veja as constatações do revisor ao lado do bloco correspondente.
- O relatório de verificação vem em dois níveis: primeiro os critérios, as verificações aprovadas e o custo, todo o resto em “Detalhes”.
- Um projeto sem comandos de verificação confirmados começa com uma configuração que os detecta, permite escolher o que copiar junto e executa um teste em uma worktree própria; só uma execução de teste verde confirma a configuração.
- Nomes mais claros: “Relatório de Verificação”, “Verificações”, “Caminhos permitidos” e “Ajudante”. A visão geral vazia explica as quatro etapas de uma ordem de serviço.

## Aba de IA
- Nas abas do Claude, um subagente ou comando de shell que demora mais de 10 segundos passa para segundo plano, e a conversa continua enquanto ele trabalha.
- O link para o trabalho em segundo plano aparece só nas abas do Claude, as únicas em que ele faz algo.
- Um comando do Codex recusado pela sandbox agora aparece como um cartão de comando próprio, também quando o Codex o executou a partir de um script.
- Com uma assinatura do Claude, uma conversa limpa não mostra mais custos em dólares.

## Espaços de Trabalho
- A aba de boas-vindas de um espaço de trabalho é a página inicial do projeto: nome, caminho, branch, arquivos alterados e estado da CI, “Começar” com nova thread de IA, terminal, Abrir Rapidamente e ordem de serviço, e “Continuar” com as sessões de agente mais recentes da pasta.
- Ao abrir o app, a janela aparece após meio segundo, também com muitos espaços de trabalho: os espaços de trabalho fora da tela voltam logo em seguida.
- A seleção na lista de espaços de trabalho continua cinza quando a lista tem o foco do teclado.

## Editor
- As dicas embutidas do rust-analyzer aparecem assim que ele carrega o projeto, sem precisar rolar ou digitar antes.
