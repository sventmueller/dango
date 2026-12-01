## Terminal
- Cambiar el tamaño de una ventana mientras un terminal está desplazado hacia atrás en su historial ya no hace que Dango se cierre inesperadamente.
- Un programa que envía más de 64 KB al portapapeles ya no deja allí una parte cortada; Dango ignora toda la solicitud.
- Se ha corregido un caso poco frecuente en el que un terminal mostraba brevemente una pantalla anterior tras desplazarse o cambiar de tamaño.

## Pestaña de IA
- Iniciar sesión en Codex, o en un servidor MCP a través de Codex, ahora indica si ha funcionado, y un diálogo abierto muestra el nuevo estado.

## Git
- Dango lee el archivo `.git` de un repositorio exactamente como lo hace Git, como máximo 1 MiB y nunca a través de un enlace, de modo que un repositorio preparado ya no puede hacer que Dango lea gigabytes ni el archivo al que apunta el enlace.
