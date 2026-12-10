## Réglages
- La fenêtre des réglages est organisée comme celle de macOS : les pages dans une barre latérale avec leurs symboles, le nom de la page comme titre de la fenêtre, et chaque page en sections de cadres arrondis, avec à gauche le titre d’une ligne, à droite son interrupteur ou sa commande et, en gris en dessous, son explication. La page « Général » est organisée en fenêtres, tailles de police, éditeur, navigateur et synchronisation.

## Espaces de travail et Git
- Git a son propre symbole dans la barre d’activités, deux branches qui se rejoignent, avec le nombre de modifications dans son coin.
- La liste des espaces de travail est plus calme : chaque ligne affiche le nom au-dessus du dossier que vous avez choisi et de ce qui vous attend, sans symbole de dossier.

## Agents
- Les autorisations de Codex restent entre vos mains : sauf indication contraire, Codex 0.175 confie les autorisations de certaines sessions OpenAI à son propre agent relecteur ; Dango demande donc désormais toujours qu’elles vous parviennent.
- Un fil Claude peut de nouveau se poursuivre sous un autre compte avec Claude Code 2.1.341, qui refuse sinon de reprendre une session lancée par un autre compte.
- Le menu des comptes affiche de nouveau son premier en-tête, et les comptes se passent de l’étincelle de l’agent ; ce sont les en-têtes qui les regroupent.

## Corrigé
- Changer d’espace de travail pouvait laisser la fenêtre ne plus se dessiner et refuser toute alerte, y compris la confirmation pour quitter, lorsque AppKit levait une erreur en regroupant les onglets. Le changement se termine désormais toujours et la fenêtre retrouve ses onglets.
- Toutes les dépendances sont mises à jour vers leur dernière version.
