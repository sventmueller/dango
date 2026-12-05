## Éditeur
- Les très gros fichiers s’ouvrent avec bien moins de mémoire : un fichier de 100 Mo occupe désormais environ 300 Mo au lieu de plus de 540 Mo.
- Les fichiers de plus d’environ 600 000 lignes affichent toutes leurs lignes ; jusqu’ici, l’éditeur restait vide plus bas et un saut à la fin n’affichait rien.
- La saisie dans un long fichier avec un serveur de langage ne saccade plus : l’éditeur ne recolore l’écran que lorsque les diagnostics du serveur changent réellement, et non après chaque frappe.
- Chaque frappe coûte moins, même avec de nombreux diagnostics en fin de ligne.
- Dans un fichier Python, le repli fonctionne dès l’ouverture, selon l’indentation, jusqu’à ce que la structure du fichier soit lue.

## Agents
- Arrêter une session Claude qui ne travaille sur rien ne signale plus d’erreur.
