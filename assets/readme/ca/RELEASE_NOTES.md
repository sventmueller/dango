## Espais de treball remots
- «Ordinador remot…», sota «+» al tauler Espais de treball, obre un espai de treball en una altra màquina per SSH, al costat de les teves carpetes. Els terminals i els agents d’IA s’hi executen; la seva fila mostra el compte, la carpeta i la connexió, i el menú contextual ofereix «Torna a connectar», «Separa» i «Edita la connexió…». Després d’un reinici torna a estar connectat.
- La llista de fitxers, la cerca, «Obertura ràpida» i la previsualització treballen sobre una còpia de només lectura dels fitxers que segueix el servidor. Desar, crear, canviar el nom i eliminar es fan al servidor.
- Git funciona al servidor: estat, preparació, commit, descartar, stash i push, amb les marques de canvis a l’editor.
- Els servidors de llenguatge s’executen en aquest Mac sobre la còpia, sense iniciar res del que configura el projecte. Les proves, Prettier, Docker, els ports reenviats, la CI i els punts de control s’executen al servidor un cop has triat «Executa al servidor».
- El depurador executa el seu adaptador al servidor per a Go, Node.js, Python i Rust (Rust hi necessita LLDB); els punts d’interrupció es posen i s’activen als fitxers de la còpia.

## Espais de treball
- El punt d’un espai de treball al tauler Espais de treball segueix els seus agents a l’instant.
