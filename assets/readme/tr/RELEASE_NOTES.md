## Software Factory
- “Yeni İş Emri…” artık küçük bir sayfa yerine bir taslak sekmesi açar. Hedefi AI sekmesindeki aynı yazma alanında, Markdown ile anlatırsınız; dosyaları, resimleri ve metni sürükleyip bırakabilir veya yapıştırabilirsiniz. Uygulama bunların kopyalarını iş emriyle birlikte saklar ve başlamadan önce metin eklerinde gizli bilgi olup olmadığını denetler.
- Akışı kendiniz seçin: “Planlamalı” seçildiğinde önce bir planlayıcı belirtimi yazar, “Doğrudan” ise hemen yapıma başlar.
- Planlamalı akışta planlayıcı size sekmede yanıtlayacağınız sorular sorabilir veya büyük bir hedefi iki ile sekiz arasında alt iş emrine bölebilir. Bunları oluşturulmadan önce birleştirebilir, çıkarabilir veya yorumlayabilirsiniz; başka birine bağlı olan bir alt iş emri, o aktarılana kadar bekler ve ardından yeni durum üzerinde başlar.
- İş emri sekmesi şu anda olanı gösterir: tur, süre, maliyet ve son araç çağrıları. Builder’ın soruları metinlerini bir yanıt alanıyla, izin istekleri ise komutu “İzin Ver” ve “Reddet” ile gösterir.
- Diff’i doğrudan sekmede incelersiniz: her parçayı kabul eder veya atarsınız, dosyaları görüldü olarak işaretlersiniz ve inceleyicinin bulgularını ilgili parçanın yanında görürsünüz.
- Test raporu iki düzeyde gelir: önce ölçütler, geçen denetim adımları ve maliyet, geri kalan her şey “Ayrıntılar” altında.
- Onaylanmış denetim komutları olmayan bir proje, bunları algılayan bir kurulumla başlar; neyin birlikte kopyalanacağını seçmenize izin verir ve kendine ait bir worktree’de bir deneme çalıştırması yapar. Kurulumu yalnızca başarılı bir deneme çalıştırması onaylar.
- Daha anlaşılır adlar: “Test Raporu”, “Denetim Adımları”, “İzin verilen yollar” ve “Yardımcı”. Boş genel bakış, bir iş emrinin dört adımını açıklar.

## AI sekmesi
- Claude sekmelerinde 10 saniyeden uzun süren bir alt ajan veya kabuk komutu arka plana geçer; böylece o çalışırken konuşma devam eder.
- Arka plandaki çalışmaya giden bağlantı yalnızca Claude sekmelerinde, bir işe yaradığı tek yerde görünür.
- Korumalı alanın reddettiği bir Codex komutu artık kendi komut kartı olarak görünür; Codex onu bir betikten çalıştırdığında da.
- Claude aboneliğiyle temizlenmiş bir konuşma artık maliyetleri dolar olarak göstermez.

## Çalışma Alanları
- Bir çalışma alanının karşılama sekmesi projenin başlangıç sayfasıdır: adı, yolu, dalı, değişen dosyaları ve CI durumu; yeni AI sohbeti, terminal, “Hızlı Aç…” ve iş emri içeren “Başlayın” ile klasörün en son ajan oturumlarını içeren “Devam Et”.
- Açılışta pencere, çok sayıda çalışma alanı olsa bile yarım saniye sonra görünür: ekran dışındaki çalışma alanları hemen ardından geri gelir.
- Çalışma alanı listesindeki seçim, liste klavye odağına sahipken gri kalır.

## Düzenleyici
- rust-analyzer’ın satır içi ipuçları, önce kaydırmaya veya yazmaya gerek kalmadan proje yüklenir yüklenmez görünür.
