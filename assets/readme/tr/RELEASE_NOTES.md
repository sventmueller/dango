## Düzenleyici
- Prettier metninizi artık yalnızca dosyanın tamamını okuyup eksiksiz yanıt verdiğinde değiştirir; aksi halde metin olduğu gibi kalır ve Dango size nedenini söyler. Biçimlendirme arka planda hesaplanır ve tek bir geri alma adımı olarak uygulanır; bu arada yazdıklarınızın üzerine asla yazılmaz.
- Büyük bir dosyayı biçimlendirmek ve birden çok dosyaya yayılan bir yeniden adlandırmayı geri almak çok daha az bellek kullanır: 6 MB’lık bir dosyayı biçimlendirmek en yoğun anında yaklaşık üçte bir daha az bellek gerektirir.
- Tanılamalar, anlamsal renkler ve ana hat, büyük bir dosyanın başında her işareti tek tek kaydırmadan yazma hızına ayak uydurur.
- Projede Değiştir ve dil sunucularının birden çok dosyaya yayılan değişiklikleri dosyalarını ana iş parçacığının dışında arar ve uygulamadan önce her dosyanın değişmediğini ve klasörüne hâlâ güvenildiğini yeniden denetler; böylece yazmaya devam edebilirsiniz ve kaydedilmemiş değişiklikler korunur.

## Ajanlar ve terminaller
- Bir ajan akış yaparken, bir terminal çıktı yazarken ve tanılamalar gelirken yazdıklarınız ve tıklamalarınız önce gelir; arka plandaki güncellemeler en fazla birkaç kare bekler ve ilerlemeyi sürdürür.
- Kapatılan düzenleyiciler, AI sekmeleri ve terminaller belleklerini hemen serbest bırakır; ajanların zaman çizelgeleri ve terminalin kopyalama modu artık gösterdikleri şeyin ikinci bir kopyasını tutmaz.

## Docker, Git ve Prettier
- Kesilmiş ya da sınırından büyük bir çıktı kısmi başarı yerine hata sayılır ve çıktısını açık tutan bir program süresi dolduğunda durdurulur.

## Ayarlar
- Değiştirilen bir ayar kaydedilir kaydedilmez geçerli olur; kaydetme başarısız olursa her yerde önceki değer kalır.

## Dango Server
- Dango ile sunucu arasındaki mesajlar ve terminal çıktıları yalnızca sayıyla değil boyutla da sınırlanır; böylece yavaş bir bağlantı belleği dolduramaz ve bir oturumu durdurma isteği her zaman ulaşır.
- Her istek türü için ağ üzerinden gelip gelemeyeceği açıkça belirlenmiştir.

## iPhone
- Claude oturumlarının izin isteklerine, ajan oturumuna ad vermeden önce de, iPhone’dan kartın sunduğu her seçenekle yanıt verilebilir; örneğin bir komuta tüm oturum boyunca izin verilebilir.
