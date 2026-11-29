## Terminal
- Programlar görsel gösterebilir: animasyonlar ve Unicode yer tutucularıyla kitty grafik protokolü, Sixel ve iTerm2 satır içi görselleri. `kitten icat`, `timg`, `chafa` ve `img2sixel` gibi araçlar ayar gerektirmeden çalışır. Görsel dosyaları yalıtılmış kod çözücüde çözülür.
- Programlar Glyph Protocol ile kendi simgelerini kaydedebilir ve Ratty Graphics Protocol ile terminale 3B modeller (OBJ, STL, glTF) yerleştirebilir.
- Programların `kitten notify` gibi OSC 99 ile gönderdiği bildirimler düğme içerebilir ve sessizce gelebilir. Tıklama, seçilen düğme ve kapatma programa geri iletilir; böylece `kitten notify -w` sona erer.
- Çok renkli çıktı çok daha hızlı, uzun geçmiş tüm renklerini koruyor, görüntüleme daha az tekrarlı işlem yapıyor ve yoğun çıktı sırasında yazmaya öncelik veriliyor.

## AI sekmesi
- ACP Kayıt Defteri’nden bir ajan yüklemek artık indirme sürerken AI sekmesini yavaşlatmıyor: ilerleme artık okunan her parçada değil, saniyede beş kez güncelleniyor.
