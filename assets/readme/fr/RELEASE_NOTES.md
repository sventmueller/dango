## Éditeur
- Shift-Tab retire un niveau d’indentation aux lignes qu’il touche, conserve une sélection de lignes entières et ne forme qu’une seule étape d’annulation, comme Tab ; les lignes vides d’une sélection restent telles quelles, si bien que Shift-Tab annule Tab.
- Enter indente après les mots qui ouvrent un bloc, et ceux qui le ferment reviennent à la profondeur de son début ; en Python, la ligne qui suit `return`, `pass`, `raise`, `break` ou `continue` recule d’un niveau.
- CSS, SCSS et Less sont entièrement colorés : sélecteurs, propriétés, valeurs, unités et règles @ comme `@font-face`. Lua prend ses couleurs de son serveur de langage là où aucun lexer ne le colore.
- Le formatage avec un serveur de langage ou le Prettier du projet laisse le curseur et la sélection sur les caractères qu’il ne modifie pas et conserve le saut de ligne en fin de fichier ; « Formater le document » et « Renommer » ne sont proposés que là où un serveur ou Prettier sait le faire.
- Un fichier s’ouvre avec le curseur au début ; un fichier Latin-1 indique pourquoi il s’ouvre en lecture seule ; la barre d’un fichier modifié ou supprimé hors de Dango garde ses boutons sur le bord droit.
- La saisie à plusieurs curseurs s’annule comme la saisie à un seul, un double espace dans le code ne se change plus en point, et ⌥⇧F formate le document au lieu de saisir « Ï ».
- Le Blame en fin de ligne apparaît dès que le curseur y arrive, et pas seulement après une modification de la ligne, et en mode restreint les couleurs syntaxiques s’affichent aussitôt.
- L’aperçu Markdown affiche tout le document après « Aller à la définition », et pas seulement son titre.

## Serveurs de langage
- Les textes de survol affichent le code, les titres, les mises en valeur et les caractères HTML tels quels, sans accents graves, astérisques ni `&lt;` ; un clic sur le mot situé sous un survol ouvert place le curseur, et un survol disparaît quand une annulation modifie son texte.
- Le message d’erreur apparaît quand le pointeur s’arrête sur le problème, et pas seulement quand vous y sautez.
- L’aide à la signature s’ouvre quand une complétion laisse le curseur dans un appel, suit le curseur quand une indication intégrée placée avant lui change de largeur, affiche sa documentation en texte enrichi, suit le rythme quand vous tapez plus vite que le serveur ne répond, et fonctionne en Java.
- Les listes de complétion se ferment quand le curseur se déplace ailleurs, et un fichier servi par deux serveurs, comme CSS avec Emmet, liste les entrées du second quand le premier n’en a aucune. Les complétions Lua insèrent leurs parenthèses et leurs espaces réservés, et Lua affiche des indications intégrées.
- Les corrections rapides omettent les refactorisations que le serveur désactive ; les corrections du serveur CSS s’appliquent ; renommer avec gopls et clangd atteint les fichiers qu’aucun éditeur n’a ouverts, la deuxième fois aussi.
- « Ouverture rapide » trouve les symboles avec `#` pendant que le serveur d’un éditeur tourne, va à `file:line`, trouve les fichiers que Git suit bien qu’une règle d’exclusion les couvre, et ouvre le symbole choisi avec son nom sélectionné ; « Précédent » après « Aller à la définition » vers un fichier tout juste ouvert ne demande qu’une étape.
- La barre d’état propose d’installer le serveur principal manquant de HTML et de CSS plutôt qu’un second.

## Exécution, tests et débogage
- La sortie de go test et de nextest se lit comme du texte, et « Sortie de l’exécution des tests » s’ouvre au début ; un test arrêté par l’utilisateur ne compte plus comme échoué.
- « Rechercher les tests » avec nextest liste les tests ; un dossier sans outil de test, ou dont l’outil ne sait pas lister (Python sans pytest), indique pourquoi au lieu d’afficher un panneau vide ; après un simple listage, le panneau indique « Aucun test exécuté pour l’instant ».
- « Déboguer le test » compile le programme de test Rust du paquet auquel appartient le test et arrête un test Python en échec une seule fois, sans s’arrêter de nouveau à la sortie de pytest.
- Le débogueur s’arrête sur un panic Rust avec les chaînes d’outils actuelles, affiche la sortie des programmes Go, sépare les messages de l’adaptateur de la sortie du programme et reste réactif avec 200 000 lignes de sortie.
- Deux variables de même nom apparaissent chacune sur sa propre ligne ; un adaptateur de débogage manquant nomme le langage ; un `launch.json` modifié apparaît aussitôt dans le menu, et la configuration choisie s’affiche dans son menu.
- L’icône de test dans la marge n’est plus coupée, et un clic dessus lance le test au lieu de poser un point d’arrêt.

