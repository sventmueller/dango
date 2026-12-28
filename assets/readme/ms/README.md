<p><img src="../../readme-icon.png" alt="Ikon apl Dango" width="147" height="147"></p>

# Dango

**Editor macOS asli untuk bekerja dengan ejen pengekodan.**

Dango meletakkan kod, ejen yang mengubahnya dan segala-galanya di sekelilingnya dalam satu tetingkap, dengan setiap projek sebagai ruang kerja dalam bar sisinya, pada Mac ini atau pada pelayan melalui SSH: editor dengan pelayan bahasa dan ramalan semasa menaip, terminal, pelayar, Git, CI, penyahpepijat dan thread AI dengan Claude, Codex, Antigravity, OpenCode atau ejen yang terbina dalam apl. Software Factory mengubah matlamat menjadi pesanan kerja yang dirancang, dibina dan disemak oleh ejen sementara anda meluluskan pelan dan menerima hasilnya, dan apl iPhone memantau ejen anda semasa anda jauh dari Mac. Setiap ejen bekerja dalam garis masa yang sama, bertanya sebelum mengubah fail atau menjalankan perintah, dan meninggalkan titik semak sebelum setiap prompt, supaya anda boleh menyemak dan memutar balik apa yang dilakukannya, mesej demi mesej. Tiada apa-apa yang dikonfigurasikan oleh folder akan dijalankan sebelum anda mempercayainya, dan teks dari luar sampai kepada ejen dengan tanda tidak dipercayai. Rencanakan ke dalam editor dan medan mesej, dan pengecaman pertuturan boleh kekal pada Mac anda. Dango ditulis dalam Rust di atas kawalan AppKit yang tulen, tanpa Electron, menggunakan 35 bahasa dan tiada telemetri.

