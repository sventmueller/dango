## iPhone
- Le téléphone affiche les espaces de travail dans l'ordre de la barre latérale du Mac et montre chaque copie de Dango en cours d'exécution dans sa propre section ; une copie fermée quitte la liste en moins de trois minutes.
- Les fichiers texte jusqu'à 256 Ko peuvent être modifiés sur le téléphone ; l'enregistrement n'atteint le Mac que si le fichier n'y a pas changé et qu'aucun éditeur ne le garde non enregistré. Images, PDF, audio, vidéo, polices et documents bureautiques jusqu'à 20 Mo s'ouvrent dans un aperçu.
- Corrections issues des tests sur le téléphone : la branche suit un commit ou un push, une commande arrêtée avec Ctrl-C ne compte plus comme un échec, une question n'envoie de notification qu'une fois ses réponses disponibles, et la liste des espaces de travail explique l'absence de compte iCloud ou de Mac au lieu de rester vide.
- La commande vocale répond plus brièvement : elle ne répète ni ne confirme plus ce que vous avez dit et ne nomme que le fil auquel va un prompt. Elle répond dans la langue que vous parlez, sinon dans celle de l'app, et la dictée est transcrite dans la langue de l'app.

## CI
- L'état CI d'un espace de travail sur le Mac et le téléphone ne compte plus que l'exécution la plus récente de chaque workflow : un ancien échec corrigé par une exécution ultérieure n'apparaît plus comme échoué.