## Agents
- Le panneau des agents indique « Aucune session pour l’instant » et propose d’en démarrer une tant qu’un dossier n’en a aucune.
- Après un retour en arrière, un seul fichier s’annonce comme « 1 fichier restauré », une conversation n’apparaît qu’une fois sous « Reprendre », une erreur d’OpenCode n’apparaît qu’une fois, et un onglet Codex ou OpenCode ramené en arrière revient après un redémarrage avec son propre agent.
- Une session Claude reprise conserve l’heure propre à chaque entrée ; une session Claude renommée et un onglet IA archivé mais ouvert reviennent après les redémarrages ; un échec du démarrage de Claude n’affiche son erreur qu’une fois.
- Le champ de saisie IA reprend la sélection actuelle de l’éditeur après un changement d’onglet, et une erreur d’OpenCode ne propose plus de se connecter à Claude.
- Dans un onglet Claude, /mcp ouvre la vue d’ensemble MCP et un simple /config ouvre les réglages ; les noms longs dans les vues d’ensemble des agents passent à la ligne au lieu d’être tronqués.

## Software Factory
- La barre des étapes d’un ordre de travail est aussi large que ses étapes, compte « Acceptation » comme atteinte une fois l’acceptation donnée, et son « il y a 9 min » continue de compter même quand aucun ordre de travail ne s’exécute.
- Le formulaire « Nouvel ordre de travail » tient dans la fenêtre sans l’élargir, affiche en gris ce qui manque encore jusqu’à ce que vous saisissiez quelque chose, et son champ « Commande de contrôle » vide conserve ce que vous tapez.
- Les boutons de la liste de priorité ne sont activés que là où ils ont un effet, et le bouton de confirmation de la préparation ne prend l’aspect d’une action principale qu’une fois qu’il a un effet.

## Fichiers, onglets et fenêtres
- Le panneau Fichiers indique « Dossier introuvable » quand le dossier ouvert est renommé ou supprimé, et le liste de nouveau dès qu’il est revenu ; un dossier sans droit de lecture le signale ; un double-clic garde un fichier dans son propre onglet.
- Les clics sur la barre d’onglets atteignent l’onglet situé sous le pointeur après un redémarrage avec des espaces de travail restaurés ou l’ouverture d’un fichier dans un espace de travail en arrière-plan, et les onglets gardent leurs icônes ; un onglet en arrière-plan affiche les modifications non enregistrées.
- Un nouvel onglet ouvert par « + » s’ouvre là où se trouve maintenant la fenêtre ; « Fusionner toutes les fenêtres » fusionne chaque fenêtre avec son contenu ; ⌘W ferme les réglages et la fenêtre du registre ACP.
- Les espaces de travail restaurés au lancement gardent l’ordre de leurs onglets et rétablissent les onglets d’image, de PDF et de dessin ; la question de confiance d’un espace de travail en arrière-plan attend qu’il passe au premier plan.
- Remplacer dans le projet atteint les fichiers dont l’onglet restauré n’avait pas encore été affiché, et la palette de commandes s’ouvre devant la barre latérale et l’inspecteur dans l’onglet actuel.

## Terminal et Git
- Le « ⋯ lignes masquées : 3 » d’un bloc replié se déplie d’un clic, et la barre d’un bloc de commande ne masque plus la commande.
- Après un changement de branche refusé, le panneau Git affiche la branche actuelle ; annuler un message de commit écrit par l’IA retire aussi sa note.

## Réglages
- Les prix et les budgets s’affichent avec la virgule décimale là où vos réglages régionaux en utilisent une ; la fenêtre des réglages ouverte affiche aussitôt les modifications faites sur un autre Mac, dans les menus ou dans la barre latérale.
- « Règles enregistrées de Claude » affiche sa colonne « S’applique à » en entier.

## App
- Rouvrir Dango juste après l’avoir quitté le démarre, au lieu d’afficher une fenêtre qui disparaît aussitôt ; quitter ne signale plus la fin de la connexion d’un espace de travail distant, et la zone de dialogue des modifications non enregistrées nomme un fichier unique et indique « Enregistrer ».
- Après avoir fait confiance à un dossier, la barre d’état n’indique plus que les suggestions ne fonctionnent que dans les dossiers de confiance.
- La zone de dialogue de connexion à distance indique que Git, les tests, les conteneurs et le débogueur s’exécutent sur le serveur une fois que vous l’autorisez, et le panneau Conteneurs tient l’âge d’un conteneur à jour.
- Les textes anglais écrivent « … » sans espace avant, comme macOS, et les langues de droite à gauche orientent correctement les flèches de l’arborescence des fichiers et de la recherche.
- JSON est lu avec serde_json 1.0.157, qui corrige deux vulnérabilités publiées dans l’analyse d’entrées non fiables.
