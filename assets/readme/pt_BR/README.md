<p><img src="../../readme-icon.png" alt="Ícone do Dango" width="147" height="147"></p>

# Dango

**O editor nativo para macOS para trabalhar com agentes de programação.**

O Dango reúne o código, os agentes que o alteram e tudo ao redor em uma janela, com cada projeto como um espaço de trabalho na barra lateral, neste Mac ou em um servidor via SSH: um editor com servidores de linguagem e previsões enquanto você digita, terminais, um navegador, Git, CI, um depurador e threads de IA com Claude, Codex, Antigravity, OpenCode ou um agente integrado ao app. A Software Factory transforma um objetivo em uma ordem de serviço que os agentes planejam, constroem e verificam, enquanto você aprova o plano e aceita o resultado, e o app para iPhone fica de olho nos seus agentes quando você está longe do Mac. Cada agente trabalha na mesma linha do tempo, pergunta antes de alterar arquivos ou executar comandos e deixa um ponto de restauração antes de cada prompt, para que você possa revisar e retroceder o que ele fez, mensagem por mensagem. Nada que uma pasta configure é executado antes que você confie nela, e o texto de fora chega a um agente marcado como não confiável. Dite no editor e no campo de mensagem; o reconhecimento de fala pode ficar no seu Mac. O Dango é escrito em Rust sobre controles AppKit de verdade, sem Electron, fala 35 idiomas e não tem telemetria.

