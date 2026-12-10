## Definições
- A janela das definições está organizada como a do próprio macOS: as páginas numa barra lateral com os seus símbolos, o nome da página como título da janela e cada página em secções de caixas arredondadas, com o título de uma linha à esquerda, o seu interruptor ou controlo à direita e a sua explicação a cinzento por baixo. A página “Geral” está agrupada em janelas, tamanhos do tipo de letra, editor, navegador e sincronização.

## Espaços de trabalho e Git
- O Git tem um símbolo próprio na barra de atividades, dois branches que se fundem, com o número de alterações no canto.
- A lista de espaços de trabalho está mais calma: cada linha mostra o nome sobre a pasta que escolheu e o que está à sua espera, sem símbolo de pasta.

## Agentes
- As permissões do Codex ficam consigo: salvo indicação em contrário, o Codex 0.175 entrega as permissões de algumas sessões da OpenAI ao seu próprio agente revisor, pelo que o Dango passa a pedir sempre que cheguem até si.
- Um thread do Claude volta a poder continuar noutra conta com o Claude Code 2.1.341, que de outro modo se recusa a retomar uma sessão iniciada por outra conta.
- O menu de contas volta a mostrar o primeiro cabeçalho, e as contas dispensam o brilho do agente; são os cabeçalhos que as agrupam.

## Corrigido
- Alternar entre espaços de trabalho podia deixar a janela sem se desenhar e a recusar todos os alertas, incluindo a confirmação para sair, quando o AppKit gerava um erro ao reagrupar os separadores. A alternância termina agora sempre e a janela recupera os seus separadores.
- Todas as dependências foram atualizadas para a versão mais recente.
