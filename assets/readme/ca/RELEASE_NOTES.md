## Editor
- Shift-Tab treu un nivell de sagnat a les línies que toca, manté una selecció de línies senceres i és un sol pas de desfer, com Tab; les línies buides d’una selecció es queden com estan, de manera que Shift-Tab desfà Tab.
- Enter aplica sagnat després de les paraules que obren un bloc, i les que el tanquen tornen a la profunditat del seu inici; en Python, la línia que segueix `return`, `pass`, `raise`, `break` o `continue` recula un nivell.
- CSS, SCSS i Less es coloregen del tot: selectors, propietats, valors, unitats i regles at com ara `@font-face`. Lua pren els colors del seu servidor de llenguatge allà on cap lexer no el coloreja.
- Formatar amb un servidor de llenguatge o amb el Prettier del projecte deixa el cursor i la selecció als caràcters que no canvia i manté el salt de línia al final del fitxer; «Formata el document» i «Canvia el nom» només s’ofereixen on un servidor o Prettier ho poden fer.
- Un fitxer s’obre amb el cursor al principi; un fitxer Latin-1 explica per què s’obre només de lectura; la barra d’un fitxer modificat o eliminat fora de Dango manté els botons a la vora dreta.
- Escriure amb diversos cursors es desfà igual que escriure amb un, un doble espai al codi ja no es converteix en un punt, i ⌥⇧F formata el document en lloc d’escriure «Ï».
- El Blame al final de la línia apareix tan bon punt el cursor hi arriba, no només després d’editar la línia, i en mode restringit els colors de sintaxi apareixen de seguida.
- La previsualització de Markdown mostra tot el document després de «Ves a la definició», no només el seu encapçalament.

## Servidors de llenguatge
- Els textos emergents en passar el punter mostren el codi, els encapçalaments, l’èmfasi i els caràcters HTML com a tals, sense accents greus, asteriscs ni `&lt;`; un clic a la paraula sota un text emergent obert hi col·loca el cursor, i el text emergent desapareix quan desfer en canvia el text.
- El missatge d’error apareix quan el punter s’atura sobre el problema, no només quan hi saltes.
- L’ajuda de signatura s’obre quan una compleció deixa el cursor dins d’una crida, segueix el cursor quan una indicació inline anterior canvia d’amplada, mostra la seva documentació com a text enriquit, segueix el ritme quan escrius més de pressa del que respon el servidor i funciona en Java.
- Les llistes de compleció es tanquen quan el cursor es mou a un altre lloc, i un fitxer amb dos servidors, com ara CSS amb Emmet, mostra les entrades del segon quan el primer no en té cap. Les complecions de Lua insereixen els parèntesis i els marcadors de posició, i Lua mostra indicacions inline.
- Les correccions ràpides ometen les refactoritzacions que el servidor desactiva; les correccions del servidor de CSS s’apliquen; canviar el nom amb gopls i clangd arriba als fitxers que cap editor no té oberts, també la segona vegada.
- «Obertura ràpida» troba símbols amb `#` mentre s’executa el servidor d’un editor, va a `file:line`, troba els fitxers que Git segueix encara que una regla d’exclusió els cobreixi i obre el símbol triat amb el nom seleccionat; «Enrere» després de «Ves a la definició» cap a un fitxer acabat d’obrir fa un sol pas.
- La barra d’estat ofereix instal·lar el servidor principal que falta d’HTML i CSS en lloc d’un de secundari.

## Execució, proves i depuració
- La sortida de go test i nextest es llegeix com a text, i «Sortida de l’execució de proves» s’obre pel principi; una prova que l’usuari atura ja no compta com a fallida.
- «Cerca proves» amb nextest llista les proves; una carpeta sense eina de proves, o amb una que no les pot llistar (Python sense pytest), explica per què en lloc de mostrar un tauler buit; després de només llistar-les, el tauler diu «Encara no s'ha executat cap prova».
- «Depura la prova» compila el programa de proves de Rust del paquet al qual pertany la prova i atura una prova de Python que falla una sola vegada, no de nou a la sortida de pytest.
- El depurador s’atura en un panic de Rust amb les toolchains actuals, mostra la sortida dels programes Go, separa els missatges de l’adaptador de la sortida del programa i continua responent amb 200.000 línies de sortida.
- Dues variables amb el mateix nom es mostren cadascuna a la seva fila; un adaptador de depuració que falta indica el llenguatge; un `launch.json` modificat apareix de seguida al menú, i la configuració triada es veu al seu menú.
- La icona de prova del marge ja no queda tallada, i un clic a sobre executa la prova en lloc de posar-hi un punt d’interrupció.

