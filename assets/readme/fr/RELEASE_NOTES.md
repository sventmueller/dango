## Software Factory
- « Nouvel ordre de travail… » ouvre un onglet de brouillon au lieu d’une petite feuille. Vous décrivez l’objectif dans le même champ de saisie que dans l’onglet IA, avec Markdown, et pouvez y faire glisser ou coller des fichiers, des images et du texte ; l’app en conserve des copies avec l’ordre de travail et vérifie l’absence de secrets dans les pièces jointes textuelles avant de démarrer.
- Choisissez vous-même le déroulement : avec « Avec planification », un planificateur rédige d’abord la spécification, « Direct » lance la construction tout de suite.
- Avec planification, le planificateur peut vous poser des questions, auxquelles vous répondez dans l’onglet, ou découper un objectif important en deux à huit sous-ordres. Vous pouvez les fusionner, les abandonner ou les commenter avant leur création ; un sous-ordre qui dépend d’un autre attend que celui-ci ait été intégré, puis démarre sur le nouvel état.
- L’onglet de l’ordre de travail montre ce qui se passe en ce moment : le tour, le temps, le coût et les derniers appels d’outils. Les questions du builder affichent leur texte avec un champ de réponse, les demandes d’autorisation affichent la commande avec « Autoriser » et « Refuser ».
- Vous relisez le diff directement dans l’onglet : accepter ou abandonner chaque bloc, marquer des fichiers comme vus et voir les constats du relecteur à côté de leur bloc.
- Le rapport de vérification se lit sur deux niveaux : d’abord les critères, les contrôles réussis et le coût, tout le reste sous « Détails ».
- Un projet sans commandes de vérification confirmées commence par une préparation qui les détecte, vous laisse choisir ce qui est copié aussi et lance une exécution d’essai dans son propre worktree ; seule une exécution d’essai au vert confirme la préparation.
- Des noms plus clairs : « Rapport de vérification », « Contrôles », « Chemins autorisés » et « Assistant ». La vue d’ensemble vide explique les quatre étapes d’un ordre de travail.

## Onglet IA
- Dans les onglets Claude, un sous-agent ou une commande shell qui dure plus de 10 secondes passe en arrière-plan, et la conversation continue pendant qu’il travaille.
- Le lien vers le travail en arrière-plan n’apparaît que dans les onglets Claude, les seuls où il a un effet.
- Une commande Codex refusée par la sandbox s’affiche désormais comme une carte de commande à part, même lorsque Codex l’a lancée depuis un script.
- Avec un abonnement Claude, une conversation effacée n’affiche plus de coûts en dollars.

## Espaces de travail
- L’onglet de bienvenue d’un espace de travail est la page d’accueil du projet : son nom, son chemin, sa branche, les fichiers modifiés et l’état de la CI, « Commencer » avec un nouveau fil IA, un terminal, Ouvrir rapidement et un ordre de travail, et « Reprendre » avec les dernières sessions d’agent du dossier.
- Au lancement, la fenêtre s’affiche au bout d’une demi-seconde, même avec de nombreux espaces de travail : ceux qui sont hors de l’écran reviennent juste après.
- La sélection dans la liste des espaces de travail reste grise lorsque la liste a le focus clavier.

## Éditeur
- Les indications intégrées de rust-analyzer apparaissent dès qu’il a chargé le projet, sans avoir à défiler ou à taper d’abord.
