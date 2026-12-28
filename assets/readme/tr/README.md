<p><img src="../../readme-icon.png" alt="Dango uygulama simgesi" width="147" height="147"></p>

# Dango

**Kodlama ajanlarıyla çalışmak için yerel macOS düzenleyicisi.**

Dango kodu, onu değiştiren ajanları ve çevrelerindeki her şeyi, her projenin kenar çubuğunda bir çalışma alanı olduğu tek bir pencerede toplar; bu Mac’te ya da SSH üzerinden bir sunucuda: dil sunucuları ve düzenleme tahminleri olan bir düzenleyici, terminaller, bir tarayıcı, Git, CI, bir hata ayıklayıcı ve Claude, Codex, Antigravity, OpenCode ya da uygulamaya yerleşik bir ajanla AI sohbetleri. Software Factory bir hedefi, ajanların planlayıp yapıp denetlediği bir iş emrine dönüştürür; siz de planı onaylar ve sonucu kabul edersiniz. iPhone uygulaması ise siz Mac’in başında değilken ajanlarınıza göz kulak olur. Her ajan aynı zaman çizelgesinde çalışır, dosyaları değiştirmeden ya da komut çalıştırmadan önce sorar ve her istemden önce bir kontrol noktası bırakır; böylece yaptıklarını ileti ileti gözden geçirip geri sarabilirsiniz. Bir klasörün yapılandırdığı hiçbir şey, siz o klasöre güvenmeden çalışmaz ve dışarıdan gelen metin ajana güvenilmeyen olarak işaretlenmiş şekilde ulaşır. Düzenleyiciye ve ileti alanına dikte edin; konuşma tanıma Mac’inizde kalabilir. Dango, Electron olmadan gerçek AppKit denetimleri üzerinde Rust ile yazılmıştır, 35 dil konuşur ve telemetri içermez.

