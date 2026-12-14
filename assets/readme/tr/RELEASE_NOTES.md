## Düzenleyici
- Bir dosya kaydedilirken yazdığınız metin artık bir çökmeden sonra kaybolamaz: kurtarma kopyası ancak belge gerçekten kaydedildiğinde kaldırılır ve daha eski bir kopyalama işi ne daha yeni bir kopyayı silebilir ne de kaldırılmış bir kopyayı geri getirebilir.
- Kaydetme her zaman sonuçlanır: disk meşgul ya da erişilemez olduğunda Dango donmadan sınırlı bir süre yeniden dener, ardından nedenini size söyler ve takılıp kalmak ya da başarı bildirmek yerine kaydedilmemiş değişikliklerinizi düzenleyicide tutar.
- Dosyaları açmak ve kaydetmek önizlemelerin ve arka plandaki bakım işlerinin önüne geçer; böylece yavaş bir Markdown önizlemesi ya da yoğun bir klasör artık ⌘S’yi bekletmez, disk meşgulken ayarlar ve pencere düzenleri artık ana iş parçacığında yazılmaz.
- Tanıma Git, Kullanımları Bul ve simge listesi sonuçlarını ana iş parçacığının dışında hazırlar, dosyayı yeniden okumak yerine her satıra doğrudan bakar ve siz yazdıktan ya da sekme değiştirdikten sonra gelen yanıtları yok sayar.
- Tahminin bir önerisini kabul ettiğinizde belgenin yalnızca değişen kısmı değiştirilir ve metin harici bir sağlayıcıya gönderilmeden önceki gizli bilgi denetimi artık tam olarak gönderilen metne uygulanır; bir dosya farklı içerikle yeniden açıldığında bile.

## Ajanlar
- Bir mesaja dosya eklemek artık dosyaları ana iş parçacığında okumaz; büyük dosyalar ve satır alıntıları yalnızca gerektiği kadar okunur, ekler de her biri ne kadar sürerse sürsün sıralarını korur.
- API anahtarları oturum boyunca bellekte tutulmak yerine kullanıldıkları anda Anahtar Zinciri’nden okunur, ardından bellekten silinir ve tanılama çıktısına alınmaz.
- Dango terminallerinin, düzenleyicilerinin, ajan zaman çizelgelerinin ve görüntülerinin ne kadar bellek tuttuğunu izler ve bellek sıkıştığında bir süredir görünmeyen sekmelerin verilerini geçmişe, geri kaydırma arabelleğine, seçimlere ya da kaydedilmemiş metne dokunmadan serbest bırakır.

## Güvenlik
- Bir projeye duyulan güven artık bir bağlantının işaret ettiği klasörü izler: başka bir klasöre taşınan bağlantı yeniden denetlenir ve okunamayan bir güven dosyası üzerine yazılmak yerine değişiklikleri engeller.

## Dango Server
- Ajanlara giden istekler her zaman yanıt alır: başarısız bir başlatma, bir istek sırasında çökme ya da kopan bir bağlantı bekleyen istekleri açık bir nedenle sonlandırır, işi yeni bir işlem devralır ve hiçbir komut iki kez çalışmaz; kuyruğun boyutu sınırlıdır ve bir oturumu durdurmak için her zaman yer ayırır.

## iPhone
- Bir sohbet, kendi yanıtı bittikten sonra da arka plandaki ajanları çalıştığı sürece çalışıyor sayılır.
- Atlanan, iptal edilen ya da sonuçsuz biten CI çalıştırmaları ve işleri başarılı gibi değil, gerçekte oldukları gibi gri gösterilir; atlanan bir iş de deponun var olmadığını iddia etmek yerine günlüğü olmadığını söyler.
- Software Factory taslakları iPhone’da gösterilebilir, düzenlenebilir, başlatılabilir ve atılabilir; açık bir taslak sekmesi iPhone’daki düzenlemeleri alır ve iPhone eski sunucu yerine yeniden başlatılan sunucuya bağlanır.
