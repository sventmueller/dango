## Terminal
- Los programas pueden mostrar imágenes: el protocolo gráfico de kitty con animaciones y marcadores Unicode, Sixel e imágenes en línea de iTerm2. Herramientas como `kitten icat`, `timg`, `chafa` e `img2sixel` funcionan sin configuración. Los archivos de imagen se decodifican en el decodificador aislado.
- Los programas pueden registrar sus propios iconos con el Glyph Protocol y colocar modelos 3D (OBJ, STL, glTF) en el terminal con el Ratty Graphics Protocol.
- Las notificaciones que los programas envían con OSC 99, como hace `kitten notify`, pueden tener botones y llegar en silencio. Un clic, el botón elegido y el cierre vuelven al programa, así que `kitten notify -w` termina.
- La salida con muchos colores es mucho más rápida, un historial largo conserva todos sus colores, el dibujado repite menos trabajo y la escritura tiene prioridad cuando hay mucha salida.

## Pestaña de IA
- Instalar un agente desde el Registro ACP ya no ralentiza la pestaña de IA mientras dura la descarga: el progreso se actualiza ahora cinco veces por segundo en lugar de con cada fragmento leído.
