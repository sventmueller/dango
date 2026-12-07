## Düzenleyici
- Shift-Tab dokunduğu satırların girintisini bir düzey azaltır, tam satırlardan oluşan seçimi korur ve Tab gibi tek adımda geri alınır; seçimdeki boş satırlar olduğu gibi kalır, böylece Shift-Tab, Tab’ın yaptığını geri alır.
- Enter, blok açan sözcüklerden sonra girinti ekler ve blok kapatan sözcükler bloğun başladığı derinliğe geri döner; Python’da `return`, `pass`, `raise`, `break` veya `continue` sonrasındaki satır bir düzey geri gelir.
- CSS, SCSS ve Less tam olarak renklendirilir: seçiciler, özellikler, değerler, birimler ve `@font-face` gibi at-kuralları. Lua, hiçbir lexer’ın renklendirmediği yerlerde renklerini kendi dil sunucusundan alır.
- Bir dil sunucusuyla veya projenin Prettier’ıyla biçimlendirme, imleci ve seçimi değiştirmediği karakterlerde bırakır ve dosya sonundaki satır sonunu korur; “Belgeyi Biçimlendir” ve “Adını Değiştir” yalnızca bir sunucunun veya Prettier’ın bunları yapabildiği yerlerde sunulur.
- Bir dosya, imleç başta olacak şekilde açılır; Latin-1 bir dosya neden salt okunur açıldığını söyler; Dango dışında değiştirilen veya silinen bir dosyanın çubuğu düğmelerini sağ kenarda tutar.
- Birden çok imleçte yazılanlar, tek imleçte yazılanlar gibi geri alınır, kodda çift boşluk artık noktaya dönüşmez ve ⌥⇧F, “Ï” yazmak yerine belgeyi biçimlendirir.
- Satır sonundaki blame, satır düzenlendikten sonra değil, imleç oraya varır varmaz görünür ve kısıtlı modda sözdizimi renkleri hemen görünür.
- Markdown önizlemesi, “Tanıma Git” sonrasında yalnızca başlığı değil belgenin tamamını gösterir.

## Dil sunucuları
- Üzerine gelme metinleri kodu, başlıkları, vurguları ve HTML karakterlerini ters tırnak, yıldız veya `&lt;` olmadan olduğu gibi gösterir; açık bir üzerine gelme kutusunun altındaki sözcüğe tıklamak imleci yerleştirir ve geri alma metnini değiştirdiğinde kutu kaybolur.
- Hata iletisi, yalnızca soruna atladığınızda değil, işaretçi sorunun üzerinde durduğunda da görünür.
- İmza yardımı, bir tamamlama imleci bir çağrının içinde bıraktığında açılır, önündeki satır içi ipucunun genişliği değiştiğinde imleci izler, belgelerini biçimli metin olarak gösterir, sunucunun yanıt verdiğinden hızlı yazdığınızda da geri kalmaz ve Java’da çalışır.
- Tamamlama listeleri imleç başka bir yere gittiğinde kapanır ve CSS ile Emmet gibi iki sunuculu bir dosya, ilk sunucunun girdisi olmadığında ikincisinin girdilerini listeler. Lua tamamlamaları parantezlerini ve yer tutucularını ekler ve Lua satır içi ipuçlarını gösterir.
- Hızlı düzeltmeler sunucunun devre dışı bıraktığı yeniden düzenlemeleri dışarıda bırakır; CSS sunucusunun düzeltmeleri uygulanır; gopls ve clangd ile yeniden adlandırma, hiçbir düzenleyicide açık olmayan dosyalara ikinci seferde de ulaşır.
- “Hızlı Aç”, bir düzenleyicinin sunucusu çalışırken `#` ile simgeleri bulur, `file:line` konumuna gider, bir yok sayma kuralı kapsasa da Git’in izlediği dosyaları bulur ve seçilen simgeyi adı seçili olarak açar; “Tanıma Git” ile yeni açılan bir dosyaya gidildikten sonra “Geri” tek adım atar.
- Durum çubuğu, HTML ve CSS için ikinci bir sunucu yerine eksik ana sunucuyu kurmayı önerir.

## Çalıştırma, test ve hata ayıklama
- go test ve nextest test çıktısı metin olarak okunur ve “Test Çalıştırmasının Çıktısı” baştan açılır; kullanıcının durdurduğu bir test artık başarısız sayılmaz.
- nextest ile “Testleri Bul” testleri listeler; test aracı olmayan veya aracı listeleme yapamayan bir klasör (pytest olmadan Python), boş bir panel göstermek yerine nedenini söyler; yalnızca listelemeden sonra panel “Henüz test çalıştırılmadı” der.
- “Testte Hata Ayıkla”, testin kendi paketinin Rust test programını derler ve başarısız bir Python testinde bir kez durur, pytest’in çıkışında yeniden durmaz.
- Hata ayıklayıcı, güncel araç zincirleriyle bir Rust panic’inde durur, Go programlarının çıktısını gösterir, bağdaştırıcı iletilerini program çıktısından ayrı tutar ve 200.000 satırlık çıktıda da yanıt vermeye devam eder.
- Aynı adlı iki değişken ayrı satırlarda görünür; eksik bir hata ayıklama bağdaştırıcısı dili belirtir; değişen bir `launch.json` menüde hemen görünür ve seçilen yapılandırma kendi menüsünde görünür.
- Kenar boşluğundaki test simgesi artık kesilmez ve üzerine tıklamak kesme noktası koymak yerine testi çalıştırır.

