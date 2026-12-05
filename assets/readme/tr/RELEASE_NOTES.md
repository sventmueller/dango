## Düzenleyici
- Komut Paleti (⇧⌘P), menü çubuğundaki her komutu klavye kısayolu ve menü yoluyla birlikte listeler ve onu menünün yaptığı gibi çalıştırır.
- “Seçimi Genişlet” (⌃⇧⌘→) ve “Seçimi Daralt” (⌃⇧⌘←), seçimi adım adım çevresindeki koda genişletir ve yeniden daraltır. Katlama, ana hat, gezinme yolu ve Yapışkan Kaydırma artık Rust, Go, TypeScript, JavaScript, Python ve JSON için dil sunucusu olmadan da çalışır.
- Birden çok imleçle, ölü tuşla yazılan veya basılı tutulan bir tuşun menüsünden seçilen aksan her imlece girer; üste veya alta eklenen bir imleç de ok tuşunun götüreceği yere gelir, emoji yanında ve kaydırılmış satırlarda da.
- 20 MB ve üzeri dosyalar ile küçültülmüş bundle’lar gibi 10.000 karakterden uzun bir satırı olan dosyalar, metnin üstünde bir bildirimle, renksiz, katlamasız ve dil sunucusu olmadan salt okunur açılır.
- Çok büyük dosyalarda yazmak daha hızlı: 10 MB’lık bir dosyada her tuş yaklaşık 11 ms içinde görünür.
- TypeScript ve JavaScript, parametre adları ve türleri için satır içi ipuçları gösterir.
- Projenin `.dango/settings.json` dosyasında `goBuildTags` olarak ayarlanan Go derleme etiketleri gopls’e ulaşır; böylece derleme kısıtlamaları olan dosyalar da hatalarını ve tamamlamalarını alır.

## Dışarıdan gelen değişiklikler
- Aynı anda çok sayıda dosyayı değiştiren bir git checkout veya ajan artık uygulamayı bekletmez.
- Dosya listesinin hiç genişletmediği klasörlerdeki açık dosyalar, diskteki bir değişikliği yalnızca Dango öne geldiğinde değil, hemen izler.
- Kaydedilmemiş değişikliği olmayan bir düzenleyici, bir ajan dosyasını yeniden yazdığında imlecini, ekranın en üstündeki satırı ve geri alma geçmişini korur.
- Birden çok dosyaya yayılan bir yeniden adlandırma, hiçbiri o zamandan beri değişmediği sürece, hiçbir düzenleyicinin göstermediği dosyalarda da dahil olmak üzere tek bir ⌘Z ile hepsinde geri alınır.

## Araç Çubuğu
- Dal düğmesinin genişliği sabittir, bu yüzden dal değiştirmek artık araç çubuğunun takılmasına yol açmaz; uzun dal adları kısaltılır.
