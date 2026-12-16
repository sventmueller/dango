## Espaces de travail sur des serveurs
- Chaque espace de travail réside désormais sur un seul serveur, celui de votre Mac ou un hôte Linux, et chaque client affiche la liste de ce serveur : connectez l’app Mac ou l’app iPhone à un serveur et ses espaces de travail sont là, sans avoir à les ajouter de nouveau.
- L’app Mac comme l’app iPhone créent et suppriment des espaces de travail sur un serveur. Supprimer un espace de travail n’efface jamais son dossier ; si des terminaux ou des agents y tournent encore, Dango les nomme et vous demande avant de les arrêter.
- Ajouter un serveur et créer un espace de travail sont désormais deux étapes distinctes, si bien qu’un serveur peut commencer vide. Sur l’iPhone, un nouvel espace de travail choisit un dossier dans le dossier de départ du serveur, peut en créer un nouveau et demande Face ID ou votre code avant de lui faire confiance.
- Sous Linux, `ide-server workspace list|add|remove|rename|trust` fait de même en ligne de commande.
- Les espaces de travail existants, les dossiers de confiance et les dispositions de fenêtres sont repris au premier démarrage.
- Dans la barre latérale, un espace de travail distant affiche son adresse sous la forme `ssh://account:folder` à la place de l’interrupteur de connexion, en orange tant qu’il est déconnecté et en rouge si la connexion a échoué ; Se reconnecter, Se déconnecter et Modifier la connexion se trouvent dans son menu contextuel.

## iPhone
- Les PDF, images, documents Office et autres fichiers que l’iPhone sait prévisualiser s’ouvrent de nouveau pour les espaces de travail situés sur un serveur que l’iPhone atteint directement ; auparavant, ils ne passaient que par iCloud, qu’un serveur Linux n’utilise pas.

## Agents
- Après chaque tour de l’agent intégré de Dango, l’onglet IA affiche « N fichiers modifiés · Relire » : conservez ou rejetez chaque modification, annulez un rejet et modifiez une partie sur place d’un double-clic.
- L’agent de Dango ne peut plus écrire dans `.git` ni lire les identifiants enregistrés, même avec toutes les autorisations accordées, et il refuse les commandes qui effaceraient votre dossier de départ, le projet ou le disque.
- Une commande shell de l’agent de Dango peut demander un accès au réseau ou des dossiers supplémentaires en écriture pour cette seule commande ; vous l’autorisez une fois, pour le fil ou pas du tout.
- L’agent de Dango modifie les fichiers de façon plus fiable : plusieurs remplacements en une étape, correspondance tolérante de l’indentation et une erreur claire lorsque le fichier a changé depuis qu’il l’a lu. Il trouve aussi les définitions et les références, renomme des symboles et applique des actions de code via les serveurs de langage.
- Vérifié avec Claude Code 2.1.348 et Codex 0.178.0.

## Éditeur
- La marge affiche les modifications indexées et non indexées en deux nuances, et sa fenêtre contextuelle indexe, désindexe ou restaure une modification.
- Un nouveau panneau « Problèmes » rassemble les diagnostics des serveurs de langage et les erreurs trouvées dans la sortie du terminal, par fichier, filtrables par gravité et par source.
- Les occurrences du symbole sous le curseur sont mises en évidence, lectures et écritures en deux nuances, et des Code Lens apparaissent au-dessus des définitions.
- Renommer un fichier dans l’arborescence des fichiers met à jour les imports qui y font référence, lorsque le serveur de langage le permet.
- Copiez un lien vers la ligne actuelle ou vers un commit pour GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps et sourcehut.
- Le mode Vim connaît les fonctions, les classes, les commentaires et l’indentation comme objets texte.
- Des tâches personnalisées avec des variables issues de `tasks.json` dans le projet ou pour tous les projets, avec « Exécuter une tâche… » et « Réexécuter la dernière tâche » ; `.vscode/tasks.json` peut être importé.
- Le débogueur modifie les variables pendant la pause et complète la saisie dans sa console, lorsque l’adaptateur le permet.

## Git
- Push, pull et fetch demandent un mot de passe ou une phrase de passe dans une zone de dialogue lorsque Git en a besoin, et peuvent conserver un mot de passe HTTPS dans le trousseau.
- Lorsque moins de 500 fichiers ont changé, Git ne lit l’état que de ces fichiers, ce qui garde les grands dépôts réactifs.

## Projets
- Dans les dossiers de confiance, Dango charge l’environnement de `direnv` (`.envrc`) et de `mise` (`mise.toml`) pour les terminaux, les tâches et les serveurs de langage.
- Lorsqu’aucun Node adapté n’est installé, Dango propose de télécharger une version LTS vérifiée pour les serveurs de langage JavaScript et TypeScript et pour le débogueur.

## Fiabilité
- Dango remarque quand il se fige ou s’est arrêté de manière inattendue, le consigne dans son journal et propose un rapport au démarrage suivant ; tout reste sur votre Mac.
- Quitter n’attend plus derrière un message d’erreur concernant un espace de travail qui apparaît pendant que Dango se ferme.
- Annuler un renommage portant sur plusieurs fichiers juste après l’avoir fait rétablit aussi les fichiers qui ne sont pas ouverts.
- Le terminal ne cesse plus de dessiner lorsque plusieurs fenêtres demandent leur police au même moment.
- Les commandes renommées dans vos propres raccourcis clavier sont reprises automatiquement.
- Après l’ouverture d’un fichier par un double-clic dans l’arborescence des fichiers, le clic suivant n’est plus perdu : les onglets de PDF, de documents Word et d’archives se ferment de nouveau au premier clic sur leur bouton de fermeture.
