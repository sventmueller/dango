## Servidor Linux
- Un servidor Linux ara ofereix a l’iPhone tot el que ofereix un Mac, també mentre el teu Mac està apagat: l’estat de Git, diffs, commit i push, navegar, previsualitzar, crear i desar fitxers, execucions de CI amb els seus logs, reiniciar i corregir, tots els agents instal·lats al host en lloc de tres de fixos, i la Software Factory.
- L’iPhone t’avisa quan un agent d’un servidor Linux ha acabat, quan una ordre de treball t’espera o quan un pipeline ha fallat, i allà et demana els permisos d’un agent.
- Git, CI i la Software Factory en un servidor Linux fan servir les credencials pròpies del host (gh, glab o variables d’entorn); no s’agafa res del teu Mac.
- La Software Factory en un servidor Linux executa els seus controls i les comandes dels agents en un sandbox de bubblewrap. Sense un bubblewrap que funcioni es queda desactivada, i l’iPhone en diu el motiu.
- A Linux 6.12 i posteriors, el sandbox també bloqueja les connexions a sockets abstractes i els senyals a processos de fora, i manté ocults els fitxers de credencials que només es creen després de l’inici.

## iPhone
- Els espais de treball d’un servidor Linux ja no apareixen dues vegades mentre el teu Mac els té oberts.
