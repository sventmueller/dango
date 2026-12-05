## Éditeur
- La palette de commandes (⇧⌘P) répertorie chaque commande de la barre des menus avec son raccourci et son chemin de menu, et l’exécute comme le fait le menu.
- « Étendre la sélection » (⌃⇧⌘→) et « Réduire la sélection » (⌃⇧⌘←) étendent la sélection pas à pas au code qui l’entoure, puis la réduisent à nouveau. Le repli, la structure, le fil d’Ariane et le défilement épinglé fonctionnent désormais aussi sans serveur de langage pour Rust, Go, TypeScript, JavaScript, Python et JSON.
- Avec plusieurs curseurs, un accent saisi avec une touche morte ou choisi dans le menu d’une touche maintenue s’insère à chaque curseur, et un curseur ajouté au-dessus ou en dessous arrive là où la touche fléchée irait, y compris à côté d’un emoji et sur les lignes renvoyées à la ligne.
- Les fichiers de 20 Mo ou plus, et ceux qui ont une ligne de plus de 10 000 caractères comme les bundles minifiés, s’ouvrent en lecture seule, sans couleurs, repli ni serveur de langage, avec un avis au-dessus du texte.
- La saisie dans les très gros fichiers est plus rapide : dans un fichier de 10 Mo, chaque touche s’affiche en 11 ms environ.
- TypeScript et JavaScript affichent des indications intégrées pour les noms et les types des paramètres.
- Les build tags Go définis comme `goBuildTags` dans le fichier `.dango/settings.json` du projet parviennent à gopls, si bien que les fichiers avec des contraintes de build obtiennent leurs erreurs et leurs complétions.

## Modifications de l’extérieur
- Un checkout Git ou un agent qui modifie de nombreux fichiers à la fois ne bloque plus l’app.
- Les fichiers ouverts dans des dossiers que la liste des fichiers n’a jamais développés suivent immédiatement une modification sur le disque, et pas seulement quand Dango passe au premier plan.
- Un éditeur sans modifications non enregistrées conserve son curseur, la ligne en haut de l’écran et son historique d’annulation quand un agent réécrit son fichier.
- Un renommage sur plusieurs fichiers s’annule dans tous avec un seul ⌘Z, y compris dans les fichiers qu’aucun éditeur n’affiche, tant qu’aucun d’eux n’a changé depuis.

## Barre d’outils
- Le bouton de branche a une largeur fixe, si bien que changer de branche ne fait plus saccader la barre d’outils ; les noms de branche longs sont raccourcis.
