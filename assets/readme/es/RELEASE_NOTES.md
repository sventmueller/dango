## Servidor Linux
- Un servidor Linux ahora ofrece al iPhone todo lo que ofrece un Mac, también mientras tu Mac está apagado: estado de Git, diffs, commit y push, explorar, previsualizar, crear y guardar archivos, ejecuciones de CI con sus logs, reiniciar y corregir, todos los agentes instalados en el host en lugar de tres fijos, y la Software Factory.
- El iPhone te avisa cuando un agente de un servidor Linux ha terminado, una orden de trabajo te espera o un pipeline ha fallado, y allí te pide los permisos de un agente.
- Git, CI y la Software Factory en un servidor Linux usan las credenciales propias del host (gh, glab o variables de entorno); no se toma nada de tu Mac.
- La Software Factory en un servidor Linux ejecuta sus controles y los comandos de los agentes en un sandbox de bubblewrap. Sin un bubblewrap que funcione se queda desactivada, y el iPhone dice por qué.
- En Linux 6.12 y posteriores, el sandbox también bloquea las conexiones a sockets abstractos y las señales a procesos fuera de él, y mantiene ocultos los archivos de credenciales que se crean solo después del inicio.

## iPhone
- Los espacios de trabajo de un servidor Linux ya no aparecen dos veces mientras tu Mac los tiene abiertos.
