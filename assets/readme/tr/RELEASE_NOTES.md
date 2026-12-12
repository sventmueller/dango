## Linux Sunucusu
- Bir Linux sunucusu artık iPhone’a bir Mac’in sunduğu her şeyi sunuyor, Mac’iniz kapalıyken de: Git durumu, diff’ler, commit ve push, dosyalara göz atma, önizleme, dosya oluşturma ve kaydetme, günlükleriyle birlikte CI çalıştırmaları, yeniden başlatma ve düzeltme, üç sabit ajan yerine sunucuda kurulu her ajan ve Software Factory.
- iPhone, Linux sunucusundaki bir ajan işini bitirdiğinde, bir iş emri sizi beklediğinde veya bir pipeline başarısız olduğunda size haber verir ve orada bir ajanın izinlerini size sorar.
- Linux sunucusundaki Git, CI ve Software Factory sunucunun kendi kimlik bilgilerini (gh, glab veya ortam değişkenleri) kullanır; Mac’inizden hiçbir şey alınmaz.
- Linux sunucusundaki Software Factory, denetim adımlarını ve ajan komutlarını bir bubblewrap korumalı alanında çalıştırır. Çalışan bir bubblewrap yoksa kapalı kalır ve iPhone nedenini söyler.
- Linux 6.12 ve sonrasında korumalı alan ayrıca soyut soketlere bağlantıları ve dışındaki süreçlere gönderilen sinyalleri engeller, yalnızca başlatmadan sonra oluşturulan kimlik bilgisi dosyalarını da gizli tutar.

## iPhone
- Bir Linux sunucusunun çalışma alanları, Mac’iniz onları açık tutarken artık iki kez görünmez.