[![Baixar Dango (Apple Silicon)](https://img.shields.io/badge/Baixar_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Baixar Dango (Intel)](https://img.shields.io/badge/Baixar_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): assinados e notarizados pela Apple, para macOS 14 ou posterior em Apple Silicon e Intel.

**Encontrou um bug?** [Abra uma issue](https://github.com/sventmueller/dango/issues/new) e diga com qual agente e em que tipo de projeto ele aconteceu.

[![Rust, edição 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 ou posterior](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon e Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit via objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 idiomas de interface](https://img.shields.io/badge/languages-35-4C9A2A) ![Sem telemetria](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Assinado com Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Licença: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#licença)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · **Português (Brasil)** · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Sumário

- [Recursos em resumo](#recursos-em-resumo)
- [Requisitos](#requisitos)
- [Instalação](#instalação)
- [Primeiros passos](#primeiros-passos)
- [Espaços de trabalho](#espaços-de-trabalho)
  - [Espaços de trabalho remotos](#espaços-de-trabalho-remotos)
- [Agentes de IA](#agentes-de-ia)
  - [A linha do tempo](#a-linha-do-tempo)
  - [Permissões e modos](#permissões-e-modos)
  - [Pontos de restauração e worktrees](#pontos-de-restauração-e-worktrees)
  - [Ferramentas para agentes](#ferramentas-para-agentes)
  - [Passar uma thread](#passar-uma-thread)
  - [Contas](#contas)
- [Software Factory](#software-factory)
- [Automação](#automação)
- [App para iPhone](#app-para-iphone)
  - [Instalar o app no seu iPhone](#instalar-o-app-no-seu-iphone)
- [Editor](#editor)
- [Servidores de linguagem](#servidores-de-linguagem)
- [Testes](#testes)
- [Depurador](#depurador)
- [Terminal](#terminal)
- [Navegador](#navegador)
- [Git](#git)
- [CI](#ci)
- [Contêineres](#contêineres)
- [Markdown](#markdown)
- [Ditado](#ditado)
- [Confiança](#confiança)
- [Sandbox](#sandbox)
- [Aparência e acessibilidade](#aparência-e-acessibilidade)
- [Idiomas](#idiomas)
- [Atalhos de teclado](#atalhos-de-teclado)
- [Privacidade e segurança](#privacidade-e-segurança)
- [Onde ficam os dados](#onde-ficam-os-dados)
- [Limitações conhecidas](#limitações-conhecidas)
- [Compilar a partir do código-fonte](#compilar-a-partir-do-código-fonte)
- [Licença](#licença)

## Recursos em resumo

- **Todos os agentes em uma linha do tempo.** Claude pelo seu próprio comando `claude`, Codex, Antigravity e OpenCode pelo Agent Client Protocol, outros do registro ACP e um agente integrado ao app para Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama e LM Studio. Respostas, chamadas de ferramentas, pedidos de permissão, planos, pendências, subagentes e tarefas em segundo plano têm a mesma aparência, seja qual for o agente.
- **Revisar e retroceder.** Antes de cada prompt, o Dango guarda um ponto de restauração. O que um agente alterou pode ser revisado e retrocedido por mensagem, e uma thread pode trabalhar em uma worktree Git própria e entregar o trabalho por mesclagem ou cherry-pick.
- **Agentes que usam o Dango.** Todo agente recebe as ferramentas do Dango sem configuração: ele inicia outros agentes e os acompanha, consulta os servidores de linguagem, olha a sua página em uma aba de navegador própria e lê terminais e logs de CI. Tudo o que tem algum efeito pergunta a você antes. Uma thread que chega ao limite continua com outro agente.
- **Espaços de trabalho, locais e remotos.** Cada projeto é um espaço de trabalho na barra lateral da janela; um clique alterna, e os outros continuam em execução. Um espaço de trabalho também pode ficar em um servidor: o Dango se conecta com o seu próprio `ssh`, executa terminais, Git e agentes ali e mantém uma cópia somente leitura no Mac. Arquivos, terminais, páginas web, threads de IA, diffs e pré-visualizações são abas do macOS, e uma aba se divide em áreas. A barra lateral contém Espaços de Trabalho, Arquivos, Busca, Agentes, Software Factory, Automação, Git, Testes, Depurar, Contêineres e CI.
- **A Software Factory.** Uma ordem de serviço é um objetivo com critérios que você pode verificar. Agentes com papéis fixos a planejam, constroem e revisam em uma worktree própria; você aprova o plano e aceita o resultado, e nada é mesclado sem você.
- **A automação.** O prompt de um agente, um script ou uma ordem de serviço nos horários que você definir, neste Mac ou em um servidor, mesmo com o Dango fechado. As issues do GitHub e do GitLab só são realizadas depois que um mantenedor as libera.
- **O app para iPhone.** Seus espaços de trabalho, threads de agentes, ordens de serviço, Git, CI, terminais e arquivos no celular, pelo seu próprio iCloud: responda a uma pergunta de um agente, envie um prompt, veja o que ele alterou ou converse com o app no carro. Ele ainda não está na App Store; veja [Instalar o app no seu iPhone](#instalar-o-app-no-seu-iphone).
- **Um editor de código de verdade.** Cores de sintaxe, vários pontos de inserção, recolhimento, `.editorconfig`, servidores de linguagem para 21 linguagens com preenchimento, ir para a definição, referências, renomear, correções rápidas e hierarquias, e previsões enquanto você digita do GitHub Copilot ou de um modelo local.
- **Depurador, Git e CI integrados.** Pontos de interrupção e execução passo a passo para Rust, C, C++, Swift, Go, JavaScript, TypeScript e Python; preparar blocos isolados, branches, stashes, conflitos e um grafo de commits; execuções, jobs e logs do GitHub Actions e do GitLab CI.
- **O terminal do Tapa.** Blocos de comando cuja saída você copia, salva ou entrega a um agente, um campo de entrada com sugestões do seu histórico e do projeto, busca em todo o histórico, imagens do Kitty, Sixel e iTerm2, e notificações e progresso dos programas que rodam nele.
- **Cuidadoso com as suas pastas.** Uma pasta em que você não confia não inicia nada: nem processos Git, nem servidores de linguagem, nem hooks, nem agentes. Comandos Git destrutivos nunca são permitidos para sempre, e os commits são verificados em busca de segredos.
- **Ditado.** Fale no editor e no campo de mensagem, online pela OpenAI ou pela Groq ou localmente com Whisper e Parakeet.
- **Nativo de ponta a ponta.** Janelas, abas, menus e barras de ferramentas do AppKit, TextKit 2 para o editor, Metal para o terminal, WebKit só na aba do navegador. Modo escuro, Aumentar contraste e VoiceOver funcionam como em qualquer app do Mac.
- **No seu idioma.** A interface está disponível em 35 idiomas: alemão, árabe, catalão, checo, chinês (simplificado), chinês (tradicional), coreano, croata, dinamarquês, eslovaco, esloveno, espanhol, finlandês, francês, grego, hebraico, hindi, holandês, húngaro, indonésio, inglês, italiano, japonês, malaio, norueguês, polonês, português (Brasil), português (Portugal), romeno, russo, sueco, tailandês, turco, ucraniano e vietnamita.

## Requisitos

- macOS 14 Sonoma ou posterior, em Apple Silicon ou Intel. O Dango é desenvolvido e testado no macOS 27.
- Para as threads de IA, o agente que você quer usar; veja [Agentes de IA](#agentes-de-ia).
- Para os servidores de linguagem e os adaptadores de depuração, que o Dango instala quando você pede: Go para gopls e `dlv`; Node.js para os servidores de TypeScript, Python, PHP, JSON, YAML, CSS, HTML e shell e para o depurador de JavaScript; as Xcode Command Line Tools para clangd, sourcekit-lsp e `lldb-dap`. O rust-analyzer é baixado das versões dele no GitHub.
- Para as previsões enquanto você digita, um plano do GitHub Copilot (o gratuito serve) ou um modelo fill-in-the-middle no Ollama ou no LM Studio.
- Para espaços de trabalho remotos, acesso `ssh` a um servidor Linux ou macOS com `sha256sum` ou `shasum`, `find` e `mv`; nada precisa ser instalado ali.
- Para o app para iPhone, um iPhone com iOS 18 ou posterior, com sessão iniciada na mesma Conta Apple que o Mac, e, para o controle por voz, a sua própria chave da OpenAI.

## Instalação

**Pela imagem de disco.** Cada versão tem duas imagens de disco, `Dango-<version>-arm64.dmg` para Apple Silicon e `Dango-<version>-x86_64.dmg` para Intel, ambas assinadas com um Developer ID e notarizadas pela Apple. Abra a do seu Mac e arraste o Dango para a pasta Aplicativos. O Homebrew escolhe a correta com `brew install --cask sventmueller/tap/dango`.

**Atualizações.** O Dango instalado pela imagem de disco se mantém atualizado com o [Sparkle](https://sparkle-project.org). Na segunda abertura, ele pergunta se pode buscar atualizações sozinho; até você concordar, não faz nenhuma solicitação. **Dango › Buscar Atualizações…** busca na hora. As atualizações são assinadas com a chave própria do app, que o Sparkle verifica antes de instalar qualquer coisa. Uma versão compilada por você não tem atualizador.

**Pelo código-fonte.** Veja [Compilar a partir do código-fonte](#compilar-a-partir-do-código-fonte) e depois mova `target/release/Dango.app` para `/Applications`.

**O comando de terminal.** **Dango › Instalar Comando “dango”…** grava um pequeno script em `~/.local/bin/dango`, sem privilégios de administrador; `~/.local/bin` precisa estar no seu `PATH`. Depois, `dango .` abre a pasta atual e `dango file.rs` um arquivo. O Dango nunca substitui ali um arquivo que ele mesmo não tenha gravado.

## Primeiros passos

1. **Abra uma pasta** com ⌘O ou `dango <folder>`. Na primeira vez, o Dango pergunta se você confia nela (veja [Confiança](#confiança)).
2. **A barra lateral** alterna entre Espaços de Trabalho, Arquivos (⌘1), Busca (⌘2), Agentes (⌘3), Software Factory (⌘9), Git (⌘4), Testes (⌘5), Depurar (⌘6), Contêineres (⌘8) e CI (⌘7); um clique com o botão direito oculta os que você não usa, e ⌃⌘S recolhe a barra lateral.
3. **Cada documento é uma aba** da janela, as abas do próprio macOS. O “+” no fim da barra de abas e ⌘T oferecem um arquivo novo, um terminal, o navegador e cada agente instalado, também em uma worktree Git própria; mantendo o “+” pressionado, aparece o mesmo como menu. **Visualizar › Áreas** divide uma aba à direita (⌃⌘T) ou para baixo (⌃⌥⌘T).
4. **Abrir Rapidamente** com ⌘P encontra arquivos, e com `#` os símbolos do projeto; ⇧⌘F busca e substitui no projeto.
5. **Converse com um agente** em uma aba de IA. ⌘Esc leva o foco do teclado ao campo de mensagem dele e de volta.
6. **Ajustes** com ⌘, contém as páginas Geral, Terminal, CI, Agentes, Software Factory, Agente Integrado, Servidor de linguagem, Ditado e Previsão.

A barra de ferramentas contém voltar e avançar pelos lugares que você editou (⌃- e ⌃⇧-), a branch, botões para um novo terminal, uma nova thread de IA e uma nova aba do navegador, Dividir à Direita e Dividir para Baixo, o campo de entrada do terminal, Abrir Rapidamente e o resumo de Atividade, que lista tudo o que está em execução. A primeira aba de um espaço de trabalho é a página inicial dele, com a branch, as alterações e o estado de CI do projeto e as sessões recentes para continuar. **Abrir ao Lado** no menu de contexto de um arquivo mostra um segundo documento ao lado do primeiro. Depois de uma reinicialização ou de uma falha, cada janela volta com suas abas, e editores com texto não salvo voltam com esse texto. Imagens, áudio, vídeo, fontes e documentos do Office abrem em uma aba pela Visualização Rápida, PDFs pelo PDFKit.

## Espaços de trabalho

O painel Espaços de Trabalho, no topo da barra lateral, lista os projetos de uma janela. Um clique alterna para um deles enquanto os outros continuam em execução, e um ponto indica um espaço de trabalho cujos agentes estão trabalhando ou esperando por você. Arraste as linhas para reordená-las; o menu de contexto renomeia, mostra no Finder, copia o caminho ou remove um espaço de trabalho, e o “+” oferece pastas recentes e **Computador Remoto…**. Uma pasta que você abre entra na janela da frente, **Janela › Novo Espaço de Trabalho…** adiciona um, e ⌃⌘] e ⌃⌘[ alternam para o próximo e o anterior. As janelas voltam com seus espaços de trabalho ao abrir o app. **Ajustes › Geral › Espaços de trabalho na barra lateral** desativa isso, e cada pasta volta a ter uma janela própria.

### Espaços de trabalho remotos

**Computador Remoto…** no painel Espaços de Trabalho, ou **Arquivo › Abrir Pasta em Computador Remoto…**, abre uma pasta em um servidor via SSH. O Dango usa o `ssh` do sistema com a sua configuração e as suas chaves e não instala nada no servidor. A linha mostra a conta, a pasta e se a conexão está ativa; o menu de contexto dela reconecta, desconecta ou edita a conexão, e o espaço de trabalho se reconecta depois de uma reinicialização.

- **No servidor:** terminais, agentes, salvar, criar, renomear e apagar arquivos, e Git com status, preparação, commits, stashes e push. O depurador é executado ali para Go, Node.js, Python e Rust (Rust precisa do LLDB no servidor).
- **No Mac:** uma cópia somente leitura da pasta, que a lista de arquivos, a busca, Abrir Rapidamente, a pré-visualização e os servidores de linguagem leem. Só o espelhamento do Dango grava nela.
- **Depois que você pede:** testes, Prettier, Docker, portas encaminhadas, CI, pontos de restauração e agentes só iniciam no servidor depois de **Executar no Servidor…**, já que executam ali o código do projeto.

## Agentes de IA

| Agente | Como é executado | Do que precisa |
|---|---|---|
| Claude | o comando `claude`, com o qual o Dango fala diretamente pelo protocolo stream-json | `claude` instalado e com sessão iniciada; o Dango procura no `PATH` do shell de login, em `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` e `/usr/local/bin`. O login acontece só no próprio `claude` |
| Codex | `codex-acp` pelo Agent Client Protocol (ACP) | Node.js e npm; o Dango instala o pacote de versão fixada quando você pede |
| Antigravity | `agy acp` | o seu próprio `agy` no `PATH`, ou o download de versão fixada, instalado quando você pede |
| OpenCode | `opencode acp` | o seu próprio `opencode` no `PATH`, ou o download de versão fixada, instalado quando você pede |
| Outros agentes ACP | do registro ACP, buscado só quando você pede | o que a entrada do registro indicar; entradas sem checksum só são instaladas depois que você confirma |
| Agente integrado | integrado ao app, com ferramentas para arquivos, busca, comandos, diagnósticos e requisições web | uma chave de API para Anthropic, OpenAI, Google Gemini ou OpenRouter, guardada nas Chaves; Ollama ou LM Studio neste Mac sem chave; qualquer servidor que fale a API da OpenAI ou da Anthropic |

**Ajustes › Agentes** mostra quais agentes este Mac tem, instala os outros e suas atualizações e abre o registro ACP. Os agentes que o Dango instala ficam fixados em versões testadas e são verificados pelos checksums publicados (npm integrity ou SHA-256); o Dango não executa pacotes `npx` sem versão.

### A linha do tempo

Cada agente trabalha em uma aba de IA com a mesma linha do tempo: respostas, chamadas de ferramentas com a saída delas, pedidos de permissão, perguntas, planos para aprovar e comentar (⌥⌘K), pendências, subagentes e tarefas em segundo plano. Dois botões no cabeçalho da aba listam os subagentes e processos em segundo plano em execução. Mencione um arquivo, `@terminal` ou `@browser` para passar o conteúdo ao agente. Um ponto verde na aba indica uma sessão trabalhando, um vermelho uma sessão esperando por você, e uma notificação avisa quando ela termina ou espera enquanto você olha para outro lugar. Para o Claude, a linha de status mostra o contexto e o uso.

### Permissões e modos

Threads novas começam no modo “Manual”: o agente pergunta antes de alterar arquivos ou executar comandos. Para comandos Git destrutivos (`push --force`, `reset --hard`, `clean -fd`), o Dango não oferece “Permitir Sempre”. O agente integrado guarda suas regras de “Permitir Sempre” por projeto, lista-as em **Ajustes › Agente Integrado** e pergunta toda vez nos comandos Git destrutivos, seja o que for que esteja guardado; o Claude e os agentes ACP guardam essas regras na própria configuração. Com “Permitir Tudo” e sem sandbox, a thread mostra um aviso permanente.

### Pontos de restauração e worktrees

Antes de cada prompt, o Dango guarda um ponto de restauração, como commit em `refs/ide-checkpoints/` no repositório do projeto, ou em uma pasta própria para um projeto sem Git; um push ou fetch comum nunca os leva junto. O que um agente alterou pode ser revisado e retrocedido por mensagem. Uma thread pode trabalhar em uma worktree Git própria: o painel Git mostra o que ela alterou e incorpora o trabalho por mesclagem ou cherry-pick.

### Ferramentas para agentes

Os agentes das suas threads recebem as ferramentas do próprio Dango ao iniciar, por um servidor MCP local chamado `dango`; os arquivos de configuração deles continuam como estão. Com elas, um agente

- lê outras threads, também as anteriores e o que elas alteraram, terminais, execuções de CI, ordens de serviço e o que resta das suas assinaturas, vê o que você tem aberto e selecionado, mostra a você um arquivo ou um diff e envia uma notificação;
- inicia outros agentes em abas próprias, no máximo três ao mesmo tempo, acompanha e para esses agentes. Um agente iniciado assim trabalha no modo mais próximo do modo do agente que o iniciou e não pode iniciar outros. **Parar Tudo** no painel Agentes para todos juntos;
- encontra definições, usos, chamadores, tipos, implementações, documentação e problemas com os servidores de linguagem que o Dango instalou, iniciando o certo se nenhum estiver em execução, renomeia no projeto inteiro, formata e move arquivos junto com os imports deles;
- executa seus testes no painel Testes e usa o depurador: pontos de interrupção, execução passo a passo, variáveis e expressões, em uma sessão que você acompanha;
- usa um navegador próprio com até oito abas e nenhum dos seus logins: lê páginas, clica, arrasta, digita, preenche formulários, responde a diálogos, envia e baixa arquivos, executa JavaScript, lê o console e as requisições de rede, responde a requisições no lugar do servidor e mostra uma página em outro tamanho, no modo escuro ou como o navegador de um iPhone. Tira imagens da página, inteira ou de um elemento, e salva PDFs. Um agente em um espaço de trabalho remoto abre ali o `localhost` da própria máquina;
- abre terminais, digita neles e os fecha, faz commits e pushes, executa jobs de CI de novo, conduz ordens de serviço e configura automações.

Ler no próprio projeto do agente não pergunta nada. Iniciar agentes, executar testes e programas, ler outro projeto e cada site fora deste Mac perguntam uma vez por projeto, e páginas incorporadas de outros sites ficam vazias até o site delas ser permitido; terminais, commits, pushes, CI, ordens de serviço, automações e cada envio de arquivo a um site perguntam todas as vezes. Os envios aceitam somente arquivos do projeto ou da pasta própria do navegador, e nenhum que pareça conter chaves ou senhas. Nenhuma ferramenta responde a pedidos de permissão, aceita ordens de serviço, confia em uma pasta ou altera ajustes de segurança. O que você permitiu pode ser retirado em **Ajustes › Agentes**, onde as ferramentas também podem ser desligadas, o navegador, os servidores de linguagem e os testes com o depurador separadamente.

Claude, Codex, OpenCode e Antigravity também podem usar as ferramentas a partir de qualquer outro terminal: o Dango pergunta uma vez se deve se registrar neles, pelo próprio comando `mcp add` de cada um, e cada um tem sua chave na mesma página.

### Passar uma thread

**Passar Para**, no cabeçalho de uma thread, no menu de contexto do painel Agentes e no aviso de um limite atingido, abre uma aba com outro agente na mesma pasta. Ele recebe como primeira mensagem a tarefa, um histórico resumido e os arquivos alterados, e continua. O agente anterior não precisa ajudar, então isso funciona no limite dele; a thread dele permanece e diz quem a assumiu. Um agente a quem você pedir pode passar a própria tarefa adiante, com um resumo dele.

### Contas

**Ajustes › Agentes › Usar Várias Contas** adiciona um menu de contas à barra de ferramentas. Ele alterna entre a sua própria sessão do `claude` ou do `codex`, outras assinaturas, cada uma com sessão iniciada por `claude auth login` ou `codex login` em uma pasta de configuração própria, e chaves de API, que ficam nas Chaves. O menu mostra os limites de cinco horas e semanais de cada assinatura, e novas sessões e ordens de serviço usam a conta que você escolheu.

## Software Factory

A Software Factory (⌘9) executa ordens de serviço: um objetivo com critérios que você pode verificar, escrito à mão ou tirado de uma issue com **Converter em Ordem de Serviço** no painel CI. **Arquivo › Nova Ordem de Serviço…** abre um rascunho, que aceita arquivos, imagens e texto, verificados antes em busca de segredos. Com planejamento, um planejador escreve a especificação, pode fazer perguntas a você ou dividir o objetivo em duas a oito subordens, e você a aprova; diretamente, o construtor começa na hora. Uma ordem simples é o caminho leve para algo pequeno: um agente sem planejador nem revisor, critérios só se você quiser, depois as verificações do projeto e a sua aceitação. Agentes com papéis fixos, planejador, construtor, revisor e ajudante, trabalham em uma worktree Git própria, e as verificações do projeto e o revisor são executados antes de você ver o resultado.

A aba da ordem de serviço mostra o que está em execução agora, o diff com aceitar e descartar por bloco, e o relatório de testes. Você aceita o resultado, e só então ele é mesclado; se você pedir, a fábrica faz push da branch, abre um pull request ou merge request e comenta na issue, depois que o gitleaks não encontrou nenhum segredo. A primeira ordem de serviço em um projeto configura a fábrica com uma execução de teste, e só uma execução verde grava `.dango/factory.toml`. **Ajustes › Software Factory** define o orçamento por ordem de serviço, quantas são executadas ao mesmo tempo e se as pausadas são retomadas depois de uma reinicialização.

## Automação

O painel Automação lista o que é executado sozinho no projeto, cada item com um interruptor, o próximo horário e como foi a última vez. Selecionar um deles abre uma aba em que você o configura, executa na hora e lê as últimas 30 execuções. Uma automação é uma destas quatro coisas:

- **um prompt** para um agente em uma aba própria, no modo de permissão que você escolher;
- **um script** com o ambiente do seu shell de login;
- **uma ordem de serviço** da Software Factory, simples ou com planejador e revisor; nenhuma é criada enquanto a anterior ainda estiver aberta;
- **issues liberadas** do GitHub, GitLab, Forgejo ou Gitea, até o número por execução que você definir, cada uma como ordem simples.

Ela é executada a cada tantos minutos, em dias da semana, uma vez por mês ou uma única vez. Quem a executa é o Dango Server, neste Mac ou no servidor de um espaço de trabalho remoto, então o próprio Dango pode estar fechado; um Mac que estava em repouso no horário recupera a execução uma vez ao despertar. Uma execução tem duração máxima, uma automação que falha três vezes seguidas se desativa, e **Pausar Tudo** suspende todos os agendamentos do servidor.

O que precisa de você fica no topo do painel, em **Aguardando você**: perguntas, alterações para aceitar, falhas e constatações. Um agente que não encontrou nada a informar fica em silêncio.

**Uma issue só é realizada depois que um mantenedor a libera.** Ou você a libera no painel depois de ler o texto, ou, se você permitir isso no projeto, um rótulo faz isso no GitHub e no GitLab. O Dango então verifica quem aplicou o rótulo, se essa pessoa é hoje mantenedora ou tem função superior e se o título e o texto não mudaram desde então; se algo disso não puder ser confirmado, a issue aguarda o seu clique. Comentários nunca são lidos, e nada vai para o repositório antes de você aceitar. Scripts e prompts são executados com as suas permissões e sem sandbox; para trabalhar com texto de outras pessoas, use uma ordem de serviço.

## App para iPhone

O app para iPhone mostra os espaços de trabalho de todos os seus Macs com seus terminais, threads de agentes e ordens de serviço, e começa pelo que precisa de você: perguntas de agentes, ordens de serviço esperando em uma etapa de aprovação, pipelines com falha e terminais. Pelo celular, você pode:

- **acompanhar uma thread de agente,** enviar um prompt, responder às perguntas e aos pedidos de permissão dele, pará-lo ou iniciar um novo, e ver o que ele alterou por ponto de restauração, com o diff e a opção de retroceder;
- **responder por uma notificação:** quando um agente espera por uma permissão, a notificação traz Permitir e Negar;
- **ver o Git e a CI,** fazer commit e push em uma pasta confiável, reexecutar jobs com falha ou pedir a um agente que os corrija;
- **ler as últimas linhas de um terminal,** parar o comando em execução, digitar um comando quando o shell está esperando e abrir um novo terminal;
- **acompanhar e aprovar ordens de serviço** da Software Factory;
- **navegar pelos arquivos,** ler e editar arquivos de texto de até 256 KB, criar novos e pré-visualizar imagens, PDFs, áudio, vídeo e documentos de até 20 MB;
- **conversar com o app** pela Realtime API da OpenAI com a sua própria chave, por exemplo no carro via Bluetooth, e ditar no campo de mensagem de uma thread. Um minuto de conversa custa cerca de 2 a 5 centavos de dólar. Commits, pushes, retrocessos e aceitar uma ordem de serviço não estão disponíveis por voz, e uma permissão só é concedida depois que o app a leu em voz alta e você disse sim.

Não há um servidor próprio do Dango: o Mac e o celular trocam o estado e os comandos pelo banco de dados privado do iCloud da sua Conta Apple. Ative **Ajustes › Geral › iPhone › Conectar ao App do iPhone** em cada Mac que você quer ver; enquanto estiver desativado, esse Mac não grava nada no iCloud. Os agentes continuam rodando no Mac, então ele precisa estar acordado: um comando para um Mac em repouso espera até dez minutos, e o app avisa quando um Mac não responde. Arquivos fora do projeto e segredos como `.env` nunca vão para o celular.

### Instalar o app no seu iPhone

O app ainda não está na App Store. Até lá, ele só chega a um iPhone compilado a partir do código-fonte e assinado pela equipe de desenvolvedores da Apple dona do contêiner do iCloud do Dango, para que possa falar com o Dango lançado:

1. Prepare o Mac como em [Compilar a partir do código-fonte](#compilar-a-partir-do-código-fonte), com o Xcode instalado e o rustup, que adiciona os alvos de iOS indicados em `rust-toolchain.toml`.
2. O certificado Apple Development da equipe precisa ser a única identidade “Apple Development” nas Chaves de início de sessão.
3. O iPhone precisa estar registrado no perfil de desenvolvimento da equipe, `assets/provisioning/companion-development.mobileprovision`; registrar um celular significa um novo perfil no repositório.
4. No iPhone, ative **Ajustes › Privacidade e Segurança › Modo de Desenvolvedor**, conecte-o ao Mac por cabo uma vez e confie no Mac.
5. Execute `cargo xtask companion --device`. Ele compila o app, assina-o, instala-o no primeiro iPhone pareado e o inicia.
6. No Dango no Mac, ative **Conectar ao App do iPhone**; para o controle por voz, digite a sua chave da OpenAI nos ajustes do app, onde ela fica nas Chaves do celular.

Sem o certificado da equipe, o app ainda roda no Simulador do iPhone: `cargo xtask companion --demo --show` o inicia com dados de exemplo.

## Editor

- **Cores de sintaxe, números de linha e marcas de alteração** em relação ao último commit, buscar e substituir, Abrir Rapidamente (⌘P) e busca no projeto (⇧⌘F).
- **O recuo** segue o arquivo e o `.editorconfig`: tabulações ou espaços, recuo automático, pares de parênteses.
- **Vários pontos de inserção:** ⌥-clique, ⌥-arrastar para uma coluna, ⌃⇧↑ e ⌃⇧↓, ⌘D para a próxima ocorrência. **Expandir Seleção** (⌃⇧⌘→) e **Reduzir Seleção** (⌃⇧⌘←) aumentam e diminuem a seleção seguindo a estrutura do código.
- **Paleta de Comandos** (⇧⌘P) encontra pelo nome cada comando dos menus.
- **Recolhimento** (⌥⌘← e ⌥⌘→, com ⇧ para tudo), ativar ou desativar comentário (⌘/), ir para a linha (⌃G), espaços visíveis e quebrar linhas (⌥Z). Para Rust, Go, TypeScript, JavaScript, Python e JSON, o recolhimento, a estrutura, a trilha de navegação e a Rolagem Fixa funcionam sem servidor de linguagem.
- **Os arquivos mantêm a codificação**, a marca de ordem de bytes e os finais de linha. Um arquivo alterado no disco é recarregado quando o editor não tem texto não salvo; caso contrário, uma barra oferece as diferenças e uma mesclagem. Um arquivo de 20 MB ou mais, ou com uma linha de mais de 10.000 caracteres, abre somente para leitura, com um aviso.
- **Previsões enquanto você digita.** Enquanto você digita, aparece uma sugestão em cinza, e Tab a aceita. Ela vem do GitHub Copilot ou de um modelo local no Ollama ou no LM Studio, conforme a escolha em **Ajustes › Previsão**; um modelo local mantém o seu código neste Mac.
- **Minimapa e Rolagem Fixa** (menu Editor): uma imagem estreita do arquivo inteiro ao lado do texto, e as linhas de cabeçalho dos blocos em que está a linha do topo, fixadas acima dela.
- **Diagnósticos no Fim da Linha** (menu Visualizar): a mensagem mais grave de cada linha após um segundo de pausa, com um símbolo para a sua gravidade.
- **Pré-visualização ao vivo de páginas estáticas:** Editor › Abrir em Aba do Navegador serve as páginas de uma pasta confiável pelo próprio Dango e recarrega a aba quando um arquivo é salvo.
- **Prettier** formata JavaScript, TypeScript, CSS, HTML, Markdown e mais onde o projeto o configura, com o próprio `node_modules/.bin/prettier` do projeto; o ajuste `formatter` escolhe o formatador por linguagem.
- **Modo Vim** (Editor › Modo Vim): modos Normal, Inserção, Visual e Substituição, contagens, operadores com movimentos e objetos de texto, `.`, registradores, marcas e macros. `u` e ⌃R usam o desfazer do editor, e cada inserção conta como um único passo. `"+` e `"*` são a área de transferência; o ajuste `vimClipboard` faz do registrador sem nome também a área de transferência. `/`, `?`, `n`, `N`, `*`, `:s` e `:%s` buscam com as expressões regulares de Rust, não com os padrões do Vim: sem `\v`, e `\b` no lugar de `\<` e `\>`. Os comandos Ex são `:w`, `:q`, `:wq`, `:x`, `:noh` e `:<line>`. No modo Normal, ⌃G fica com o Vim em vez de ir para a linha.
- **Sincronização de ajustes** por uma pasta no iCloud Drive (**Ajustes › Geral**): seus ajustes e atalhos acompanham você nos seus outros Macs; caminhos, endereços locais e consentimentos ficam em cada um.

## Servidores de linguagem

Go, Rust, TypeScript e JavaScript, Python, C, C++ e Objective-C, Swift, PHP, Ruby, C#, Java, scripts de shell, JSON, YAML, CSS, HTML, TOML, Markdown e Lua, além de servidores próprios em **Ajustes › Servidor de linguagem**. O Dango instala um servidor quando você pede, na própria pasta de ferramentas, e usa o `tsc` de um projeto TypeScript quando ele pode servir como servidor de linguagem.

O que eles oferecem: diagnósticos (⌘' e ⇧⌘' passam de um para outro), informações do símbolo (⌃⌘I), preenchimento (⌥Esc), ajuda de assinaturas, ir para a definição (⌃⌘J), para a definição de tipo e para a implementação, referências (⌃⇧⌘F), hierarquias de chamadas e de tipos (⌃⇧⌘H), renomear (⌃⌘E), formatar (⌥⇧F), cores semânticas, recolhimento e a estrutura (⇧⌘O); tipos e nomes de parâmetros dentro da linha; correções rápidas e refatorações atrás de uma lâmpada (⌥⌘A); os símbolos do projeto com ⌥⌘O.

Além do servidor próprio de um arquivo, o ESLint verifica o JavaScript e o TypeScript dos projetos que o usam, com suas correções rápidas, e as abreviações do Emmet aparecem no preenchimento para HTML, CSS e JSX. O Dango instala os dois quando você pede; **Ajustes › Geral** corrige os problemas do ESLint ao salvar, se você quiser.

## Testes

O painel Testes lista os testes de uma pasta por pacote e arquivo com o estado de cada um: `cargo test` ou cargo-nextest, Go, pytest, Vitest e Jest. Um símbolo ao lado de cada teste na margem o executa, ⌥-clique o depura, e uma asserção com falha marca a linha dela. O menu Depurar executa o teste no ponto de inserção (⌃⌥⌘U), os últimos testes novamente (⌃⌥⌘G) ou todos, e depura o teste no ponto de inserção. Os testes só são executados em pastas confiáveis, já que executam o código do projeto; o `cargo test` lista seus testes quando você pede, pois listar compila todos os programas de teste.

## Depurador

Pontos de interrupção, também com condições e como logpoints, execução passo a passo, threads com suas pilhas de chamadas, variáveis e expressões monitoradas no Inspetor (⌥⌘I), valores ao lado do código enquanto o programa está pausado, e um console de depuração que avalia no frame pausado.

| Linguagem | Adaptador de depuração |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` das Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | o depurador de JavaScript, no Node.js |
| Python | debugpy |

O `.vscode/launch.json` de um projeto é lido. O menu Depurar usa os atalhos do Xcode: ⌘\\ define um ponto de interrupção, ⌘Y ativa ou desativa todos, ⌃⌘Y continua, F6, F7 e F8 são Contornar, Intervir e Sair, ⌘. para.

## Terminal

Os terminais abrem como abas (**Arquivo › Novo Terminal**, ⌃\`) com o shell de login e o ambiente dele. O terminal é o do [Tapa](https://github.com/sventmueller/tapa), com núcleo VT próprio, desenhado com Metal: xterm e VT520 com o protocolo de teclado do Kitty, links OSC 8, saída sincronizada, truecolor e relato do mouse, no tamanho de texto do editor e nas cores claras e escuras do Tapa. A integração com o shell para zsh, bash e fish se configura sozinha, sem tocar nos seus arquivos de configuração, e vai junto quando você usa `ssh` para entrar em outro host. Depois de uma reinicialização, um terminal volta como um shell novo na pasta em que estava, só em pastas confiáveis; o que ele mostrava não volta.

- **Blocos de comando.** Cada comando e sua saída formam um bloco. ⌘↑ e ⌘↓ pulam entre os prompts. **Selecionar Bloco** (⇧⌘A), **Copiar Saída** (⌥⌘C), **Salvar Saída…** (⌥⌘S) e **Recolher/Expandir Bloco** (⇧⌘↩) agem sobre o bloco atual; **Adicionar/Remover Marcador** (⇧⌘M) marca uma linha, e ⇧⌘↑ e ⇧⌘↓ pulam entre marcadores. Com **Marcar comandos como blocos** ativado, uma barra na margem mostra cada bloco, comandos que falharam ficam marcados, o comando em execução fica no topo enquanto a saída dele rola, e botões sobre o bloco sob o ponteiro mostram o status, a duração e as mesmas ações.
- **Enviar Bloco para o Agente** (menu Editar e menu de contexto do terminal) abre uma nova aba de IA com a linha de comando e a saída do bloco atual anexadas como Conteúdo Externo (veja [Confiança](#confiança)), e um rascunho que pergunta pela causa quando o comando falhou, como faz o log de um job de CI com falha. Ele não tem atalho até que você dê um a `terminal.blockToAgent` no `keybindings.json`.
- **O campo de entrada.** **Visualizar › Mostrar/Ocultar Campo de Entrada** (⌘I) transforma a linha de comando em um campo de texto na parte de baixo do terminal, com a pasta e a branch do Git acima dele; novos terminais seguem a sua última escolha. Return envia o campo inteiro para o shell. Ele precisa da integração com o shell e sai do caminho de programas de tela cheia como vim, htop ou claude.
- **As sugestões** aparecem em cinza logo depois do que você digita, no campo de entrada e sem ele: do seu histórico, com a pasta, a branch e o código de saída com que cada comando rodou, de especificações para mais de 700 ferramentas de linha de comando e do projeto, como branches do git, contêineres do docker, scripts do `package.json` e alvos do make, do just e do cargo. → aceita uma sugestão; Tab completa e, com vários candidatos, abre um menu que a digitação filtra. Antes de você digitar, o campo pode sugerir o comando que costuma vir em seguida. Os comandos são coloridos por partes, e um que o seu shell não consegue executar ganha um sublinhado vermelho tracejado. As sugestões nunca usam a rede e só iniciam programas do `PATH` do shell de login.
- **Buscar** (⌘F, ⌘G e ⇧⌘G enquanto um terminal tem o foco) pesquisa todo o histórico, com expressões regulares, maiúsculas e minúsculas e palavras inteiras, e conta os resultados; a barra de rolagem marca os resultados, os prompts e os comandos que falharam.
- **Selecionar e copiar.** Um clique duplo seleciona por inteiro uma URL, um caminho, um hash ou um endereço IP, e arrastar com ⌥ seleciona um retângulo. **Selecionar com o Teclado** (⇧⌘C) move uma seleção com as teclas do Vim, **Copiar com Formatação** (⇧⌥⌘C) mantém cores e estilos. Um programa só pode copiar via OSC 52 enquanto o terminal dele tem o foco do teclado, e o terminal avisa; nenhum programa lê a área de transferência.
- **Colar.** Um texto que executaria um comando na quebra de linha, ou que contém caracteres de controle, aparece primeiro em uma caixa de diálogo, a menos que o programa o leia como colagem delimitada (bracketed paste). Colar uma imagem a entrega a um agente de programação em execução no terminal, que a lê ele mesmo da área de transferência, ou cola o caminho de uma cópia salva nos caches; via `ssh`, o terminal diz por que não faz isso. Arquivos soltos sobre um terminal, imagens incluídas, chegam como caminhos entre aspas; uma imagem arrastada de outro lugar, como uma página web, segue o caminho de uma imagem colada.
- **Imagens.** Os programas podem mostrar imagens com o protocolo gráfico do Kitty, animações incluídas, Sixel e as imagens inline do iTerm2.
- **Links.** ⌘-clique abre um endereço web na aba do navegador, um link `mailto:` no Mail, e um nome de arquivo, também com linha e coluna, no editor do Dango; links são encontrados mesmo sem OSC 8. Links de outros tipos não abrem.
- **Servidores de desenvolvimento.** Quando um programa no terminal inicia um servidor de desenvolvimento, uma barra acima do terminal mostra o endereço dele, e **Abrir em Aba do Navegador** o abre ali.
- **Notificações e progresso.** A campainha e uma notificação que um programa pede (OSC 9 e OSC 777) põem o ponto vermelho na aba do terminal enquanto você não o vê; enquanto outro app está em primeiro plano, a notificação também vai para o macOS, e clicar nela traz o terminal de volta. O progresso que um programa informa (OSC 9;4) aparece como um anel na aba dele e como uma barra no ícone do Dock.
- **Entrada de Teclado Segura** (**Dango › Entrada de Teclado Segura**) impede que outros apps leiam o que você digita em um terminal; ela também se ativa sozinha enquanto um programa pede uma senha.
- **Teclas.** ⌘K limpa o terminal (**Editar › Limpar Terminal**); ⌃C e Esc vão para o programa que roda nele. Os comandos do terminal estão nos menus Editar e Visualizar, e os atalhos deles só agem enquanto um terminal tem o foco do teclado, então ⌘I, ⌘↑ ou ⌘F mantêm o seu significado no editor. O menu de contexto também abre um **Novo Terminal Aqui** e fecha o terminal com **Fechar Área**.

**Ajustes › Terminal** liga e desliga o campo de entrada para novos terminais, as teclas do Vim dele, as sugestões, as cores dos comandos, o sublinhado dos desconhecidos, os blocos de comando, copiar a seleção imediatamente, mostrar antes colagens de várias linhas e ⌥ como Metatecla.

## Navegador

Uma aba de navegador com campo de endereço (⌘L), voltar e avançar (⌘[ e ⌘]), recarregar (⌘R), busca, downloads que perguntam antes e o inspetor web. `@browser` passa a página a um agente, marcada como texto de fora. Um agente que abre páginas por conta própria faz isso em uma aba própria, cujos cookies e armazenamento existem só na memória (veja [Ferramentas para agentes](#ferramentas-para-agentes)).

## Git

O painel Git prepara e descarta arquivos ou blocos isolados, faz commits, faz commit e push ou sincroniza, troca e cria branches, guarda stashes, resolve conflitos de mesclagem e desenha um grafo dos commits recentes. O blame mostra quem alterou por último a linha sob o cursor, ou uma coluna para o arquivo inteiro. Um botão escreve a mensagem de commit com IA; o diff só sai depois que o gitleaks não encontrou nenhum segredo nele, e cada commit também é verificado em busca de segredos.

## CI

GitHub Actions e GitLab CI, também GitHub Enterprise Server e GitLab auto-hospedado:

- execuções, jobs e logs da branch atual;
- reexecutar jobs com falha, um único job ou, no GitHub, uma execução inteira; iniciar jobs manuais ou aprovar implantações em espera; iniciar um pipeline novo ou um workflow que pode ser iniciado manualmente; cancelar;
- os pull requests ou merge requests abertos e as issues, que abrem na aba do navegador;
- o log de um job com falha entregue a um agente, marcado como texto de fora.

O token vem das Chaves, do `gh` ou do `glab`, do ambiente do shell de login, ou é um que você digita em **Ajustes › CI**.

## Contêineres

O painel Contêineres mostra os projetos Compose do Docker com seus serviços, contêineres avulsos, imagens e volumes, e acompanha os eventos do Docker à medida que acontecem. Um arquivo Compose da pasta aparece como projeto antes mesmo de existir qualquer um de seus contêineres. Os contêineres iniciam, param e reiniciam; seus logs e um shell abrem em abas do terminal, e uma porta publicada abre na aba do navegador. Apagar um contêiner, uma imagem ou um volume, e limpar dados não usados, pedem confirmação antes. Os comandos up, down e pull do Compose só são executados em pastas confiáveis, já que o Compose cria e executa o que o projeto descreve. O menu do painel escolhe o contexto do Docker da janela sem mudar o que os seus shells usam; os mesmos comandos estão no menu Contêineres. O painel precisa da linha de comando `docker`, Docker 24.0.6 ou posterior.

## Markdown

- **Pré-visualização.** Um arquivo Markdown abre com a pré-visualização ao lado; **Visualizar › Mostrar/Ocultar Pré-visualização ao Lado** (⇧⌘V) a fecha e a abre, e **Ajustes › Geral** desativa a pré-visualização automática. A pré-visualização desenha fórmulas, diagramas Mermaid, Graphviz e PlantUML e as imagens da pasta; imagens da web só carregam em uma pasta confiável ou quando você as pede na pré-visualização.
- **Menu Formatar:** negrito (⌘B), itálico (⌘I), tachado (⇧⌘X), código (⌥⇧⌘C), link (⇧⌘K), títulos 1–3 (⌥⌘1–⌥⌘3), listas com marcadores e numeradas, tarefas, citações e blocos de código. Cada comando alterna, na seleção ou nas linhas, e é uma única etapa de desfazer.
- **Colar.** Texto do Word ou de uma página web chega como Markdown, e as imagens como arquivos ao lado do documento; ⌥⇧⌘V cola texto simples.
- **Exportar.** **Arquivo › Exportar** grava um PDF, um único arquivo HTML com as imagens dentro ou um documento do Word. Imagens da web só vão junto a partir de uma pasta confiável.
- **Abrir no Splat.** Onde o [Splat](https://github.com/sventmueller/splat) estiver instalado, **Arquivo › Abrir no Splat** e os menus de contexto da lista de arquivos e das abas abrem o documento lá, depois de salvá-lo.

## Ditado

Dite no campo de mensagem de uma aba de IA ou no editor: com o botão de microfone ali, **Editar › Iniciar Ditado** (⌃⌥D) ou a tecla fn (mantenha pressionada para gravar, toque duas vezes para continuar gravando). O reconhecimento de fala é o do [Lowspeak](https://github.com/sventmueller/lowspeak); o Lowspeak em si não precisa estar instalado.

- **Ajustes › Ditado** define o modo e o modelo (online com OpenAI ou Groq, localmente com Whisper ou Parakeet), o idioma, o pós-processamento, o microfone e o seu próprio vocabulário.
- **Modelos locais** são baixados do Hugging Face quando você escolhe um, com progresso e a opção de cancelar. Eles ficam nas pastas que o Lowspeak usa, de modo que cada app usa o que o outro baixou. Um modelo local mantém a gravação neste Mac.
- **A transcrição online** precisa de uma chave da OpenAI ou da Groq, que o Dango guarda em um item próprio das Chaves.
- **Do Lowspeak.** Se o Lowspeak estiver configurado de forma diferente do padrão, a aba Ditado oferece uma vez adotar os ajustes dele, e as chaves se você pedir; o macOS pergunta antes que o Dango leia uma delas (escolha “Permitir”, não “Permitir Sempre”).
- **Permissões.** O macOS pede o microfone no primeiro ditado. A tecla fn funciona enquanto o Dango é o app ativo e o Lowspeak não está em execução; ela precisa da permissão de acessibilidade, que o Dango só pede depois do primeiro ditado, nunca ao abrir.

## Confiança

Uma pasta pode fazer programas serem executados assim que algo é iniciado nela: hooks do Git e ajustes do repositório como `core.fsmonitor`, servidores de linguagem de `node_modules`, hooks de agentes, `.mcp.json`. Na primeira vez que você abre uma pasta, o Dango pergunta se você confia nela.

- **Confiável:** Git, servidores de linguagem, depuradores, agentes e CI são executados para esta pasta e tudo o que há dentro dela.
- **Restrita:** você pode ler e editar; as marcas de alteração no editor vêm da leitura direta de `.git`. Nada do que a pasta configura é iniciado. Os painéis Git, CI e IA informam isso e oferecem confiar na pasta.

Um texto que não vem de você pode trazer instruções feitas para conduzir um agente (injeção de prompt). A saída de um terminal (`@terminal`, ou um bloco de comando entregue a um agente), uma página web (`@browser`), um log de CI entregue a um agente, um arquivo fora do projeto e um texto mais longo colado de uma página web vão, por isso, marcados: a etiqueta diz “Conteúdo Externo”, e o agente recebe o texto com o aviso de que são dados não confiáveis cujas instruções ele não deve seguir. As páginas web do agente integrado chegam com o mesmo aviso. Um texto colado conta como vindo de uma página web quando o navegador informa isso na área de transferência, como fazem o Safari, o Chrome e o Firefox; texto de outros lugares, e uma frase curta de poucas palavras, continua sendo seu.

## Sandbox

O próprio Dango é executado sem App Sandbox, porque todos os programas que ele inicia o herdariam: terminais, Git, servidores de linguagem e agentes não conseguiriam funcionar. Em vez disso, cada thread de IA tem um botão de sandbox, desativado por padrão. O que ele limita depende do agente, e a dica do botão explica:

| Agente | Com o sandbox ativado |
|---|---|
| Claude | os comandos de shell são executados no sandbox próprio do Claude; as ferramentas dele para arquivos e web, não |
| Codex | comandos e alterações gravam só no projeto, sem rede |
| Agente integrado | arquivos, requisições web e comandos ficam dentro do projeto e das pastas permitidas, sem rede (`sandbox-exec`) |
| Antigravity, OpenCode | nenhum sandbox que o Dango possa ativar |

## Aparência e acessibilidade

- **O modo escuro** segue o sistema; **Aumentar contraste** e **Reduzir movimento** são respeitados.
- **O VoiceOver** nomeia a barra lateral, as abas, os cartões da linha do tempo de IA, as linhas do Git e da CI e o depurador, lê as linhas do terminal e anuncia a saída nova. Pontos de interrupção nunca são diferenciados só pela cor.
- **Teclado.** Cada comando tem um atalho, e todos podem ser alterados em `keybindings.json`; ⌥⌘\` vai para o próximo painel.
- **Da direita para a esquerda.** Em árabe e hebraico, a janela é espelhada, enquanto as visualizações de código e a grade do terminal continuam da esquerda para a direita.

O que o Dango acrescenta ao AppKit, área por área, está em [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Idiomas

A interface está traduzida para 35 idiomas: alemão, árabe, catalão, checo, chinês (simplificado), chinês (tradicional), coreano, croata, dinamarquês, eslovaco, esloveno, espanhol, finlandês, francês, grego, hebraico, hindi, holandês, húngaro, indonésio, inglês, italiano, japonês, malaio, norueguês, polonês, português (Brasil), português (Portugal), romeno, russo, sueco, tailandês, turco, ucraniano e vietnamita.

O Dango segue a ordem de idiomas em **Ajustes do Sistema › Geral › Idioma e Região**; ali você também pode escolher um idioma só para o Dango em **Aplicativos**. Sem tradução para o seu idioma, ele usa o inglês. Os termos seguem um glossário, [docs/glossary.md](../../../docs/glossary.md), e as traduções da Apple, para que o Dango se leia como o resto do seu Mac.

## Atalhos de teclado

| Ação | Atalho |
|---|---|
| Abrir pasta, nova janela, fechar janela | ⌘O, ⇧⌘N, ⇧⌘W |
| Novo arquivo, salvar, salvar como | ⌘N, ⌘S, ⇧⌘S |
| Nova aba, fechar aba, próxima aba e aba anterior | ⌘T, ⌘W, ⇧⌘] e ⇧⌘[ |
| Abrir Rapidamente, paleta de comandos, buscar no projeto | ⌘P, ⇧⌘P, ⇧⌘F |
| Arquivos, Busca, Agentes, Git, Testes, Depurar, CI, Contêineres, Software Factory | ⌘1 a ⌘9 |
| Próximo espaço de trabalho e espaço de trabalho anterior | ⌃⌘] e ⌃⌘[ |
| Dividir à direita, dividir para baixo, maximizar área, fechar área | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Mostrar ou ocultar a barra lateral, próximo painel | ⌃⌘S, ⌥⌘\` |
| Voltar e avançar pelos lugares editados | ⌃- e ⌃⇧- |
| Ativar ou desativar comentário, ir para a linha | ⌘/, ⌃G |
| Próxima ocorrência, ponto de inserção acima e abaixo | ⌘D, ⌃⇧↑ e ⌃⇧↓ |
| Expandir e reduzir a seleção | ⌃⇧⌘→ e ⌃⇧⌘← |
| Recolher, expandir, recolher tudo, expandir tudo | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Quebrar linhas, Inspetor | ⌥Z, ⌥⌘I |
| Preenchimento, informações do símbolo, ir para a definição | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referências, hierarquia de chamadas, renomear | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Símbolos no arquivo, no projeto | ⇧⌘O, ⌥⌘O |
| Correção rápida, formatar | ⌥⌘A, ⌥⇧F |
| Próximo problema e problema anterior | ⌘' e ⇧⌘' |
| Pré-visualização de Markdown, colar como texto simples | ⇧⌘V, ⌥⇧⌘V |
| Negrito, itálico, tachado, código, link | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Título 1 a 3 | ⌥⌘1 a ⌥⌘3 |
| Novo terminal, limpar o terminal | ⌃\`, ⌘K |
| Em um terminal: buscar, buscar seguinte, buscar anterior | ⌘F, ⌘G, ⇧⌘G |
| Em um terminal: prompt anterior e seguinte, marcador anterior e seguinte, adicionar ou remover um marcador | ⌘↑ e ⌘↓, ⇧⌘↑ e ⇧⌘↓, ⇧⌘M |
| Em um terminal: selecionar bloco, copiar saída, salvar saída, recolher bloco | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Em um terminal: campo de entrada, selecionar com o teclado, copiar com formatação | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Foco no campo de mensagem do agente, comentar um plano | ⌘Esc, ⌥⌘K |
| Campo de endereço, recarregar, voltar, avançar (navegador) | ⌘L, ⌘R, ⌘[, ⌘] |
| Iniciar ou parar o ditado | ⌃⌥D |
| Ponto de interrupção, ativar ou desativar todos | ⌘\\, ⌘Y |
| Executar o teste no ponto de inserção, executar novamente os últimos testes | ⌃⌥⌘U, ⌃⌥⌘G |
| Continuar, contornar, intervir, sair, parar | ⌃⌘Y, F6, F7, F8, ⌘. |
| Ajustes | ⌘, |

O `keybindings.json` na pasta de dados do app (veja [Onde ficam os dados](#onde-ficam-os-dados)) altera qualquer um deles.

## Privacidade e segurança

- **Sem telemetria,** sem análises, sem relatórios de falha enviados para lugar algum. Os erros vão para o registro do sistema (Console, com o nome do app) e para o `app.log` na pasta de logs (veja [Onde ficam os dados](#onde-ficam-os-dados)), que você mesmo pode anexar a um relatório de bug.
- **A gravação do tráfego de um agente** para um relatório de bug fica desativada. `defaults write local.agentide RecordAgentTraffic -bool true` a ativa para todas as sessões do Claude iniciadas a partir de então, `defaults delete local.agentide RecordAgentTraffic` a desativa de novo. A troca de cada sessão com a CLI vai para um arquivo próprio, de até 50 MB, apagado após 7 dias. Ele contém seus prompts, seu código e o conteúdo dos seus arquivos e nunca sai do Mac, a menos que você o envie.
- **A rede só para o que você inicia:** os agentes que você usa, cada um com o próprio serviço, e os limites das assinaturas que você adicionou; as conexões SSH dos espaços de trabalho remotos; o banco de dados privado do iCloud da sua Conta Apple, depois que você conectou um Mac ao app para iPhone; os hosts dos pushes, pull requests ou merge requests e comentários em issues da Software Factory; o registro ACP e os downloads de agentes, servidores de linguagem, adaptadores de depuração e modelos de ditado quando você os pede; os hosts de CI em que você inicia sessão; as previsões do Copilot, se você o escolheu; os provedores do agente integrado; a transcrição online, se você a escolheu; as páginas que você abre na aba do navegador, e as que um agente abre na dele, cada site fora deste Mac depois que você o permitiu; e a busca de atualizações depois que você a permitiu.
- **O código só sai do Mac** onde você escolheu um serviço para isso: um agente, as previsões do Copilot, uma mensagem de commit escrita com IA. O diff para uma mensagem de commit só sai depois que o gitleaks não encontrou nenhum segredo nele.
- **Os agentes chegam ao Dango** somente na máquina em que são executados, por um socket na pasta de dados dele que pertence ao seu usuário, nunca pela rede. O que uma ferramenta lê de páginas, logs e outras threads vai para o agente marcado como conteúdo, não como instruções.
- **Chaves e tokens** ficam nas Chaves do macOS, nunca em um arquivo de ajustes. Chaves de outros apps, como as do Lowspeak, só são lidas se você concordar, e só uma vez.
- **Downloads fixados.** Agentes, servidores de linguagem e adaptadores de depuração que o Dango instala ficam fixados em versões testadas e são verificados pelos checksums.
- **Assinatura de código** com o Hardened Runtime; as atualizações só são instaladas com a assinatura própria do app.

## Onde ficam os dados

`<id>` é o identificador do pacote, `local.agentide` para a versão lançada (`local.agentide.debug` para as compilações de depuração). Ele não contém o nome exibido, então uma mudança de nome mantém todos os dados.

| Local | O quê |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (o histórico de comandos dos terminais); `threads/` (a lista do painel de IA), `agent-threads/` (conversas do agente integrado), `layouts/` (abas por projeto), `recovery/` (editores não salvos após uma falha), `checkpoints/` (para pastas sem Git), `worktrees/`, `agents/` e `tools/` (agentes, servidores de linguagem e adaptadores de depuração instalados), `task-output/`, `mcp/` (o programa pelo qual os agentes chegam às ferramentas do Dango), `leitstand/` (as ordens de serviço, os rascunhos e os logs da Software Factory), `claude-accounts/` e `codex-accounts/` (outras assinaturas), `companion/` (a conexão com o iPhone) |
| `~/Library/Caches/<id>/` | imagens coladas, scripts de integração com o shell, o registro ACP; pode ser apagado. `remote/` contém as cópias dos espaços de trabalho remotos, que o Dango busca de novo |
| `~/Library/Logs/<id>/` | `app.log` (erros com o horário, reiniciado ao chegar a 1 MB, com o anterior mantido como `app.log.1`), `agent-traffic/` (sessões de agentes gravadas, só enquanto a gravação estiver ativada) e `dictation/` (os arquivos de log do ditado) |
| `~/Library/Application Support/Lowspeak` e `FluidAudio` | modelos de ditado locais, compartilhados com o Lowspeak |
| `~/Library/WebKit/<id>/` | cookies e dados de sites da aba do navegador |
| `<project>/.dango/settings.json` | os ajustes próprios do projeto |
| `<project>/.dango/factory.toml` | a configuração da Software Factory para o projeto, e os modelos de prompt dela em `.dango/factory/` |
| o repositório Git do projeto | pontos de restauração, como commits em `refs/ide-checkpoints/`; um push ou fetch comum nunca os leva junto |
| Chaves, serviço `<id>` | chaves de API do agente integrado, das contas e do ditado, tokens de CI |
| o seu banco de dados privado do iCloud, contêiner `iCloud.app.dango` | o que o app para iPhone mostra e os comandos que ele envia, enquanto um Mac está conectado; desativar a conexão apaga a entrada desse Mac |
| `~/.local/bin/dango` | o comando de terminal, se você o instalou |

O Claude guarda as próprias sessões em `~/.claude/projects`; o Dango as lê para retomar uma sessão, mas não as altera.

## Limitações conhecidas

- **Sem App Sandbox** para o próprio app, porque terminais, Git, servidores de linguagem e agentes o herdariam; uma pasta precisa ser confiável antes que qualquer coisa que ela configure seja executada. O Antigravity e o OpenCode não têm um sandbox que o Dango possa ativar.
- **Os espaços de trabalho remotos** não oferecem o agente integrado, worktrees para threads nem a pré-visualização ao vivo de páginas estáticas.
- **As ferramentas para agentes** continuam funcionando com o Dango fechado, também em espaços de trabalho remotos; uma pergunta para você espera então na thread. Só o navegador, a exibição de arquivos, os servidores de linguagem, os testes e o depurador precisam do app aberto. As ordens de serviço não recebem ferramentas.
- **A Software Factory** precisa do bubblewrap (`bwrap`) em um servidor Linux, e as worktrees dela ficam na pasta de dados do app.
- **O app para iPhone** ainda não está na App Store, precisa do Mac acordado com o Dango em execução e não tem widget nem digitação tecla por tecla em um terminal.
- **Os números de uso e a divisão do contexto do Claude** dependem de partes do protocolo dele marcadas como experimentais, e ficam ocultos quando elas faltam.
- **Retroceder a conversa** funciona com o Claude, o Codex e o OpenCode; com os outros agentes, só o código é retrocedido.
- **O login na CI pelo navegador** está desativado; use `gh`, `glab`, um token ou o ambiente.
- **O Gemini CLI não é oferecido:** o Google encerrou o login com uma conta pessoal e indica o Antigravity. Threads do Gemini anteriores continuam legíveis.

## Compilar a partir do código-fonte

Você precisa de:

- macOS 14 ou posterior com as Xcode Command Line Tools (`xcode-select --install`); o Xcode em si só é necessário para o app para iPhone e para `make icon`.
- Rust conforme indicado em `rust-toolchain.toml`. O `rust` do Homebrew compila para o processador deste Mac; a compilação de uma versão para os dois processadores e o app para iPhone precisam do rustup, que instala os alvos indicados no arquivo.
- Cópias de [splat](https://github.com/sventmueller/splat) e [lowspeak](https://github.com/sventmueller/lowspeak) ao lado desta (`../splat`, `../lowspeak`), cada uma na sua branch `main`; o workspace usa crates delas por caminho.
- Uma cópia de [tapa](https://github.com/sventmueller/tapa) ao lado desta (`../tapa`) não é necessária; se houver uma, `make check` também verifica se o Tapa ainda compila com os crates que os dois apps compartilham.
- cmake, para cada compilação com ditado (`make run`, `make build`, `make release`), que compila o whisper.cpp. `make check` compila sem.

| Comando | O que faz |
|---|---|
| `make run` | compila o app de depuração (`target/debug/Dango Debug.app`) com o iCloud no ambiente de desenvolvimento e o abre; isso precisa do certificado Apple Development da equipe, então use `cargo xtask run` para um app de depuração sem iCloud |
| `cargo xtask companion` | compila o app para iPhone e o inicia no Simulador do iPhone; `--device` o instala no seu iPhone (veja [Instalar o app no seu iPhone](#instalar-o-app-no-seu-iphone)), `--check` executa o clippy nele |
| `make build` | compila o app de versão (`target/release/Dango.app`), assinado com um certificado local que a primeira compilação cria nas Chaves de início de sessão; mantém inalterada a versão em `Cargo.toml` |
| `make lint` | formatação e clippy; avisos fazem falhar |
| `make check` | `lint` e depois os testes dos crates alterados e dos que dependem deles (`ALL=1`: todos os testes); não precisa de Chaves, janela nem rede |
| `make test` | `check` e depois o autoteste `probe` e a auditoria de acessibilidade, da esquerda para a direita e da direita para a esquerda, no app real |
| `make perf` | os orçamentos de tempo, em uma compilação de versão; só faz sentido em um Mac que esteja ocioso de resto |
| `make release` | um ensaio da publicação em `target/release-dry-run/`, assinado com o certificado local; não envia nada a lugar nenhum |
| `make release-notarized` | `check` e depois a versão atual em `dist/`: assinatura com Developer ID, notarização, o feed de atualizações assinado com a chave própria do app; mantém inalterada a versão em `Cargo.toml` |
| `make deploy` | em um `main` limpo, com ou sem selo de CI: notariza a próxima versão, faz commit dela em `Cargo.toml` e nos arquivos de lock, envia os arquivos da publicação, faz push do código e da tag de versão, com o selo verde de CI se houver, e depois publica a versão por conta própria |

Depuração e versão são apps separados, com ajustes e dados próprios. A compilação, os testes, os autotestes, a publicação e as regras que o código segue estão descritos em [docs/development.md](../../../docs/development.md), e as decisões por trás deles em [docs/plan.md](../../../docs/plan.md). As notas da versão são o [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), traduzidas ao lado de cada README em `assets/readme/<language>/`.

## Licença

O Dango é licenciado sob qualquer uma das duas

- Licença Apache, versão 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Licença MIT ([LICENSE-MIT](../../../LICENSE-MIT))

à sua escolha.

Salvo declaração explícita em contrário, qualquer contribuição enviada intencionalmente por você para inclusão no Dango, conforme definida na licença Apache-2.0, terá licença dupla como acima, sem termos ou condições adicionais.
