## Terminal
- Redimensionner une fenêtre pendant qu’un terminal est remonté dans son historique ne fait plus planter Dango.
- Un programme qui envoie plus de 64 Ko au presse-papiers n’y laisse plus une partie tronquée ; Dango ignore toute la demande.
- Un cas rare où un terminal affichait brièvement un écran plus ancien après un défilement ou un redimensionnement est corrigé.

## Onglet IA
- La connexion à Codex, ou à un serveur MCP via Codex, indique désormais si elle a réussi, et une zone de dialogue ouverte affiche le nouvel état.

## Git
- Dango lit le fichier `.git` d’un dépôt exactement comme Git, au plus 1 Mio et jamais à travers un lien : un dépôt piégé ne peut plus lui faire lire des gigaoctets ni le fichier vers lequel pointe le lien.
