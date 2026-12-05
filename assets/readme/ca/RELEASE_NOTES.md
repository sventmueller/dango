## Editor
- La paleta d’ordres (⇧⌘P) mostra totes les ordres de la barra de menús amb la seva drecera i el camí del menú, i les executa com ho fa el menú.
- «Amplia la selecció» (⌃⇧⌘→) i «Redueix la selecció» (⌃⇧⌘←) amplien la selecció pas a pas al codi que l’envolta i la tornen a reduir. El plegat, l’esquema, la ruta de navegació i el desplaçament fix ara també funcionen sense servidor de llenguatge per a Rust, Go, TypeScript, JavaScript, Python i JSON.
- Amb diversos cursors, un accent escrit amb una tecla morta o triat al menú d’una tecla mantinguda entra a cada cursor, i un cursor afegit a sobre o a sota va a parar on aniria la tecla de fletxa, també al costat d’emojis i en línies ajustades.
- Els fitxers de 20 MB o més, i els fitxers amb una línia de més de 10.000 caràcters, com ara els bundles minificats, s’obren només de lectura, sense colors, plegat ni servidor de llenguatge, amb un avís damunt del text.
- Escriure en fitxers molt grans és més ràpid: en un fitxer de 10 MB cada tecla apareix en uns 11 ms.
- TypeScript i JavaScript mostren indicacions inline per als noms i els tipus dels paràmetres.
- Les build tags de Go definides com a `goBuildTags` al fitxer `.dango/settings.json` del projecte arriben a gopls, de manera que els fitxers amb restriccions de compilació obtenen els seus errors i complecions.

## Canvis des de fora
- Un checkout de Git o un agent que canvia molts fitxers alhora ja no bloqueja l’app.
- Els fitxers oberts en carpetes que la llista de fitxers no ha desplegat mai segueixen de seguida un canvi al disc, no només quan el Dango passa al davant.
- Un editor sense canvis per desar conserva el cursor, la línia de dalt de la pantalla i l’historial de desfer quan un agent reescriu el seu fitxer.
- Un canvi de nom en diversos fitxers es desfà en tots amb un sol ⌘Z, també en fitxers que cap editor no mostra, sempre que cap d’ells no hagi canviat des de llavors.

## Barra d’eines
- El botó de la branca té una amplada fixa, de manera que canviar de branca ja no fa que la barra d’eines vagi a batzegades; els noms de branca llargs s’escurcen.
