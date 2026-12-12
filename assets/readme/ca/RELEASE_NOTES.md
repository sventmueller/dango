## Dango Server
- Els terminals, les sessions d’agent, la Software Factory i la connexió amb l’iPhone ara s’executen a Dango Server, una aplicació en segon pla amb la seva pròpia icona a la barra de menús. Tancar Dango ja no els atura: torna a obrir Dango i els mateixos terminals i fils continuen. Del servidor en surts des de la seva icona a la barra de menús, i abans pregunta mentre hi hagi agents, terminals amb agents o ordres de treball en execució.
- La nova pàgina de configuració “Servidor” mostra des de quan s’executa el servidor, la seva versió i els Mac i iPhone connectats, i ofereix iniciar en iniciar la sessió, reiniciar, sortir i el log.
- Altres dispositius es connecten directament per la xarxa, per exemple a través de Tailscale o d’un túnel ssh, després d’haver-los vinculat un cop amb un codi de sis xifres; cada connexió està xifrada, i cada dispositiu vinculat es pot eliminar.
- Els programes del terminal ara s’executen sota “Dango Server”, de manera que macOS torna a demanar els permisos que havies concedit a Dango.

## Espais de treball remots
- En un host amb el servidor de Dango instal·lat, els terminals i els agents s’executen al mateix host: continuen quan la connexió cau i tornen a ser-hi quan et tornes a connectar. Dango es connecta directament per la xarxa quan pot i, si no, per ssh.
- Un servidor Linux apareix a l’iPhone a través d’iCloud fins i tot quan el Mac està apagat; el Mac el vincula pel seu compte la propera vegada que es connecta.

## iPhone
- Els agents i els terminals continuen visibles i es poden respondre mentre Dango està tancat al Mac, i “Nou fil d’IA” inicia la sessió al servidor.

## Mac
- La finestra de configuració creix i s’encongeix amb la mida del text de la interfície, i la seva fila ara es diu “Interfície”.
- Les actualitzacions només baixen el que ha canviat des d’una de les tres últimes versions, i la imatge de disc és més petita.