## Agents
- El tauler d’agents diu «Encara no hi ha cap sessió» i ofereix iniciar-ne una mentre una carpeta no en tingui cap.
- Després de retrocedir, un sol fitxer s’anuncia com a «1 fitxer restaurat», una conversa apareix una sola vegada a «Continua», un error d’OpenCode apareix una sola vegada, i una pestanya de Codex o OpenCode retrocedida torna després d’un reinici amb el seu propi agent.
- Una sessió de Claude represa conserva l’hora de cada entrada; una sessió de Claude reanomenada i una pestanya d’IA arxivada però oberta tornen després dels reinicis; un inici fallit de Claude mostra l’error una sola vegada.
- El camp d’entrada d’IA agafa la selecció actual de l’editor després d’un canvi de pestanya, i un error d’OpenCode ja no ofereix iniciar la sessió a Claude.
- En una pestanya de Claude, /mcp obre la vista general de MCP i un /config sol obre la configuració; els noms llargs de les vistes generals dels agents salten de línia en lloc de quedar tallats.

## Software Factory
- La barra d’etapes d’una ordre de treball és tan ampla com les seves etapes, compta «Acceptació» com a assolida un cop acceptada, i el seu «fa 9 min» continua comptant encara que no s’executi cap ordre de treball.
- El formulari «Nova ordre de treball» cap a la finestra sense eixamplar-la, mostra en gris el que encara falta fins que hi introdueixes alguna cosa, i el seu camp «Ordre de control» buit conserva el que escrius.
- Els botons de la llista de prioritat només estan actius on fan alguna cosa, i el botó de confirmar de la inicialització només apareix com a acció principal quan fa alguna cosa.

## Fitxers, pestanyes i finestres
- El tauler Fitxers diu «No s’ha trobat la carpeta» quan la carpeta oberta es reanomena o s’elimina, i la torna a llistar quan torna a ser-hi; una carpeta sense permís de lectura ho diu; un doble clic manté un fitxer a la seva pròpia pestanya.
- Els clics a la barra de pestanyes arriben a la pestanya que hi ha sota el punter després d’un reinici amb espais de treball restaurats o d’obrir un fitxer en un espai de treball en segon pla, i les pestanyes conserven les icones; una pestanya en segon pla mostra els canvis sense desar.
- Una pestanya nova oberta amb «+» s’obre on és ara la finestra; «Fusiona totes les finestres» fusiona cada finestra amb el seu contingut; ⌘W tanca la configuració i la finestra del registre d’ACP.
- Els espais de treball restaurats en obrir l’app conserven l’ordre de les pestanyes i recuperen les pestanyes d’imatge, PDF i dibuix; la pregunta de confiança d’un espai de treball en segon pla espera fins que passa al davant.
- Substituir al projecte arriba als fitxers la pestanya restaurada dels quals encara no s’havia mostrat, i la paleta d’ordres s’obre davant de la barra lateral i de l’inspector a la pestanya actual.

## Terminal i Git
- El «⋯ línies amagades: 3» d’un bloc plegat es desplega amb un clic, i la barra d’un bloc d’ordre ja no tapa l’ordre.
- Després d’un canvi de branca rebutjat, el tauler Git mostra la branca actual; desfer un missatge de commit escrit per la IA també en treu la nota.

## Configuració
- Els preus i els pressupostos es mostren amb la coma decimal on la teva configuració regional en fa servir; la finestra de configuració oberta mostra de seguida els canvis fets en un altre Mac, als menús o a la barra lateral.
- «Regles desades de Claude» mostra la columna «S’aplica a» sencera.

## App
- Tornar a obrir Dango just després de sortir-ne l’inicia, en lloc de mostrar una finestra que desapareix de seguida; sortir ja no informa del final de la connexió d’un espai de treball remot, i el diàleg de canvis sense desar anomena un sol fitxer i diu «Desa».
- Després de confiar en una carpeta, la barra d’estat ja no diu que els suggeriments només funcionen en carpetes de confiança.
- El diàleg de connexió remota diu que Git, les proves, els contenidors i el depurador s’executen al servidor un cop ho permets, i el tauler Contenidors manté al dia l’antiguitat d’un contenidor.
- Els textos en anglès escriuen «…» sense espai al davant, com fa macOS, i en els idiomes de dreta a esquerra les fletxes de l’arbre de fitxers i de la cerca apunten cap on toca.
- JSON es llegeix amb serde_json 1.0.157, que corregeix dues vulnerabilitats publicades en l’anàlisi d’entrades no fiables.
