## Editor
- O Prettier só altera o texto quando leu o ficheiro inteiro e respondeu por completo; caso contrário, o texto fica como estava e o Dango indica porquê. A formatação é calculada em segundo plano e aplicada como um único passo de anulação, e o que escrever entretanto nunca é substituído.
- Formatar um ficheiro grande e desfazer uma mudança de nome em vários ficheiros ocupam muito menos memória: formatar um ficheiro de 6 MB precisa de cerca de um terço a menos no pico.
- Os diagnósticos, as cores semânticas e a estrutura acompanham a escrita no início de um ficheiro grande, sem mover cada marca uma a uma.
- Substituir no projeto e as alterações dos servidores de linguagem em vários ficheiros procuram os ficheiros fora do thread principal e, antes de as aplicar, verificam de novo que cada ficheiro está inalterado e que a sua pasta continua a ser de confiança, pelo que pode continuar a escrever e as alterações não guardadas são mantidas.

## Agentes e terminais
- Enquanto um agente transmite, um terminal escreve e chegam diagnósticos, o que escreve e os seus cliques têm prioridade; as atualizações em segundo plano esperam no máximo alguns fotogramas e continuam a avançar.
- Editores, separadores de IA e terminais fechados libertam a memória de imediato, e as cronologias dos agentes e o modo de cópia do terminal já não guardam uma segunda cópia do que mostram.

## Docker, Git e Prettier
- Uma saída cortada ou maior do que o seu limite conta como erro em vez de sucesso parcial, e um programa que mantém a saída aberta é terminado no prazo.

## Definições
- Uma definição alterada tem efeito assim que é guardada; se guardar falhar, o valor anterior mantém-se em todo o lado.

## Dango Server
- As mensagens entre o Dango e o servidor e a saída dos terminais são limitadas em tamanho, e não só em número, para que uma ligação lenta não possa encher a memória, e terminar uma sessão chega sempre ao destino.
- Para cada tipo de pedido está definido explicitamente se pode chegar pela rede.

## iPhone
- Os pedidos de permissão das sessões do Claude podem ser respondidos no iPhone com todas as opções do cartão, como permitir um comando para toda a sessão, mesmo antes de o agente ter dado nome à sessão.
