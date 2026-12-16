## Espaços de trabalho em servidores
- Cada espaço de trabalho fica agora em exatamente um servidor, o do próprio Mac ou um anfitrião Linux, e cada cliente mostra a lista desse servidor: ligue a aplicação para Mac ou a aplicação para iPhone a um servidor e os respetivos espaços de trabalho estão lá, sem ter de os adicionar novamente.
- Tanto a aplicação para Mac como a aplicação para iPhone criam e removem espaços de trabalho num servidor. Remover um nunca apaga a respetiva pasta; se ainda houver terminais ou agentes em execução nele, o Dango indica-os e pergunta antes de os parar.
- Adicionar um servidor e criar um espaço de trabalho são agora passos separados, pelo que um servidor pode começar vazio. No iPhone, um novo espaço de trabalho escolhe uma pasta na pasta pessoal do servidor, pode criar uma nova e pede o Face ID ou o seu código antes de confiar nela.
- No Linux, `ide-server workspace list|add|remove|rename|trust` faz o mesmo a partir da linha de comandos.
- Os espaços de trabalho, as pastas fidedignas e as disposições de janelas existentes são mantidos no primeiro arranque.
- Na barra lateral, um espaço de trabalho remoto mostra o endereço como `ssh://account:folder` em vez do interruptor de ligação, a laranja enquanto está desligado e a vermelho quando a ligação falhou; Voltar a ligar, Desligar e Editar ligação estão no menu de contexto.

## iPhone
- PDF, imagens, documentos do Office e outros ficheiros que o iPhone pré-visualiza voltam a abrir em espaços de trabalho num servidor que o iPhone alcança diretamente; antes só chegavam através do iCloud, que um servidor Linux não utiliza.

## Agentes
- Após cada turno do agente integrado do Dango, o separador de IA mostra “N ficheiros alterados · Rever”: mantenha ou descarte cada alteração, anule um descarte e edite uma parte no local com um duplo clique.
- O agente do Dango já não consegue escrever em `.git` nem ler credenciais guardadas, nem mesmo com todas as permissões concedidas, e recusa comandos que apagariam a sua pasta pessoal, o projeto ou o disco.
- Um comando de shell do agente do Dango pode pedir acesso à rede ou pastas graváveis adicionais apenas para esse comando; permite-o uma vez, para a thread ou de todo não.
- O agente do Dango edita de forma mais fiável: várias substituições num só passo, correspondência tolerante da indentação e um erro claro quando o ficheiro mudou desde que o leu. Também encontra definições e referências, muda o nome de símbolos e aplica ações de código através dos servidores de linguagem.
- Verificado com o Claude Code 2.1.348 e o Codex 0.178.0.

## Editor
- A margem mostra as alterações preparadas e não preparadas em dois tons, e o respetivo popover prepara, anula a preparação ou restaura uma alteração.
- Um novo painel Problemas reúne os diagnósticos dos servidores de linguagem e os erros encontrados na saída do terminal, por ficheiro, filtráveis por gravidade e origem.
- As ocorrências do símbolo sob o cursor são realçadas, leituras e escritas em dois tons, e aparecem code lenses por cima das definições.
- Mudar o nome de um ficheiro na árvore de ficheiros atualiza as importações que se referem a ele, quando o servidor de linguagem o suporta.
- Copie uma hiperligação para a linha atual ou para um commit no GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps e sourcehut.
- O modo Vim reconhece funções, classes, comentários e indentação como objetos de texto.
- Tarefas personalizadas com variáveis de `tasks.json` no projeto ou para todos os projetos, com Executar tarefa e Repetir a última tarefa; é possível importar `.vscode/tasks.json`.
- O depurador altera variáveis enquanto está em pausa e completa a entrada na respetiva consola, quando o adaptador o suporta.

## Git
- Push, pull e fetch pedem uma palavra-passe ou frase-passe numa folha quando o Git precisa de uma, e podem guardar uma palavra-passe HTTPS no Porta-chaves.
- Quando mudaram menos de 500 ficheiros, o Git lê o estado apenas desses ficheiros, o que mantém os repositórios grandes reativos.

## Projetos
- Em pastas fidedignas, o Dango carrega o ambiente do `direnv` (`.envrc`) e do `mise` (`mise.toml`) para terminais, tarefas e servidores de linguagem.
- Quando não está instalado nenhum Node adequado, o Dango propõe descarregar uma versão LTS verificada para os servidores de linguagem de JavaScript e TypeScript e para o depurador.

## Fiabilidade
- O Dango deteta quando bloqueia ou terminou inesperadamente, regista-o no respetivo registo e propõe um relatório no arranque seguinte; tudo fica no seu Mac.
- Sair já não fica à espera de uma mensagem de erro sobre um espaço de trabalho que aparece enquanto o Dango sai.
- Anular uma mudança de nome em vários ficheiros logo a seguir também reverte os ficheiros que não estão abertos.
- O terminal já não deixa de desenhar quando várias janelas pedem o respetivo tipo de letra no mesmo momento.
- Os comandos com nome alterado nos seus próprios atalhos de teclado são transferidos automaticamente.
- Depois de um duplo clique na árvore de ficheiros abrir um ficheiro, o clique seguinte já não se perde: os separadores de PDF, documentos Word e arquivos voltam a fechar com o primeiro clique no botão de fechar.
