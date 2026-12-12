## Dango Server
- Terminaller, ajan oturumları, Software Factory ve iPhone bağlantısı artık menü çubuğunda kendi simgesi olan bir arka plan uygulaması olan Dango Server’da çalışıyor. Dango’yu kapatmak artık onları sonlandırmaz: Dango’yu yeniden açtığınızda aynı terminaller ve sohbetler devam eder. Sunucudan menü çubuğundaki simgesiyle çıkarsınız; ajanlar, ajan çalışan terminaller veya iş emirleri çalıştığı sürece önce sorar.
- Yeni “Sunucu” ayarlar sayfası sunucunun ne zamandan beri çalıştığını, sürümünü ve bağlı Mac ve iPhone’ları gösterir; girişte başlatma, yeniden başlatma, çıkma ve günlüğü sunar.
- Diğer aygıtlar, onları bir kez altı haneli bir kodla eşledikten sonra ağ üzerinden doğrudan bağlanır, örneğin Tailscale veya bir ssh tüneli üzerinden; her bağlantı şifrelidir ve eşlenmiş her aygıt kaldırılabilir.
- Terminal programları artık “Dango Server” altında çalışıyor, bu yüzden macOS, Dango’ya verdiğiniz izinleri bir kez daha sorar.

## Uzak Çalışma Alanları
- Dango’nun sunucusunun kurulu olduğu bir sunucuda terminaller ve ajanlar doğrudan o sunucuda çalışır: bağlantı koptuğunda çalışmaya devam eder ve yeniden bağlandığınızda yine oradadır. Dango mümkün olduğunda ağ üzerinden doğrudan, aksi halde ssh üzerinden bağlanır.
- Bir Linux sunucusu, Mac’iniz kapalıyken bile iCloud üzerinden iPhone’da görünür; Mac bir sonraki bağlandığında onu kendiliğinden eşler.
- Dango’nun sunucusu kurulu olmayan bir Linux sunucusunda Dango, onu tek tıklamayla kurmayı önerir: sunucuyu x86_64 ve arm64 için yanında getirir, girişte systemd ile başlatır ve Dango’nun sürümünde tutar. Çalışma alanının menüsündeki “Dango Sunucusu…” onu kurar veya kaldırır.

## iPhone
- Dango Mac’te kapalıyken ajanlar ve terminaller görünür ve yanıtlanabilir kalır, “Yeni AI Sohbeti” ise oturumu sunucuda başlatır.
- Doğrudan sunucular artık listedeki ayrı bir düğme yerine uygulamanın ayarlarında kurulur.

## Mac
- Ayarlar penceresi arayüzün metin boyutuyla birlikte büyür ve küçülür, satırının adı artık “Arayüz”.
- Güncellemeler yalnızca son üç sürümden biri ile arasındaki değişiklikleri indirir ve disk görüntüsü daha küçük.
- Tam ekranda çalışma alanları arasında geçiş yapmak artık pencereyi durağan bir görüntünün arkasında donmuş bırakmaz.
- Araç çubuğundaki hesaplar öğesi beş saatlik gösterge yerine bir kişi gösterir.
- Günlük klasörü her tanılama raporunu app.log içinde saklar.
