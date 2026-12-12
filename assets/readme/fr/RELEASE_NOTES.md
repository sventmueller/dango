## Dango Server
- Les terminaux, les sessions d’agent, la Software Factory et la liaison avec l’iPhone s’exécutent désormais dans Dango Server, une app d’arrière-plan avec sa propre icône dans la barre des menus. Fermer Dango ne les arrête plus : rouvrez Dango et les mêmes terminaux et fils continuent. Vous quittez le serveur depuis son icône dans la barre des menus, et il demande d’abord tant que des agents, des terminaux avec des agents ou des ordres de travail sont en cours.
- La nouvelle page de réglages « Serveur » indique depuis quand le serveur tourne, sa version et les Mac et iPhone connectés, et propose le démarrage à l’ouverture de session, le redémarrage, l’arrêt et le journal.
- Les autres appareils se connectent directement par le réseau, par exemple via Tailscale ou un tunnel ssh, après les avoir jumelés une fois avec un code à six chiffres ; chaque connexion est chiffrée, et chaque appareil jumelé peut être supprimé.
- Les programmes du terminal s’exécutent désormais sous « Dango Server », si bien que macOS redemande les autorisations que vous aviez accordées à Dango.

## Espaces de travail distants
- Sur un hôte où le serveur de Dango est installé, les terminaux et les agents s’exécutent sur l’hôte lui-même : ils continuent quand la connexion tombe et sont de nouveau là quand vous vous reconnectez. Dango se connecte directement par le réseau quand il le peut, et sinon par ssh.
- Un serveur Linux apparaît sur l’iPhone via iCloud même quand votre Mac est éteint ; le Mac le jumelle de lui-même la prochaine fois qu’il se connecte.

## iPhone
- Les agents et les terminaux restent visibles et on peut leur répondre pendant que Dango est fermé sur le Mac, et « Nouveau fil IA » démarre la session sur le serveur.

## Mac
- La fenêtre des réglages grandit et rétrécit avec la taille du texte de l’interface, et sa ligne s’appelle désormais « Interface ».
- Les mises à jour ne téléchargent que ce qui a changé depuis l’une des trois dernières versions, et l’image disque est plus petite.
