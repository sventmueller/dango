## Editor
- La paleta de comandos (⇧⌘P) muestra todos los comandos de la barra de menús con su atajo y su ruta de menú, y los ejecuta igual que el menú.
- «Expandir selección» (⌃⇧⌘→) y «Reducir selección» (⌃⇧⌘←) amplían la selección paso a paso al código que la rodea y la vuelven a reducir. El plegado, el esquema, la ruta de navegación y el desplazamiento fijo ahora también funcionan sin servidor de lenguaje para Rust, Go, TypeScript, JavaScript, Python y JSON.
- Con varios cursores, un acento escrito con una tecla muerta o elegido en el menú de una tecla mantenida se inserta en cada cursor, y un cursor añadido encima o debajo llega adonde iría la tecla de flecha, también junto a emojis y en líneas ajustadas.
- Los archivos de 20 MB o más, y los que tienen una línea de más de 10.000 caracteres, como los bundles minificados, se abren en modo de solo lectura sin colores, plegado ni servidor de lenguaje, con un aviso encima del texto.
- Escribir en archivos muy grandes es más rápido: en un archivo de 10 MB cada tecla aparece en unos 11 ms.
- TypeScript y JavaScript muestran sugerencias insertadas para los nombres y los tipos de los parámetros.
- Las build tags de Go definidas como `goBuildTags` en el archivo `.dango/settings.json` del proyecto llegan a gopls, de modo que los archivos con restricciones de compilación obtienen sus errores y sus completados.

## Cambios desde fuera
- Un checkout de Git o un agente que cambia muchos archivos a la vez ya no bloquea la app.
- Los archivos abiertos en carpetas que la lista de archivos nunca expandió siguen al instante un cambio en el disco, no solo cuando Dango pasa al primer plano.
- Un editor sin cambios sin guardar conserva su cursor, la línea de la parte superior de la pantalla y su historial de deshacer cuando un agente reescribe su archivo.
- Un cambio de nombre en varios archivos se deshace en todos con un solo ⌘Z, también en archivos que ningún editor muestra, siempre que ninguno haya cambiado desde entonces.

## Barra de herramientas
- El botón de la rama tiene un ancho fijo, así que cambiar de rama ya no hace que la barra de herramientas dé tirones; los nombres de rama largos se acortan.
