## Espaços de trabalho em servidores
- Cada espaço de trabalho agora fica em exatamente um servidor, o do seu próprio Mac ou um host Linux, e todo cliente mostra a lista desse servidor: conecte o app do Mac ou o app do iPhone a um servidor e os espaços de trabalho dele estarão lá, sem precisar adicioná-los de novo.
- Tanto o app do Mac quanto o app do iPhone criam e removem espaços de trabalho em um servidor. Remover um nunca apaga a pasta dele; se terminais ou agentes ainda estiverem rodando nele, o Dango os nomeia e pergunta antes de pará-los.
- Adicionar um servidor e criar um espaço de trabalho agora são etapas separadas, então um servidor pode começar vazio. No iPhone, um novo espaço de trabalho escolhe uma pasta na pasta de início do servidor, pode criar uma nova e pede o Face ID ou seu código antes de confiar nela.
- No Linux, `ide-server workspace list|add|remove|rename|trust` faz o mesmo pela linha de comando.
- Espaços de trabalho, pastas confiáveis e layouts de janela existentes são mantidos na primeira inicialização.
- Na barra lateral, um espaço de trabalho remoto mostra seu endereço como `ssh://account:folder` no lugar do botão de conexão, em laranja enquanto está desconectado e em vermelho quando a conexão falhou; Reconectar, Desconectar e Editar Conexão ficam no menu de contexto.

## iPhone
- PDFs, imagens, documentos do Office e outros arquivos que o iPhone pré-visualiza voltam a abrir em espaços de trabalho de um servidor que o iPhone alcança diretamente; antes eles chegavam só pelo iCloud, que um servidor Linux não usa.

## Agentes
- Após cada turno do agente integrado do Dango, a aba de IA mostra “N arquivos alterados · Revisar”: mantenha ou descarte cada alteração, desfaça um descarte e edite uma parte no lugar com um clique duplo.
- O agente do Dango não consegue mais gravar em `.git` nem ler credenciais armazenadas, nem mesmo com todas as permissões concedidas, e recusa comandos que apagariam sua pasta de início, o projeto ou o disco.
- Um comando de shell do agente do Dango pode pedir acesso à rede ou pastas graváveis extras só para aquele comando; você permite uma vez, para a thread ou não permite.
- O agente do Dango edita de forma mais confiável: várias substituições em uma etapa, correspondência tolerante de indentação e um erro claro quando o arquivo mudou desde que ele o leu. Ele também encontra definições e referências, renomeia símbolos e aplica ações de código pelos servidores de linguagem.
- Verificado com Claude Code 2.1.348 e Codex 0.178.0.

## Editor
- A medianiz mostra alterações preparadas e não preparadas em dois tons, e seu popover prepara, remove da preparação ou restaura uma alteração.
- Um novo painel Problemas reúne os diagnósticos dos servidores de linguagem e os erros encontrados na saída do terminal, por arquivo, filtráveis por gravidade e origem.
- As ocorrências do símbolo sob o cursor são destacadas, leituras e gravações em dois tons, e code lenses aparecem acima das definições.
- Renomear um arquivo na árvore de arquivos atualiza os imports que se referem a ele, quando o servidor de linguagem oferece suporte.
- Copie um link para a linha atual ou para um commit no GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps e sourcehut.
- O Modo Vim reconhece funções, classes, comentários e indentação como objetos de texto.
- Tarefas personalizadas com variáveis de `tasks.json` no projeto ou para todos os projetos, com Executar Tarefa e Executar a Última Tarefa Novamente; `.vscode/tasks.json` pode ser importado.
- O depurador altera variáveis enquanto está pausado e completa a entrada no console, quando o adaptador oferece suporte.

## Git
- Push, pull e fetch pedem uma senha ou frase secreta em uma folha quando o Git precisa de uma, e podem guardar uma senha HTTPS nas Chaves.
- Quando menos de 500 arquivos mudaram, o Git lê o status apenas desses arquivos, o que mantém repositórios grandes responsivos.

## Projetos
- Em pastas confiáveis, o Dango carrega o ambiente do `direnv` (`.envrc`) e do `mise` (`mise.toml`) para terminais, tarefas e servidores de linguagem.
- Quando nenhum Node adequado está instalado, o Dango oferece baixar uma versão LTS verificada para os servidores de linguagem de JavaScript e TypeScript e para o depurador.

## Confiabilidade
- O Dango percebe quando trava ou foi encerrado inesperadamente, registra isso no log e oferece um relatório na próxima inicialização; tudo fica no seu Mac.
- Encerrar não fica mais esperando atrás de uma mensagem de erro sobre um espaço de trabalho que aparece enquanto o Dango encerra.
- Desfazer uma renomeação em vários arquivos logo depois dela também reverte os arquivos que não estão abertos.
- O terminal não para mais de desenhar quando várias janelas pedem sua fonte no mesmo momento.
- Comandos renomeados nos seus próprios atalhos de teclado são transferidos automaticamente.
- Depois que um clique duplo na árvore de arquivos abre um arquivo, o clique seguinte não se perde mais: abas de PDFs, documentos do Word e arquivos compactados voltam a fechar no primeiro clique no botão de fechar.
