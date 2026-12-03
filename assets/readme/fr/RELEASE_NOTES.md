## Espaces de travail distants
- « Ordinateur distant… », sous « + » dans le panneau Espaces de travail, ouvre un espace de travail sur une autre machine via SSH, à côté de vos dossiers. Les terminaux et les agents IA s’y exécutent ; sa ligne indique le compte, le dossier et la connexion, et son menu contextuel propose « Reconnecter », « Détacher » et « Modifier la connexion… ». Il se reconnecte après un redémarrage.
- La liste des fichiers, la recherche, « Ouverture rapide » et l’aperçu travaillent sur une copie en lecture seule des fichiers, qui suit le serveur. L’enregistrement, la création, le renommage et la suppression se font sur le serveur.
- Git s’exécute sur le serveur : état, indexation, commit, abandon des modifications, stash et push, avec les marques de modification dans l’éditeur.
- Les serveurs de langage s’exécutent sur ce Mac, sur la copie, sans rien lancer de ce que le projet configure. Les tests, Prettier, Docker, les ports redirigés, la CI et les points de contrôle s’exécutent sur le serveur dès que vous avez choisi « Exécuter sur le serveur ».
- Le débogueur lance son adaptateur sur le serveur pour Go, Node.js, Python et Rust (Rust y requiert LLDB) ; les points d’arrêt sont posés et atteints dans les fichiers de la copie.

## Espaces de travail
- Le point d’un espace de travail dans le panneau Espaces de travail suit ses agents sans délai.
