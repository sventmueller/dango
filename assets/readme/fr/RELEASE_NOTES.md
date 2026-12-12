## Serveur Linux
- Un serveur Linux offre désormais à l’iPhone tout ce qu’offre un Mac, même quand votre Mac est éteint : état Git, diffs, commit et push, parcourir, prévisualiser, créer et enregistrer des fichiers, exécutions CI avec leurs journaux, redémarrage et correction, chaque agent installé sur l’hôte au lieu de trois agents fixes, et la Software Factory.
- L’iPhone vous prévient quand un agent sur un serveur Linux a terminé, qu’un ordre de travail vous attend ou qu’un pipeline a échoué, et vous y demande les autorisations d’un agent.
- Git, CI et la Software Factory sur un serveur Linux utilisent les identifiants propres de l’hôte (gh, glab ou variables d’environnement) ; rien n’est repris de votre Mac.
- La Software Factory sur un serveur Linux exécute ses contrôles et les commandes des agents dans une sandbox bubblewrap. Sans bubblewrap fonctionnel, elle reste désactivée, et l’iPhone indique pourquoi.
- Sous Linux 6.12 et versions ultérieures, la sandbox bloque aussi les connexions aux sockets abstraits et les signaux vers les processus extérieurs, et garde cachés les fichiers d’identifiants créés seulement après le démarrage.

## iPhone
- Les espaces de travail d’un serveur Linux n’apparaissent plus en double tant que votre Mac les a ouverts.
