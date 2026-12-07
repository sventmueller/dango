## Editor
- Shift-Tab quita un nivel de sangría a las líneas que toca, mantiene una selección de líneas completas y es un único paso de deshacer, como Tab; las líneas vacías de una selección se quedan como están, de modo que Shift-Tab deshace Tab.
- Enter aplica sangría tras las palabras que abren un bloque, y las que lo cierran vuelven a la profundidad de su inicio; en Python, la línea que sigue a `return`, `pass`, `raise`, `break` o `continue` retrocede un nivel.
- CSS, SCSS y Less se colorean por completo: selectores, propiedades, valores, unidades y reglas at como `@font-face`. Lua toma sus colores de su servidor de lenguaje donde ningún lexer lo colorea.
- Formatear con un servidor de lenguaje o con el Prettier del proyecto deja el cursor y la selección en los caracteres que no cambia y conserva el salto de línea al final del archivo; «Formatear documento» y «Renombrar» solo se ofrecen donde un servidor o Prettier pueden hacerlo.
- Un archivo se abre con el cursor al principio; un archivo Latin-1 explica por qué se abre en modo de solo lectura; la barra de un archivo modificado o eliminado fuera de Dango mantiene sus botones en el borde derecho.
- Escribir con varios cursores se deshace igual que escribir con uno, un doble espacio en el código ya no se convierte en un punto, y ⌥⇧F formatea el documento en lugar de escribir «Ï».
- Blame al final de la línea aparece en cuanto el cursor llega allí, no solo después de editar la línea, y en el modo restringido los colores de sintaxis aparecen de inmediato.
- La vista previa de Markdown muestra el documento entero tras «Ir a la definición», no solo su encabezado.

## Servidores de lenguaje
- Las descripciones que aparecen al pasar el puntero muestran el código, los encabezados, el énfasis y los caracteres HTML como tales, sin comillas invertidas, asteriscos ni `&lt;`; un clic en la palabra bajo una descripción abierta coloca el cursor, y la descripción desaparece cuando deshacer cambia su texto.
- El mensaje de error aparece cuando el puntero se detiene sobre el problema, no solo cuando saltas a él.
- La ayuda de firma se abre cuando un autocompletado deja el cursor dentro de una llamada, sigue al cursor cuando una sugerencia insertada delante de él cambia de anchura, muestra su documentación como texto enriquecido, sigue el ritmo cuando escribes más rápido de lo que responde el servidor y funciona en Java.
- Las listas de autocompletado se cierran cuando el cursor se mueve a otro sitio, y un archivo con dos servidores, como CSS con Emmet, muestra las entradas del segundo cuando el primero no tiene ninguna. Los autocompletados de Lua insertan sus paréntesis y marcadores de posición, y Lua muestra sugerencias insertadas.
- Las correcciones rápidas omiten las refactorizaciones que el servidor desactiva; las correcciones del servidor de CSS se aplican; renombrar con gopls y clangd llega a archivos que ningún editor tiene abiertos, también la segunda vez.
- «Abrir rápidamente» encuentra símbolos con `#` mientras se ejecuta el servidor de un editor, va a `file:line`, encuentra los archivos que Git sigue aunque una regla de exclusión los cubra y abre el símbolo elegido con su nombre seleccionado; «Atrás» tras «Ir a la definición» hacia un archivo recién abierto da un solo paso.
- La barra de estado ofrece instalar el servidor principal que falta para HTML y CSS en lugar de uno secundario.

## Ejecución, pruebas y depuración
- La salida de go test y nextest se lee como texto, y «Salida de la ejecución de pruebas» se abre por el principio; una prueba que detiene el usuario ya no cuenta como fallida.
- «Buscar pruebas» con nextest lista las pruebas; una carpeta sin herramienta de pruebas, o con una que no puede listarlas (Python sin pytest), explica por qué en lugar de mostrar un panel vacío; tras solo listar, el panel dice «Aún no se han ejecutado pruebas».
- «Depurar prueba» compila el programa de pruebas de Rust del paquete al que pertenece la prueba y detiene una prueba de Python que falla una sola vez, no de nuevo en la salida de pytest.
- El depurador se detiene en un panic de Rust con las toolchains actuales, muestra la salida de los programas Go, mantiene los mensajes del adaptador separados de la salida del programa y sigue respondiendo con 200.000 líneas de salida.
- Dos variables con el mismo nombre aparecen cada una en su propia fila; un adaptador de depuración que falta nombra el lenguaje; un `launch.json` modificado aparece en el menú de inmediato, y la configuración elegida se ve en su menú.
- El icono de prueba del margen ya no aparece cortado, y un clic en él ejecuta la prueba en lugar de poner un punto de interrupción.

