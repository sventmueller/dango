## Éditeur
- Le texte saisi pendant l’enregistrement d’un fichier ne peut plus être perdu après un plantage : la copie de récupération n’est supprimée qu’une fois le document réellement enregistré, et une ancienne tâche de copie ne peut ni effacer une copie plus récente ni faire revenir une copie supprimée.
- L’enregistrement aboutit toujours : lorsque le disque est occupé ou indisponible, Dango réessaie pendant un temps limité sans se figer, puis vous en indique la raison et garde vos modifications non enregistrées dans l’éditeur au lieu de rester bloqué ou d’annoncer un succès.
- L’ouverture et l’enregistrement des fichiers passent avant les aperçus et l’entretien en arrière-plan : un aperçu Markdown lent ou un dossier très sollicité ne retarde plus ⌘S, et les réglages et la disposition des fenêtres ne sont plus écrits sur le fil principal quand le disque est occupé.
- Aller à la définition, Rechercher les utilisations et la liste des symboles préparent leurs résultats hors du fil principal, lisent chaque ligne directement au lieu de relire le fichier et ignorent les réponses qui arrivent après que vous avez tapé ou changé d’onglet.
- Les suggestions de la prédiction ne remplacent que la partie modifiée du document quand vous les acceptez, et la vérification des secrets avant l’envoi de texte à un fournisseur externe porte désormais exactement sur le texte envoyé, même lorsqu’un fichier est rouvert avec un autre contenu.

## Agents
- Joindre des fichiers à un message ne les lit plus sur le fil principal ; les gros fichiers et les extraits de lignes ne sont lus que dans la mesure nécessaire, et les pièces jointes gardent leur ordre, quel que soit le temps que prend chacune.
- Les clés d’API sont lues dans le trousseau au moment où elles servent au lieu de rester en mémoire toute la session, sont effacées de la mémoire ensuite et n’apparaissent pas dans les sorties de diagnostic.
- Dango suit la mémoire qu’occupent ses terminaux, éditeurs, fils d’agents et images et, en cas de manque de mémoire, libère les données des onglets restés hors de vue depuis un moment, sans toucher à l’historique, au défilement arrière, aux sélections ni au texte non enregistré.

## Sécurité
- La confiance accordée à un projet suit désormais le dossier vers lequel pointe un lien : un lien déplacé vers un autre dossier est vérifié à nouveau, et un fichier de confiance illisible bloque les modifications au lieu d’être écrasé.

## Dango Server
- Les demandes aux agents reçoivent toujours une réponse : un démarrage manqué, un plantage pendant une demande ou une connexion perdue termine les demandes en attente avec une raison claire, un nouveau processus prend le relais et aucune commande ne s’exécute deux fois ; la file d’attente a une taille limitée et garde toujours de la place pour arrêter une session.

## iPhone
- Un fil compte comme actif tant que ses agents en arrière-plan tournent, même après la fin de sa propre réponse.
- Les exécutions et jobs CI ignorés, annulés ou terminés sans résultat s’affichent comme tels, en gris, au lieu d’apparaître réussis, et un job ignoré indique qu’il n’a pas de journal au lieu de prétendre que le dépôt n’existe pas.
- Les brouillons de la Software Factory peuvent être affichés, modifiés, lancés et supprimés sur l’iPhone ; un onglet de brouillon ouvert reprend les modifications faites sur l’iPhone, et l’iPhone se connecte à un serveur redémarré plutôt qu’à l’ancien.
