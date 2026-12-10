## Ajustes
- A janela de ajustes é organizada como a do próprio macOS: as páginas numa barra lateral com seus símbolos, o nome da página como título da janela e cada página em seções de caixas arredondadas, com o título de uma linha à esquerda, seu botão ou controle à direita e sua explicação em cinza embaixo. A página “Geral” é agrupada em janelas, tamanhos da fonte, editor, navegador e sincronização.

## Espaços de Trabalho e Git
- O Git tem um símbolo próprio na barra de atividades, dois branches que se mesclam, com o número de alterações no canto.
- A lista de espaços de trabalho está mais calma: cada linha mostra o nome sobre a pasta que você escolheu e o que está esperando por você, sem símbolo de pasta.

## Agentes
- As permissões do Codex ficam com você: salvo indicação contrária, o Codex 0.175 entrega as permissões de algumas sessões da OpenAI ao seu próprio agente revisor, por isso o Dango agora sempre pede que elas cheguem até você.
- Um thread do Claude volta a continuar com outra conta no Claude Code 2.1.341, que de outro modo se recusa a retomar uma sessão iniciada por outra conta.
- O menu de contas volta a mostrar seu primeiro cabeçalho, e as contas dispensam o brilho do agente; os cabeçalhos as agrupam.

## Corrigido
- Alternar espaços de trabalho podia deixar a janela sem desenhar e recusando todo alerta, inclusive a confirmação de encerrar, quando o AppKit gerava um erro ao reagrupar as abas. Agora a troca sempre termina e a janela recupera suas abas.
- Todas as dependências foram atualizadas para a versão mais recente.
