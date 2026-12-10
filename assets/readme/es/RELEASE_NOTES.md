## Ajustes
- La ventana de ajustes se organiza como la de macOS: las páginas en una barra lateral con sus símbolos, el nombre de la página como título de la ventana y cada página en secciones de recuadros redondeados, con el título de una fila a la izquierda, su interruptor o control a la derecha y su explicación en gris debajo. La página «General» se agrupa en ventanas, tamaños de letra, editor, navegador y sincronización.

## Espacios de trabajo y Git
- Git tiene un símbolo propio en la barra de actividades, dos ramas que se fusionan, con el número de cambios en su esquina.
- La lista de espacios de trabajo es más tranquila: cada fila muestra el nombre sobre la carpeta que elegiste y lo que te espera, sin símbolo de carpeta.

## Agentes
- Los permisos de Codex siguen en tus manos: salvo que se le indique lo contrario, Codex 0.175 delega los permisos de algunas sesiones de OpenAI en su propio agente revisor, así que Dango ahora pide siempre que te lleguen a ti.
- Un hilo de Claude vuelve a poder continuar con otra cuenta con Claude Code 2.1.341, que de lo contrario se niega a reanudar una sesión iniciada por otra cuenta.
- El menú de cuentas vuelve a mostrar su primer encabezado, y las cuentas prescinden del destello del agente; los encabezados las agrupan.

## Corregido
- Cambiar de espacio de trabajo podía dejar la ventana sin dibujarse y rechazando cualquier alerta, incluida la confirmación para salir, cuando AppKit lanzaba un error al reagrupar las pestañas. Ahora el cambio siempre termina y la ventana recupera sus pestañas.
- Todas las dependencias se han actualizado a su versión más reciente.
