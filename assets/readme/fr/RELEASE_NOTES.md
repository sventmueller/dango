## Terminal
- Les programmes peuvent afficher des images : le protocole graphique de kitty avec animations et caractères de substitution Unicode, Sixel et les images intégrées d’iTerm2. Des outils comme `kitten icat`, `timg`, `chafa` et `img2sixel` fonctionnent sans configuration. Les fichiers image sont décodés dans le décodeur isolé.
- Les programmes peuvent enregistrer leurs propres icônes avec le Glyph Protocol et placer des modèles 3D (OBJ, STL, glTF) dans le terminal avec le Ratty Graphics Protocol.
- Les notifications que les programmes envoient avec OSC 99, comme `kitten notify`, peuvent avoir des boutons et arriver en silence. Un clic, le bouton choisi et la fermeture sont renvoyés au programme, si bien que `kitten notify -w` se termine.
- La sortie avec de nombreuses couleurs est bien plus rapide, un long historique conserve toutes ses couleurs, le rendu répète moins de travail et la saisie passe en priorité quand la sortie est abondante.

## Onglet IA
- Installer un agent depuis le Registre ACP ne ralentit plus l’onglet IA pendant le téléchargement : la progression se met désormais à jour cinq fois par seconde au lieu de le faire à chaque fragment lu.
