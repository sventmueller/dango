## Editor
- O Prettier só altera seu texto quando leu o arquivo inteiro e respondeu por completo; caso contrário, o texto fica como estava e o Dango diz por quê. A formatação é calculada em segundo plano e aplicada como uma única etapa de desfazer, e o que você digitar nesse meio-tempo nunca é sobrescrito.
- Formatar um arquivo grande e desfazer uma renomeação em vários arquivos ocupam muito menos memória: formatar um arquivo de 6 MB precisa de cerca de um terço a menos no pico.
- Os diagnósticos, as cores semânticas e a estrutura de tópicos acompanham a digitação no início de um arquivo grande, sem mover cada marcação uma a uma.
- Substituir no Projeto e as alterações dos servidores de linguagem em vários arquivos procuram seus arquivos fora do thread principal e, antes de aplicar, verificam de novo se cada arquivo continua inalterado e se sua pasta ainda é confiável, então você pode continuar digitando e as alterações não salvas são mantidas.

## Agentes e terminais
- Enquanto um agente transmite, um terminal imprime e diagnósticos chegam, sua digitação e seus cliques vêm primeiro; as atualizações em segundo plano esperam no máximo alguns quadros e continuam avançando.
- Editores, abas de IA e terminais fechados liberam a memória na hora, e as linhas do tempo dos agentes e o modo de cópia do terminal não guardam mais uma segunda cópia do que mostram.

## Docker, Git e Prettier
- Uma saída cortada ou maior que seu limite conta como erro em vez de sucesso parcial, e um programa que mantém sua saída aberta é encerrado no prazo.

## Ajustes
- Um ajuste alterado passa a valer assim que é salvo; se salvar falhar, o valor anterior continua em todos os lugares.

## Dango Server
- As mensagens entre o Dango e o servidor e a saída dos terminais são limitadas por tamanho, e não só por quantidade, para que uma conexão lenta não possa encher a memória, e encerrar uma sessão sempre chega ao destino.
- Para cada tipo de solicitação está definido explicitamente se ela pode vir pela rede.

## iPhone
- As solicitações de permissão das sessões do Claude podem ser respondidas no iPhone com todas as opções do cartão, como permitir um comando para a sessão inteira, também antes de o agente dar nome à sessão.
