## Espaços de trabalho remotos
- “Computador remoto…”, em “+” no painel Espaços de trabalho, abre um espaço de trabalho noutra máquina através de SSH, ao lado das suas pastas. Os terminais e os agentes de IA são executados lá; a respetiva linha mostra a conta, a pasta e a ligação, e o menu de contexto oferece “Voltar a ligar”, “Desanexar” e “Editar ligação…”. Após um reinício, volta a ligar-se.
- A lista de ficheiros, a pesquisa, “Abrir rapidamente” e a pré-visualização trabalham sobre uma cópia só de leitura dos ficheiros que acompanha o servidor. Guardar, criar, alterar o nome e eliminar são feitos no servidor.
- O Git é executado no servidor: estado, preparação, commit, descartar, stash e push, com as marcas de alteração no editor.
- Os servidores de linguagem são executados neste Mac sobre a cópia, sem iniciar nada do que o projeto configura. Testes, Prettier, Docker, portas reencaminhadas, CI e pontos de restauro são executados no servidor assim que escolher “Executar no servidor”.
- O depurador executa o respetivo adaptador no servidor para Go, Node.js, Python e Rust (o Rust precisa lá de LLDB); os pontos de interrupção são definidos e atingidos nos ficheiros da cópia.

## Espaços de trabalho
- O ponto de um espaço de trabalho no painel Espaços de trabalho acompanha de imediato os respetivos agentes.
