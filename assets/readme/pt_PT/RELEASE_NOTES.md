## Editor
- A paleta de comandos (⇧⌘P) lista todos os comandos da barra de menus com o respetivo atalho e caminho no menu, e executa-os tal como o menu.
- «Expandir seleção» (⌃⇧⌘→) e «Reduzir seleção» (⌃⇧⌘←) alargam a seleção passo a passo ao código à volta e voltam a reduzi-la. A recolha de blocos, a estrutura, o trilho de navegação e o deslocamento fixo funcionam agora também sem servidor de linguagem para Rust, Go, TypeScript, JavaScript, Python e JSON.
- Com vários cursores, um acento escrito com uma tecla morta ou escolhido no menu de uma tecla mantida premida entra em cada cursor, e um cursor adicionado acima ou abaixo vai para onde a tecla de seta iria, também ao lado de emojis e em linhas com quebra.
- Os ficheiros com 20 MB ou mais, e os ficheiros com uma linha de mais de 10 000 caracteres, como bundles minificados, abrem só de leitura, sem cores, recolha de blocos e servidor de linguagem, com um aviso por cima do texto.
- Escrever em ficheiros muito grandes é mais rápido: num ficheiro de 10 MB, cada tecla aparece em cerca de 11 ms.
- TypeScript e JavaScript mostram sugestões incorporadas para os nomes e os tipos dos parâmetros.
- As build tags do Go definidas como `goBuildTags` no `.dango/settings.json` do projeto chegam ao gopls, pelo que os ficheiros com restrições de build recebem os seus erros e conclusões.

## Alterações vindas de fora
- Um checkout do Git ou um agente que altera muitos ficheiros de uma vez já não bloqueia a app.
- Os ficheiros abertos em pastas que a lista de ficheiros nunca expandiu acompanham de imediato uma alteração no disco, e não apenas quando o Dango passa para a frente.
- Um editor sem alterações por guardar mantém o cursor, a linha no topo do ecrã e o histórico de desfazer quando um agente reescreve o seu ficheiro.
- Uma mudança de nome em vários ficheiros é desfeita em todos com um único ⌘Z, também em ficheiros que nenhum editor mostra, desde que nenhum deles tenha mudado entretanto.

## Barra de ferramentas
- O botão do branch tem uma largura fixa, pelo que mudar de branch já não faz a barra de ferramentas engasgar; os nomes de branch longos são encurtados.