## Agentes
- El panel de agentes dice «Aún no hay sesiones» y ofrece iniciar una mientras una carpeta no tenga ninguna.
- Tras rebobinar, un solo archivo se indica como «1 archivo restaurado», una conversación aparece una sola vez en «Continuar», un error de OpenCode aparece una sola vez, y una pestaña de Codex u OpenCode rebobinada vuelve tras un reinicio con su propio agente.
- Una sesión de Claude reanudada conserva la hora de cada entrada; una sesión de Claude renombrada y una pestaña de IA archivada pero abierta vuelven tras los reinicios; un inicio fallido de Claude muestra su error una sola vez.
- El campo de entrada de IA toma la selección actual del editor tras cambiar de pestaña, y un error de OpenCode ya no ofrece iniciar sesión en Claude.
- En una pestaña de Claude, /mcp abre la vista general de MCP y un /config a secas abre los ajustes; los nombres largos en las vistas generales de los agentes pasan a la línea siguiente en lugar de cortarse.

## Software Factory
- La barra de etapas de una orden de trabajo es tan ancha como sus etapas, cuenta «Aceptación» como alcanzada en cuanto se acepta, y su «hace 9 min» sigue contando aunque no haya ninguna orden de trabajo en ejecución.
- El formulario «Nueva orden de trabajo» cabe en la ventana sin ensancharla, muestra en gris lo que aún falta hasta que introduces algo, y su campo «Comando de control» vacío conserva lo que escribes.
- Los botones de la lista de prioridad solo están activos donde hacen algo, y el botón de confirmar de la inicialización solo aparece como acción principal cuando hace algo.

## Archivos, pestañas y ventanas
- El panel Archivos dice «No se ha encontrado la carpeta» cuando la carpeta abierta se renombra o se elimina, y vuelve a listarla en cuanto regresa; una carpeta sin permiso de lectura lo indica; un doble clic mantiene un archivo en su propia pestaña.
- Los clics en la barra de pestañas llegan a la pestaña que está bajo el puntero tras un reinicio con espacios de trabajo restaurados o tras abrir un archivo en un espacio de trabajo en segundo plano, y las pestañas conservan sus iconos; una pestaña en segundo plano muestra los cambios sin guardar.
- Una pestaña nueva abierta con «+» se abre donde está ahora la ventana; «Fusionar todas las ventanas» fusiona cada ventana con su contenido; ⌘W cierra los ajustes y la ventana del registro ACP.
- Los espacios de trabajo restaurados al abrir la app conservan el orden de sus pestañas y recuperan las pestañas de imagen, PDF y dibujo; la pregunta de confianza de un espacio de trabajo en segundo plano espera hasta que pasa al frente.
- Reemplazar en el proyecto llega a los archivos cuya pestaña restaurada aún no se había mostrado, y la paleta de comandos se abre delante de la barra lateral y del inspector en la pestaña actual.

## Terminal y Git
- El «⋯ líneas ocultas: 3» de un bloque contraído se expande con un clic, y la barra de un bloque de comando ya no tapa el comando.
- Tras un cambio de rama rechazado, el panel Git muestra la rama actual; deshacer un mensaje de commit escrito por la IA también quita su nota.

## Ajustes
- Los precios y presupuestos se muestran con coma decimal donde tu configuración regional la usa; la ventana de ajustes abierta muestra al instante los cambios hechos en otro Mac, en los menús o en la barra lateral.
- «Reglas guardadas de Claude» muestra su columna «Se aplica a» completa.

## App
- Volver a abrir Dango justo después de salir de él lo inicia, en lugar de mostrar una ventana que desaparece al momento; salir ya no informa del fin de la conexión de un espacio de trabajo remoto, y el diálogo de cambios sin guardar nombra un único archivo y dice «Guardar».
- Después de confiar en una carpeta, la barra de estado ya no dice que las propuestas solo funcionan en carpetas de confianza.
- El diálogo de conexión remota dice que Git, las pruebas, los contenedores y el depurador se ejecutan en el servidor en cuanto lo permites, y el panel Contenedores mantiene al día la antigüedad de un contenedor.
- Los textos en inglés escriben «…» sin espacio delante, como hace macOS, y en los idiomas de derecha a izquierda las flechas del árbol de archivos y de la búsqueda apuntan en la dirección correcta.
- JSON se lee con serde_json 1.0.157, que corrige dos vulnerabilidades publicadas al analizar entradas no fiables.