## Ajanlar
- Ajan paneli, bir klasörde hiç oturum yokken “Henüz oturum yok” der ve bir oturum başlatma yolu sunar.
- Geri sarmadan sonra tek bir dosya “1 dosya geri yüklendi” olarak bildirilir, bir konuşma “Devam Et” altında bir kez görünür, bir OpenCode hatası bir kez görünür ve geri sarılmış bir Codex veya OpenCode sekmesi yeniden başlatmadan sonra kendi ajanıyla geri gelir.
- Sürdürülen bir Claude oturumu her girdinin kendi zamanını korur; yeniden adlandırılmış bir Claude oturumu ve arşivlenmiş ama açık bir AI sekmesi yeniden başlatmalardan sonra geri gelir; başarısız bir Claude başlatması hatasını bir kez gösterir.
- AI giriş alanı, sekme değiştirildikten sonra düzenleyicinin geçerli seçimini alır ve bir OpenCode hatası artık Claude’a giriş yapmayı önermez.
- Bir Claude sekmesinde /mcp, MCP katmanını, tek başına /config ise ayarları açar; ajan katmanlarındaki uzun adlar kesilmek yerine alt satıra kayar.

## Software Factory
- Bir iş emrinin istasyon şeridi istasyonları kadar geniştir, kabul edildiğinde “Kabul” istasyonunu ulaşılmış sayar ve hiçbir iş emri çalışmazken de “9 dk önce” göstergesi saymaya devam eder.
- “Yeni İş Emri” formu pencereyi genişletmeden pencereye sığar, bir şey girene kadar neyin eksik olduğunu gri gösterir ve boş “Denetim komutu” alanı yazdıklarınızı korur.
- Öncelik sırasının düğmeleri yalnızca bir işe yaradıkları yerde etkindir ve kurulumun onay düğmesi ancak bir işe yaradığında birincil görünür.

## Dosyalar, sekmeler ve pencereler
- Dosyalar paneli, açık klasör yeniden adlandırıldığında veya silindiğinde “Klasör bulunamadı” der ve klasör geri geldiğinde onu yeniden listeler; okuma izni olmayan bir klasör bunu söyler; çift tıklama bir dosyayı kendi sekmesinde tutar.
- Sekme çubuğundaki tıklamalar, geri yüklenen çalışma alanlarıyla yeniden başlatmadan veya arka plandaki bir çalışma alanına dosya açıldıktan sonra da işaretçinin altındaki sekmeye ulaşır ve sekmeler simgelerini korur; arka plandaki bir sekme kaydedilmemiş değişiklikleri gösterir.
- “+” ile açılan yeni sekme, pencerenin şu anki konumunda açılır; “Tüm Pencereleri Birleştir” her pencereyi içeriğiyle birleştirir; ⌘W ayarları ve ACP kayıt defteri penceresini kapatır.
- Açılışta geri yüklenen çalışma alanları sekme sıralarını korur ve resim, PDF ve çizim sekmelerini geri getirir; arka plandaki bir çalışma alanının güven sorusu, çalışma alanı öne gelene kadar bekler.
- Projede değiştirme, geri yüklenen sekmesi henüz gösterilmemiş dosyalara da ulaşır ve komut paleti geçerli sekmede kenar çubuğunun ve denetçinin önünde açılır.

## Terminal ve Git
- Daraltılmış bloğun “⋯ 3 satır gizlendi” satırı tıklandığında genişler ve bir komut bloğunun çubuğu artık komutu örtmez.
- Reddedilen bir dal değişikliğinden sonra Git paneli geçerli dalı gösterir; AI’ın yazdığı bir commit iletisini geri almak notunu da kaldırır.

## Ayarlar
- Fiyatlar ve bütçeler, bölgenizin ondalık virgül kullandığı yerlerde ondalık virgülle gösterilir; açık ayarlar penceresi başka bir Mac’te, menülerde veya kenar çubuğunda yapılan değişiklikleri hemen gösterir.
- “Claude’un Kayıtlı Kuralları”, “Kapsam” sütununu tam olarak gösterir.

## Uygulama
- Dango’dan çıktıktan hemen sonra onu yeniden açmak, hemen kaybolan bir pencere göstermek yerine uygulamayı başlatır; çıkış artık uzak bir çalışma alanının bağlantısının sona erdiğini bildirmez ve kaydedilmemiş değişiklikler iletişim kutusu tek bir dosyayı adıyla anar ve “Kaydet” der.
- Bir klasöre güvendikten sonra durum çubuğu artık önerilerin yalnızca güvenilen klasörlerde çalıştığını söylemez.
- Uzak bağlantı iletişim kutusu, izin verdiğinizde Git’in, testlerin, container’ların ve hata ayıklayıcının sunucuda çalıştığını söyler ve Container’lar paneli bir container’ın yaşını güncel tutar.
- İngilizce metinler, macOS’te olduğu gibi “…” karakterini önünde boşluk olmadan yazar ve sağdan sola yazılan dillerde dosya ağacının ve aramanın okları doğru yönü gösterir.
- JSON, güvenilmeyen girdilerin ayrıştırılmasındaki yayımlanmış iki güvenlik açığını kapatan serde_json 1.0.157 ile okunur.