[![Dango indir (Apple Silicon)](https://img.shields.io/badge/Dango_indir-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Dango indir (Intel)](https://img.shields.io/badge/Dango_indir-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): imzalanmış ve Apple tarafından onaylanmış (notarized) disk görüntüleri; Apple Silicon ve Intel üzerinde macOS 14 veya üstü için.

**Bir hata mı buldunuz?** [Bir issue açın](https://github.com/sventmueller/dango/issues/new) ve hatanın hangi ajanla ve ne tür bir projede ortaya çıktığını belirtin.

[![Rust, 2024 sürümü](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 veya üstü](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon ve Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![objc2 ile AppKit](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 arayüz dili](https://img.shields.io/badge/languages-35-4C9A2A) ![Telemetri yok](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Hardened Runtime ile imzalı](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Lisans: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#lisans)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · **Türkçe** · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## İçindekiler

- [Bir bakışta özellikler](#bir-bakışta-özellikler)
- [Gereksinimler](#gereksinimler)
- [Kurulum](#kurulum)
- [Başlarken](#başlarken)
- [Çalışma alanları](#çalışma-alanları)
  - [Uzak çalışma alanları](#uzak-çalışma-alanları)
- [AI ajanları](#ai-ajanları)
  - [Zaman çizelgesi](#zaman-çizelgesi)
  - [Ajan izinleri ve modlar](#ajan-izinleri-ve-modlar)
  - [Kontrol noktaları ve worktree’ler](#kontrol-noktaları-ve-worktreeler)
  - [Ajanlar için araçlar](#ajanlar-için-araçlar)
  - [Sohbeti devretme](#sohbeti-devretme)
  - [Hesaplar](#hesaplar)
- [Software Factory](#software-factory)
- [Otomasyon](#otomasyon)
- [iPhone uygulaması](#iphone-uygulaması)
  - [Uygulamayı iPhone’unuza yükleme](#uygulamayı-iphoneunuza-yükleme)
- [Düzenleyici](#düzenleyici)
- [Dil sunucuları](#dil-sunucuları)
- [Testler](#testler)
- [Hata ayıklayıcı](#hata-ayıklayıcı)
- [Terminal](#terminal)
- [Tarayıcı](#tarayıcı)
- [Git](#git)
- [CI](#ci)
- [Container’lar](#containerlar)
- [Markdown](#markdown)
- [Dikte](#dikte)
- [Güven](#güven)
- [Korumalı alan](#korumalı-alan)
- [Görünüm ve erişilebilirlik](#görünüm-ve-erişilebilirlik)
- [Diller](#diller)
- [Klavye kestirmeleri](#klavye-kestirmeleri)
- [Gizlilik ve güvenlik](#gizlilik-ve-güvenlik)
- [Verilerin bulunduğu yerler](#verilerin-bulunduğu-yerler)
- [Bilinen sınırlamalar](#bilinen-sınırlamalar)
- [Kaynaktan derleme](#kaynaktan-derleme)
- [Lisans](#lisans)

## Bir bakışta özellikler

- **Tüm ajanlar tek bir zaman çizelgesinde.** Kendi `claude` komutu üzerinden Claude, Agent Client Protocol üzerinden Codex, Antigravity ve OpenCode, ACP kayıt defterinden daha fazlası ve Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama ve LM Studio için uygulamaya yerleşik bir ajan. Yanıtlar, araç çağrıları, izin istekleri, planlar, yapılacaklar, alt ajanlar ve arka plan görevleri hangi ajan çalışırsa çalışsın aynı görünür.
- **Gözden geçirin ve geri sarın.** Dango her istemden önce bir kontrol noktası tutar. Bir ajanın değiştirdikleri ileti bazında gözden geçirilip geri sarılabilir; bir sohbet kendine ait bir Git worktree’sinde çalışıp işini birleştirme ya da cherry-pick ile teslim edebilir.
- **Dango’yu kullanan ajanlar.** Her ajan Dango’nun araçlarını hiçbir kurulum gerekmeden alır: başka ajanları başlatıp izler, dil sunucularına sorar, sayfanıza kendine ait bir tarayıcı sekmesinde bakar, terminalleri ve CI günlüklerini okur. Etkisi olan her şey önce size sorulur. Sınırına ulaşan bir sohbet başka bir ajanla devam eder.
- **Yerel ve uzak çalışma alanları.** Her proje, pencerenin kenar çubuğunda bir çalışma alanıdır; tek tıklama geçiş yapar, diğerleri çalışmaya devam eder. Bir çalışma alanı bir sunucuda da olabilir: Dango kendi `ssh`’nizle bağlanır, terminalleri, Git’i ve ajanları orada çalıştırır ve Mac’te salt okunur bir kopya tutar. Dosyalar, terminaller, tarayıcı sayfaları, AI sohbetleri, diff’ler ve önizlemeler macOS sekmeleridir ve bir sekme bölmelere ayrılabilir. Kenar çubuğunda Çalışma Alanları, Dosyalar, Arama, Ajanlar, Software Factory, Otomasyon, Git, Testler, Hata Ayıkla, Container’lar ve CI bulunur.
- **Software Factory.** Bir iş emri, denetleyebileceğiniz ölçütleri olan bir hedeftir. Sabit rollerdeki ajanlar onu kendine ait bir worktree’de planlar, yapar ve inceler; planı siz onaylar, sonucu siz kabul edersiniz ve siz olmadan hiçbir şey birleştirilmez.
- **Otomasyon.** Belirlediğiniz zamanlarda, bu Mac’te ya da bir sunucuda, Dango kapalıyken de bir ajana istem, bir betik ya da bir iş emri. GitHub ve GitLab issue’ları yalnızca bir Maintainer onları serbest bıraktıktan sonra yapılır.
- **iPhone uygulaması.** Çalışma alanlarınız, ajan sohbetleriniz, iş emirleriniz, Git, CI, terminaller ve dosyalar, kendi iCloud’unuz üzerinden telefonda: bir ajanın sorusunu yanıtlayın, bir istem gönderin, neyi değiştirdiğine bakın ya da arabada uygulamayla konuşun. Henüz App Store’da değil; bkz. [Uygulamayı iPhone’unuza yükleme](#uygulamayı-iphoneunuza-yükleme).
- **Gerçek bir kod düzenleyici.** Sözdizimi renkleri, birden fazla imleç, katlama, `.editorconfig`, tamamlama, tanıma git, başvurular, yeniden adlandırma, hızlı düzeltmeler ve hiyerarşilerle 21 dil için dil sunucuları ve GitHub Copilot’tan ya da yerel bir modelden düzenleme tahminleri.
- **Hata ayıklayıcı, Git ve CI yerleşik.** Rust, C, C++, Swift, Go, JavaScript, TypeScript ve Python için kesme noktaları ve adım adım ilerleme; tek tek parçaları hazırlama, dallar, stash’ler, çakışmalar ve bir commit grafiği; GitHub Actions ve GitLab CI’dan çalıştırmalar, işler ve günlükler.
- **Tapa’nın terminali.** Çıktısını kopyaladığınız, kaydettiğiniz ya da bir ajana verdiğiniz komut blokları, geçmişinizden ve projeden öneriler sunan bir giriş alanı, tüm geçmişte arama, Kitty, Sixel ve iTerm2 görüntüleri ve içindeki programlardan bildirimler ve ilerleme.
- **Klasörlerinize karşı özenli.** Güvenmediğiniz bir klasör hiçbir şey başlatmaz: Git işlemleri, dil sunucuları, hook’lar ya da ajanlar çalışmaz. Yıkıcı Git komutlarına hiçbir zaman kalıcı olarak izin verilmez ve commit’ler gizli bilgiler için denetlenir.
- **Dikte.** Düzenleyiciye ve ileti alanına konuşun; çevrimiçi olarak OpenAI ya da Groq üzerinden veya yerel olarak Whisper ve Parakeet ile.
- **Özüne kadar yerel.** AppKit pencereleri, sekmeleri, menüleri ve araç çubukları, düzenleyici için TextKit 2, terminal için Metal, WebKit yalnızca tarayıcı sekmesinde. Koyu mod, Karşıtlığı Artır ve VoiceOver her Mac uygulamasında olduğu gibi çalışır.
- **Kendi dilinizde.** Arayüz 35 dilde sunulur: Arapça, Katalanca, Çince (Basitleştirilmiş), Çince (Geleneksel), Hırvatça, Çekçe, Danca, Felemenkçe, İngilizce, Fince, Fransızca, Almanca, Yunanca, İbranice, Hintçe, Macarca, Endonezce, İtalyanca, Japonca, Korece, Malayca, Norveççe, Lehçe, Portekizce (Brezilya), Portekizce (Portekiz), Romence, Rusça, Slovakça, Slovence, İspanyolca, İsveççe, Tayca, Türkçe, Ukraynaca ve Vietnamca.

## Gereksinimler

- Apple Silicon ya da Intel üzerinde macOS 14 Sonoma veya üstü. Dango, macOS 27 üzerinde geliştirilir ve test edilir.
- AI sohbetleri için kullanmak istediğiniz ajan; bkz. [AI ajanları](#ai-ajanları).
- Dango’nun istediğinizde kurduğu dil sunucuları ve hata ayıklama bağdaştırıcıları için: gopls ve `dlv` için Go; TypeScript, Python, PHP, JSON, YAML, CSS, HTML ve kabuk sunucuları ile JavaScript hata ayıklayıcısı için Node.js; clangd, sourcekit-lsp ve `lldb-dap` için Xcode Command Line Tools. rust-analyzer, GitHub sürümlerinden indirilir.
- Düzenleme tahminleri için bir GitHub Copilot aboneliği (ücretsiz olanı da yeterli) ya da Ollama veya LM Studio’da bir fill-in-the-middle modeli.
- Uzak çalışma alanları için `sha256sum` ya da `shasum`, `find` ve `mv` bulunan bir Linux veya macOS sunucusuna `ssh` erişimi; orada hiçbir şey kurulması gerekmez.
- iPhone uygulaması için Mac ile aynı Apple Hesabı’nda oturum açmış, iOS 18 veya üstü yüklü bir iPhone; sesli kontrol için de kendi OpenAI anahtarınız.

## Kurulum

**Disk görüntüsünden.** Her sürümün iki disk görüntüsü vardır: Apple Silicon için `Dango-<version>-arm64.dmg` ve Intel için `Dango-<version>-x86_64.dmg`; ikisi de Developer ID ile imzalanmış ve Apple tarafından onaylanmıştır. Mac’inize uygun olanı açın ve Dango’yu Uygulamalar klasörüne sürükleyin. Homebrew doğru olanı `brew install --cask sventmueller/tap/dango` ile seçer.

**Güncellemeler.** Disk görüntüsünden kurulan Dango kendini [Sparkle](https://sparkle-project.org) ile güncel tutar. İkinci açılışta güncellemeleri kendiliğinden denetleyip denetleyemeyeceğini sorar; siz onay verene kadar hiçbir istek göndermez. **Dango › Güncellemeleri Denetle…** hemen denetler. Güncellemeler uygulamanın kendi anahtarıyla imzalanır ve Sparkle herhangi bir şeyi kurmadan önce bu imzayı denetler. Kendi derlediğiniz bir sürümde güncelleyici yoktur.

**Kaynaktan.** Bkz. [Kaynaktan derleme](#kaynaktan-derleme); ardından `target/release/Dango.app` uygulamasını `/Applications` klasörüne taşıyın.

**Terminal komutu.** **Dango › “dango” Komutunu Yükle…**, yönetici hakları gerektirmeden `~/.local/bin/dango` konumuna küçük bir betik yazar; `~/.local/bin` dizininin `PATH` değişkeninizde olması gerekir. Ardından `dango .` geçerli klasörü, `dango file.rs` ise bir dosyayı açar. Dango orada kendi yazmadığı bir dosyayı asla değiştirmez.

## Başlarken

1. **Bir klasör açın:** ⌘O ile ya da `dango <folder>` ile. Dango ilk seferde o klasöre güvenip güvenmediğinizi sorar (bkz. [Güven](#güven)).
2. **Kenar çubuğu** Çalışma Alanları, Dosyalar (⌘1), Arama (⌘2), Ajanlar (⌘3), Software Factory (⌘9), Git (⌘4), Testler (⌘5), Hata Ayıkla (⌘6), Container’lar (⌘8) ve CI (⌘7) arasında geçiş yapar; sağ tıklama kullanmadıklarınızı gizler, ⌃⌘S de kenar çubuğunu kapatır.
3. **Her belge bir sekmedir;** pencerede, macOS’in kendi sekmeleriyle. Sekme çubuğunun sonundaki “+” ve ⌘T yeni bir dosya, bir terminal, tarayıcı ve kurulu her ajanı sunar, kendine ait bir Git worktree’sinde de; “+” düğmesini basılı tutmak aynı seçenekleri menü olarak gösterir. **Görüntü › Bölmeler** bir sekmeyi sağa (⌃⌘T) ya da aşağı (⌃⌥⌘T) böler.
4. **Hızlı Aç** ⌘P ile dosyaları, `#` ile de projenin sembollerini bulur; ⇧⌘F projede arar ve değiştirir.
5. **Bir ajanla konuşun:** bir AI sekmesinde. ⌘Esc klavye odağını ajanın ileti alanına taşır ve geri getirir.
6. **Ayarlar** (⌘,) Genel, Terminal, CI, Ajanlar, Software Factory, Yerleşik Ajan, Dil sunucusu, Dikte ve Tahmin sayfalarını içerir.

Araç çubuğunda düzenlediğiniz yerler arasında geri ve ileri gitme (⌃- ve ⌃⇧-), dal, yeni terminal, AI sohbeti ve tarayıcı sekmesi düğmeleri, Sağa Böl ve Aşağı Böl, terminalin giriş alanı, Hızlı Aç ve çalışan her şeyi listeleyen Etkinlik genel görünümü bulunur. Bir çalışma alanının ilk sekmesi, projenin dalı, değişiklikleri ve CI durumuyla birlikte devam edilecek son oturumları gösteren başlangıç sayfasıdır. Bir dosyanın bağlam menüsündeki **Yanda Aç** ikinci bir belgeyi ilkinin yanında gösterir. Yeniden başlatma ya da çökme sonrasında her pencere sekmeleriyle geri gelir; kaydedilmemiş metin içeren düzenleyiciler de bu metinle birlikte geri gelir. Görüntüler, ses, video, fontlar ve Office belgeleri bir sekmede Quick Look ile, PDF’ler PDFKit ile açılır.

## Çalışma alanları

Kenar çubuğunun en üstündeki Çalışma Alanları paneli bir pencerenin projelerini listeler. Bir tıklama birine geçer, diğerleri çalışmaya devam eder; bir nokta, ajanları çalışan ya da sizi bekleyen bir çalışma alanını gösterir. Satırları sürükleyerek yeniden sıralayın; bağlam menüsü bir çalışma alanını yeniden adlandırır, gösterir, yolunu kopyalar ya da kaldırır, “+” ise son klasörleri ve **Uzak Bilgisayar…** seçeneğini sunar. Açtığınız bir klasör öndeki pencereye katılır, **Pencere › Yeni Çalışma Alanı…** bir tane ekler, ⌃⌘] ve ⌃⌘[ de sonrakine ve öncekine geçer. Pencereler açılışta çalışma alanlarıyla birlikte geri gelir. **Ayarlar › Genel › Kenar çubuğunda çalışma alanları** bunu kapatır ve her klasör yeniden kendi penceresini alır.

### Uzak çalışma alanları

Çalışma Alanları panelindeki **Uzak Bilgisayar…** ya da **Dosya › Uzak Bilgisayarda Klasör Aç…**, SSH üzerinden bir sunucudaki klasörü açar. Dango sistemin `ssh`’sini sizin yapılandırmanız ve anahtarlarınızla kullanır ve sunucuya hiçbir şey kurmaz. Satır hesabı, klasörü ve bağlantının kurulu olup olmadığını gösterir; bağlam menüsü yeniden bağlanır, bağlantıyı keser ya da bağlantıyı düzenler, çalışma alanı da yeniden başlatmadan sonra yeniden bağlanır.

- **Sunucuda:** terminaller, ajanlar, dosyaları kaydetme, oluşturma, yeniden adlandırma ve silme, ayrıca durum, hazırlama, commit’ler, stash’ler ve push ile Git. Hata ayıklayıcı orada Go, Node.js, Python ve Rust için çalışır (Rust, sunucuda LLDB gerektirir).
- **Mac’te:** dosya listesinin, aramanın, Hızlı Aç’ın, önizlemenin ve dil sunucularının okuduğu, klasörün salt okunur bir kopyası. İçine yalnızca Dango’nun yansıtması yazar.
- **Siz istedikten sonra:** testler, Prettier, Docker, yönlendirilen bağlantı noktaları, CI, kontrol noktaları ve ajanlar, projenin kodunu orada çalıştırdıkları için sunucuda ancak **Sunucuda Çalıştır…** sonrasında başlar.

## AI ajanları

| Ajan | Nasıl çalışır | Neye ihtiyaç duyar |
|---|---|---|
| Claude | `claude` komutu, doğrudan stream-json protokolü üzerinden konuşulur | `claude` kurulu ve giriş yapılmış olmalı; Dango giriş kabuğunun `PATH` değişkenine, `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` ve `/usr/local/bin` konumlarına bakar. Giriş yalnızca `claude` içinde yapılır |
| Codex | Agent Client Protocol (ACP) üzerinden `codex-acp` | Node.js ve npm; Dango istediğinizde sabitlenmiş paketi kurar |
| Antigravity | `agy acp` | `PATH` içindeki kendi `agy` komutunuz ya da istediğinizde kurulan sabitlenmiş indirme |
| OpenCode | `opencode acp` | `PATH` içindeki kendi `opencode` komutunuz ya da istediğinizde kurulan sabitlenmiş indirme |
| Diğer ACP ajanları | yalnızca istediğinizde getirilen ACP kayıt defterinden | kayıt defteri girdisinin belirttiği her şey; sağlama toplamı olmayan girdiler ancak siz onayladıktan sonra kurulur |
| Yerleşik ajan | uygulamaya yerleşik; dosyalar, arama, komutlar, tanılamalar ve web istekleri için araçlarla | Anthropic, OpenAI, Google Gemini ya da OpenRouter için Anahtar Zinciri’nde tutulan bir API anahtarı; anahtar olmadan bu Mac’te Ollama ya da LM Studio; OpenAI’ın ya da Anthropic’in API’sini konuşan herhangi bir sunucu |

**Ayarlar › Ajanlar** bu Mac’te hangi ajanların bulunduğunu gösterir, diğerlerini ve güncellemelerini kurup kaldırır ve ACP kayıt defterini açar. Dango’nun kurduğu ajanlar test edilmiş sürümlere sabitlenir ve yayımlanmış sağlama toplamlarıyla (npm integrity ya da SHA-256) doğrulanır; Dango sürümü belirtilmemiş hiçbir `npx` paketini çalıştırmaz.

### Zaman çizelgesi

Her ajan aynı zaman çizelgesine sahip bir AI sekmesinde çalışır: yanıtlar, çıktılarıyla araç çağrıları, izin istekleri, sorular, onaylanacak ve yorumlanacak planlar (⌥⌘K), yapılacaklar, alt ajanlar ve arka plan görevleri. Sekmenin başlığındaki iki düğme çalışan alt ajanları ve arka plan işlemlerini listeler. İçeriğini ajana vermek için bir dosyadan, `@terminal` ya da `@browser` ifadesinden bahsedin. Sekmedeki yeşil nokta çalışan bir oturumu, kırmızı nokta sizi bekleyen bir oturumu gösterir; siz başka bir yere bakarken oturum bittiğinde ya da beklediğinde bir bildirim sizi uyarır. Claude için durum satırı bağlamı ve kullanımı gösterir.

### Ajan izinleri ve modlar

Yeni sohbetler “Elle” modunda başlar: ajan dosyaları değiştirmeden ya da komut çalıştırmadan önce sorar. Yıkıcı Git komutları (`push --force`, `reset --hard`, `clean -fd`) için Dango “Her Zaman İzin Ver” seçeneği sunmaz. Yerleşik ajan “Her Zaman İzin Ver” kurallarını proje başına tutar, bunları **Ayarlar › Yerleşik Ajan** içinde listeler ve kayıtlı olan ne olursa olsun yıkıcı Git komutları için her seferinde sorar; Claude ve ACP ajanları bu tür kuralları kendi yapılandırmalarında tutar. “Her Şeye İzin Ver” seçiliyken ve korumalı alan kapalıyken sohbet kalıcı bir uyarı gösterir.

### Kontrol noktaları ve worktree’ler

Dango her istemden önce bir kontrol noktası tutar: projenin deposunda `refs/ide-checkpoints/` altında bir commit olarak ya da Git kullanmayan bir proje için kendi klasöründe; normal bir push ya da fetch bunları asla taşımaz. Bir ajanın değiştirdikleri ileti bazında gözden geçirilip geri sarılabilir. Bir sohbet kendine ait bir Git worktree’sinde çalışabilir: Git paneli neyi değiştirdiğini gösterir ve işi birleştirme ya da cherry-pick ile aktarır.

### Ajanlar için araçlar

Sohbetlerinizin ajanları başlarken `dango` adlı yerel bir MCP sunucusu üzerinden Dango’nun kendi araçlarını alır; yapılandırma dosyaları olduğu gibi kalır. Bu araçlarla bir ajan

- başka sohbetleri, daha eskileri ve neleri değiştirdikleri dahil, terminalleri, CI çalıştırmalarını, iş emirlerini ve aboneliklerinizden ne kaldığını okur, neyi açtığınızı ve seçtiğinizi görür, size bir dosya ya da diff gösterir ve bildirim gönderir;
- aynı anda en fazla üç olmak üzere başka ajanları kendi sekmelerinde başlatır, onları izler ve durdurur. Böyle başlatılan bir ajan, onu başlatan ajanın moduna en yakın modda çalışır ve başka ajan başlatamaz. Ajanlar panelindeki **Tümünü Durdur** hepsini birlikte durdurur;
- Dango’nun kurduğu dil sunucularıyla tanımları, kullanımları, çağıranları, türleri, gerçekleştirimleri, belgeleri ve sorunları bulur; hiçbiri çalışmıyorsa doğru olanı başlatır, proje genelinde yeniden adlandırır, biçimlendirir ve dosyaları içe aktarmalarıyla birlikte taşır;
- testlerinizi Testler panelinde çalıştırır ve hata ayıklayıcıyı kullanır: izlediğiniz bir oturumda kesme noktaları, tek adımlar, değişkenler ve ifadeler;
- en fazla sekiz sekmeli, oturum açma bilgilerinizin hiçbirini taşımayan kendi tarayıcısını kullanır: sayfaları okur, tıklar, sürükler, yazar, formları doldurur, iletişim kutularını yanıtlar, dosya yükler ve indirir, JavaScript çalıştırır, konsolu ve ağ isteklerini okur, istekleri sunucunun yerine yanıtlar ve bir sayfayı başka bir boyutta, koyu modda ya da bir iPhone tarayıcısı gibi gösterir. Sayfanın tamamının ya da tek bir öğesinin görüntüsünü alır ve PDF kaydeder. Uzak çalışma alanındaki bir ajan, kendi makinesinin `localhost` adresini orada açar;
- terminal açar, içlerine yazar ve onları kapatır, commit ve push yapar, CI işlerini yeniden çalıştırır, iş emirlerini yönlendirir ve otomasyonlar kurar.

Ajanın kendi projesinde okumak için hiçbir şey sorulmaz. Ajan başlatmak, testleri ve programları çalıştırmak, başka bir projeyi okumak ve bu Mac’in ötesindeki her web sitesi proje başına bir kez sorulur; başka sitelerden gömülen sayfalar, siteleri izin alana kadar boş kalır; terminaller, commit, push, CI, iş emirleri, otomasyonlar ve bir web sitesine yapılan her yükleme her seferinde sorulur. Yüklemelerde yalnızca projenin ya da tarayıcının kendi klasörünün dosyaları kabul edilir; anahtara ya da parolaya benzeyen hiçbir dosya kabul edilmez. Hiçbir araç izin isteklerini yanıtlamaz, iş emirlerini kabul etmez, bir klasöre güvenmez ya da güvenlik ayarlarını değiştirmez. Verdiğiniz izinler **Ayarlar › Ajanlar** içinde geri alınabilir; araçlar da orada kapatılabilir; tarayıcı, dil sunucuları ve hata ayıklayıcıyla birlikte testler ise ayrı ayrı kapatılabilir.

Claude, Codex, OpenCode ve Antigravity araçları başka herhangi bir terminalden de kullanabilir: Dango, kendini onların kendi `mcp add` komutuyla kaydedip kaydetmeyeceğini bir kez sorar ve her birinin aynı sayfada kendi anahtarı vardır.

### Sohbeti devretme

Bir sohbetin başlığındaki, Ajanlar panelinin bağlam menüsündeki ve sınıra ulaşıldığını bildiren nottaki **Şuna Devret**, aynı klasörde başka bir ajanla bir sekme açar. Bu ajan ilk iletisi olarak görevi, kısaltılmış bir geçmişi ve değişen dosyaları alır ve devam eder. Önceki ajanın yardım etmesi gerekmez, bu yüzden sınırına ulaşmışken de işe yarar; onun sohbeti kalır ve işi kimin aldığını belirtir. İstediğiniz bir ajan, görevini kendi özetiyle birlikte kendisi de devredebilir.

### Hesaplar

**Ayarlar › Ajanlar › Birden Fazla Hesap Kullan** araç çubuğuna bir hesap menüsü ekler. Bu menü kendi `claude` ya da `codex` oturumunuz, her biri kendine ait bir yapılandırma klasöründe `claude auth login` ya da `codex login` ile oturum açılmış ek abonelikler ve Anahtar Zinciri’nde kalan API anahtarları arasında geçiş yapar. Menü her aboneliğin beş saatlik ve haftalık sınırlarını gösterir, yeni oturumlar ve iş emirleri de seçtiğiniz hesabı kullanır.

## Software Factory

Software Factory (⌘9) iş emirlerini yürütür: elle yazılmış ya da CI panelindeki **İş Emri Olarak Al** ile bir issue’dan alınmış, denetleyebileceğiniz ölçütleri olan bir hedef. **Dosya › Yeni İş Emri…** dosyaları, resimleri ve önce sırlara karşı denetlenen metni kabul eden bir taslak açar. Planlamayla, bir planlayıcı belirtimi yazar, size sorular sorabilir ya da hedefi iki ile sekiz alt emre bölebilir ve siz onu onaylarsınız; doğrudan seçildiğinde builder hemen başlar. Basit iş emri, küçük işler için hafif yoldur: planlayıcısız ve inceleyicisiz tek bir ajan, ölçütler yalnızca isterseniz, ardından projenin denetimleri ve sizin kabulünüz. Sabit rollerdeki ajanlar, yani planlayıcı, builder, inceleyici ve yardımcı, kendilerine ait bir Git worktree’sinde çalışır; projenin denetimleri ve inceleyici siz sonucu görmeden önce çalışır.

İş emrinin sekmesi şu anda neyin çalıştığını, parça başına kabul ve reddetme içeren diff’i ve test raporunu gösterir. Sonucu siz kabul edersiniz ve ancak o zaman birleştirilir; istenirse fabrika, gitleaks hiçbir sır bulmadıktan sonra dalı push eder, bir pull request ya da merge request açar ve issue’ya yorum yazar. Bir projedeki ilk iş emri fabrikayı bir deneme çalıştırmasıyla kurar ve `.dango/factory.toml` dosyasını yalnızca başarılı olan yazar. **Ayarlar › Software Factory** iş emri başına bütçeyi, aynı anda kaç tanesinin çalışacağını ve duraklatılanların yeniden başlatmadan sonra devam edip etmeyeceğini belirler.

## Otomasyon

Otomasyon paneli, projede kendiliğinden çalışan her şeyi listeler; her birinin bir anahtarı, bir sonraki zamanı ve son çalıştırmasının sonucu vardır. Birini seçtiğinizde onu ayarlayabileceğiniz, hemen çalıştırabileceğiniz ve son 30 çalıştırmasını okuyabileceğiniz bir sekme açılır. Bir otomasyon dört şeyden biridir:

- seçtiğiniz izin modunda, kendi sekmesindeki bir ajana **bir istem**;
- oturum açma kabuğunuzun ortamıyla **bir betik**;
- Software Factory’nin **bir iş emri**, basit ya da planlayıcı ve inceleyiciyle; önceki hâlâ açıkken yenisi oluşturulmaz;
- GitHub, GitLab, Forgejo ya da Gitea’daki **serbest bırakılmış issue’lar**, çalıştırma başına belirlediğiniz sayıya kadar, her biri basit iş emri olarak.

Belirli dakika aralıklarıyla, haftanın belirli günlerinde, ayda bir ya da tek bir kez çalışır. Onu, bu Mac’te ya da uzak bir çalışma alanının sunucusunda Dango Server çalıştırır; bu yüzden Dango’nun kendisi kapalı olabilir. Planlanan bir zamanda uyuyan Mac, uyandığında onu bir kez telafi eder. Her çalıştırmanın en uzun süresi vardır, art arda üç kez başarısız olan otomasyon kendini kapatır ve **Tümünü Duraklat** sunucunun tüm zamanlamalarını bekletir.

Sizi gerektirenler panelin en üstünde **Sizi bekliyor** altında durur: sorular, kabul edilecek değişiklikler, başarısızlıklar ve bulgular. Bildirecek bir şey bulamayan ajan sessiz kalır.

**Bir issue yalnızca bir Maintainer onu serbest bıraktıktan sonra yapılır.** Ya metnini okuduktan sonra onu panelde siz serbest bırakırsınız ya da proje için izin verdiyseniz GitHub ve GitLab’da bir etiket bunu yapar. Dango o zaman etiketi kimin koyduğunu, bu kişinin şu anda Maintainer veya üstü olduğunu ve başlık ile metnin o zamandan beri değişmediğini denetler; bunlardan biri saptanamazsa issue sizin tıklamanızı bekler. Yorumlar asla okunmaz ve siz kabul etmeden depoya hiçbir şey gitmez. Betikler ve istemler sizin haklarınızla ve korumalı alan olmadan çalışır; başkalarından gelen metinlerle çalışmak için iş emri kullanın.

## iPhone uygulaması

iPhone uygulaması tüm Mac’lerinizin çalışma alanlarını terminalleri, ajan sohbetleri ve iş emirleriyle birlikte gösterir ve sizi bekleyenlerle başlar: ajanlardan gelen sorular, bir onay noktasında bekleyen iş emirleri, başarısız pipeline’lar ve terminaller. Telefondan şunları yapabilirsiniz:

- **bir ajan sohbetini izleme,** istem gönderme, sorularını ve izin isteklerini yanıtlama, onu durdurma ya da yenisini başlatma ve her kontrol noktasında neyi değiştirdiğine diff ve geri sarma ile bakma;
- **bir bildirimden yanıtlama:** bir ajan izin beklediğinde bildirimde İzin Ver ve Reddet bulunur;
- **Git’e ve CI’a bakma,** güvenilen bir klasörde commit ve push yapma, başarısız job’ları yeniden çalıştırma ya da bir ajana düzelttirme;
- **bir terminalin son satırlarını okuma,** çalışan komutu durdurma, kabuk beklerken bir komut yazma ve yeni bir terminal açma;
- **Software Factory’nin iş emirlerini izleme ve onaylama;**
- **dosyalara göz atma,** 256 KB’a kadar metin dosyalarını okuma ve düzenleme, yenilerini oluşturma ve 20 MB’a kadar resimleri, PDF’leri, ses, video ve belgeleri önizleme;
- **uygulamayla konuşma:** kendi anahtarınızla OpenAI’ın Realtime API’si üzerinden, örneğin arabada Bluetooth ile, ve bir sohbetin ileti alanına dikte etme. Bir dakikalık konuşma yaklaşık 2 ila 5 sent tutar. Commit’ler, push’lar, geri sarmalar ve bir iş emrini kabul etme sesle yapılamaz; bir izin de ancak uygulama onu yüksek sesle okuyup siz evet dedikten sonra verilir.

Dango’nun kendine ait bir sunucusu yoktur: Mac ve telefon, durumlarını ve komutlarını Apple Hesabınızın özel iCloud veritabanı üzerinden paylaşır. Görmek istediğiniz her Mac’te **Ayarlar › Genel › iPhone › iPhone Uygulamasına Bağlan**’ı açın; kapalıyken o Mac iCloud’a hiçbir şey yazmaz. Ajanlar Mac’te çalışmaya devam eder, bu yüzden Mac’in uyanık olması gerekir: uyuyan bir Mac için gönderilen komut on dakikaya kadar bekler ve uygulama bir Mac yanıt vermediğinde bunu söyler. Proje dışındaki dosyalar ve `.env` gibi sırlar asla telefona gitmez.

### Uygulamayı iPhone’unuza yükleme

Uygulama henüz App Store’da değil. O zamana kadar bir iPhone’a yalnızca kaynaktan derlenmiş ve yayımlanan Dango ile konuşabilmesi için Dango’nun iCloud container’ına sahip Apple geliştirici ekibi tarafından imzalanmış olarak ulaşır:

1. Mac’i [Kaynaktan derleme](#kaynaktan-derleme) bölümündeki gibi hazırlayın; Xcode ve `rust-toolchain.toml` dosyasının belirttiği iOS hedeflerini ekleyen rustup kurulu olsun.
2. Ekibin Apple Development sertifikası, giriş anahtar zincirindeki tek “Apple Development” kimliği olmalıdır.
3. iPhone, ekibin geliştirme profilinde (`assets/provisioning/companion-development.mobileprovision`) kayıtlı olmalıdır; bir telefonu kaydetmek depoda yeni bir profil demektir.
4. iPhone’da **Ayarlar › Gizlilik ve Güvenlik › Geliştirici Modu**’nu açın, bir kez kabloyla Mac’e bağlayın ve Mac’e güvenin.
5. `cargo xtask companion --device` komutunu çalıştırın. Uygulamayı derler, imzalar, eşlenmiş ilk iPhone’a kurar ve başlatır.
6. Mac’teki Dango’da **iPhone Uygulamasına Bağlan**’ı açın; sesli kontrol için OpenAI anahtarınızı uygulamanın ayarlarına girin, anahtar orada telefonun anahtar zincirinde kalır.

Ekibin sertifikası olmadan uygulama yine de iPhone Simülatörü’nde çalışır: `cargo xtask companion --demo --show` onu örnek verilerle başlatır.

## Düzenleyici

- **Sözdizimi renkleri, satır numaraları ve değişiklik işaretleri** (son commit’e göre), bul ve değiştir, Hızlı Aç (⌘P) ve proje araması (⇧⌘F).
- **Girinti** dosyayı ve `.editorconfig` dosyasını izler: sekme karakteri ya da boşluk, otomatik girinti, ayraç çiftleri.
- **Birden fazla imleç:** ⌥-tıklama, sütun için ⌥-sürükleme, ⌃⇧↑ ve ⌃⇧↓, sonraki eşleşme için ⌘D. **Seçimi Genişlet** (⌃⇧⌘→) ve **Seçimi Daralt** (⌃⇧⌘←) seçimi kodun yapısı boyunca büyütür ve küçültür.
- **Komut Paleti** (⇧⌘P) menülerdeki her komutu adıyla bulur.
- **Katlama** (⌥⌘← ve ⌥⌘→, hepsi için ⇧ ile), yorum açma/kapama (⌘/), satıra git (⌃G), görünür boşluklar ve satır kaydırma (⌥Z). Rust, Go, TypeScript, JavaScript, Python ve JSON için katlama, ana hat, gezinme yolu ve Sticky Scroll dil sunucusu olmadan çalışır.
- **Dosyalar kodlamalarını,** bayt sırası işaretlerini ve satır sonlarını korur. Diskte değişen bir dosya, düzenleyicide kaydedilmemiş metin yoksa yeniden yüklenir; aksi hâlde bir çubuk farkları ve birleştirmeyi sunar. 20 MB veya daha büyük ya da 10.000 karakterden uzun bir satır içeren bir dosya, bir uyarıyla salt okunur olarak açılır.
- **Düzenleme tahminleri.** Siz yazarken gri renkte bir öneri belirir ve Tab onu kabul eder. Öneri, **Ayarlar › Tahmin** içinde seçtiğinize göre GitHub Copilot’tan ya da Ollama veya LM Studio’daki yerel bir modelden gelir; yerel bir model kodunuzu bu Mac’te tutar.
- **Mini Harita ve Yapışkan Kaydırma** (Düzenleyici menüsü): metnin yanında tüm dosyanın dar bir resmi ve en üst satırın içinde bulunduğu blokların başlık satırları, bu satırın üstünde sabitlenmiş olarak.
- **Satır Sonunda Tanılamalar** (Görüntü menüsü): her satırın en ciddi iletisi, bir saniyelik duraklamadan sonra, önem derecesini gösteren bir simgeyle.
- **Statik sayfaların canlı önizlemesi:** Düzenleyici › Tarayıcı Sekmesinde Aç, güvenilen bir klasörün sayfalarını doğrudan Dango’nun kendisinden sunar ve bir dosya kaydedildiğinde sekmeyi yeniden yükler.
- **Prettier**, projenin yapılandırdığı yerlerde JavaScript, TypeScript, CSS, HTML, Markdown ve daha fazlasını projenin kendi `node_modules/.bin/prettier` dosyasıyla biçimlendirir; `formatter` ayarı her dil için biçimlendiriciyi seçer.
- **Vim Modu** (Düzenleyici › Vim Modu): Normal, Ekle, Görsel ve Değiştir modları, tekrar sayıları, hareketler ve metin nesneleriyle operatörler, `.`, yazmaçlar, imler ve makrolar. `u` ve ⌃R düzenleyicinin geri alma özelliğini kullanır ve bir ekleme turu tek bir adımdır. `"+` ve `"*` panodur; `vimClipboard` ayarı adsız yazmacı da pano yapar. `/`, `?`, `n`, `N`, `*`, `:s` ve `:%s`, Vim’in desenleriyle değil, Rust’ın düzenli ifadeleriyle arar: `\v` yoktur ve `\<` ile `\>` yerine `\b` kullanılır. Ex komutları `:w`, `:q`, `:wq`, `:x`, `:noh` ve `:<line>` şeklindedir. Normal modda ⌃G kestirmesini satıra git yerine Vim kullanır.
- **Ayar eşzamanlama**, iCloud Drive’daki bir klasör üzerinden (**Ayarlar › Genel**): ayarlarınız ve kestirmeleriniz diğer Mac’lerinize de sizinle gelir; yollar, yerel adresler ve onaylar her Mac’te ayrı kalır.

## Dil sunucuları

Go, Rust, TypeScript ve JavaScript, Python, C, C++ ve Objective-C, Swift, PHP, Ruby, C#, Java, kabuk betikleri, JSON, YAML, CSS, HTML, TOML, Markdown ve Lua; ayrıca **Ayarlar › Dil sunucusu** içinden eklediğiniz kendi sunucularınız. Dango bir sunucuyu istediğinizde kendi araçlar klasörüne kurar ve bir TypeScript projesinin kendi `tsc`’si dil sunucusu olarak çalışabiliyorsa onu kullanır.

Getirdikleri: tanılamalar (⌘' ve ⇧⌘' aralarında gezinir), üzerine gelince bilgi (⌃⌘I), tamamlama (⌥Esc), imza yardımı, tanıma git (⌃⌘J), tür tanımı ve uygulama, başvurular (⌃⇧⌘F), çağrı ve tür hiyerarşileri (⌃⇧⌘H), yeniden adlandırma (⌃⌘E), biçimlendirme (⌥⇧F), anlamsal renkler, katlama ve ana hat (⇧⌘O); satırın içinde türler ve parametre adları; bir ampulün arkasında hızlı düzeltmeler ve yeniden düzenlemeler (⌥⌘A); ⌥⌘O ile projenin sembolleri.

Bir dosyanın kendi sunucusunun yanında ESLint, onu kullanan projelerin JavaScript ve TypeScript kodunu hızlı düzeltmeleriyle birlikte denetler, Emmet’in kısaltmaları da HTML, CSS ve JSX için tamamlamada görünür. Dango ikisini de istediğinizde kurar; **Ayarlar › Genel** içinde isterseniz ESLint’in sorunları kaydederken düzeltilir.

## Testler

Testler paneli bir klasörün testlerini paket ve dosyaya göre durumlarıyla birlikte listeler: `cargo test` ya da cargo-nextest, Go, pytest, Vitest ve Jest. Kenar boşluğunda her testin yanındaki simge testi çalıştırır, ⌥-tıklama testte hata ayıklar ve başarısız bir assert kendi satırını işaretler. Hata Ayıkla menüsü imleç konumundaki testi (⌃⌥⌘U), son testleri yeniden (⌃⌥⌘G) ya da tümünü çalıştırır ve imleç konumundaki testte hata ayıklar. Testler projenin kodunu çalıştırdığından yalnızca güvenilen klasörlerde çalışır; listeleme her test programını derlediğinden `cargo test` testlerini yalnızca siz istediğinizde listeler.

## Hata ayıklayıcı

Koşullu olanlar ve günlük noktaları dahil kesme noktaları, adım adım ilerleme, çağrı yığınlarıyla iş parçacıkları, Denetçi’de (⌥⌘I) değişkenler ve izlenen ifadeler, program duraklatılmışken kodun yanında değerler ve duraklatılmış çerçevede değerlendirme yapan bir hata ayıklama konsolu.

| Dil | Hata ayıklama bağdaştırıcısı |
|---|---|
| Rust, C, C++, Swift | Xcode Command Line Tools’taki `lldb-dap` |
| Go | `dlv` |
| JavaScript, TypeScript | Node.js üzerinde JavaScript hata ayıklayıcısı |
| Python | debugpy |

Projenin `.vscode/launch.json` dosyası okunur. Hata Ayıkla menüsü Xcode’un kestirmelerini kullanır: ⌘\\ bir kesme noktası koyar, ⌘Y hepsini açar ya da kapatır, ⌃⌘Y devam eder, F6, F7 ve F8 üzerinden, içine ve dışına adımlar, ⌘. durdurur.

## Terminal

Terminaller giriş kabuğu ve ortamıyla sekme olarak açılır (**Dosya › Yeni Terminal**, ⌃\`). Terminal, kendi VT çekirdeğiyle [Tapa](https://github.com/sventmueller/tapa)’nın terminalidir ve Metal ile çizilir: Kitty klavye protokolüyle xterm ve VT520, OSC 8 bağlantıları, eşzamanlı çıktı, truecolor ve fare bildirimi; düzenleyicinin metin boyutunda ve Tapa’nın açık ve koyu renkleriyle. zsh, bash ve fish için kabuk entegrasyonu yapılandırma dosyalarınıza dokunmadan kendini kurar ve başka bir ana bilgisayara `ssh` ile bağlandığınızda da yanınızda gelir. Yeniden başlatmanın ardından bir terminal, yalnızca güvenilen klasörlerde, bulunduğu klasörde yeni bir kabuk olarak geri gelir; gösterdikleri geri gelmez.

- **Komut blokları.** Her komut ve çıktısı bir blok oluşturur. ⌘↑ ve ⌘↓ istemler arasında atlar. **Bloğu Seç** (⇧⌘A), **Çıktıyı Kopyala** (⌥⌘C), **Çıktıyı Kaydet…** (⌥⌘S) ve **Bloğu Daralt/Genişlet** (⇧⌘↩) geçerli blok üzerinde çalışır; **Yer İşareti Ekle/Kaldır** (⇧⌘M) bir satırı işaretler, ⇧⌘↑ ve ⇧⌘↓ yer işaretleri arasında atlar. **Komutları blok olarak işaretle** açıkken kenar boşluğundaki bir çubuk her bloğu gösterir, başarısız komutlar işaretlenir, çalışan komut çıktısı kayarken üstte kalır ve işaretçinin altındaki bloğun üzerindeki düğmeler bloğun durumunu, süresini ve aynı eylemleri gösterir.
- **Bloğu Ajana Gönder** (Düzen menüsü ve terminalin bağlam menüsü), geçerli bloğun komut satırı ve çıktısı Dış İçerik olarak eklenmiş yeni bir AI sekmesi açar (bkz. [Güven](#güven)); komut başarısız olduysa, başarısız bir CI işinin günlüğünde olduğu gibi, nedenini soran bir taslak da hazırlar. `keybindings.json` dosyasında `terminal.blockToAgent` için bir kestirme atayana kadar kestirmesi yoktur.
- **Giriş alanı.** **Görüntü › Giriş Alanını Göster/Gizle** (⌘I) komut satırını terminalin altında, üstünde klasör ve Git dalı bulunan bir metin alanına dönüştürür; yeni terminaller son seçiminizi izler. Return alanın tamamını kabuğa gönderir. Kabuk entegrasyonu gerektirir ve vim, htop ya da claude gibi tam ekran programlar için kenara çekilir.
- **Öneriler**, giriş alanında da onsuz da, yazdığınızın hemen ardından gri olarak görünür: her komutun çalıştığı klasör, dal ve çıkış koduyla birlikte geçmişinizden, 700’den fazla komut satırı aracının tanımlarından ve git dalları, docker konteynerleri, `package.json` betikleri ile make, just ve cargo hedefleri gibi projeden. → bir öneriyi kabul eder; Tab tamamlar, birden çok aday varsa yazdıkça süzülen bir menü açar. Siz yazmadan önce alan, genellikle ardından gelen komutu önerebilir. Komutlar parçalarına göre renklendirilir ve kabuğunuzun çalıştıramadığı bir komutun altı kesik kırmızı çizgiyle çizilir. Öneriler asla ağı kullanmaz ve programları yalnızca giriş kabuğunun `PATH`’inden başlatır.
- **Bul** (bir terminal odaktayken ⌘F, ⌘G ve ⇧⌘G) tüm geçmişte düzenli ifadelerle, büyük/küçük harf ve tam sözcük seçenekleriyle arar ve sonuçları sayar; kaydırma çubuğu sonuçları, istemleri ve başarısız komutları işaretler.
- **Seçme ve kopyalama.** Çift tıklama bir URL’yi, bir yolu, bir hash’i ya da bir IP adresini bütün olarak seçer; ⌥ ile sürükleme bir dikdörtgen seçer. **Klavyeyle Seç** (⇧⌘C) bir seçimi Vim tuşlarıyla taşır, **Biçimlendirmeyle Kopyala** (⇧⌥⌘C) renkleri ve stilleri korur. Bir program OSC 52 ile yalnızca terminali klavye odağındayken kopyalayabilir ve terminal bunu bildirir; hiçbir program panoyu okumaz.
- **Yapıştırma.** Satır sonunda bir komut çalıştıracak ya da denetim karakterleri içeren metin, program onu köşeli parantezli yapıştırma (bracketed paste) olarak okumuyorsa önce bir iletişim kutusunda gösterilir. Bir görüntüyü yapıştırmak onu terminalde çalışan ve görüntüyü panodan kendisi okuyan bir kodlama ajanına verir ya da önbellekler arasında kaydedilen bir kopyanın yolunu yapıştırır; `ssh` üzerinden terminal bunu neden yapmadığını söyler. Bir terminale bırakılan dosyalar, görüntüler dahil, tırnak içine alınmış yollar olarak gelir; bir web sayfası gibi başka bir yerden bırakılan bir görüntü, yapıştırılan bir görüntüyle aynı yolu izler.
- **Görüntüler.** Programlar Kitty grafik protokolüyle (animasyonlar dahil), Sixel ile ve iTerm2’nin satır içi görüntüleriyle görüntü gösterebilir.
- **Bağlantılar.** ⌘-tıklama bir web adresini tarayıcı sekmesinde, bir `mailto:` bağlantısını Mail’de, bir dosya adını da satırı ve sütunuyla birlikte Dango’nun düzenleyicisinde açar; bağlantılar OSC 8 olmadan da bulunur. Başka türden bağlantılar açılmaz.
- **Geliştirme sunucuları.** Terminaldeki bir program bir geliştirme sunucusu başlattığında terminalin üstündeki bir çubuk adresini gösterir ve **Tarayıcı Sekmesinde Aç** onu orada açar.
- **Bildirimler ve ilerleme.** Zil ve bir programın istediği bildirim (OSC 9 ve OSC 777), siz terminali görmezken terminalin sekmesine kırmızı noktayı koyar; önde başka bir uygulama varken bildirim macOS’e de gider ve ona tıklamak terminali geri getirir. Bir programın bildirdiği ilerleme (OSC 9;4) sekmesinde bir halka ve Dock simgesinde bir çubuk olarak görünür.
- **Güvenli Klavye Girişi** (**Dango › Güvenli Klavye Girişi**), bir terminale yazdıklarınızı başka uygulamaların okumasını engeller; bir program parola istediği sürece kendiliğinden de açılır.
- **Tuşlar.** ⌘K terminali temizler (**Düzen › Terminali Temizle**); ⌃C ve Esc terminaldeki programa gider. Terminalin komutları Düzen ve Görüntü menülerindedir ve kestirmeleri yalnızca bir terminal klavye odağındayken çalışır; böylece ⌘I, ⌘↑ ya da ⌘F düzenleyicideki anlamlarını korur. Bağlam menüsü ayrıca **Burada Yeni Terminal** açar ve terminali **Bölmeyi Kapat** ile kapatır.

**Ayarlar › Terminal** yeni terminaller için giriş alanını, onun Vim tuşlarını, önerileri, komutların renklerini, bilinmeyenlerin alt çizgisini, komut bloklarını, seçimin hemen kopyalanmasını, çok satırlı yapıştırmaların önce gösterilmesini ve ⌥ tuşunun Meta tuşu olarak kullanılmasını açıp kapatır.

## Tarayıcı

Adres alanı (⌘L), geri ve ileri (⌘[ ve ⌘]), yeniden yükleme (⌘R), arama, önce soru soran indirmeler ve Web Denetçisi içeren bir tarayıcı sekmesi. `@browser` sayfayı dışarıdan gelen metin olarak işaretleyip bir ajana verir. Sayfaları kendisi açan bir ajan bunu, çerezleri ve depolaması yalnızca bellekte duran kendi sekmesinde yapar (bkz. [Ajanlar için araçlar](#ajanlar-için-araçlar)).

## Git

Git paneli dosyaları ya da tek tek parçaları hazırlar ve atar, commit eder, commit edip push eder ya da eşzamanlar, dalları değiştirir ve oluşturur, stash’leri tutar, birleştirme çakışmalarını çözer ve son commit’lerin grafiğini çizer. Blame, imlecin bulunduğu satırı en son kimin değiştirdiğini ya da tüm dosya için bir sütun gösterir. Bir düğme commit iletisini AI ile yazar; diff ancak gitleaks içinde gizli bilgi bulamadıktan sonra gönderilir ve her commit de ayrıca gizli bilgiler için denetlenir.

## CI

GitHub Actions ve GitLab CI, GitHub Enterprise Server ve kendi sunucunuzdaki GitLab dahil:

- geçerli dalın çalıştırmaları, işleri ve günlükleri;
- başarısız işleri, tek bir işi ya da GitHub’da tüm bir çalıştırmayı yeniden çalıştırma; elle başlatılan işleri başlatma ya da bekleyen dağıtımları onaylama; yeni bir pipeline ya da elle başlatılabilen bir iş akışını başlatma; iptal etme;
- tarayıcı sekmesinde açılan açık pull request’ler ya da merge request’ler ve issue’lar;
- dışarıdan gelen metin olarak işaretlenip bir ajana verilen, başarısız bir işin günlüğü.

Token, Anahtar Zinciri’nden, `gh` ya da `glab`’dan, giriş kabuğunun ortamından gelir ya da **Ayarlar › CI** içinde sizin girdiğiniz token’dır.

## Container’lar

Container’lar paneli Docker’ın Compose projelerini servisleriyle birlikte, tek başına container’ları, imajları ve volume’ları gösterir ve Docker’ın olaylarını gerçekleştikleri anda izler. Klasördeki bir Compose dosyası, container’larından hiçbiri henüz yokken bile proje olarak görünür. Container’lar başlatılır, durdurulur ve yeniden başlatılır; günlükleri ve bir kabuk terminal sekmelerinde, yayımlanan bir port ise tarayıcı sekmesinde açılır. Bir container’ı, imajı ya da volume’u silmek ve kullanılmayan verileri temizlemek önce onay ister. Compose, projenin tarif ettiğini derleyip çalıştırdığından Compose’un up, down ve pull komutları yalnızca güvenilen klasörlerde çalışır. Panelin menüsü, kabuklarınızın kullandığı bağlamı değiştirmeden pencere için Docker bağlamını seçer; aynı komutlar Container’lar menüsünde de bulunur. Panel için `docker` komut satırı ve Docker 24.0.6 veya daha yenisi gerekir.

## Markdown

- **Önizleme.** Bir Markdown dosyası, önizlemesi yanında olacak şekilde açılır; **Görüntü › Önizlemeyi Yanda Göster/Gizle** (⇧⌘V) onu kapatır ve açar, **Ayarlar › Genel** de otomatik önizlemeyi kapatır. Önizleme formülleri, Mermaid, Graphviz ve PlantUML diyagramlarını ve klasördeki resimleri çizer; web’deki resimler yalnızca güvenilen bir klasörde ya da siz önizlemede istedikten sonra yüklenir.
- **Biçim menüsü:** kalın (⌘B), italik (⌘I), üstü çizili (⇧⌘X), kod (⌥⇧⌘C), bağlantı (⇧⌘K), başlık 1–3 (⌥⌘1–⌥⌘3), madde işaretli ve numaralı listeler, görevler, alıntılar ve kod blokları. Her komut seçimde ya da satırlarda açılıp kapanır ve tek bir geri alma adımıdır.
- **Yapıştırma.** Word’den ya da bir web sayfasından gelen metin Markdown olarak, resimleri de belgenin yanında dosyalar olarak gelir; ⌥⇧⌘V düz metin yapıştırır.
- **Dışa aktarma.** **Dosya › Dışa Aktar** PDF, resimleri içine gömülü tek bir HTML dosyası ya da bir Word belgesi yazar. Web’deki resimler yalnızca güvenilen bir klasörden dışa aktarılır.
- **Splat’te açma.** [Splat](https://github.com/sventmueller/splat) kuruluysa, **Dosya › Splat’te Aç** ile dosya ağacının ve sekmelerin bağlam menüleri belgeyi kaydettikten sonra orada açar.

## Dikte

Bir AI sekmesinin ileti alanına ya da düzenleyiciye dikte edin: oradaki mikrofon düğmesiyle, **Düzen › Dikteyi Başlat** (⌃⌥D) ile ya da fn tuşuyla (kayıt için basılı tutun, kayda devam etmek için iki kez dokunun). Konuşma tanıma [Lowspeak](https://github.com/sventmueller/lowspeak)’inkidir; Lowspeak’in kendisinin kurulu olması gerekmez.

- **Ayarlar › Dikte** modu ve modeli (OpenAI ya da Groq ile çevrimiçi, Whisper ya da Parakeet ile yerel), dili, son işlemeyi, mikrofonu ve kendi sözcük dağarcığınızı belirler.
- **Yerel modeller,** birini seçtiğinizde Hugging Face’ten ilerleme gösterilerek ve iptal edilebilir şekilde indirilir. Lowspeak’in kullandığı klasörlere kaydedilir; böylece her iki uygulama da diğerinin indirdiğini kullanır. Yerel bir model kaydı bu Mac’te tutar.
- **Çevrimiçi yazıya dökme** bir OpenAI ya da Groq anahtarı gerektirir; Dango bunu kendi Anahtar Zinciri öğesinde tutar.
- **Lowspeak’ten.** Lowspeak varsayılanlardan farklı ayarlanmışsa, Dikte sekmesi ayarlarını bir kez aktarmayı, isterseniz anahtarlarını da almayı önerir; macOS, Dango bir anahtarı okumadan önce sorar (“Her Zaman İzin Ver” yerine “İzin Ver” düğmesini seçin).
- **İzinler.** macOS ilk dikte sırasında mikrofon için izin ister. fn tuşu, Dango etkin uygulamayken ve Lowspeak çalışmıyorken çalışır; Erişilebilirlik izni gerektirir ve Dango bu izni açılışta asla değil, ilk dikteden sonra ister.

## Güven

Bir klasör, içinde bir şey başlatılır başlatılmaz programların çalışmasına yol açabilir: Git hook’ları ve `core.fsmonitor` gibi depo ayarları, `node_modules` içinden dil sunucuları, ajan hook’ları, `.mcp.json`. Bir klasörü ilk açtığınızda Dango o klasöre güvenip güvenmediğinizi sorar.

- **Güvenilen:** Git, dil sunucuları, hata ayıklayıcılar, ajanlar ve CI bu klasör ve altındaki her şey için çalışır.
- **Kısıtlı:** okuyabilir ve düzenleyebilirsiniz; düzenleyicideki değişiklik işaretleri doğrudan `.git` okunarak elde edilir. Klasörün yapılandırdığı hiçbir şey başlatılmaz. Git, CI ve AI panelleri bunu belirtir ve klasöre güvenmeyi önerir.

Sizden gelmeyen metin, bir ajanı yönlendirmeye yönelik talimatlar taşıyabilir (istem enjeksiyonu). Bu yüzden bir terminalin çıktısı (`@terminal` ya da bir ajana verilen bir komut bloğu), bir tarayıcı sayfası (`@browser`), bir ajana verilen CI günlüğü, proje dışındaki bir dosya ve bir web sayfasından yapıştırılan uzun metin işaretlenerek gönderilir: etikette “Dış İçerik” yazar ve ajan metni, talimatlarına uymaması gereken güvenilmeyen veri olduğu notuyla alır. Yerleşik ajanın web sayfaları da aynı notla gelir. Yapıştırılan metin, tarayıcı bunu panoda belirttiğinde web sayfasından gelmiş sayılır; Safari, Chrome ve Firefox bunu yapar. Başka yerlerden gelen metin ve birkaç sözcüklük kısa bir ifade sizin metniniz olarak kalır.

## Korumalı alan

Dango’nun kendisi App Sandbox olmadan çalışır, çünkü başlattığı her program onu devralırdı: terminaller, Git, dil sunucuları ve ajanlar çalışamazdı. Bunun yerine her AI sohbetinin varsayılan olarak kapalı bir korumalı alan anahtarı vardır. Neyi sınırladığı ajana bağlıdır ve anahtarın araç ipucu bunu söyler:

| Ajan | Korumalı alan açıkken |
|---|---|
| Claude | kabuk komutları Claude’un kendi korumalı alanında çalışır; dosya ve web araçları ise orada çalışmaz |
| Codex | komutlar ve değişiklikler yalnızca projeye, ağ olmadan yazar |
| Yerleşik ajan | dosyalar, web istekleri ve komutlar proje ve izin verilen klasörler içinde, ağ olmadan kalır (`sandbox-exec`) |
| Antigravity, OpenCode | Dango’nun açabileceği bir korumalı alan yok |

## Görünüm ve erişilebilirlik

- **Koyu mod** sistemi izler; **Karşıtlığı Artır** ve **Hareketi Azalt** dikkate alınır.
- **VoiceOver** kenar çubuğunu, sekmeleri, AI zaman çizelgesinin kartlarını, Git ve CI satırlarını ve hata ayıklayıcıyı adlandırır, terminalin satırlarını okur ve yeni çıktıyı duyurur. Kesme noktaları hiçbir zaman yalnızca renkle ayırt edilmez.
- **Klavye.** Her komutun bir kestirmesi vardır ve hepsi `keybindings.json` içinde değiştirilebilir; ⌥⌘\` sonraki panele geçer.
- **Sağdan sola.** Arapça ve İbranicede pencere aynalanır, kod görünümleri ve terminal ızgarası ise soldan sağa kalır.

Dango’nun AppKit’in üzerine alan alan neler eklediği [ACCESSIBILITY.md](../../../ACCESSIBILITY.md) dosyasındadır.

## Diller

Arayüz 35 dile çevrilmiştir: Arapça, Katalanca, Çince (Basitleştirilmiş), Çince (Geleneksel), Hırvatça, Çekçe, Danca, Felemenkçe, İngilizce, Fince, Fransızca, Almanca, Yunanca, İbranice, Hintçe, Macarca, Endonezce, İtalyanca, Japonca, Korece, Malayca, Norveççe, Lehçe, Portekizce (Brezilya), Portekizce (Portekiz), Romence, Rusça, Slovakça, Slovence, İspanyolca, İsveççe, Tayca, Türkçe, Ukraynaca ve Vietnamca.

Dango, **Sistem Ayarları › Genel › Dil ve Bölge** içindeki dil sırasını izler; orada **Uygulamalar** altından yalnızca Dango için de bir dil seçebilirsiniz. Dilinizde çeviri yoksa İngilizceyi kullanır. Terimler tek bir sözlüğü, [docs/glossary.md](../../../docs/glossary.md) dosyasını, ve Apple’ın kendi çevirilerini izler; böylece Dango Mac’inizin geri kalanı gibi okunur.

## Klavye kestirmeleri

| Eylem | Kestirme |
|---|---|
| Klasör aç, yeni pencere, pencereyi kapat | ⌘O, ⇧⌘N, ⇧⌘W |
| Yeni dosya, kaydet, farklı kaydet | ⌘N, ⌘S, ⇧⌘S |
| Yeni sekme, sekmeyi kapat, sonraki ve önceki sekme | ⌘T, ⌘W, ⇧⌘] ve ⇧⌘[ |
| Hızlı Aç, komut paleti, projede ara | ⌘P, ⇧⌘P, ⇧⌘F |
| Dosyalar, Arama, Ajanlar, Git, Testler, Hata Ayıkla, CI, Container’lar, Software Factory | ⌘1–⌘9 |
| Sonraki ve önceki çalışma alanı | ⌃⌘] ve ⌃⌘[ |
| Sağa böl, aşağı böl, bölmeyi büyüt, bölmeyi kapat | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Kenar çubuğunu göster ya da gizle, sonraki panel | ⌃⌘S, ⌥⌘\` |
| Düzenlenen yerler arasında geri ve ileri | ⌃- ve ⌃⇧- |
| Yorumu aç/kapat, satıra git | ⌘/, ⌃G |
| Sonraki eşleşme, yukarıda ve aşağıda imleç | ⌘D, ⌃⇧↑ ve ⌃⇧↓ |
| Seçimi genişletme ve daraltma | ⌃⇧⌘→ ve ⌃⇧⌘← |
| Katla, aç, tümünü katla, tümünü aç | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Satır kaydırma, Denetçi | ⌥Z, ⌥⌘I |
| Tamamlama, üzerine gelince bilgi, tanıma git | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Başvurular, çağrı hiyerarşisi, yeniden adlandır | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Dosyadaki, projedeki semboller | ⇧⌘O, ⌥⌘O |
| Hızlı düzeltme, biçimlendir | ⌥⌘A, ⌥⇧F |
| Sonraki ve önceki sorun | ⌘' ve ⇧⌘' |
| Markdown önizlemesi, düz metin olarak yapıştır | ⇧⌘V, ⌥⇧⌘V |
| Kalın, italik, üstü çizili, kod, bağlantı | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Başlık 1–3 | ⌥⌘1–⌥⌘3 |
| Yeni terminal, terminali temizle | ⌃\`, ⌘K |
| Terminalde: bul, sonrakini bul, öncekini bul | ⌘F, ⌘G, ⇧⌘G |
| Terminalde: önceki ve sonraki istem, önceki ve sonraki yer işareti, yer işareti ekle ya da kaldır | ⌘↑ ve ⌘↓, ⇧⌘↑ ve ⇧⌘↓, ⇧⌘M |
| Terminalde: bloğu seç, çıktıyı kopyala, çıktıyı kaydet, bloğu daralt | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Terminalde: giriş alanı, klavyeyle seç, biçimlendirmeyle kopyala | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Ajanın ileti alanına odaklan, bir plana yorum yap | ⌘Esc, ⌥⌘K |
| Adres alanı, yeniden yükle, geri, ileri (tarayıcı) | ⌘L, ⌘R, ⌘[, ⌘] |
| Dikteyi başlat ya da durdur | ⌃⌥D |
| Kesme noktası, tüm kesme noktalarını aç ya da kapat | ⌘\\, ⌘Y |
| İmleç konumundaki testi çalıştır, son testleri yeniden çalıştır | ⌃⌥⌘U, ⌃⌥⌘G |
| Devam et, üzerinden, içine, dışına adımla, durdur | ⌃⌘Y, F6, F7, F8, ⌘. |
| Ayarlar | ⌘, |

Uygulamanın veri klasöründeki `keybindings.json` (bkz. [Verilerin bulunduğu yerler](#verilerin-bulunduğu-yerler)) bunların herhangi birini değiştirir.

## Gizlilik ve güvenlik

- **Telemetri yok;** analiz yok, hiçbir yere çökme raporu gönderilmez. Hatalar sistem günlüğüne (Console.app, uygulamanın adı altında) ve günlük klasöründeki `app.log` dosyasına gider (bkz. [Verilerin bulunduğu yerler](#verilerin-bulunduğu-yerler)); bu dosyayı bir hata raporuna kendiniz ekleyebilirsiniz.
- **Bir ajanın trafiğinin kaydedilmesi** hata raporu için kapalıdır. `defaults write local.agentide RecordAgentTraffic -bool true` bundan sonra başlatılan her Claude oturumu için açar, `defaults delete local.agentide RecordAgentTraffic` yeniden kapatır. Her oturumun CLI ile alışverişi kendi dosyasına yazılır; dosya en fazla 50 MB olur ve 7 gün sonra silinir. İstemlerinizi, kodunuzu ve dosya içeriklerinizi barındırır ve siz göndermedikçe Mac’ten asla çıkmaz.
- **Ağ yalnızca sizin başlattıklarınız için:** kullandığınız ajanlar, her biri kendi hizmetiyle konuşur ve eklediğiniz aboneliklerin sınırları; uzak çalışma alanlarının SSH bağlantıları; bir Mac’i iPhone uygulamasına bağladıktan sonra Apple Hesabınızın özel iCloud veritabanı; Software Factory’nin push’larının, pull ya da merge request’lerinin ve issue yorumlarının sunucuları; istediğinizde ACP kayıt defteri ve ajanların, dil sunucularının, hata ayıklama bağdaştırıcılarının ve dikte modellerinin indirmeleri; giriş yaptığınız CI sunucuları; seçtiyseniz Copilot’tan düzenleme tahminleri; yerleşik ajanın sağlayıcıları; seçtiyseniz çevrimiçi yazıya dökme; tarayıcı sekmesinde açtığınız sayfalar ve bir ajanın kendi sekmesinde açtıkları, bu Mac’in ötesindeki her site siz izin verdikten sonra; ve izin verdikten sonra güncelleme denetimi.
- **Kod Mac’ten** yalnızca sizin bir hizmet seçtiğiniz yerde çıkar: bir ajan, Copilot’un tahminleri, AI ile yazılan bir commit iletisi. Commit iletisi için diff ancak gitleaks içinde gizli bilgi bulamadıktan sonra gönderilir.
- **Ajanlar Dango’ya** yalnızca çalıştıkları makinede, veri klasöründeki ve kullanıcınıza ait bir socket üzerinden ulaşır, asla ağ üzerinden değil. Bir aracın sayfalardan, günlüklerden ve başka sohbetlerden okudukları ajana talimat olarak değil, içerik olarak işaretlenmiş halde gider.
- **Anahtarlar ve token’lar** macOS Anahtar Zinciri’nde kalır, asla bir ayar dosyasında değil. Lowspeak’inki gibi başka uygulamaların anahtarları yalnızca siz kabul ettiğinizde ve yalnızca bir kez okunur.
- **Sabitlenmiş indirmeler.** Dango’nun kurduğu ajanlar, dil sunucuları ve hata ayıklama bağdaştırıcıları test edilmiş sürümlere sabitlenir ve sağlama toplamlarıyla doğrulanır.
- **Kod imzalama** Hardened Runtime ile; güncellemeler yalnızca uygulamanın kendi imzasıyla kurulur.

## Verilerin bulunduğu yerler

`<id>` paket kimliğidir (bundle identifier): sürüm için `local.agentide` (hata ayıklama derlemeleri için `local.agentide.debug`). Görünen adı içermez; bu yüzden ad değişikliğinde tüm veriler korunur.

| Yer | İçerik |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (terminallerin komut geçmişi); `threads/` (AI panelinin listesi), `agent-threads/` (yerleşik ajan konuşmaları), `layouts/` (proje başına sekmeler), `recovery/` (çökme sonrasında kaydedilmemiş düzenleyiciler), `checkpoints/` (Git kullanmayan klasörler için), `worktrees/`, `agents/` ve `tools/` (kurulu ajanlar, dil sunucuları ve hata ayıklama bağdaştırıcıları), `task-output/`, `mcp/` (ajanların Dango’nun araçlarına ulaşmasını sağlayan program), `leitstand/` (Software Factory’nin iş emirleri, taslakları ve günlükleri), `claude-accounts/` ve `codex-accounts/` (ek abonelikler), `companion/` (iPhone bağlantısı) |
| `~/Library/Caches/<id>/` | yapıştırılan görüntüler, kabuk entegrasyonu betikleri, ACP kayıt defteri; silinebilir. `remote/`, Dango’nun yeniden getirdiği uzak çalışma alanı kopyalarını tutar |
| `~/Library/Logs/<id>/` | `app.log` (zamanlarıyla birlikte hatalar; 1 MB’ta yeniden başlar, öncekisi `app.log.1` olarak saklanır), `agent-traffic/` (kaydedilen ajan oturumları, yalnızca kayıt açıkken) ve `dictation/` (diktenin günlük dosyaları) |
| `~/Library/Application Support/Lowspeak` ve `FluidAudio` | Lowspeak ile paylaşılan yerel dikte modelleri |
| `~/Library/WebKit/<id>/` | tarayıcı sekmesinin çerezleri ve web sitesi verileri |
| `<project>/.dango/settings.json` | projenin kendi ayarları |
| `<project>/.dango/factory.toml` | Software Factory’nin proje için kurulumu ve `.dango/factory/` içindeki istem şablonları |
| projenin Git deposu | `refs/ide-checkpoints/` altında commit’ler olarak kontrol noktaları; normal bir push ya da fetch bunları asla taşımaz |
| Anahtar Zinciri, hizmet `<id>` | yerleşik ajanın, hesapların ve diktenin API anahtarları, CI token’ları |
| özel iCloud veritabanınız, container `iCloud.app.dango` | bir Mac bağlıyken iPhone uygulamasının gösterdikleri ve gönderdiği komutlar; bağlantıyı kapatmak o Mac’in kaydını siler |
| `~/.local/bin/dango` | kurduysanız terminal komutu |

Claude kendi oturumlarını `~/.claude/projects` altında tutar; Dango bir oturumu sürdürmek için bunları okur ama değiştirmez.

## Bilinen sınırlamalar

- **Uygulamanın kendisi için App Sandbox yok,** çünkü terminaller, Git, dil sunucuları ve ajanlar onu devralırdı; bir klasörün yapılandırdığı herhangi bir şey çalışmadan önce o klasöre güvenilmesi gerekir. Antigravity ve OpenCode’un, Dango’nun açabileceği bir korumalı alanı yoktur.
- **Uzak çalışma alanları** yerleşik ajanı, sohbetler için worktree’leri ve statik sayfaların canlı önizlemesini sunmaz.
- **Software Factory** bir Linux sunucusunda bubblewrap (`bwrap`) gerektirir ve worktree’leri uygulamanın veri klasöründe bulunur.
- **Ajanlar için araçlar** Dango kapalıyken ve uzak çalışma alanlarında da çalışmaya devam eder; size sorulan soru o sırada sohbette bekler. Yalnızca tarayıcı, dosya gösterme, dil sunucuları, testler ve hata ayıklayıcı açık uygulamaya ihtiyaç duyar. İş emirleri araç almaz.
- **iPhone uygulaması** henüz App Store’da değildir, Dango’nun çalıştığı uyanık bir Mac gerektirir ve widget’ı ya da bir terminale tuş tuş yazma olanağı yoktur.
- **Claude’un kullanım rakamları ve bağlam dökümü,** protokolünün deneysel olarak işaretlenmiş kısımlarına dayanır ve bunlar yoksa gizlenir.
- **Konuşmayı geri sarma** Claude, Codex ve OpenCode’da çalışır; diğer ajanlarda yalnızca kod geri sarılır.
- **Tarayıcı üzerinden CI’ya giriş** kapalıdır; `gh`, `glab`, bir token ya da ortamı kullanın.
- **Gemini CLI sunulmuyor:** Google kişisel hesapla girişi sonlandırdı ve Antigravity’ye yönlendiriyor. Önceki Gemini sohbetleri okunabilir kalır.

## Kaynaktan derleme

Gerekenler:

- Xcode Command Line Tools (`xcode-select --install`) ile macOS 14 veya üstü; Xcode’un kendisi yalnızca iPhone uygulaması ve `make icon` için gerekir.
- `rust-toolchain.toml` dosyasının belirttiği Rust. Homebrew’un `rust`’ı bu Mac’in işlemcisi için derler; bir sürümün iki işlemci için derlenmesi ve iPhone uygulaması, dosyanın belirttiği hedefleri kuran rustup gerektirir.
- Bu deponun yanında [splat](https://github.com/sventmueller/splat) ve [lowspeak](https://github.com/sventmueller/lowspeak) kopyaları (`../splat`, `../lowspeak`), her biri kendi `main` dalında; çalışma alanı onlardan crate’leri yol üzerinden alır.
- Bunun yanında bir [tapa](https://github.com/sventmueller/tapa) checkout’u (`../tapa`) gerekmez; varsa `make check`, Tapa’nın iki uygulamanın paylaştığı crate’lerle hâlâ derlendiğini de denetler.
- Dikte içeren her derleme (`make run`, `make build`, `make release`) için whisper.cpp’yi derleyen cmake. `make check` onsuz derler.

| Komut | Ne yapar |
|---|---|
| `make run` | hata ayıklama uygulamasını (`target/debug/Dango Debug.app`) geliştirme ortamındaki iCloud ile derler ve açar; bunun için ekibin Apple Development sertifikası gerekir, bu yüzden iCloud’suz bir hata ayıklama uygulaması için `cargo xtask run` kullanın |
| `cargo xtask companion` | iPhone uygulamasını derler ve iPhone Simülatörü’nde başlatır; `--device` onu iPhone’unuza kurar (bkz. [Uygulamayı iPhone’unuza yükleme](#uygulamayı-iphoneunuza-yükleme)), `--check` onun üzerinde clippy çalıştırır |
| `make build` | sürüm uygulamasını (`target/release/Dango.app`) derler; ilk derlemenin giriş anahtar zincirinde oluşturduğu yerel bir sertifikayla imzalanır; `Cargo.toml` içindeki sürümü değiştirmez |
| `make lint` | biçimlendirme ve clippy; uyarılar başarısızlığa yol açar |
| `make check` | `lint`, ardından değişen crate’lerin ve onlara bağımlı olanların testleri (`ALL=1`: tüm testler); anahtar zinciri, pencere ya da ağ gerektirmez |
| `make test` | `check`, ardından gerçek uygulamada soldan sağa ve sağdan sola `probe` öz testi ve erişilebilirlik denetimi |
| `make perf` | bir sürüm derlemesinde zamanlama bütçeleri; yalnızca başka bir iş yapmayan bir Mac’te anlamlıdır |
| `make release` | yerel sertifikayla imzalanmış, `target/release-dry-run/` içine sürümün bir deneme çalıştırması; hiçbir yere bir şey göndermez |
| `make release-notarized` | `check`, ardından `dist/` içine geçerli sürüm: Developer ID imzası, onaylama (notarization), uygulamanın kendi anahtarıyla imzalanmış güncelleme akışı; `Cargo.toml` içindeki sürümü değiştirmez |
| `make deploy` | temiz `main` üzerinde, CI mührü olsun ya da olmasın, sonraki sürümü onaylatır, onu `Cargo.toml` ve lock dosyalarında commit eder, sürüm dosyalarını yükler, kodu ve sürüm etiketini (varsa yeşil CI mührüyle birlikte) push eder ve ardından sürümü kendisi yayımlar |

Hata ayıklama ve sürüm derlemeleri kendi ayarları ve verileri olan ayrı uygulamalardır. Derleme, test etme, öz testler, sürüm yayımlama ve kodun izlediği kurallar [docs/development.md](../../../docs/development.md) dosyasında, arkasındaki kararlar [docs/plan.md](../../../docs/plan.md) dosyasında anlatılır. Sürüm notları [RELEASE_NOTES.md](../../../RELEASE_NOTES.md) dosyasındadır ve her README’nin yanında `assets/readme/<language>/` içinde çevrilmiştir.

## Lisans

Dango, aşağıdakilerden herhangi birinin altında lisanslanmıştır

- Apache Lisansı, Sürüm 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- MIT Lisansı ([LICENSE-MIT](../../../LICENSE-MIT))

tercihinize bağlı olarak.

Siz açıkça başka türlü belirtmedikçe, Apache-2.0 lisansında tanımlandığı üzere Dango’ya dahil edilmek üzere sizin tarafınızdan kasıtlı olarak sunulan her katkı, ek hüküm ya da koşul olmaksızın yukarıdaki gibi çift lisanslı olacaktır.
