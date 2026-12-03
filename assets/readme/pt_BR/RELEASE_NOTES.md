## Espaços de Trabalho Remotos
- “Computador Remoto…”, em “+” no painel Espaços de Trabalho, abre um espaço de trabalho em outra máquina via SSH, ao lado das suas pastas. Os terminais e os agentes de IA rodam lá; a linha dele mostra a conta, a pasta e a conexão, e o menu de contexto oferece “Reconectar”, “Desanexar” e “Editar Conexão…”. Depois de reiniciar, ele volta conectado.
- A lista de arquivos, a busca, “Abrir Rapidamente” e a pré-visualização trabalham sobre uma cópia somente leitura dos arquivos que acompanha o servidor. Salvar, criar, renomear e apagar acontecem no servidor.
- O Git roda no servidor: estado, preparação, commit, descarte, stash e push, com as marcas de alteração no editor.
- Os servidores de linguagem rodam neste Mac sobre a cópia, sem iniciar nada que o projeto configure. Testes, Prettier, Docker, portas encaminhadas, CI e pontos de restauração rodam no servidor assim que você escolhe “Executar no Servidor”.
- O depurador executa o adaptador dele no servidor para Go, Node.js, Python e Rust (o Rust precisa de LLDB lá); os pontos de interrupção são definidos e atingidos nos arquivos da cópia.

## Espaços de Trabalho
- O ponto de um espaço de trabalho no painel Espaços de Trabalho acompanha seus agentes na hora.
