## Editor
- Prettier només canvia el teu text quan ha llegit tot el fitxer i ha respost del tot; si no, el text es queda com estava i Dango et diu per què. El format es calcula en segon pla i s’aplica com un sol pas de desfer, i el que escriguis mentrestant no se sobreescriu mai.
- Formatar un fitxer gran i desfer un canvi de nom en diversos fitxers ocupen molta menys memòria: formatar un fitxer de 6 MB necessita al màxim al voltant d’un terç menys.
- Els diagnòstics, els colors semàntics i l’esquema segueixen el ritme de l’escriptura al principi d’un fitxer gran, sense moure cada marca una per una.
- Substitueix al projecte i els canvis dels servidors de llenguatge en diversos fitxers cerquen els seus fitxers fora del fil principal i, abans d’aplicar-los, tornen a comprovar que cada fitxer no ha canviat i que la seva carpeta encara és de confiança, de manera que pots continuar escrivint i els canvis sense desar es conserven.

## Agents i terminals
- Mentre un agent transmet, un terminal escriu i arriben diagnòstics, el que escrius i els teus clics van primer; les actualitzacions en segon pla esperen com a molt uns quants fotogrames i continuen avançant.
- Els editors, les pestanyes d’IA i els terminals tancats alliberen la memòria de seguida, i els historials dels agents i el mode de còpia del terminal ja no guarden una segona còpia del que mostren.

## Docker, Git i Prettier
- Una sortida retallada o més gran que el seu límit compta com a error en lloc d’èxit parcial, i un programa que manté la sortida oberta s’atura quan venç el termini.

## Configuració
- Un ajust canviat té efecte un cop desat; si el desament falla, el valor anterior es manté a tot arreu.

## Dango Server
- Els missatges entre Dango i el servidor i la sortida dels terminals es limiten per mida a més de per quantitat, de manera que una connexió lenta no pot omplir la memòria, i aturar una sessió sempre arriba a destí.
- Per a cada tipus de sol·licitud està decidit explícitament si pot arribar per la xarxa.

## iPhone
- Les sol·licituds de permís de les sessions de Claude es poden respondre des de l’iPhone amb totes les opcions de la targeta, com ara permetre una ordre per a tota la sessió, també abans que l’agent hagi posat nom a la seva sessió.