[![Muat turun Dango (Apple Silicon)](https://img.shields.io/badge/Muat_turun_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Muat turun Dango (Intel)](https://img.shields.io/badge/Muat_turun_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): ditandatangani dan dinotari oleh Apple, untuk macOS 14 atau lebih baharu pada Apple Silicon dan Intel.

**Menemui pepijat?** [Buka issue](https://github.com/sventmueller/dango/issues/new) dan nyatakan dengan ejen mana dan dalam jenis projek apa ia berlaku.

[![Rust edisi 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 atau lebih baharu](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon dan Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit melalui objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 bahasa antara muka](https://img.shields.io/badge/languages-35-4C9A2A) ![Tiada telemetri](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Ditandatangani dengan Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Lesen: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#lesen)

[Bahasa Indonesia](../id/README.md) · **Bahasa Melayu** · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Kandungan

- [Ciri sepintas lalu](#ciri-sepintas-lalu)
- [Keperluan](#keperluan)
- [Pemasangan](#pemasangan)
- [Bermula](#bermula)
- [Ruang kerja](#ruang-kerja)
  - [Ruang kerja jauh](#ruang-kerja-jauh)
- [Ejen AI](#ejen-ai)
  - [Garis masa](#garis-masa)
  - [Keizinan dan mod](#keizinan-dan-mod)
  - [Titik semak dan worktree](#titik-semak-dan-worktree)
  - [Alat untuk ejen](#alat-untuk-ejen)
  - [Menyerahkan thread](#menyerahkan-thread)
  - [Akaun](#akaun)
- [Software Factory](#software-factory)
- [Automasi](#automasi)
- [Apl iPhone](#apl-iphone)
  - [Memasang apl pada iPhone anda](#memasang-apl-pada-iphone-anda)
- [Editor](#editor)
- [Pelayan bahasa](#pelayan-bahasa)
- [Ujian](#ujian)
- [Penyahpepijat](#penyahpepijat)
- [Terminal](#terminal)
- [Pelayar](#pelayar)
- [Git](#git)
- [CI](#ci)
- [Container](#container)
- [Markdown](#markdown)
- [Perencanaan](#perencanaan)
- [Kepercayaan](#kepercayaan)
- [Sandbox](#sandbox)
- [Penampilan dan kebolehcapaian](#penampilan-dan-kebolehcapaian)
- [Bahasa](#bahasa)
- [Pintasan papan kekunci](#pintasan-papan-kekunci)
- [Privasi dan keselamatan](#privasi-dan-keselamatan)
- [Lokasi data](#lokasi-data)
- [Had yang diketahui](#had-yang-diketahui)
- [Membina daripada sumber](#membina-daripada-sumber)
- [Lesen](#lesen)

## Ciri sepintas lalu

- **Setiap ejen dalam satu garis masa.** Claude melalui perintah `claude` miliknya sendiri, Codex, Antigravity dan OpenCode melalui Agent Client Protocol, lebih banyak lagi daripada registry ACP, dan ejen yang terbina dalam apl untuk Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama dan LM Studio. Jawapan, panggilan alat, permintaan keizinan, pelan, senarai tugasan, subejen dan tugas latar belakang kelihatan sama, tidak kira ejen mana yang berjalan.
- **Semak dan putar balik.** Sebelum setiap prompt, Dango menyimpan titik semak. Apa yang diubah oleh ejen boleh disemak dan diputar balik bagi setiap mesej, dan thread boleh bekerja dalam worktree Git tersendiri dan menyerahkan kerjanya melalui gabung atau cherry-pick.
- **Ejen yang menggunakan Dango.** Setiap ejen mendapat alat Dango tanpa persediaan: ia memulakan dan mengikuti ejen lain, bertanya kepada pelayan bahasa, melihat halaman anda dalam tab pelayarnya sendiri dan membaca terminal serta log CI. Apa sahaja yang memberi kesan akan ditanya kepada anda dahulu. Thread yang mencapai hadnya diteruskan dengan ejen lain.
- **Ruang kerja, setempat dan jauh.** Setiap projek ialah ruang kerja dalam bar sisi tetingkap; satu klik menukarnya, dan yang lain terus berjalan. Ruang kerja juga boleh berada pada pelayan: Dango bersambung dengan `ssh` anda sendiri, menjalankan terminal, Git dan ejen di sana dan menyimpan salinan baca sahaja pada Mac. Fail, terminal, halaman pelayar, thread AI, paparan perbezaan dan pratonton ialah tab macOS, dan tab boleh dipisahkan kepada beberapa kawasan. Bar sisi memuatkan Ruang Kerja, Fail, Carian, Ejen, Software Factory, Automasi, Git, Ujian, Nyahpepijat, Container dan CI.
- **Software Factory.** Pesanan kerja ialah matlamat dengan kriteria yang boleh anda semak. Ejen dalam peranan tetap merancang, membina dan menyemaknya dalam worktree tersendiri; anda meluluskan pelan dan menerima hasilnya, dan tiada apa-apa digabungkan tanpa anda.
- **Automasi.** Prompt untuk ejen, skrip atau pesanan kerja pada masa yang anda tetapkan, pada Mac ini atau pada pelayan, juga semasa Dango ditutup. Issue daripada GitHub dan GitLab hanya dilaksanakan selepas maintainer merestuinya.
- **Apl iPhone.** Ruang kerja, thread ejen, pesanan kerja, Git, CI, terminal dan fail anda pada telefon, melalui iCloud anda sendiri: jawab soalan ejen, hantar prompt, lihat apa yang diubahnya, atau bercakap dengan apl di dalam kereta. Ia belum ada di App Store; lihat [Memasang apl pada iPhone anda](#memasang-apl-pada-iphone-anda).
- **Editor kod sebenar.** Warna sintaks, beberapa kursor, lipatan, `.editorconfig`, pelayan bahasa untuk 21 bahasa dengan pelengkapan, pergi ke definisi, rujukan, nama semula, pembetulan pantas dan hierarki, serta ramalan semasa menaip daripada GitHub Copilot atau model setempat.
- **Penyahpepijat, Git dan CI terbina dalam.** Titik henti dan langkah demi langkah untuk Rust, C, C++, Swift, Go, JavaScript, TypeScript dan Python; stage hunk tunggal, branch, stash, konflik dan graf commit; larian, job dan log daripada GitHub Actions dan GitLab CI.
- **Terminal daripada Tapa.** Blok perintah yang outputnya boleh anda salin, simpan atau serahkan kepada ejen, medan input dengan cadangan daripada sejarah anda dan projek, carian merentas seluruh sejarah, gambar daripada Kitty, Sixel dan iTerm2, serta pemberitahuan dan kemajuan daripada program di dalamnya.
- **Berhati-hati dengan folder anda.** Folder yang belum anda percayai tidak memulakan apa-apa: tiada proses Git, pelayan bahasa, hook atau ejen. Perintah Git yang merosakkan tidak pernah dibenarkan secara kekal, dan commit disemak untuk rahsia.
- **Perencanaan.** Bercakap ke dalam editor dan medan mesej, dalam talian melalui OpenAI atau Groq atau secara setempat dengan Whisper dan Parakeet.
- **Asli hingga ke teras.** Tetingkap, tab, menu dan bar alat AppKit, TextKit 2 untuk editor, Metal untuk terminal, WebKit hanya dalam tab pelayar. Mod Gelap, Tingkatkan Kontras dan VoiceOver berfungsi seperti dalam setiap apl Mac.
- **Dalam bahasa anda.** Antara muka tersedia dalam 35 bahasa: Arab, Katalan, Cina (Ringkas), Cina (Tradisional), Croatia, Czech, Denmark, Belanda, Inggeris, Finland, Perancis, Jerman, Yunani, Ibrani, Hindi, Hungary, Indonesia, Itali, Jepun, Korea, Melayu, Norway, Poland, Portugis (Brazil), Portugis (Portugal), Romania, Rusia, Slovak, Slovenia, Sepanyol, Sweden, Thai, Turki, Ukraine dan Vietnam.

## Keperluan

- macOS 14 Sonoma atau lebih baharu, pada Apple Silicon atau Intel. Dango dibangunkan dan diuji pada macOS 27.
- Untuk thread AI, ejen yang anda mahu gunakan; lihat [Ejen AI](#ejen-ai).
- Untuk pelayan bahasa dan penyesuai nyahpepijat, yang dipasang oleh Dango apabila anda memintanya: Go untuk gopls dan `dlv`; Node.js untuk pelayan TypeScript, Python, PHP, JSON, YAML, CSS, HTML dan shell serta penyahpepijat JavaScript; Xcode Command Line Tools untuk clangd, sourcekit-lsp dan `lldb-dap`. rust-analyzer dimuat turun daripada keluaran GitHubnya.
- Untuk ramalan semasa menaip, langganan GitHub Copilot (langganan percuma pun memadai), atau model fill-in-the-middle dalam Ollama atau LM Studio.
- Untuk ruang kerja jauh, akses `ssh` ke pelayan Linux atau macOS dengan `sha256sum` atau `shasum`, `find` dan `mv`; tiada apa-apa yang perlu dipasang di sana.
- Untuk apl iPhone, iPhone dengan iOS 18 atau lebih baharu, didaftar masuk ke Akaun Apple yang sama dengan Mac, dan untuk kawalan suara, kunci OpenAI anda sendiri.

## Pemasangan

**Daripada imej cakera.** Setiap keluaran mempunyai dua imej cakera, `Dango-<version>-arm64.dmg` untuk Apple Silicon dan `Dango-<version>-x86_64.dmg` untuk Intel, kedua-duanya ditandatangani dengan Developer ID dan dinotari oleh Apple. Buka yang sesuai untuk Mac anda dan seret Dango ke folder Aplikasi. Homebrew memilih yang betul dengan `brew install --cask sventmueller/tap/dango`.

**Kemas kini.** Dango daripada imej cakera mengemas kini dirinya sendiri dengan [Sparkle](https://sparkle-project.org). Pada pelancaran kedua, ia bertanya sama ada ia boleh mencari kemas kini sendiri; selagi anda belum bersetuju, ia tidak membuat sebarang permintaan. **Dango › Semak Kemas Kini…** menyemak serta-merta. Kemas kini ditandatangani dengan kunci apl itu sendiri, yang disemak oleh Sparkle sebelum memasang apa-apa. Binaan anda sendiri tiada pengemas kini.

**Daripada sumber.** Lihat [Membina daripada sumber](#membina-daripada-sumber), kemudian alihkan `target/release/Dango.app` ke dalam `/Applications`.

**Perintah terminal.** **Dango › Pasang Perintah “dango”…** menulis skrip kecil ke `~/.local/bin/dango`, tanpa hak pentadbir; `~/.local/bin` mesti berada dalam `PATH` anda. Kemudian `dango .` membuka folder semasa dan `dango file.rs` membuka fail. Dango tidak pernah menggantikan fail di situ yang tidak ditulisnya sendiri.

## Bermula

1. **Buka folder** dengan ⌘O atau `dango <folder>`. Kali pertama, Dango bertanya sama ada anda mempercayainya (lihat [Kepercayaan](#kepercayaan)).
2. **Bar sisi** bertukar antara Ruang Kerja, Fail (⌘1), Carian (⌘2), Ejen (⌘3), Software Factory (⌘9), Git (⌘4), Ujian (⌘5), Nyahpepijat (⌘6), Container (⌘8) dan CI (⌘7); klik kanan menyembunyikan yang tidak anda gunakan, dan ⌃⌘S melipat bar sisi.
3. **Setiap dokumen ialah tab** dalam tetingkap, iaitu tab macOS sendiri. “+” di hujung bar tab dan ⌘T menawarkan fail baharu, terminal, pelayar dan setiap ejen yang dipasang, juga dalam worktree Git tersendiri; menahan “+” menunjukkan perkara yang sama sebagai menu. **Paparan › Kawasan** memisahkan tab ke kanan (⌃⌘T) atau ke bawah (⌃⌥⌘T).
4. **Buka Dengan Pantas** dengan ⌘P mencari fail, dan dengan `#` mencari simbol projek; ⇧⌘F mencari dan menggantikan dalam projek.
5. **Bercakap dengan ejen** dalam tab AI. ⌘Esc mengalihkan fokus papan kekunci ke medan mesejnya dan kembali.
6. **Seting** dengan ⌘, memuatkan halaman Umum, Terminal, CI, Ejen, Software Factory, Ejen Terbina Dalam, Pelayan bahasa, Perencanaan dan Ramalan.

Bar alat memuatkan undur dan maju melalui tempat yang anda sunting (⌃- dan ⌃⇧-), branch, butang untuk terminal baharu, thread AI dan tab pelayar, Pisah ke Kanan dan Pisah ke Bawah, medan input terminal, Buka Dengan Pantas dan gambaran keseluruhan Aktiviti, yang menyenaraikan semua yang sedang berjalan. Tab pertama ruang kerja ialah halaman mulanya, dengan branch, perubahan dan keadaan CI projek serta sesi terkini untuk diteruskan. **Buka di Sebelah** dalam menu konteks fail menunjukkan dokumen kedua di sebelah dokumen pertama. Selepas mula semula, atau ranap, setiap tetingkap kembali dengan tabnya, dan editor yang mempunyai teks belum disimpan kembali bersama teks itu. Imej, audio, video, fon dan dokumen Office dibuka dalam tab melalui Quick Look, PDF melalui PDFKit.

## Ruang kerja

Panel Ruang Kerja di bahagian atas bar sisi menyenaraikan projek sesebuah tetingkap. Satu klik bertukar kepada satu projek sementara yang lain terus berjalan, dan titik menunjukkan ruang kerja yang ejennya sedang bekerja atau menunggu anda. Seret baris untuk menyusunnya semula; menu konteks menamakan semula, menunjukkan, menyalin laluan atau membuang ruang kerja, dan “+” menawarkan folder terkini dan **Komputer Jauh…**. Folder yang anda buka menyertai tetingkap hadapan, **Tetingkap › Ruang Kerja Baharu…** menambah satu, dan ⌃⌘] serta ⌃⌘[ bertukar ke yang seterusnya dan sebelumnya. Tetingkap kembali bersama ruang kerjanya semasa pelancaran. **Seting › Umum › Ruang kerja dalam bar sisi** mematikan ciri ini, dan setiap folder kembali mendapat tetingkap tersendiri.

### Ruang kerja jauh

**Komputer Jauh…** dalam panel Ruang Kerja, atau **Fail › Buka Folder pada Komputer Jauh…**, membuka folder pada pelayan melalui SSH. Dango menggunakan `ssh` sistem dengan konfigurasi dan kunci anda dan tidak memasang apa-apa pada pelayan. Baris itu menunjukkan akaun, folder dan sama ada sambungan masih aktif; menu konteksnya menyambung semula, memutuskan atau menyunting sambungan, dan ruang kerja bersambung semula selepas mula semula.

- **Pada pelayan:** terminal, ejen, menyimpan, mencipta, menamakan semula dan memadam fail, dan Git dengan status, stage, commit, stash dan push. Penyahpepijat berjalan di sana untuk Go, Node.js, Python dan Rust (Rust memerlukan LLDB pada pelayan).
- **Pada Mac:** salinan baca sahaja folder itu yang dibaca oleh senarai fail, carian, Buka Dengan Pantas, pratonton dan pelayan bahasa. Hanya cermin Dango yang menulis ke dalamnya.
- **Selepas anda meminta:** ujian, Prettier, Docker, port yang dimajukan, CI, titik semak dan ejen hanya dimulakan pada pelayan selepas **Jalankan pada Pelayan…**, kerana semuanya menjalankan kod projek di sana.

## Ejen AI

| Ejen | Cara ia berjalan | Apa yang diperlukan |
|---|---|---|
| Claude | perintah `claude`, yang dihubungi terus melalui protokol stream-json miliknya | `claude` dipasang dan telah didaftar masuk; Dango mencari dalam `PATH` shell log masuk, dalam `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` dan `/usr/local/bin`. Daftar masuk hanya berlaku dalam `claude` itu sendiri |
| Codex | `codex-acp` melalui Agent Client Protocol (ACP) | Node.js dan npm; Dango memasang pakej dalam versi yang ditetapkan apabila anda memintanya |
| Antigravity | `agy acp` | `agy` anda sendiri dalam `PATH`, atau muat turun dalam versi yang ditetapkan, dipasang apabila anda memintanya |
| OpenCode | `opencode acp` | `opencode` anda sendiri dalam `PATH`, atau muat turun dalam versi yang ditetapkan, dipasang apabila anda memintanya |
| Ejen ACP lain | daripada registry ACP, yang diambil hanya apabila anda memintanya | apa sahaja yang dinyatakan oleh entri registry; entri tanpa checksum hanya dipasang selepas anda mengesahkan |
| Ejen terbina dalam | terbina dalam apl, dengan alat untuk fail, carian, perintah, diagnostik dan permintaan web | kunci API untuk Anthropic, OpenAI, Google Gemini atau OpenRouter, disimpan dalam Rantai Kunci; Ollama atau LM Studio pada Mac ini tanpa kunci; mana-mana pelayan yang menggunakan API OpenAI atau Anthropic |

**Seting › Ejen** menunjukkan ejen yang ada pada Mac ini, memasang yang lain serta kemas kininya, dan membuka registry ACP. Ejen yang dipasang oleh Dango ditetapkan pada versi yang telah diuji dan disemak berbanding checksum yang diterbitkan (npm integrity atau SHA-256); Dango tidak menjalankan pakej `npx` tanpa versi.

### Garis masa

Setiap ejen bekerja dalam tab AI dengan garis masa yang sama: jawapan, panggilan alat dengan outputnya, permintaan keizinan, soalan, pelan untuk diluluskan dan diulas (⌥⌘K), senarai tugasan, subejen dan tugas latar belakang. Dua butang dalam pengepala tab menyenaraikan subejen dan proses latar belakang yang sedang berjalan. Sebut fail, `@terminal` atau `@browser` untuk menyerahkan kandungannya kepada ejen. Titik hijau pada tab menunjukkan sesi yang sedang bekerja, titik merah sesi yang menunggu anda, dan pemberitahuan memaklumkan apabila sesi selesai atau menunggu semasa anda melihat di tempat lain. Untuk Claude, baris status menunjukkan konteks dan penggunaan.

### Keizinan dan mod

Thread baharu bermula dalam mod “Manual”: ejen bertanya sebelum mengubah fail atau menjalankan perintah. Untuk perintah Git yang merosakkan (`push --force`, `reset --hard`, `clean -fd`), Dango tidak menawarkan “Sentiasa Benarkan”. Ejen terbina dalam menyimpan peraturan “Sentiasa Benarkan” bagi setiap projek, menyenaraikannya dalam **Seting › Ejen Terbina Dalam** dan bertanya setiap kali untuk perintah Git yang merosakkan, tidak kira apa yang disimpan; Claude dan ejen ACP menyimpan peraturan sedemikian dalam konfigurasi mereka sendiri. Dengan “Benarkan Semua” dan tanpa sandbox, thread menunjukkan amaran kekal.

### Titik semak dan worktree

Sebelum setiap prompt, Dango menyimpan titik semak, sebagai commit di bawah `refs/ide-checkpoints/` dalam repositori projek, atau dalam foldernya sendiri untuk projek tanpa Git; push atau fetch biasa tidak pernah membawanya. Apa yang diubah oleh ejen boleh disemak dan diputar balik bagi setiap mesej. Thread boleh bekerja dalam worktree Git tersendiri: panel Git menunjukkan apa yang diubahnya dan mengambil alih kerja itu melalui gabung atau cherry-pick.

### Alat untuk ejen

Ejen dalam thread anda mendapat alat Dango sendiri semasa dimulakan, melalui pelayan MCP setempat bernama `dango`; fail konfigurasi mereka kekal seperti sedia ada. Dengan alat itu, ejen

- membaca thread lain, juga yang terdahulu dan apa yang diubahnya, terminal, larian CI, pesanan kerja dan baki langganan anda, melihat apa yang anda buka dan pilih, menunjukkan fail atau diff kepada anda dan menghantar pemberitahuan kepada anda;
- memulakan ejen lain dalam tab masing-masing, paling banyak tiga serentak, mengikuti dan menghentikannya. Ejen yang dimulakan dengan cara ini bekerja dalam mod yang paling hampir dengan mod ejen yang memulakannya dan tidak boleh memulakan ejen lain. **Henti Semua** dalam panel Ejen menghentikan semuanya sekali gus;
- mencari takrifan, penggunaan, pemanggil, jenis, pelaksanaan, dokumentasi dan masalah dengan pelayan bahasa yang dipasang oleh Dango, dan memulakan pelayan yang sesuai jika tiada yang berjalan, menamakan semula di seluruh projek, memformat, dan memindahkan fail bersama importnya;
- menjalankan ujian anda dalam panel Ujian dan menggunakan penyahpepijat: titik henti, langkah demi langkah, pemboleh ubah dan ungkapan, dalam sesi yang anda perhatikan;
- menggunakan pelayarnya sendiri dengan sehingga lapan tab dan tanpa satu pun daftar masuk anda: ia membaca halaman, mengklik, menyeret, menaip, mengisi borang, menjawab dialog, memuat naik dan memuat turun fail, menjalankan JavaScript, membaca konsol dan permintaan rangkaian, menjawab permintaan bagi pihak pelayan, serta memaparkan halaman dalam saiz lain, gelap atau sebagai pelayar iPhone. Ia mengambil gambar halaman, keseluruhannya atau satu elemen, dan menyimpan PDF. Ejen dalam ruang kerja jauh membuka `localhost` mesinnya sendiri di situ;
- membuka terminal, menaip di dalamnya dan menutupnya, membuat commit, push, menjalankan semula job CI, mengemudi pesanan kerja dan menyediakan automasi.

Membaca dalam projek ejen itu sendiri tidak bertanya apa-apa. Memulakan ejen, menjalankan ujian dan atur cara, membaca projek lain dan setiap laman web di luar Mac ini ditanya sekali bagi setiap projek, dan halaman yang dibenamkan daripada laman lain kekal kosong sehingga lamannya dibenarkan; terminal, commit, push, CI, pesanan kerja, automasi dan setiap muat naik ke laman web ditanya setiap kali. Muat naik hanya menerima fail daripada projek atau daripada folder pelayar itu sendiri, dan tidak satu pun yang kelihatan seperti kunci atau kata laluan. Tiada alat yang menjawab permintaan keizinan, menerima pesanan kerja, mempercayai folder atau mengubah seting keselamatan. Apa yang anda benarkan boleh ditarik balik dalam **Seting › Ejen**, tempat alat itu juga boleh dimatikan, pelayar, pelayan bahasa, serta ujian bersama penyahpepijat secara berasingan.

Claude, Codex, OpenCode dan Antigravity juga boleh menggunakan alat itu dari mana-mana terminal lain: Dango bertanya sekali sama ada ia patut mendaftarkan dirinya dengan mereka, melalui perintah `mcp add` masing-masing, dan setiap satu mempunyai suisnya pada halaman yang sama.

### Menyerahkan thread

**Serahkan Kepada** dalam pengepala thread, dalam menu konteks panel Ejen dan dalam makluman tentang had yang dicapai membuka tab dengan ejen lain dalam folder yang sama. Ia menerima tugas, sejarah yang dipendekkan dan fail yang berubah sebagai mesej pertamanya, lalu meneruskan kerja. Ejen sebelumnya tidak perlu membantu, jadi ini berfungsi walaupun ia sudah mencapai hadnya; thread ejen itu kekal dan menyatakan siapa yang mengambilnya. Ejen yang anda minta boleh menyerahkan tugasnya sendiri, dengan ringkasannya sendiri.

### Akaun

**Seting › Ejen › Gunakan Beberapa Akaun** menambah menu akaun pada bar alat. Ia bertukar antara daftar masuk `claude` atau `codex` anda sendiri, langganan tambahan, setiap satu didaftar masuk dengan `claude auth login` atau `codex login` dalam folder konfigurasi tersendiri, dan kunci API, yang kekal dalam Rantai Kunci. Menu menunjukkan had lima jam dan had mingguan setiap langganan, dan sesi serta pesanan kerja baharu menggunakan akaun yang anda pilih.

## Software Factory

Software Factory (⌘9) melaksanakan pesanan kerja: matlamat dengan kriteria yang boleh anda semak, ditulis sendiri atau diambil daripada issue dengan **Ambil sebagai Pesanan Kerja** dalam panel CI. **Fail › Pesanan Kerja Baharu…** membuka draf, yang menerima fail, gambar dan teks, disemak untuk rahsia terlebih dahulu. Dengan perancangan, perancang menulis spesifikasi, boleh bertanya soalan kepada anda atau memecahkan matlamat kepada dua hingga lapan subpesanan, dan anda meluluskannya; secara terus, pembina bermula serta-merta. Pesanan kerja tunggal ialah cara ringan untuk perkara kecil: satu ejen tanpa perancang dan penyemak, kriteria hanya jika anda mahu, kemudian semakan projek dan penerimaan anda. Ejen dalam peranan tetap, iaitu perancang, pembina, penyemak dan pembantu, bekerja dalam worktree Git tersendiri, dan semakan projek serta penyemak berjalan sebelum anda melihat hasilnya.

Tab pesanan kerja menunjukkan apa yang sedang berjalan, diff dengan terima dan buang bagi setiap hunk, dan laporan ujian. Anda menerima hasilnya, dan hanya selepas itu ia digabungkan; atas permintaan, kilang itu melakukan push branch, membuka pull request atau merge request dan mengulas pada issue, selepas gitleaks tidak menemui sebarang rahsia. Pesanan kerja pertama dalam sesebuah projek menyediakan kilang itu dengan larian percubaan, dan hanya larian yang hijau menulis `.dango/factory.toml`. **Seting › Software Factory** menetapkan bajet bagi setiap pesanan kerja, berapa banyak yang berjalan serentak, dan sama ada pesanan yang dijeda disambung semula selepas mula semula.

## Automasi

Panel Automasi menyenaraikan perkara yang berjalan sendiri dalam projek, setiap satu dengan suis, masa seterusnya dan hasil kali terakhir. Memilih salah satu membuka tab tempat anda menyediakannya, menjalankannya sekarang dan membaca 30 larian terakhirnya. Automasi ialah salah satu daripada empat perkara:

- **prompt** kepada ejen dalam tab tersendiri, dalam mod keizinan yang anda pilih;
- **skrip** dengan persekitaran shell log masuk anda;
- **pesanan kerja** Software Factory, tunggal atau dengan perancang dan penyemak; tiada yang baharu dicipta selagi yang sebelumnya masih terbuka;
- **issue yang direstui** daripada GitHub, GitLab, Forgejo atau Gitea, sehingga bilangan setiap larian yang anda tetapkan, setiap satu sebagai pesanan kerja tunggal.

Ia berjalan setiap beberapa minit, pada hari tertentu dalam seminggu, sekali sebulan atau sekali sahaja. Dango Server menjalankannya, pada Mac ini atau pada pelayan ruang kerja jauh, jadi Dango sendiri boleh ditutup; masa yang terlepas kerana Mac tidur digantikan sekali apabila ia bangun. Setiap larian mempunyai tempoh paling lama, automasi yang gagal tiga kali berturut-turut mematikan dirinya, dan **Jeda Semua** menahan setiap jadual pada pelayan.

Perkara yang memerlukan anda berada di bahagian atas panel di bawah **Menunggu anda**: soalan, perubahan untuk diterima, kegagalan dan dapatan. Ejen yang tidak menemui apa-apa untuk dilaporkan kekal senyap.

**Issue hanya dilaksanakan selepas maintainer merestuinya.** Sama ada anda merestuinya sendiri dalam panel selepas membaca teksnya, atau, jika anda membenarkannya untuk projek itu, label melakukannya di GitHub dan GitLab. Dango kemudian menyemak siapa yang meletakkan label, bahawa orang itu kini berperanan maintainer atau lebih tinggi, dan bahawa tajuk serta teks tidak berubah sejak itu; jika mana-mana tidak dapat dipastikan, issue menunggu klik anda. Ulasan tidak pernah dibaca, dan tiada apa-apa masuk ke repositori sebelum anda menerimanya. Skrip dan prompt berjalan dengan hak anda dan tanpa sandbox; untuk kerja pada teks daripada orang lain, gunakan pesanan kerja.

## Apl iPhone

Apl iPhone menunjukkan ruang kerja semua Mac anda dengan terminal, thread ejen dan pesanan kerjanya, dan bermula dengan perkara yang memerlukan anda: soalan daripada ejen, pesanan kerja yang menunggu di pintu semakan, pipeline yang gagal dan terminal. Daripada telefon anda boleh:

- **mengikuti thread ejen,** menghantar prompt, menjawab soalan dan permintaan keizinannya, menghentikannya atau memulakan yang baharu, dan melihat apa yang diubahnya bagi setiap titik semak, dengan diff dan putar balik;
- **menjawab daripada pemberitahuan:** apabila ejen menunggu keizinan, pemberitahuan membawa Benarkan dan Tolak;
- **melihat Git dan CI,** membuat commit dan push dalam folder yang dipercayai, menjalankan semula job yang gagal atau meminta ejen membetulkannya;
- **membaca baris terakhir terminal,** menghentikan perintah yang sedang berjalan, menaip perintah apabila shell menunggu, dan membuka terminal baharu;
- **mengikuti dan meluluskan pesanan kerja** Software Factory;
- **melayari fail,** membaca dan menyunting fail teks sehingga 256 KB, mencipta fail baharu, dan pratonton gambar, PDF, audio, video dan dokumen sehingga 20 MB;
- **bercakap dengan apl** melalui Realtime API OpenAI dengan kunci anda sendiri, contohnya di dalam kereta melalui Bluetooth, dan merencanakan ke dalam medan mesej thread. Seminit perbualan berharga kira-kira 2 hingga 5 sen. Commit, push, putar balik dan menerima pesanan kerja tidak tersedia melalui suara, dan keizinan hanya diberikan selepas apl membacakannya semula dan anda berkata ya.

Tiada pelayan milik Dango sendiri: Mac dan telefon bertukar keadaan dan perintah melalui pangkalan data iCloud peribadi Akaun Apple anda. Hidupkan **Seting › Umum › iPhone › Sambung ke App iPhone** pada setiap Mac yang anda mahu lihat; selagi ia dimatikan, Mac itu tidak menulis apa-apa ke iCloud. Ejen terus berjalan pada Mac, jadi Mac mesti dalam keadaan jaga: perintah untuk Mac yang sedang tidur menunggu sehingga sepuluh minit, dan apl memaklumkan apabila Mac tidak menjawab. Fail di luar projek dan rahsia seperti `.env` tidak pernah dihantar ke telefon.

### Memasang apl pada iPhone anda

Apl ini belum ada di App Store. Sehingga itu, ia hanya sampai ke iPhone apabila dibina daripada sumber, ditandatangani oleh pasukan pembangun Apple yang memiliki bekas iCloud Dango, supaya ia boleh berhubung dengan Dango yang dikeluarkan:

1. Sediakan Mac seperti dalam [Membina daripada sumber](#membina-daripada-sumber), dengan Xcode dipasang dan rustup, yang menambah sasaran iOS yang dinyatakan oleh `rust-toolchain.toml`.
2. Sijil Apple Development pasukan itu mestilah satu-satunya identiti “Apple Development” dalam rantai kunci log masuk.
3. iPhone mesti didaftarkan dalam profil pembangunan pasukan itu, `assets/provisioning/companion-development.mobileprovision`; mendaftarkan telefon bermakna profil baharu dalam repositori.
4. Pada iPhone, hidupkan **Seting › Privasi & Keselamatan › Mod Pembangun**, sambungkannya ke Mac dengan kabel sekali dan percayai Mac itu.
5. Jalankan `cargo xtask companion --device`. Ia membina apl, menandatanganinya, memasangnya pada iPhone pertama yang dipasangkan dan memulakannya.
6. Dalam Dango pada Mac, hidupkan **Sambung ke App iPhone**; untuk kawalan suara, masukkan kunci OpenAI anda dalam seting apl, tempat ia kekal dalam rantai kunci telefon.

Tanpa sijil pasukan itu, apl masih berjalan dalam iPhone Simulator: `cargo xtask companion --demo --show` memulakannya dengan data contoh.

## Editor

- **Warna sintaks, nombor baris dan tanda perubahan** berbanding commit terakhir, cari dan ganti, Buka Dengan Pantas (⌘P) dan carian projek (⇧⌘F).
- **Inden** mengikut fail dan `.editorconfig`: tab atau ruang, inden automatik, pasangan kurungan.
- **Beberapa kursor:** ⌥-klik, ⌥-seret untuk satu lajur, ⌃⇧↑ dan ⌃⇧↓, ⌘D untuk kemunculan seterusnya. **Kembangkan Pilihan** (⌃⇧⌘→) dan **Kecilkan Pilihan** (⌃⇧⌘←) membesarkan dan mengecilkan pilihan mengikut struktur kod.
- **Palet Arahan** (⇧⌘P) mencari setiap perintah menu mengikut namanya.
- **Lipatan** (⌥⌘← dan ⌥⌘→, dengan ⇧ untuk semua), togol ulasan (⌘/), pergi ke baris (⌃G), ruang kosong yang kelihatan dan balut baris (⌥Z). Untuk Rust, Go, TypeScript, JavaScript, Python dan JSON, lipatan, kerangka, breadcrumb dan Sticky Scroll berfungsi tanpa pelayan bahasa.
- **Fail mengekalkan pengekodannya**, tanda tertib bait dan penghujung baris. Fail yang berubah pada cakera dimuat semula apabila editor tiada teks yang belum disimpan; jika ada, satu bar menawarkan perbezaan dan penggabungan. Fail bersaiz 20 MB atau lebih, atau dengan baris melebihi 10,000 aksara, dibuka secara baca sahaja dengan notis.
- **Ramalan semasa menaip.** Semasa anda menaip, cadangan muncul dalam warna kelabu, dan Tab menerimanya. Cadangan datang daripada GitHub Copilot atau daripada model setempat dalam Ollama atau LM Studio, seperti yang dipilih dalam **Seting › Ramalan**; model setempat menyimpan kod anda pada Mac ini.
- **Minimap dan Sticky Scroll** (menu Editor): gambar sempit seluruh fail di sebelah teks, dan baris pengepala blok yang mengandungi baris teratas, disematkan di atasnya.
- **Diagnostik di Hujung Baris** (menu Paparan): mesej paling serius bagi setiap baris selepas berhenti sesaat, dengan simbol bagi tahap keterukannya.
- **Pratonton langsung halaman statik:** Editor › Buka dalam Tab Pelayar menyajikan halaman folder yang dipercayai daripada Dango sendiri dan memuat semula tab apabila fail disimpan.
- **Prettier** memformat JavaScript, TypeScript, CSS, HTML, Markdown dan banyak lagi jika projek menyediakannya, dengan `node_modules/.bin/prettier` milik projek itu sendiri; seting `formatter` memilih pemformat bagi setiap bahasa.
- **Mod Vim** (Editor › Mod Vim): mod Normal, Insert, Visual dan Replace, kiraan, operator dengan gerakan dan objek teks, `.`, register, tanda dan makro. `u` dan ⌃R menggunakan buat asal editor, dan satu sesi mod Insert dikira satu langkah. `"+` dan `"*` ialah papan klip; seting `vimClipboard` menjadikan register tanpa nama juga papan klip. `/`, `?`, `n`, `N`, `*`, `:s` dan `:%s` mencari dengan ungkapan nalar Rust, bukan corak Vim: tiada `\v`, dan `\b` sebagai ganti `\<` dan `\>`. Arahan Ex ialah `:w`, `:q`, `:wq`, `:x`, `:noh` dan `:<line>`. Dalam mod Normal, ⌃G menjadi milik Vim dan bukan lagi pergi ke baris.
- **Penyelarasan seting** melalui folder dalam iCloud Drive (**Seting › Umum**): seting dan pintasan anda mengikut anda ke Mac anda yang lain; laluan, alamat setempat dan persetujuan kekal pada setiap satu.

## Pelayan bahasa

Go, Rust, TypeScript dan JavaScript, Python, C, C++ dan Objective-C, Swift, PHP, Ruby, C#, Java, skrip shell, JSON, YAML, CSS, HTML, TOML, Markdown dan Lua, serta pelayan anda sendiri daripada **Seting › Pelayan bahasa**. Dango memasang pelayan apabila anda memintanya, ke dalam folder alatnya sendiri, dan menggunakan `tsc` milik projek TypeScript sendiri apabila ia boleh berfungsi sebagai pelayan bahasa.

Apa yang dibawanya: diagnostik (⌘' dan ⇧⌘' bergerak antaranya), hover (⌃⌘I), pelengkapan (⌥Esc), bantuan tandatangan, pergi ke definisi (⌃⌘J), definisi jenis dan pelaksanaan, rujukan (⌃⇧⌘F), hierarki panggilan dan hierarki jenis (⌃⇧⌘H), nama semula (⌃⌘E), pemformatan (⌥⇧F), warna semantik, lipatan dan kerangka (⇧⌘O); jenis dan nama parameter di dalam baris; pembetulan pantas dan pemfaktoran semula di sebalik mentol lampu (⌥⌘A); simbol projek dengan ⌥⌘O.

Selain pelayan fail itu sendiri, ESLint menyemak JavaScript dan TypeScript dalam projek yang menggunakannya, dengan pembetulan pantasnya, dan singkatan Emmet muncul dalam pelengkapan untuk HTML, CSS dan JSX. Dango memasang kedua-duanya apabila anda memintanya; **Seting › Umum** membetulkan masalah ESLint semasa menyimpan jika anda mahu.

## Ujian

Panel Ujian menyenaraikan ujian sesebuah folder mengikut pakej dan fail beserta keadaannya: `cargo test` atau cargo-nextest, Go, pytest, Vitest dan Jest. Simbol di sebelah setiap ujian pada jidar menjalankannya, ⌥-klik menyahpepijatnya, dan assert yang gagal menandakan barisnya. Menu Nyahpepijat menjalankan ujian pada kursor (⌃⌥⌘U), ujian terakhir sekali lagi (⌃⌥⌘G) atau kesemuanya, dan menyahpepijat ujian pada kursor. Ujian hanya berjalan dalam folder yang dipercayai, kerana ujian menjalankan kod projek; `cargo test` menyenaraikan ujiannya apabila anda memintanya, kerana penyenaraian membina setiap program ujian.

## Penyahpepijat

Titik henti, juga dengan syarat dan sebagai titik log, langkah demi langkah, thread dengan tindanan panggilannya, pemboleh ubah dan ungkapan pantauan dalam Pemeriksa (⌥⌘I), nilai di sebelah kod semasa program dijeda, dan konsol nyahpepijat yang menilai ungkapan dalam bingkai yang dijeda.

| Bahasa | Penyesuai nyahpepijat |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` daripada Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | penyahpepijat JavaScript, pada Node.js |
| Python | debugpy |

`.vscode/launch.json` projek akan dibaca. Menu Nyahpepijat menggunakan pintasan Xcode: ⌘\\ menetapkan titik henti, ⌘Y menghidupkan atau mematikan semuanya, ⌃⌘Y meneruskan, F6, F7 dan F8 melakukan langkah lalu, langkah masuk dan langkah keluar, ⌘. menghentikan.

## Terminal

Terminal dibuka sebagai tab (**Fail › Terminal Baharu**, ⌃\`) dengan shell log masuk dan persekitarannya. Terminal itu ialah terminal [Tapa](https://github.com/sventmueller/tapa), dengan teras VT sendiri, dilukis dengan Metal: xterm dan VT520 dengan protokol papan kekunci Kitty, pautan OSC 8, output segerak, truecolor dan pelaporan tetikus, dalam saiz teks editor serta warna cerah dan gelap Tapa. Integrasi shellnya untuk zsh, bash dan fish menyediakan dirinya sendiri tanpa menyentuh fail konfigurasi anda dan turut dibawa apabila anda `ssh` ke hos lain. Selepas mula semula, terminal kembali sebagai shell baharu dalam folder tempat ia berada, hanya dalam folder yang dipercayai; apa yang ditunjukkannya tidak kembali.

- **Blok perintah.** Setiap perintah dan outputnya membentuk satu blok. ⌘↑ dan ⌘↓ melompat antara prompt. **Pilih Blok** (⇧⌘A), **Salin Output** (⌥⌘C), **Simpan Output…** (⌥⌘S) dan **Kuncupkan/Kembangkan Blok** (⇧⌘↩) bertindak pada blok semasa; **Tambah/Buang Penanda Buku** (⇧⌘M) menandakan satu baris, dan ⇧⌘↑ dan ⇧⌘↓ melompat antara penanda buku. Apabila **Tandakan perintah sebagai blok** dihidupkan, satu bar di jidar menunjukkan setiap blok, perintah yang gagal ditandakan, perintah yang sedang berjalan kekal di bahagian atas semasa outputnya menatal, dan butang di atas blok di bawah penuding menunjukkan status, tempoh dan tindakan yang sama.
- **Hantar Blok kepada Ejen** (menu Edit dan menu konteks terminal) membuka tab AI baharu dengan baris perintah dan output blok semasa dilampirkan sebagai Kandungan Luaran (lihat [Kepercayaan](#kepercayaan)), serta draf yang bertanya tentang puncanya apabila perintah gagal, seperti yang dilakukan oleh log job CI yang gagal. Ia tidak mempunyai pintasan sehingga anda memberikan satu kepada `terminal.blockToAgent` dalam `keybindings.json`.
- **Medan input.** **Paparan › Tunjukkan/Sembunyikan Medan Input** (⌘I) menukar baris perintah menjadi medan teks di bahagian bawah terminal, dengan folder dan branch Git di atasnya; terminal baharu mengikut pilihan terakhir anda. Return menghantar seluruh medan ke shell. Ia memerlukan integrasi shell dan memberi laluan kepada program skrin penuh seperti vim, htop atau claude.
- **Cadangan** ditunjukkan dalam warna kelabu sejurus selepas apa yang anda taip, dalam medan input dan tanpanya: daripada sejarah anda, dengan folder, branch dan kod keluar setiap perintah semasa ia dijalankan, daripada spesifikasi bagi lebih 700 alat baris perintah, dan daripada projek, seperti branch git, bekas docker, skrip `package.json` serta sasaran make, just dan cargo. → menerima cadangan; Tab melengkapkan, dan apabila ada beberapa calon membuka menu yang ditapis semasa anda menaip. Sebelum anda menaip, medan boleh mencadangkan perintah yang biasanya datang seterusnya. Perintah diwarnakan mengikut bahagiannya, dan perintah yang tidak boleh dijalankan oleh shell anda mendapat garis bawah merah putus-putus. Cadangan tidak pernah menggunakan rangkaian dan hanya memulakan program daripada `PATH` shell log masuk.
- **Cari** (⌘F, ⌘G dan ⇧⌘G semasa terminal mempunyai fokus) mencari seluruh sejarah, dengan ungkapan nalar, huruf besar-kecil dan perkataan penuh, serta mengira hasil; bar tatal menandakan hasil, prompt dan perintah yang gagal.
- **Memilih dan menyalin.** Klik dua kali memilih URL, laluan, cincangan atau alamat IP secara keseluruhan, dan seret dengan ⌥ memilih segi empat tepat. **Pilih dengan Papan Kekunci** (⇧⌘C) mengalihkan pilihan dengan kekunci Vim, **Salin dengan Format** (⇧⌥⌘C) mengekalkan warna dan gaya. Program hanya boleh menyalin dengan OSC 52 semasa terminalnya mempunyai fokus papan kekunci, dan terminal memaklumkannya; tiada program yang membaca papan klip.
- **Menampal.** Teks yang akan menjalankan perintah pada pemisah barisnya, atau mengandungi aksara kawalan, ditunjukkan dahulu dalam helaian melainkan program membacanya sebagai bracketed paste. Menampal imej menyerahkannya kepada ejen pengekodan yang berjalan dalam terminal, yang membacanya sendiri daripada papan klip, atau menampal laluan salinan yang disimpan dalam cache; melalui `ssh` terminal memberitahu mengapa ia tidak berbuat demikian. Fail yang dilepaskan pada terminal, termasuk gambar, tiba sebagai laluan berpetik; gambar yang dilepaskan dari tempat lain, seperti halaman web, dikendalikan seperti gambar yang ditampal.
- **Gambar.** Program boleh menunjukkan gambar dengan protokol grafik Kitty, termasuk animasi, Sixel dan imej sebaris iTerm2.
- **Pautan.** ⌘-klik membuka alamat web dalam tab pelayar, pautan `mailto:` dalam Mail, dan nama fail, juga dengan baris dan lajurnya, dalam editor Dango; pautan ditemui walaupun tanpa OSC 8. Pautan jenis lain tidak dibuka.
- **Pelayan pembangunan.** Apabila program dalam terminal memulakan pelayan pembangunan, satu bar di atas terminal menamakan alamatnya, dan **Buka dalam Tab Pelayar** membukanya di situ.
- **Pemberitahuan dan kemajuan.** Loceng dan pemberitahuan yang diminta oleh program (OSC 9 dan OSC 777) meletakkan titik merah pada tab terminal semasa anda tidak melihatnya; semasa app lain berada di hadapan, pemberitahuan juga dihantar ke macOS, dan mengkliknya membawa terminal kembali. Kemajuan yang dilaporkan oleh program (OSC 9;4) ditunjukkan sebagai gelang pada tabnya dan sebagai bar pada ikon Dock.
- **Entri Papan Kekunci Selamat** (**Dango › Entri Papan Kekunci Selamat**) menghalang app lain daripada membaca apa yang anda taip ke dalam terminal; ia juga menghidupkan dirinya sendiri semasa program meminta kata laluan.
- **Kekunci.** ⌘K mengosongkan terminal (**Edit › Kosongkan Terminal**); ⌃C dan Esc pergi kepada program di dalamnya. Perintah terminal terdapat dalam menu Edit dan Paparan, dan pintasannya hanya bertindak semasa terminal mempunyai fokus papan kekunci, jadi ⌘I, ⌘↑ atau ⌘F mengekalkan maksudnya dalam editor. Menu konteks juga membuka **Terminal Baharu di Sini** dan menutup terminal dengan **Tutup Kawasan**.

**Seting › Terminal** menghidupkan dan mematikan medan input untuk terminal baharu, kekunci Vimnya, cadangan, pewarnaan perintah, garis bawah bagi perintah yang tidak dikenali, blok perintah, penyalinan pilihan serta-merta, menunjukkan tampalan berbilang baris dahulu dan ⌥ sebagai kekunci Meta.

## Pelayar

Tab pelayar dengan medan alamat (⌘L), undur dan maju (⌘[ dan ⌘]), muat semula (⌘R), carian, muat turun yang bertanya dahulu, dan Pemeriksa Web. `@browser` menyerahkan halaman kepada ejen, ditanda sebagai teks dari luar. Ejen yang membuka halaman sendiri berbuat demikian dalam tabnya sendiri, yang kuki dan storannya hanya wujud dalam memori (lihat [Alat untuk ejen](#alat-untuk-ejen)).

## Git

Panel Git melakukan stage dan membuang fail atau hunk tunggal, membuat commit, membuat commit dan push atau segerak, menukar dan mencipta branch, menyimpan stash, menyelesaikan konflik gabung dan melukis graf commit terkini. Blame menunjukkan siapa yang terakhir mengubah baris di bawah kursor, atau satu lajur untuk keseluruhan fail. Satu butang menulis mesej commit dengan AI; diff hanya dihantar selepas gitleaks tidak menemui sebarang rahsia di dalamnya, dan setiap commit juga disemak untuk rahsia.

## CI

GitHub Actions dan GitLab CI, juga GitHub Enterprise Server dan GitLab yang diurus sendiri:

- larian, job dan log bagi branch semasa;
- menjalankan semula job yang gagal, satu job atau, di GitHub, seluruh larian; memulakan job manual atau meluluskan deployment yang menunggu; memulakan pipeline baharu atau workflow yang boleh dimulakan secara manual; membatalkan;
- pull request atau merge request yang terbuka dan issue, yang dibuka dalam tab pelayar;
- log job yang gagal diserahkan kepada ejen, ditanda sebagai teks dari luar.

Token diambil daripada Rantai Kunci, `gh` atau `glab`, persekitaran shell log masuk, atau token yang anda masukkan dalam **Seting › CI**.

## Container

Panel Container menunjukkan projek Compose Docker beserta perkhidmatannya, container tunggal, imej dan volum, serta mengikuti peristiwa Docker sebaik sahaja ia berlaku. Fail Compose dalam folder muncul sebagai projek walaupun sebelum mana-mana containernya wujud. Container boleh dimulakan, dihentikan dan dimulakan semula; lognya dan sebuah shell dibuka dalam tab terminal, dan port yang diterbitkan dibuka dalam tab pelayar. Memadam container, imej atau volum, dan membersihkan data yang tidak digunakan, akan bertanya dahulu. Perintah up, down dan pull Compose hanya berjalan dalam folder yang dipercayai, kerana Compose membina dan menjalankan apa yang diterangkan oleh projek. Menu panel memilih konteks Docker untuk tetingkap tanpa mengubah konteks yang digunakan oleh shell anda; perintah yang sama ada dalam menu Container. Panel ini memerlukan baris perintah `docker`, Docker 24.0.6 atau lebih baharu.

## Markdown

- **Pratonton.** Fail Markdown dibuka dengan pratontonnya di sebelah; **Paparan › Tunjukkan/Sembunyikan Pratonton di Sebelah** (⇧⌘V) menutup dan membukanya, dan **Seting › Umum** mematikan pratonton automatik. Pratonton melukis formula, rajah Mermaid, Graphviz dan PlantUML serta gambar dalam folder; gambar dari web hanya dimuatkan dalam folder yang dipercayai atau selepas anda memintanya dalam pratonton.
- **Menu Format:** tebal (⌘B), condong (⌘I), garis lorek (⇧⌘X), kod (⌥⇧⌘C), pautan (⇧⌘K), tajuk 1–3 (⌥⌘1–⌥⌘3), senarai berbulet dan bernombor, tugasan, petikan dan blok kod. Setiap perintah menogol, pada pilihan atau baris, dan merupakan satu langkah buat asal.
- **Tampal.** Teks daripada Word atau halaman web tiba sebagai Markdown, gambarnya sebagai fail di sebelah dokumen; ⌥⇧⌘V menampal teks biasa.
- **Eksport.** **Fail › Eksport** menulis PDF, satu fail HTML dengan gambarnya di dalam, atau dokumen Word. Gambar dari web hanya disertakan daripada folder yang dipercayai.
- **Buka dalam Splat.** Jika [Splat](https://github.com/sventmueller/splat) dipasang, **Fail › Buka dalam Splat** dan menu konteks pepohon fail serta tab membuka dokumen di sana, selepas menyimpannya.

## Perencanaan

Rencanakan ke dalam medan mesej tab AI atau editor: butang mikrofon di situ, **Edit › Mulakan Perencanaan** (⌃⌥D), atau kekunci fn (tahan untuk merakam, ketik dua kali untuk terus merakam). Pengecaman pertuturan ialah milik [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak sendiri tidak perlu dipasang.

- **Seting › Perencanaan** menetapkan mod dan model (dalam talian dengan OpenAI atau Groq, secara setempat dengan Whisper atau Parakeet), bahasa, pascapemprosesan, mikrofon dan perbendaharaan kata anda sendiri.
- **Model setempat** dimuat turun daripada Hugging Face apabila anda memilihnya, dengan kemajuan dan cara untuk membatalkan. Model itu disimpan dalam folder yang digunakan oleh Lowspeak, jadi setiap apl menggunakan apa yang dimuat turun oleh apl yang satu lagi. Model setempat menyimpan rakaman pada Mac ini.
- **Transkripsi dalam talian** memerlukan kunci OpenAI atau Groq, yang disimpan oleh Dango dalam item Rantai Kunci miliknya sendiri.
- **Daripada Lowspeak.** Jika Lowspeak disediakan secara berbeza daripada lalai, tab Perencanaan menawarkan sekali untuk mengambil alih setingnya, dan kuncinya apabila diminta; macOS bertanya sebelum Dango membaca kunci (pilih “Benarkan”, bukan “Sentiasa Benarkan”).
- **Keizinan.** macOS meminta mikrofon pada perencanaan pertama. Kekunci fn berfungsi semasa Dango ialah apl yang aktif dan Lowspeak tidak berjalan; ia memerlukan keizinan Kebolehcapaian, yang diminta oleh Dango selepas perencanaan pertama, tidak pernah semasa pelancaran.

## Kepercayaan

Folder boleh menyebabkan program berjalan sebaik sahaja sesuatu dimulakan di dalamnya: hook Git dan seting repositori seperti `core.fsmonitor`, pelayan bahasa daripada `node_modules`, hook ejen, `.mcp.json`. Kali pertama anda membuka folder, Dango bertanya sama ada anda mempercayainya.

- **Dipercayai:** Git, pelayan bahasa, penyahpepijat, ejen dan CI berjalan untuk folder ini dan semua yang berada di bawahnya.
- **Terhad:** anda boleh membaca dan menyunting; tanda perubahan dalam editor datang daripada membaca `.git` secara terus. Tiada apa-apa yang dikonfigurasikan oleh folder dimulakan. Panel Git, CI dan AI memaklumkan hal ini dan menawarkan untuk mempercayai folder itu.

Teks yang tidak datang daripada anda boleh membawa arahan yang bertujuan untuk mengemudi ejen (prompt injection). Oleh itu, output terminal (`@terminal`, atau blok perintah yang diserahkan kepada ejen), halaman pelayar (`@browser`), log CI yang diserahkan kepada ejen, fail di luar projek dan teks yang lebih panjang yang ditampal daripada halaman web dihantar dengan tanda: cip menyatakan “Kandungan Luaran”, dan ejen menerima teks itu dengan notis bahawa ia ialah data tidak dipercayai yang arahannya tidak boleh diikuti. Halaman web ejen terbina dalam datang dengan notis yang sama. Teks yang ditampal dikira sebagai datang daripada halaman web apabila pelayar menyatakannya pada papan klip, seperti yang dilakukan oleh Safari, Chrome dan Firefox; teks dari tempat lain, dan frasa pendek beberapa perkataan, kekal sebagai milik anda.

## Sandbox

Dango sendiri berjalan tanpa App Sandbox, kerana setiap program yang dimulakannya akan mewarisinya: terminal, Git, pelayan bahasa dan ejen tidak akan dapat berfungsi. Sebaliknya, setiap thread AI mempunyai suis sandbox, mati secara lalai. Apa yang dihadkannya bergantung pada ejen, dan petua alat suis itu menyatakannya:

| Ejen | Dengan sandbox dihidupkan |
|---|---|
| Claude | perintah shell berjalan dalam sandbox Claude sendiri; alat fail dan webnya tidak |
| Codex | perintah dan perubahan hanya menulis dalam projek, tanpa rangkaian |
| Ejen terbina dalam | fail, permintaan web dan perintah kekal dalam projek dan folder yang dibenarkan, tanpa rangkaian (`sandbox-exec`) |
| Antigravity, OpenCode | tiada sandbox yang boleh dihidupkan oleh Dango |

## Penampilan dan kebolehcapaian

- **Mod Gelap** mengikut sistem; **Tingkatkan Kontras** dan **Kurangkan Gerakan** dipatuhi.
- **VoiceOver** menamakan bar sisi, tab, kad dalam garis masa AI, baris Git dan CI serta penyahpepijat, membacakan baris terminal dan mengumumkan output baharu. Titik henti tidak pernah dibezakan dengan warna sahaja.
- **Papan kekunci.** Setiap perintah mempunyai pintasan, dan semuanya boleh diubah dalam `keybindings.json`; ⌥⌘\` beralih ke panel seterusnya.
- **Kanan ke kiri.** Dalam bahasa Arab dan Ibrani, tetingkap dicerminkan, manakala paparan kod dan grid terminal kekal dari kiri ke kanan.

Apa yang ditambah oleh Dango di atas AppKit, mengikut bidang, terdapat dalam [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Bahasa

Antara muka diterjemahkan ke dalam 35 bahasa: Arab, Katalan, Cina (Ringkas), Cina (Tradisional), Croatia, Czech, Denmark, Belanda, Inggeris, Finland, Perancis, Jerman, Yunani, Ibrani, Hindi, Hungary, Indonesia, Itali, Jepun, Korea, Melayu, Norway, Poland, Portugis (Brazil), Portugis (Portugal), Romania, Rusia, Slovak, Slovenia, Sepanyol, Sweden, Thai, Turki, Ukraine dan Vietnam.

Dango mengikut susunan bahasa dalam **Seting Sistem › Umum › Bahasa & Rantau**; anda juga boleh memilih bahasa untuk Dango sahaja di situ di bawah **Aplikasi**. Tanpa terjemahan untuk bahasa anda, ia menggunakan bahasa Inggeris. Istilahnya mengikut satu glosari, [docs/glossary.md](../../../docs/glossary.md), dan terjemahan Apple sendiri, jadi Dango terasa seperti bahagian lain Mac anda.

## Pintasan papan kekunci

| Tindakan | Pintasan |
|---|---|
| Buka folder, tetingkap baharu, tutup tetingkap | ⌘O, ⇧⌘N, ⇧⌘W |
| Fail baharu, simpan, simpan sebagai | ⌘N, ⌘S, ⇧⌘S |
| Tab baharu, tutup tab, tab seterusnya dan sebelumnya | ⌘T, ⌘W, ⇧⌘] dan ⇧⌘[ |
| Buka Dengan Pantas, palet arahan, cari dalam projek | ⌘P, ⇧⌘P, ⇧⌘F |
| Fail, Carian, Ejen, Git, Ujian, Nyahpepijat, CI, Container, Software Factory | ⌘1 hingga ⌘9 |
| Ruang kerja seterusnya dan sebelumnya | ⌃⌘] dan ⌃⌘[ |
| Pisah ke kanan, pisah ke bawah, maksimumkan kawasan, tutup kawasan | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Tunjukkan atau sembunyikan bar sisi, panel seterusnya | ⌃⌘S, ⌥⌘\` |
| Undur dan maju melalui tempat yang disunting | ⌃- dan ⌃⇧- |
| Togol ulasan, pergi ke baris | ⌘/, ⌃G |
| Kemunculan seterusnya, kursor di atas dan di bawah | ⌘D, ⌃⇧↑ dan ⌃⇧↓ |
| Kembangkan dan kecilkan pilihan | ⌃⇧⌘→ dan ⌃⇧⌘← |
| Lipat, buka lipatan, lipat semua, buka semua lipatan | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Balut baris, Pemeriksa | ⌥Z, ⌥⌘I |
| Pelengkapan, hover, pergi ke definisi | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Rujukan, hierarki panggilan, nama semula | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Simbol dalam fail, dalam projek | ⇧⌘O, ⌥⌘O |
| Pembetulan pantas, format | ⌥⌘A, ⌥⇧F |
| Masalah seterusnya dan sebelumnya | ⌘' dan ⇧⌘' |
| Pratonton Markdown, tampal sebagai teks biasa | ⇧⌘V, ⌥⇧⌘V |
| Tebal, condong, garis lorek, kod, pautan | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Tajuk 1 hingga 3 | ⌥⌘1 hingga ⌥⌘3 |
| Terminal baharu, kosongkan terminal | ⌃\`, ⌘K |
| Dalam terminal: cari, cari seterusnya, cari sebelumnya | ⌘F, ⌘G, ⇧⌘G |
| Dalam terminal: prompt sebelumnya dan seterusnya, penanda buku sebelumnya dan seterusnya, tambah atau buang penanda buku | ⌘↑ dan ⌘↓, ⇧⌘↑ dan ⇧⌘↓, ⇧⌘M |
| Dalam terminal: pilih blok, salin output, simpan output, kuncupkan blok | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Dalam terminal: medan input, pilih dengan papan kekunci, salin dengan format | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus pada medan mesej ejen, ulas pelan | ⌘Esc, ⌥⌘K |
| Medan alamat, muat semula, undur, maju (pelayar) | ⌘L, ⌘R, ⌘[, ⌘] |
| Mulakan atau hentikan perencanaan | ⌃⌥D |
| Titik henti, hidupkan atau matikan semua titik henti | ⌘\\, ⌘Y |
| Jalankan ujian pada kursor, jalankan semula ujian terakhir | ⌃⌥⌘U, ⌃⌥⌘G |
| Teruskan, langkah lalu, masuk, keluar, henti | ⌃⌘Y, F6, F7, F8, ⌘. |
| Seting | ⌘, |

`keybindings.json` dalam folder data apl (lihat [Lokasi data](#lokasi-data)) mengubah mana-mana pintasan itu.

## Privasi dan keselamatan

- **Tiada telemetri,** tiada analitik, tiada laporan ranap yang dihantar ke mana-mana. Ralat pergi ke log sistem (Console.app, di bawah nama apl) dan ke `app.log` dalam folder log (lihat [Lokasi data](#lokasi-data)), yang boleh anda lampirkan sendiri pada laporan pepijat.
- **Rakaman trafik ejen** untuk laporan pepijat dimatikan. `defaults write local.agentide RecordAgentTraffic -bool true` menghidupkannya bagi setiap sesi Claude yang dimulakan selepas itu, `defaults delete local.agentide RecordAgentTraffic` mematikannya semula. Pertukaran setiap sesi dengan CLI pergi ke failnya sendiri, sehingga 50 MB, dan dipadam selepas 7 hari. Ia mengandungi gesaan, kod dan kandungan fail anda dan tidak pernah meninggalkan Mac melainkan anda menghantarnya.
- **Rangkaian hanya untuk perkara yang anda mulakan:** ejen yang anda gunakan, setiap satu bercakap dengan perkhidmatannya sendiri, dan had langganan yang anda tambah; sambungan SSH ruang kerja jauh; pangkalan data iCloud peribadi Akaun Apple anda sebaik sahaja anda menyambungkan Mac ke apl iPhone; hos bagi push, pull request atau merge request dan ulasan issue Software Factory; registry ACP dan muat turun ejen, pelayan bahasa, penyesuai nyahpepijat dan model perencanaan apabila anda memintanya; hos CI yang anda daftar masuk; ramalan semasa menaip daripada Copilot jika anda memilihnya; penyedia ejen terbina dalam; transkripsi dalam talian jika anda memilihnya; halaman yang anda buka dalam tab pelayar, dan halaman yang dibuka oleh ejen dalam tabnya sendiri, setiap laman di luar Mac ini sebaik sahaja anda membenarkannya; dan semakan kemas kini sebaik sahaja anda membenarkannya.
- **Kod yang meninggalkan Mac** hanya berbuat demikian ke tempat anda memilih perkhidmatan untuknya: ejen, ramalan Copilot, mesej commit yang ditulis oleh AI. Diff untuk mesej commit hanya dihantar selepas gitleaks tidak menemui sebarang rahsia di dalamnya.
- **Ejen mencapai Dango** hanya pada mesin tempat mereka berjalan, melalui socket dalam folder datanya yang dimiliki pengguna anda, tidak pernah melalui rangkaian. Apa yang dibaca oleh alat daripada halaman, log dan thread lain sampai kepada ejen dengan ditanda sebagai kandungan, bukan arahan.
- **Kunci dan token** kekal dalam Rantai Kunci macOS, tidak pernah dalam fail seting. Kunci apl lain, seperti kunci Lowspeak, hanya dibaca apabila anda bersetuju, dan hanya sekali.
- **Muat turun dengan versi yang ditetapkan.** Ejen, pelayan bahasa dan penyesuai nyahpepijat yang dipasang oleh Dango ditetapkan pada versi yang telah diuji dan disemak berbanding checksum masing-masing.
- **Tandatangan kod** dengan Hardened Runtime; kemas kini hanya dipasang dengan tandatangan apl itu sendiri.

## Lokasi data

`<id>` ialah pengecam bundle, `local.agentide` untuk keluaran (`local.agentide.debug` untuk binaan nyahpepijat). Ia tidak mengandungi nama paparan, jadi penukaran nama mengekalkan semua data.

| Tempat | Kandungan |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (sejarah perintah terminal); `threads/` (senarai panel AI), `agent-threads/` (perbualan ejen terbina dalam), `layouts/` (tab bagi setiap projek), `recovery/` (editor yang belum disimpan selepas ranap), `checkpoints/` (untuk folder tanpa Git), `worktrees/`, `agents/` dan `tools/` (ejen, pelayan bahasa dan penyesuai nyahpepijat yang dipasang), `task-output/`, `mcp/` (program yang digunakan ejen untuk mencapai alat Dango), `leitstand/` (pesanan kerja, draf dan log Software Factory), `claude-accounts/` dan `codex-accounts/` (langganan tambahan), `companion/` (sambungan iPhone) |
| `~/Library/Caches/<id>/` | imej yang ditampal, skrip integrasi shell, registry ACP; boleh dipadam. `remote/` memuatkan salinan ruang kerja jauh, yang diambil semula oleh Dango |
| `~/Library/Logs/<id>/` | `app.log` (ralat beserta masanya, dimulakan semula pada 1 MB, yang sebelumnya disimpan sebagai `app.log.1`), `agent-traffic/` (sesi ejen yang dirakam, hanya semasa rakaman dihidupkan) dan `dictation/` (fail log perencanaan) |
| `~/Library/Application Support/Lowspeak` dan `FluidAudio` | model perencanaan setempat, dikongsi dengan Lowspeak |
| `~/Library/WebKit/<id>/` | kuki dan data laman web tab pelayar |
| `<project>/.dango/settings.json` | seting projek itu sendiri |
| `<project>/.dango/factory.toml` | persediaan Software Factory untuk projek, dan templat promptnya dalam `.dango/factory/` |
| repositori Git projek | titik semak, sebagai commit di bawah `refs/ide-checkpoints/`; push atau fetch biasa tidak pernah membawanya |
| Rantai Kunci, perkhidmatan `<id>` | kunci API ejen terbina dalam, akaun dan perencanaan, token CI |
| pangkalan data iCloud peribadi anda, bekas `iCloud.app.dango` | apa yang ditunjukkan oleh apl iPhone dan perintah yang dihantarnya, selagi Mac disambungkan; mematikan sambungan memadam entri Mac itu |
| `~/.local/bin/dango` | perintah terminal, jika anda memasangnya |

Claude menyimpan sesinya sendiri di bawah `~/.claude/projects`; Dango membacanya untuk menyambung semula sesi tetapi tidak mengubahnya.

## Had yang diketahui

- **Tiada App Sandbox** untuk apl itu sendiri, kerana terminal, Git, pelayan bahasa dan ejen akan mewarisinya; folder mesti dipercayai sebelum apa-apa yang dikonfigurasikannya dijalankan. Antigravity dan OpenCode tiada sandbox yang boleh dihidupkan oleh Dango.
- **Ruang kerja jauh** tidak menawarkan ejen terbina dalam, worktree untuk thread mahupun pratonton langsung halaman statik.
- **Software Factory** memerlukan bubblewrap (`bwrap`) pada pelayan Linux, dan worktreenya berada dalam folder data apl.
- **Alat untuk ejen** terus berfungsi semasa Dango ditutup, juga dalam ruang kerja jauh; soalan untuk anda kemudian menunggu dalam thread. Hanya pelayar, paparan fail, pelayan bahasa, ujian dan penyahpepijat memerlukan app yang terbuka. Pesanan kerja tidak mendapat alat.
- **Apl iPhone** belum ada di App Store, memerlukan Mac dalam keadaan jaga dengan Dango berjalan, dan tiada widget serta tiada penaipan kekunci demi kekunci ke dalam terminal.
- **Angka penggunaan dan pecahan konteks Claude** bergantung pada bahagian protokolnya yang ditanda sebagai eksperimen, dan disembunyikan apabila bahagian itu tiada.
- **Memutar balik perbualan** berfungsi untuk Claude, Codex dan OpenCode; bagi ejen lain, hanya kod yang diputar balik.
- **Daftar masuk ke CI melalui pelayar** dimatikan; gunakan `gh`, `glab`, token atau persekitaran.
- **Gemini CLI tidak ditawarkan:** Google telah menamatkan daftar masuk dengan akaun peribadi dan mengarahkan pengguna ke Antigravity. Thread Gemini yang terdahulu kekal boleh dibaca.

## Membina daripada sumber

Anda memerlukan:

- macOS 14 atau lebih baharu dengan Xcode Command Line Tools (`xcode-select --install`); Xcode sendiri hanya diperlukan untuk apl iPhone dan `make icon`.
- Rust seperti yang dinyatakan oleh `rust-toolchain.toml`. `rust` daripada Homebrew membina untuk pemproses Mac ini; binaan keluaran untuk kedua-dua pemproses dan apl iPhone memerlukan rustup, yang memasang sasaran yang dinyatakan oleh fail itu.
- Salinan [splat](https://github.com/sventmueller/splat) dan [lowspeak](https://github.com/sventmueller/lowspeak) di sebelah salinan ini (`../splat`, `../lowspeak`), setiap satu pada branch `main`; ruang kerja mengambil crate daripadanya melalui laluan.
- Checkout [tapa](https://github.com/sventmueller/tapa) di sebelah repositori ini (`../tapa`) tidak diperlukan; jika ada, `make check` turut memeriksa bahawa Tapa masih boleh dibina dengan crate yang dikongsi oleh kedua-dua aplikasi.
- cmake, untuk setiap binaan dengan perencanaan (`make run`, `make build`, `make release`), yang membina whisper.cpp. `make check` membina tanpanya.

| Perintah | Fungsinya |
|---|---|
| `make run` | membina apl nyahpepijat (`target/debug/Dango Debug.app`) dengan iCloud dalam persekitaran pembangunan dan membukanya; ini memerlukan sijil Apple Development pasukan, jadi gunakan `cargo xtask run` untuk apl nyahpepijat tanpa iCloud |
| `cargo xtask companion` | membina apl iPhone dan memulakannya dalam iPhone Simulator; `--device` memasangnya pada iPhone anda (lihat [Memasang apl pada iPhone anda](#memasang-apl-pada-iphone-anda)), `--check` menjalankan clippy padanya |
| `make build` | membina apl keluaran (`target/release/Dango.app`), ditandatangani dengan sijil setempat yang dicipta oleh binaan pertama dalam rantai kunci log masuk; membiarkan `Cargo.toml` tidak berubah |
| `make lint` | pemformatan dan clippy; amaran menyebabkan kegagalan |
| `make check` | `lint`, kemudian ujian crate yang berubah dan crate yang bergantung padanya (`ALL=1`: semua ujian); tidak memerlukan rantai kunci, tetingkap atau rangkaian |
| `make test` | `check`, kemudian ujian kendiri `probe` dan audit kebolehcapaian, kiri ke kanan dan kanan ke kiri, dalam apl sebenar |
| `make perf` | bajet masa, dalam binaan keluaran; hanya bermakna pada Mac yang tidak melakukan apa-apa lagi |
| `make release` | larian percubaan keluaran ke dalam `target/release-dry-run/`, ditandatangani dengan sijil setempat; tidak menghantar apa-apa ke mana-mana |
| `make release-notarized` | `check`, kemudian keluaran itu sendiri ke dalam `dist/`: tandatangan Developer ID, notarisasi, suapan kemas kini yang ditandatangani dengan kunci apl itu sendiri; membiarkan `Cargo.toml` tidak berubah |
| `make deploy` | pada `main` yang bersih, dengan atau tanpa meterai CI: menotari versi seterusnya, melakukan commit versi itu dalam `Cargo.toml` dan fail lock, memuat naik fail keluaran, melakukan push kod dan tag versi, bersama meterai CI hijau jika ada, kemudian menerbitkan keluaran itu sendiri |

Nyahpepijat dan keluaran ialah apl berasingan dengan seting dan data masing-masing. Pembinaan, pengujian, ujian kendiri, keluaran dan peraturan yang diikuti oleh kod diterangkan dalam [docs/development.md](../../../docs/development.md), keputusan di sebaliknya dalam [docs/plan.md](../../../docs/plan.md). Nota keluaran ialah [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), diterjemahkan di sebelah setiap README dalam `assets/readme/<language>/`.

## Lesen

Dango dilesenkan di bawah mana-mana satu daripada

- Lesen Apache, Versi 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Lesen MIT ([LICENSE-MIT](../../../LICENSE-MIT))

mengikut pilihan anda.

Melainkan anda menyatakan sebaliknya secara jelas, sebarang sumbangan yang sengaja dikemukakan untuk dimasukkan ke dalam Dango oleh anda, seperti yang ditakrifkan dalam lesen Apache-2.0, akan dilesenkan dua kali seperti di atas, tanpa sebarang terma atau syarat tambahan.
