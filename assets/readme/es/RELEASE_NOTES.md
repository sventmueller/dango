## Espacios de trabajo remotos
- «Ordenador remoto…», en «+» del panel Espacios de trabajo, abre un espacio de trabajo en otra máquina por SSH, junto a tus carpetas. Los terminales y los agentes de IA se ejecutan allí; su fila muestra la cuenta, la carpeta y la conexión, y su menú contextual ofrece «Volver a conectar», «Desasociar» y «Editar conexión…». Tras reiniciar, vuelve a conectarse.
- La lista de archivos, la búsqueda, «Abrir rápidamente» y la vista previa trabajan sobre una copia de solo lectura de los archivos que sigue al servidor. Guardar, crear, renombrar y eliminar se hacen en el servidor.
- Git se ejecuta en el servidor: estado, preparar, commit, descartar, stash y push, con las marcas de cambios en el editor.
- Los servidores de lenguaje se ejecutan en este Mac sobre la copia, sin iniciar nada de lo que configura el proyecto. Las pruebas, Prettier, Docker, los puertos reenviados, la CI y los puntos de control se ejecutan en el servidor en cuanto eliges «Ejecutar en el servidor».
- El depurador ejecuta su adaptador en el servidor para Go, Node.js, Python y Rust (Rust necesita LLDB allí); los puntos de interrupción se colocan y se alcanzan en los archivos de la copia.

## Espacios de trabajo
- El punto de un espacio de trabajo en el panel Espacios de trabajo sigue al instante a sus agentes.
