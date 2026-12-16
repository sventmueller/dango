## Sunuculardaki çalışma alanları
- Her çalışma alanı artık tam olarak tek bir sunucuda bulunur, Mac’inizin kendi sunucusunda ya da bir Linux ana bilgisayarında, ve her istemci o sunucunun listesini gösterir: Mac uygulamasını veya iPhone uygulamasını bir sunucuya bağlayın, çalışma alanları yeniden eklemenize gerek kalmadan oradadır.
- Mac uygulaması ve iPhone uygulaması bir sunucuda çalışma alanı oluşturur ve kaldırır. Bir çalışma alanını kaldırmak klasörünü asla silmez; içinde hâlâ terminaller veya ajanlar çalışıyorsa Dango bunları adlarıyla belirtir ve durdurmadan önce size sorar.
- Sunucu eklemek ve çalışma alanı oluşturmak artık ayrı adımlardır, böylece bir sunucu boş başlayabilir. iPhone’da yeni bir çalışma alanı sunucunun ana klasöründe bir klasör seçer, yeni bir klasör oluşturabilir ve ona güvenmeden önce Face ID veya kodunuzu ister.
- Linux’ta `ide-server workspace list|add|remove|rename|trust` aynı işi komut satırından yapar.
- Mevcut çalışma alanları, güvenilen klasörler ve pencere yerleşimleri ilk başlatmada aktarılır.
- Kenar çubuğunda uzak bir çalışma alanı, bağlantı anahtarı yerine adresini `ssh://account:folder` olarak gösterir; bağlantı kesikken turuncu, bağlantı başarısız olduğunda kırmızıdır. Yeniden Bağlan, Bağlantıyı Kes ve Bağlantıyı Düzenle bağlam menüsündedir.

## iPhone
- iPhone’un önizlediği PDF’ler, resimler, Office belgeleri ve diğer dosyalar, iPhone’un doğrudan ulaştığı bir sunucudaki çalışma alanları için yeniden açılır; bunlar daha önce yalnızca bir Linux sunucusunun kullanmadığı iCloud üzerinden geliyordu.

## Ajanlar
- Dango’nun kendi ajanının her turundan sonra AI sekmesi “N dosya değiştirildi · İncele” gösterir: her değişikliği koruyun veya atın, bir atmayı geri alın ve bir bölümü çift tıklayarak yerinde düzenleyin.
- Dango’nun ajanı artık tüm izinler verilmiş olsa bile `.git` içine yazamaz veya saklanan kimlik bilgilerini okuyamaz ve ana klasörünüzü, projeyi veya diski silecek komutları reddeder.
- Dango’nun ajanının bir kabuk komutu, yalnızca o komut için ağ erişimi veya ek yazılabilir klasörler isteyebilir; buna bir kez, sohbet için veya hiç izin vermezsiniz.
- Dango’nun ajanı daha güvenilir düzenler: tek adımda birden fazla değiştirme, girintide toleranslı eşleştirme ve dosya okunduktan sonra değiştiğinde açık bir hata. Ayrıca dil sunucuları aracılığıyla tanımları ve başvuruları bulur, sembolleri yeniden adlandırır ve kod işlemlerini uygular.
- Claude Code 2.1.348 ve Codex 0.178.0 ile denetlendi.

## Düzenleyici
- Kenar boşluğu hazırlanmış ve hazırlanmamış değişiklikleri iki tonda gösterir; açılır penceresi bir değişikliği hazırlar, hazırlıktan çıkarır veya geri yükler.
- Yeni Sorunlar paneli, dil sunucularının tanılamalarını ve terminal çıktısında bulunan hataları dosya başına toplar; önem derecesine ve kaynağa göre filtrelenebilir.
- İmlecin altındaki sembolün geçtiği yerler vurgulanır, okumalar ve yazmalar iki tonda, ve tanımların üzerinde code lens’ler görünür.
- Dosya ağacında bir dosyayı yeniden adlandırmak, dil sunucusunun desteklediği yerlerde ona başvuran içe aktarmaları günceller.
- GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps ve sourcehut için geçerli satıra veya bir commit’e bağlantı kopyalayın.
- Vim Modu işlevleri, sınıfları, yorumları ve girintiyi metin nesneleri olarak tanır.
- Projede veya tüm projeler için `tasks.json` dosyasındaki değişkenlerle özel görevler, Görevi Çalıştır ve Son Görevi Yeniden Çalıştır ile; `.vscode/tasks.json` içe aktarılabilir.
- Hata ayıklayıcı, bağdaştırıcının desteklediği yerlerde duraklatılmışken değişkenleri değiştirir ve konsolunda girdiyi tamamlar.

## Git
- Push, pull ve fetch, Git ihtiyaç duyduğunda bir sayfada parola veya parola ifadesi ister ve bir HTTPS parolasını Anahtar Zinciri’nde saklayabilir.
- 500’den az dosya değiştiğinde Git yalnızca o dosyaların durumunu okur; bu da büyük depoların hızlı yanıt vermesini sağlar.

## Projeler
- Güvenilen klasörlerde Dango, terminaller, görevler ve dil sunucuları için `direnv` (`.envrc`) ve `mise` (`mise.toml`) ortamını yükler.
- Uygun bir Node yüklü olmadığında Dango, JavaScript ve TypeScript dil sunucuları ve hata ayıklayıcı için doğrulanmış bir LTS sürümünü indirmeyi önerir.

## Güvenilirlik
- Dango takıldığını veya beklenmedik şekilde sonlandığını fark eder, bunu günlüğüne kaydeder ve bir sonraki başlatmada bir rapor sunar; her şey Mac’inizde kalır.
- Çıkış artık Dango kapanırken beliren bir çalışma alanı hata mesajının arkasında beklemez.
- Birden fazla dosyadaki bir yeniden adlandırmayı hemen ardından geri almak, açık olmayan dosyaları da eski haline getirir.
- Birkaç pencere aynı anda yazı tipini istediğinde terminal artık çizimi durdurmaz.
- Kendi klavye kısayollarınızdaki yeniden adlandırılmış komutlar otomatik olarak aktarılır.
- Dosya ağacında çift tıklamayla bir dosya açıldıktan sonra bir sonraki tıklama artık kaybolmuyor: PDF’lerin, Word belgelerinin ve arşivlerin sekmeleri kapatma düğmesine ilk tıklamada yeniden kapanıyor.
