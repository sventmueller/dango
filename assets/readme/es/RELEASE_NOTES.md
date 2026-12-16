## Espacios de trabajo en servidores
- Ahora cada espacio de trabajo vive en un único servidor, el de tu propio Mac o un host Linux, y cada cliente muestra la lista de ese servidor: conecta la app del Mac o la app del iPhone a un servidor y sus espacios de trabajo estarán ahí, sin tener que volver a añadirlos.
- Tanto la app del Mac como la del iPhone crean y eliminan espacios de trabajo en un servidor. Eliminar uno nunca borra su carpeta; si todavía hay terminales o agentes ejecutándose en él, Dango los nombra y pregunta antes de detenerlos.
- Añadir un servidor y crear un espacio de trabajo son ahora pasos separados, así que un servidor puede empezar vacío. En el iPhone, un espacio de trabajo nuevo elige una carpeta dentro de la carpeta de inicio del servidor, puede crear una nueva y pide Face ID o tu código antes de confiar en ella.
- En Linux, `ide-server workspace list|add|remove|rename|trust` hace lo mismo desde la línea de comandos.
- Los espacios de trabajo existentes, las carpetas de confianza y la disposición de las ventanas se conservan en el primer arranque.
- En la barra lateral, un espacio de trabajo remoto muestra su dirección como `ssh://account:folder` en lugar del interruptor de conexión, en naranja mientras está desconectado y en rojo cuando la conexión falló; Volver a conectar, Desconectar y Editar conexión están en su menú contextual.

## iPhone
- Los PDF, las imágenes, los documentos de Office y otros archivos que el iPhone previsualiza vuelven a abrirse en los espacios de trabajo de un servidor al que el iPhone llega directamente; antes solo llegaban a través de iCloud, que un servidor Linux no utiliza.

## Agentes
- Tras cada turno del agente propio de Dango, la pestaña de IA muestra «N archivos modificados · Revisar»: conserva o descarta cada cambio, deshaz un descarte y edita una parte en su sitio con un doble clic.
- El agente de Dango ya no puede escribir en `.git` ni leer credenciales guardadas, ni siquiera con todos los permisos concedidos, y rechaza los comandos que borrarían tu carpeta de inicio, el proyecto o el disco.
- Un comando de shell del agente de Dango puede pedir acceso a la red o carpetas adicionales con permiso de escritura solo para ese comando; tú lo permites una vez, para el hilo o nunca.
- El agente de Dango edita de forma más fiable: varias sustituciones en un solo paso, coincidencia tolerante de la sangría y un error claro cuando el archivo ha cambiado desde que lo leyó. También encuentra definiciones y referencias, renombra símbolos y aplica acciones de código a través de los servidores de lenguaje.
- Comprobado con Claude Code 2.1.348 y Codex 0.178.0.

## Editor
- El margen muestra los cambios preparados y sin preparar en dos tonos, y su ventana emergente prepara, retira o restaura un cambio.
- Un nuevo panel «Problemas» reúne los diagnósticos de los servidores de lenguaje y los errores encontrados en la salida del terminal, por archivo, con filtro por gravedad y origen.
- Las apariciones del símbolo bajo el cursor se resaltan, las lecturas y escrituras en dos tonos, y aparecen Code Lens sobre las definiciones.
- Renombrar un archivo en el árbol de archivos actualiza las importaciones que lo referencian, si el servidor de lenguaje lo admite.
- Copia un enlace a la línea actual o a un commit para GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps y sourcehut.
- El modo Vim reconoce funciones, clases, comentarios y sangría como objetos de texto.
- Tareas personalizadas con variables de `tasks.json` en el proyecto o para todos los proyectos, con «Ejecutar tarea…» y «Volver a ejecutar la última tarea»; se puede importar `.vscode/tasks.json`.
- El depurador cambia variables mientras está en pausa y completa la entrada en su consola, si el adaptador lo admite.

## Git
- Push, pull y fetch piden una contraseña o frase de contraseña en una hoja cuando Git la necesita, y pueden guardar una contraseña HTTPS en el llavero.
- Cuando han cambiado menos de 500 archivos, Git lee el estado solo de esos archivos, lo que mantiene ágiles los repositorios grandes.

## Proyectos
- En las carpetas de confianza, Dango carga el entorno de `direnv` (`.envrc`) y `mise` (`mise.toml`) para terminales, tareas y servidores de lenguaje.
- Cuando no hay instalado un Node adecuado, Dango ofrece descargar una versión LTS verificada para los servidores de lenguaje de JavaScript y TypeScript y para el depurador.

## Fiabilidad
- Dango detecta cuándo se bloquea o se cerró inesperadamente, lo anota en su registro y ofrece un informe en el siguiente arranque; todo se queda en tu Mac.
- Salir ya no se queda esperando detrás de un mensaje de error sobre un espacio de trabajo que aparece mientras Dango se cierra.
- Deshacer un cambio de nombre en varios archivos justo después también revierte los archivos que no están abiertos.
- El terminal ya no deja de dibujar cuando varias ventanas piden su tipo de letra en el mismo momento.
- Los comandos renombrados en tus propios atajos de teclado se trasladan automáticamente.
- Después de abrir un archivo con un doble clic en el árbol de archivos, el siguiente clic ya no se pierde: las pestañas de PDF, documentos de Word y archivos comprimidos vuelven a cerrarse con el primer clic en su botón de cierre.
