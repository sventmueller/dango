## Espais de treball en servidors
- Ara cada espai de treball viu en un sol servidor, el del teu Mac o un amfitrió Linux, i cada client mostra la llista d’aquest servidor: connecta l’app del Mac o l’app de l’iPhone a un servidor i hi trobaràs els seus espais de treball, sense haver-los d’afegir de nou.
- Tant l’app del Mac com l’app de l’iPhone creen i eliminen espais de treball en un servidor. Eliminar-ne un mai no n’esborra la carpeta; si encara hi funcionen terminals o agents, Dango te’ls anomena i et pregunta abans d’aturar-los.
- Afegir un servidor i crear un espai de treball ara són passos separats, de manera que un servidor pot començar buit. A l’iPhone, un espai de treball nou tria una carpeta dins la carpeta d’inici del servidor, en pot crear una de nova i demana Face ID o el teu codi abans de confiar-hi.
- A Linux, `ide-server workspace list|add|remove|rename|trust` fa el mateix des de la línia d’ordres.
- Els espais de treball existents, les carpetes de confiança i les disposicions de les finestres es conserven en el primer inici.
- A la barra lateral, un espai de treball remot mostra la seva adreça com a `ssh://account:folder` en lloc de l’interruptor de connexió, en taronja mentre està desconnectat i en vermell quan la connexió ha fallat; Torna a connectar, Desconnecta i Edita la connexió són al seu menú contextual.

## iPhone
- Els PDF, les imatges, els documents d’Office i altres fitxers que l’iPhone previsualitza tornen a obrir-se per als espais de treball d’un servidor al qual l’iPhone arriba directament; abans només arribaven a través d’iCloud, que un servidor Linux no fa servir.

## Agents
- Després de cada torn de l’agent propi de Dango, la pestanya d’IA mostra “N fitxers modificats · Revisa”: conserva o descarta cada canvi, desfés un descart i edita una part allà mateix amb un doble clic.
- L’agent de Dango ja no pot escriure a `.git` ni llegir credencials desades, ni tan sols amb tots els permisos concedits, i rebutja les ordres que esborrarien la teva carpeta d’inici, el projecte o el disc.
- Una ordre de shell de l’agent de Dango pot demanar accés a la xarxa o carpetes addicionals amb permís d’escriptura per a aquella sola ordre; ho permets un cop, per al fil o gens.
- L’agent de Dango edita de manera més fiable: diverses substitucions en un sol pas, coincidència tolerant del sagnat i un error clar quan el fitxer ha canviat des que el va llegir. També troba definicions i referències, canvia el nom de símbols i aplica accions de codi mitjançant els servidors de llenguatge.
- Comprovat amb Claude Code 2.1.348 i Codex 0.178.0.

## Editor
- El marge mostra els canvis preparats i no preparats en dos tons, i el seu popover prepara, treu de la preparació o restaura un canvi.
- Un nou tauler “Problemes” recull els diagnòstics dels servidors de llenguatge i els errors trobats a la sortida del terminal, per fitxer, filtrables per gravetat i origen.
- Les aparicions del símbol sota el cursor es ressalten, les lectures i les escriptures en dos tons, i apareixen Code Lens sobre les definicions.
- Canviar el nom d’un fitxer a l’arbre de fitxers actualitza les importacions que s’hi refereixen, si el servidor de llenguatge ho admet.
- Copia un enllaç a la línia actual o a un commit per a GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps i sourcehut.
- El mode Vim reconeix funcions, classes, comentaris i sagnat com a objectes de text.
- Tasques personalitzades amb variables de `tasks.json` al projecte o per a tots els projectes, amb “Executa una tasca…” i “Torna a executar l’última tasca”; es pot importar `.vscode/tasks.json`.
- El depurador canvia variables mentre està en pausa i completa l’entrada a la seva consola, si l’adaptador ho admet.

## Git
- Push, pull i fetch demanen una contrasenya o frase de contrasenya en un full quan Git en necessita una, i poden guardar una contrasenya HTTPS al clauer.
- Quan han canviat menys de 500 fitxers, Git llegeix l’estat només d’aquests fitxers, cosa que manté àgils els repositoris grans.

## Projectes
- A les carpetes de confiança, Dango carrega l’entorn de `direnv` (`.envrc`) i `mise` (`mise.toml`) per als terminals, les tasques i els servidors de llenguatge.
- Quan no hi ha cap Node adequat instal·lat, Dango s’ofereix a baixar una versió LTS verificada per als servidors de llenguatge de JavaScript i TypeScript i per al depurador.

## Fiabilitat
- Dango detecta quan es penja o s’ha tancat inesperadament, ho registra al seu registre i ofereix un informe en el següent inici; tot es queda al teu Mac.
- Sortir ja no queda esperant darrere d’un missatge d’error sobre un espai de treball que apareix mentre Dango surt.
- Desfer un canvi de nom en diversos fitxers just després de fer-lo també reverteix els fitxers que no estan oberts.
- El terminal ja no deixa de dibuixar quan diverses finestres demanen el seu tipus de lletra al mateix moment.
- Les ordres reanomenades de les teves dreceres de teclat es traslladen automàticament.
- Després d’obrir un fitxer amb un doble clic a l’arbre de fitxers, el clic següent ja no es perd: les pestanyes de PDF, documents de Word i arxius es tornen a tancar amb el primer clic al botó de tancar.
