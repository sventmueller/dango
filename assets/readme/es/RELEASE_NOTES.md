## Dango Server
- Los terminales, las sesiones de agente, la Software Factory y la conexión con el iPhone ahora se ejecutan en Dango Server, una app en segundo plano con su propio icono en la barra de menús. Cerrar Dango ya no los detiene: vuelve a abrir Dango y los mismos terminales e hilos siguen. El servidor se cierra desde su icono en la barra de menús, y antes pregunta mientras haya agentes, terminales con agentes u órdenes de trabajo en ejecución.
- La nueva página de ajustes «Servidor» muestra desde cuándo se ejecuta el servidor, su versión y los Mac y iPhone conectados, y ofrece iniciar al iniciar sesión, reiniciar, salir y el log.
- Otros dispositivos se conectan directamente por la red, por ejemplo a través de Tailscale o de un túnel ssh, después de haberlos vinculado una vez con un código de seis dígitos; cada conexión está cifrada, y cada dispositivo vinculado se puede eliminar.
- Los programas del terminal ahora se ejecutan bajo «Dango Server», por lo que macOS vuelve a pedir los permisos que concediste a Dango.

## Espacios de trabajo remotos
- En un host con el servidor de Dango instalado, los terminales y los agentes se ejecutan en el propio host: siguen cuando se corta la conexión y vuelven a estar ahí cuando te reconectas. Dango se conecta directamente por la red cuando puede y, si no, por ssh.
- Un servidor Linux aparece en el iPhone a través de iCloud incluso cuando tu Mac está apagado; el Mac lo vincula por sí solo la próxima vez que se conecte.
- En un host Linux sin el servidor, Dango ofrece instalarlo con un clic: trae el servidor para x86_64 y arm64, lo inicia con systemd al iniciar sesión y lo mantiene en la versión de Dango. «Servidor de Dango…» en el menú del espacio de trabajo lo instala o lo elimina.

## iPhone
- Los agentes y los terminales siguen visibles y se pueden responder mientras Dango está cerrado en el Mac, y «Nuevo hilo de IA» inicia la sesión en el servidor.
- Los servidores directos ahora se configuran en los ajustes de la app en lugar de con un botón propio en la lista.

## Mac
- La ventana de ajustes crece y se encoge con el tamaño del texto de la interfaz, y su fila ahora se llama «Interfaz».
- Las actualizaciones solo descargan lo que cambió desde una de las tres últimas versiones, y la imagen de disco es más pequeña.
- Cambiar de espacio de trabajo en pantalla completa ya no deja la ventana congelada detrás de una imagen fija.
- El elemento de cuentas de la barra de herramientas muestra una persona en lugar del indicador de cinco horas.
- La carpeta de logs conserva cada informe de diagnóstico en app.log.
