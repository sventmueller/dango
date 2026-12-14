## Editor
- O texto escrito enquanto um ficheiro é guardado já não se pode perder após uma falha: a cópia de recuperação só é removida quando o documento está realmente guardado, e uma tarefa de cópia mais antiga não pode apagar uma cópia mais recente nem repor uma cópia removida.
- Guardar chega sempre ao fim: quando o disco está ocupado ou indisponível, o Dango tenta novamente durante um tempo limitado sem bloquear, depois indica o motivo e mantém as alterações não guardadas no editor em vez de ficar parado ou comunicar sucesso.
- Abrir e guardar ficheiros tem prioridade sobre as pré-visualizações e a manutenção em segundo plano, pelo que uma pré-visualização de Markdown lenta ou uma pasta sobrecarregada já não atrasam ⌘S; as definições e a disposição das janelas já não são escritas no thread principal quando o disco está ocupado.
- Ir para definição, Procurar utilizações e a lista de símbolos preparam os resultados fora do thread principal, consultam cada linha diretamente em vez de reler o ficheiro e ignoram respostas que chegam depois de ter escrito ou mudado de separador.
- Ao aceitar uma proposta da previsão, só a parte alterada do documento é substituída, e a verificação de segredos antes de enviar texto a um fornecedor externo aplica-se agora exatamente ao texto enviado, mesmo quando um ficheiro é reaberto com outro conteúdo.

## Agentes
- Anexar ficheiros a uma mensagem já não os lê no thread principal; os ficheiros grandes e os excertos de linhas só são lidos na medida do necessário, e os anexos mantêm a ordem, independentemente do tempo que cada um demore.
- As chaves da API são lidas do Porta-chaves no momento em que são usadas, em vez de ficarem na memória durante toda a sessão, depois são apagadas da memória e ficam fora da saída de diagnóstico.
- O Dango acompanha a memória ocupada pelos seus terminais, editores, históricos de agentes e imagens e, quando a memória escasseia, liberta dados dos separadores que estão fora de vista há algum tempo, sem tocar no histórico, no scrollback, nas seleções ou no texto não guardado.

## Segurança
- A confiança num projeto segue agora a pasta para onde aponta uma ligação: uma ligação movida para outra pasta é verificada novamente, e um ficheiro de confiança ilegível bloqueia alterações em vez de ser substituído.

## Dango Server
- Os pedidos aos agentes recebem sempre resposta: um arranque falhado, uma falha durante um pedido ou uma ligação perdida terminam os pedidos em espera com um motivo claro, um novo processo assume e nenhum comando é executado duas vezes; a fila tem tamanho limitado e reserva sempre espaço para parar uma sessão.

## iPhone
- Uma thread conta como em curso enquanto os seus agentes em segundo plano estão a correr, mesmo depois de a sua própria resposta ter terminado.
- As execuções e jobs de CI ignorados, cancelados ou terminados sem resultado aparecem como tal, a cinzento, em vez de como bem-sucedidos, e um job ignorado indica que não tem log em vez de afirmar que o repositório não existe.
- Os rascunhos da Software Factory podem ser mostrados, editados, iniciados e descartados no iPhone; um separador de rascunho aberto recebe as edições feitas no iPhone, e o iPhone liga-se a um servidor reiniciado em vez do desatualizado.
