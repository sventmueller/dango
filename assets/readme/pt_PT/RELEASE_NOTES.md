## Pedidos
- Uma pergunta ou um plano que o agente apenas mostrou e nunca fez deixa de ser um cartão que não pode ser respondido nem fechado; é retirado quando o turno termina, e um pedido que já respondeu já não volta como pendente. Isto aplica-se a agentes Claude Code, Codex, OpenCode e ACP, no Mac e no iPhone.
- O botão de fechar de uma pergunta, autorização ou plano apenas recusa esse pedido e nunca interrompe o turno do agente; onde um agente não consegue recusar sem parar, o botão fica oculto. Os agentes ACP e o OpenCode já não terminam o passo quando recusa.
- “Recusar sempre” é uma opção própria e nunca é escolhida para uma recusa única.
- Codex: os formulários MCP com campos obrigatórios podem ser preenchidos como perguntas, perguntas com o mesmo texto já não se sobrepõem, e os pedidos iniciais de subagentes já não esperam para sempre. OpenCode: os pedidos de subagentes aparecem e são respondidos na sessão do subagente, também depois de retomar, e uma resposta que não é enviada deixa o pedido por responder.

## iPhone
- Cada resposta está ligada exatamente ao seu pedido, pelo que uma notificação antiga já não pode responder a um pedido mais recente; o Mac confirma se a resposta chegou ao agente e, caso contrário, recebe de volta o cartão e o seu rascunho com o motivo. As respostas por voz também aguardam esta confirmação.
- As notificações de pedidos que respondeu noutro lado desaparecem, e uma mensagem escrita responde a um pedido apenas quando há exatamente um pendente.
- “O agente terminou” só surge quando o agente, os seus subagentes e o seu trabalho em segundo plano acalmaram, e não sempre que um subagente termina.

## Compactação
- Enquanto um agente compacta o seu contexto, conta como a trabalhar no Mac e no iPhone, as mensagens que envia aguardam até ele terminar, e o chat mostra “A compactar o contexto…”.

## Mac
- A notificação “terminou” aguarda 20 segundos depois de subagentes ou trabalho em segundo plano, pelo que já não surge enquanto o Claude recolhe os resultados deles.
