## Editor
- A paleta de comandos (⇧⌘P) lista todos os comandos da barra de menus com seu atalho e o caminho no menu, e os executa como o menu faz.
- “Expandir Seleção” (⌃⇧⌘→) e “Reduzir Seleção” (⌃⇧⌘←) ampliam a seleção passo a passo para o código ao redor e a reduzem de novo. O recolhimento, a estrutura, as trilhas de navegação e a rolagem fixa agora também funcionam sem servidor de linguagem para Rust, Go, TypeScript, JavaScript, Python e JSON.
- Com vários cursores, um acento digitado com uma tecla morta ou escolhido no menu de uma tecla mantida pressionada entra em cada cursor, e um cursor adicionado acima ou abaixo vai para onde a tecla de seta iria, também ao lado de emojis e em linhas quebradas.
- Arquivos de 20 MB ou mais, e arquivos com uma linha de mais de 10.000 caracteres, como bundles minificados, abrem somente para leitura, sem cores, recolhimento e servidor de linguagem, com um aviso acima do texto.
- Digitar em arquivos muito grandes ficou mais rápido: em um arquivo de 10 MB, cada tecla aparece em cerca de 11 ms.
- TypeScript e JavaScript mostram dicas embutidas para nomes e tipos de parâmetros.
- As build tags do Go definidas como `goBuildTags` no `.dango/settings.json` do projeto chegam ao gopls, então arquivos com restrições de build recebem seus erros e preenchimentos.

## Alterações externas
- Um checkout do Git ou um agente que altera muitos arquivos de uma vez não trava mais o app.
- Arquivos abertos em pastas que a lista de arquivos nunca expandiu acompanham na hora uma alteração no disco, e não só quando o Dango volta para a frente.
- Um editor sem alterações não salvas mantém o cursor, a linha no topo da tela e o histórico de desfazer quando um agente reescreve o arquivo dele.
- Uma renomeação em vários arquivos é desfeita em todos com um único ⌘Z, também em arquivos que nenhum editor mostra, desde que nenhum deles tenha mudado depois.

## Barra de Ferramentas
- O botão de branch tem largura fixa, então trocar de branch não faz mais a barra de ferramentas engasgar; nomes de branch longos são encurtados.
