## Editor
- Prettier solo cambia tu texto cuando ha leído todo el archivo y ha respondido por completo; si no, el texto se queda como estaba y Dango te dice por qué. El formato se calcula en segundo plano y se aplica como un solo paso de deshacer, y lo que escribas mientras tanto nunca se sobrescribe.
- Formatear un archivo grande y deshacer un cambio de nombre en varios archivos ocupan mucha menos memoria: formatear un archivo de 6 MB necesita en su punto máximo alrededor de un tercio menos.
- Los diagnósticos, los colores semánticos y el esquema siguen el ritmo de la escritura al principio de un archivo grande, sin mover cada marca una por una.
- Reemplazar en el proyecto y los cambios de los servidores de lenguaje en varios archivos buscan sus archivos fuera del hilo principal y, antes de aplicarse, vuelven a comprobar que cada archivo sigue sin cambios y su carpeta sigue siendo de confianza, así que puedes seguir escribiendo y los cambios sin guardar se conservan.

## Agentes y terminales
- Mientras un agente transmite, un terminal escribe y llegan diagnósticos, lo que escribes y tus clics van primero; las actualizaciones en segundo plano esperan como mucho unos pocos fotogramas y siguen avanzando.
- Los editores, pestañas de IA y terminales cerrados liberan su memoria al instante, y los historiales de los agentes y el modo de copia del terminal ya no guardan una segunda copia de lo que muestran.

## Docker, Git y Prettier
- Una salida cortada o que supera su límite cuenta como error en lugar de como éxito parcial, y un programa que mantiene abierta su salida se detiene al cumplirse su plazo.

## Ajustes
- Un ajuste modificado se aplica en cuanto se guarda; si falla el guardado, el valor anterior se mantiene en todas partes.

## Dango Server
- Los mensajes entre Dango y el servidor y la salida de los terminales se limitan por tamaño además de por cantidad, de modo que una conexión lenta no puede llenar la memoria, y detener una sesión siempre llega a su destino.
- Para cada tipo de solicitud está decidido de forma explícita si puede llegar por la red.

## iPhone
- Las solicitudes de permiso de las sesiones de Claude se pueden responder desde el iPhone con todas las opciones de la tarjeta, como permitir un comando para toda la sesión, incluso antes de que el agente haya puesto nombre a su sesión.
