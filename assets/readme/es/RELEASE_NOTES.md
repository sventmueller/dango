## Editor
- El texto escrito mientras se guarda un archivo ya no puede perderse tras un cierre inesperado: la copia de recuperación solo se elimina cuando el documento está guardado de verdad, y una tarea de copia antigua no puede ni borrar una copia más reciente ni recuperar una ya eliminada.
- Guardar siempre termina: cuando el disco está ocupado o no está disponible, Dango lo reintenta durante un tiempo limitado sin bloquearse, después te dice por qué y mantiene tus cambios sin guardar en el editor en lugar de quedarse colgado o indicar que todo ha ido bien.
- Abrir y guardar archivos tiene prioridad sobre las vistas previas y el mantenimiento en segundo plano, de modo que una vista previa de Markdown lenta o una carpeta muy ocupada ya no retrasan ⌘S; los ajustes y la disposición de las ventanas ya no se escriben en el hilo principal cuando el disco está ocupado.
- Ir a la definición, Buscar usos y la lista de símbolos preparan sus resultados fuera del hilo principal, consultan cada línea directamente en lugar de volver a leer el archivo e ignoran las respuestas que llegan después de que hayas escrito o cambiado de pestaña.
- Al aceptar una propuesta de la predicción solo se sustituye la parte modificada del documento, y la comprobación de secretos antes de enviar texto a un proveedor externo se aplica ahora exactamente al texto que se envía, aunque un archivo se vuelva a abrir con otro contenido.

## Agentes
- Adjuntar archivos a un mensaje ya no los lee en el hilo principal; los archivos grandes y los fragmentos de líneas solo se leen hasta donde hace falta, y los adjuntos conservan su orden tarde lo que tarde cada uno.
- Las claves de API se leen del llavero en el momento de usarlas en lugar de quedarse en memoria toda la sesión, después se borran de la memoria y no aparecen en la salida de diagnóstico.
- Dango controla cuánta memoria ocupan sus terminales, editores, historiales de agentes e imágenes y, cuando falta memoria, libera datos de las pestañas que llevan un rato sin verse, sin tocar el historial, el desplazamiento hacia atrás, las selecciones ni el texto sin guardar.

## Seguridad
- La confianza en un proyecto sigue ahora a la carpeta a la que apunta un enlace: un enlace que se mueve a otra carpeta se vuelve a comprobar, y un archivo de confianza ilegible bloquea los cambios en lugar de sobrescribirse.

## Dango Server
- Las solicitudes a los agentes siempre reciben respuesta: un inicio fallido, un fallo durante una solicitud o una conexión perdida terminan las solicitudes en espera con un motivo claro, un nuevo proceso toma el relevo y ningún comando se ejecuta dos veces; la cola tiene un tamaño limitado y siempre deja sitio para detener una sesión.

## iPhone
- Un hilo cuenta como activo mientras sus agentes en segundo plano siguen en marcha, también después de que haya terminado su propia respuesta.
- Las ejecuciones y los jobs de CI omitidos, cancelados o terminados sin resultado aparecen como tales en gris en lugar de como correctos, y un job omitido indica que no tiene log en lugar de afirmar que el repositorio no existe.
- Los borradores de la Software Factory se pueden ver, editar, iniciar y descartar en el iPhone; una pestaña de borrador abierta recoge los cambios hechos en el iPhone, y el iPhone se conecta a un servidor reiniciado en lugar de al obsoleto.
