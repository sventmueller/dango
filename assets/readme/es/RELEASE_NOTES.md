## Editor
- Los archivos muy grandes se abren con mucha menos memoria: un archivo de 100 MB ocupa ahora unos 300 MB en lugar de más de 540 MB.
- Los archivos de más de unas 600.000 líneas muestran todas sus líneas; hasta ahora el editor se quedaba en blanco más abajo y un salto al final no mostraba nada.
- Escribir en un archivo largo con un servidor de lenguaje ya no da tirones: el editor vuelve a colorear la pantalla solo cuando los diagnósticos del servidor cambian de verdad, no tras cada pulsación de tecla.
- Cada pulsación de tecla cuesta menos, también con muchos diagnósticos al final de las líneas.
- En un archivo Python, el plegado funciona nada más abrirlo, por sangría hasta que se lee la estructura del archivo.

## Agentes
- Detener una sesión de Claude que no está trabajando en nada ya no informa de un error.
