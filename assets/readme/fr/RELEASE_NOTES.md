## Éditeur
- Prettier ne modifie plus votre texte que s’il a lu tout le fichier et répondu entièrement ; sinon, le texte reste tel quel et Dango vous en indique la raison. La mise en forme est calculée en arrière-plan et appliquée en une seule étape d’annulation, et ce que vous tapez entre-temps n’est jamais écrasé.
- Formater un gros fichier et annuler un renommage sur plusieurs fichiers occupent beaucoup moins de mémoire : formater un fichier de 6 Mo demande environ un tiers de moins au plus fort.
- Les diagnostics, les couleurs sémantiques et la structure suivent la saisie au début d’un gros fichier, sans déplacer chaque marque une à une.
- Remplacer dans le projet et les modifications des serveurs de langage sur plusieurs fichiers recherchent leurs fichiers hors du fil principal et vérifient à nouveau avant de les appliquer que chaque fichier est inchangé et que son dossier est toujours de confiance ; vous pouvez continuer à taper, et les modifications non enregistrées sont conservées.

## Agents et terminaux
- Pendant qu’un agent diffuse sa réponse, qu’un terminal affiche sa sortie et que des diagnostics arrivent, votre saisie et vos clics passent en premier ; les mises à jour en arrière-plan attendent au plus quelques images et continuent d’avancer.
- Les éditeurs, onglets IA et terminaux fermés libèrent aussitôt leur mémoire, et les chronologies des agents et le mode copie du terminal ne gardent plus de seconde copie de ce qu’ils affichent.

## Docker, Git et Prettier
- Une sortie tronquée ou dépassant sa limite compte comme une erreur et non comme un succès partiel, et un programme qui garde sa sortie ouverte est arrêté à son échéance.

## Réglages
- Un réglage modifié prend effet dès qu’il est enregistré ; si l’enregistrement échoue, l’ancienne valeur reste partout en vigueur.

## Dango Server
- Les messages entre Dango et le serveur ainsi que la sortie des terminaux sont limités en taille et pas seulement en nombre, de sorte qu’une connexion lente ne peut pas remplir la mémoire, et l’arrêt d’une session passe toujours.
- Pour chaque type de demande, il est défini explicitement si elle peut arriver par le réseau.

## iPhone
- Les demandes d’autorisation des sessions Claude peuvent recevoir une réponse depuis l’iPhone avec toutes les options de la carte, par exemple autoriser une commande pour toute la session, même avant que l’agent ait nommé sa session.
