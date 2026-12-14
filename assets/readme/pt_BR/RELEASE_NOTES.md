## Editor
- O texto digitado enquanto um arquivo é salvo não se perde mais após uma falha: a cópia de recuperação só é removida quando o documento está realmente salvo, e uma tarefa de cópia mais antiga não consegue apagar uma cópia mais recente nem trazer de volta uma cópia removida.
- Salvar sempre chega ao fim: quando o disco está ocupado ou indisponível, o Dango tenta de novo por um tempo limitado sem travar, depois informa o motivo e mantém suas alterações não salvas no editor em vez de ficar travado ou informar sucesso.
- Abrir e salvar arquivos têm prioridade sobre pré-visualizações e manutenção em segundo plano, então uma pré-visualização de Markdown lenta ou uma pasta sobrecarregada não atrasam mais o ⌘S; ajustes e disposições de janelas não são mais gravados no thread principal quando o disco está ocupado.
- Ir para Definição, Buscar Usos e a lista de símbolos preparam seus resultados fora do thread principal, consultam cada linha diretamente em vez de reler o arquivo e ignoram respostas que chegam depois que você digitou ou trocou de aba.
- Ao aceitar uma sugestão da previsão, só a parte alterada do documento é substituída, e a verificação de segredos antes de enviar texto a um provedor externo agora vale exatamente para o texto enviado, mesmo quando um arquivo é reaberto com outro conteúdo.

## Agentes
- Anexar arquivos a uma mensagem não os lê mais no thread principal; arquivos grandes e trechos de linhas são lidos só até onde for preciso, e os anexos mantêm sua ordem, não importa quanto tempo cada um leve.
- As chaves de API são lidas das Chaves no momento do uso em vez de ficarem na memória durante toda a sessão, depois são apagadas da memória e ficam fora da saída de diagnóstico.
- O Dango acompanha quanta memória seus terminais, editores, históricos de agentes e imagens ocupam e, quando falta memória, libera dados de abas que estão fora de vista há algum tempo, sem mexer no histórico, no scrollback, nas seleções ou no texto não salvo.

## Segurança
- A confiança em um projeto agora segue a pasta para a qual um link aponta: um link movido para outra pasta é verificado de novo, e um arquivo de confiança ilegível bloqueia alterações em vez de ser sobrescrito.

## Dango Server
- As solicitações aos agentes sempre recebem resposta: uma inicialização com falha, uma falha durante uma solicitação ou uma conexão perdida encerram as solicitações em espera com um motivo claro, um novo processo assume e nenhum comando é executado duas vezes; a fila tem tamanho limitado e sempre guarda espaço para parar uma sessão.

## iPhone
- Uma thread conta como em andamento enquanto seus agentes em segundo plano estão rodando, também depois que a própria resposta terminou.
- Execuções e jobs de CI ignorados, cancelados ou encerrados sem resultado aparecem como tais, em cinza, em vez de como bem-sucedidos, e um job ignorado informa que não tem log em vez de afirmar que o repositório não existe.
- Os rascunhos da Software Factory podem ser exibidos, editados, iniciados e descartados no iPhone; uma aba de rascunho aberta recebe as edições feitas no iPhone, e o iPhone se conecta a um servidor reiniciado em vez do desatualizado.
