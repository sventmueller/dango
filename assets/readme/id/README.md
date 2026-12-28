<p><img src="../../readme-icon.png" alt="Ikon Dango" width="147" height="147"></p>

# Dango

**Editor macOS asli untuk bekerja dengan agen pemrograman.**

Dango menyatukan kode, agen yang mengubahnya, dan semua hal di sekitarnya dalam satu jendela, dengan setiap proyek sebagai ruang kerja di bar sampingnya, di Mac ini atau di server melalui SSH: editor dengan server bahasa dan prediksi saat mengetik, terminal, browser, Git, CI, debugger, dan utas AI dengan Claude, Codex, Antigravity, OpenCode, atau agen yang dibangun ke dalam app. Software Factory mengubah sebuah tujuan menjadi order kerja yang direncanakan, dibangun, dan diperiksa oleh agen, sementara Anda menyetujui rencananya dan menerima hasilnya, dan app iPhone mengawasi agen Anda saat Anda jauh dari Mac. Setiap agen bekerja di lini masa yang sama, bertanya sebelum mengubah file atau menjalankan perintah, dan meninggalkan checkpoint sebelum setiap prompt, sehingga Anda dapat meninjau dan membatalkan apa yang dilakukannya, pesan demi pesan. Tidak ada yang dikonfigurasi oleh sebuah folder yang berjalan sebelum Anda memercayainya, dan teks dari luar sampai ke agen dengan tanda tidak tepercaya. Diktekan ke editor dan kolom pesan; pengenalan suara bisa tetap di Mac Anda. Dango ditulis dalam Rust di atas kontrol AppKit asli, tanpa Electron, berbicara dalam 35 bahasa, dan tidak memiliki telemetri.

[![Unduh Dango (Apple Silicon)](https://img.shields.io/badge/Unduh_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Unduh Dango (Intel)](https://img.shields.io/badge/Unduh_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): ditandatangani dan dinotarisasi oleh Apple, untuk macOS 14 atau lebih baru di Apple Silicon dan Intel.

**Menemukan bug?** [Buka issue](https://github.com/sventmueller/dango/issues/new) dan sebutkan dengan agen apa dan di jenis proyek apa bug itu terjadi.

[![Rust edisi 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 atau lebih baru](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon dan Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit melalui objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 bahasa antarmuka](https://img.shields.io/badge/languages-35-4C9A2A) ![Tanpa telemetri](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Ditandatangani dengan Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Lisensi: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#lisensi)

**Bahasa Indonesia** · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · [Tiếng Việt](../vi/README.md) · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Daftar isi

- [Fitur sekilas](#fitur-sekilas)
- [Persyaratan](#persyaratan)
- [Instalasi](#instalasi)
- [Memulai](#memulai)
- [Ruang kerja](#ruang-kerja)
  - [Ruang kerja jarak jauh](#ruang-kerja-jarak-jauh)
- [Agen AI](#agen-ai)
  - [Lini masa](#lini-masa)
  - [Izin dan mode](#izin-dan-mode)
  - [Checkpoint dan worktree](#checkpoint-dan-worktree)
  - [Alat untuk agen](#alat-untuk-agen)
  - [Menyerahkan utas](#menyerahkan-utas)
  - [Akun](#akun)
- [Software Factory](#software-factory)
- [Otomatisasi](#otomatisasi)
- [App iPhone](#app-iphone)
  - [Memasang app di iPhone Anda](#memasang-app-di-iphone-anda)
- [Editor](#editor)
- [Server bahasa](#server-bahasa)
- [Tes](#tes)
- [Debugger](#debugger)
- [Terminal](#terminal)
- [Browser](#browser)
- [Git](#git)
- [CI](#ci)
- [Container](#container)
- [Markdown](#markdown)
- [Dikte](#dikte)
- [Kepercayaan](#kepercayaan)
- [Sandbox](#sandbox)
- [Tampilan dan aksesibilitas](#tampilan-dan-aksesibilitas)
- [Bahasa](#bahasa)
- [Pintasan papan ketik](#pintasan-papan-ketik)
- [Privasi dan keamanan](#privasi-dan-keamanan)
- [Lokasi data](#lokasi-data)
- [Batasan yang diketahui](#batasan-yang-diketahui)
- [Membangun dari kode sumber](#membangun-dari-kode-sumber)
- [Lisensi](#lisensi)

## Fitur sekilas

- **Semua agen dalam satu lini masa.** Claude melalui perintah `claude` miliknya sendiri, Codex, Antigravity, dan OpenCode melalui Agent Client Protocol, lebih banyak lagi dari registri ACP, serta agen yang dibangun ke dalam app untuk Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama, dan LM Studio. Jawaban, panggilan alat, permintaan izin, rencana, daftar tugas, subagen, dan tugas latar belakang tampak sama, agen mana pun yang berjalan.
- **Tinjau dan batalkan.** Sebelum setiap prompt, Dango menyimpan checkpoint. Apa yang diubah agen dapat ditinjau dan dibatalkan per pesan, dan sebuah utas dapat bekerja di worktree Git miliknya sendiri lalu menyerahkan hasilnya melalui gabungkan atau cherry-pick.
- **Agen yang memakai Dango.** Setiap agen mendapat alat Dango tanpa penyiapan: ia memulai dan mengikuti agen lain, bertanya ke server bahasa, melihat halaman Anda di tab browser miliknya sendiri, dan membaca terminal serta log CI. Apa pun yang berdampak ditanyakan dulu kepada Anda. Utas yang mencapai batasnya berlanjut dengan agen lain.
- **Ruang kerja, lokal dan jarak jauh.** Setiap proyek adalah ruang kerja di bar samping jendela; satu klik beralih, dan yang lain tetap berjalan. Ruang kerja juga dapat berada di server: Dango terhubung dengan `ssh` milik Anda sendiri, menjalankan terminal, Git, dan agen di sana, dan menyimpan salinan hanya-baca di Mac. File, terminal, halaman web, utas AI, diff, dan pratinjau adalah tab macOS, dan sebuah tab dapat dipisah menjadi beberapa area. Bar samping berisi Ruang Kerja, File, Pencarian, Agen, Software Factory, Otomatisasi, Git, Tes, Debug, Container, dan CI.
- **Software Factory.** Order kerja adalah tujuan dengan kriteria yang dapat Anda periksa. Agen dengan peran tetap merencanakan, membangun, dan meninjaunya di worktree tersendiri; Anda menyetujui rencananya dan menerima hasilnya, dan tidak ada yang digabungkan tanpa Anda.
- **Otomatisasi.** Prompt untuk agen, skrip, atau order kerja pada waktu yang Anda tentukan, di Mac ini atau di server, juga saat Dango tertutup. Issue dari GitHub dan GitLab baru dikerjakan setelah direstui maintainer.
- **App iPhone.** Ruang kerja, utas agen, order kerja, Git, CI, terminal, dan file Anda di ponsel, melalui iCloud Anda sendiri: jawab pertanyaan agen, kirim prompt, lihat apa yang diubahnya, atau berbicaralah dengan app di mobil. App ini belum ada di App Store; lihat [Memasang app di iPhone Anda](#memasang-app-di-iphone-anda).
- **Editor kode sungguhan.** Warna sintaksis, beberapa titik sisip, pelipatan, `.editorconfig`, server bahasa untuk 21 bahasa dengan pelengkapan, buka definisi, referensi, ganti nama, perbaikan cepat, dan hierarki, serta prediksi saat mengetik dari GitHub Copilot atau model lokal.
- **Debugger, Git, dan CI bawaan.** Breakpoint dan eksekusi langkah demi langkah untuk Rust, C, C++, Swift, Go, JavaScript, TypeScript, dan Python; stage hunk satu per satu, branch, stash, konflik, dan grafik commit; run, job, dan log dari GitHub Actions dan GitLab CI.
- **Terminal dari Tapa.** Blok perintah yang keluarannya dapat Anda salin, simpan, atau serahkan ke agen, bidang input dengan saran dari riwayat Anda dan proyek, pencarian di seluruh riwayat, gambar dari Kitty, Sixel, dan iTerm2, serta notifikasi dan kemajuan dari program yang berjalan di dalamnya.
- **Berhati-hati dengan folder Anda.** Folder yang tidak Anda percayai tidak memulai apa pun: tidak ada proses Git, server bahasa, hook, atau agen. Perintah Git yang merusak tidak pernah diizinkan selamanya, dan commit diperiksa dari rahasia.
- **Dikte.** Berbicaralah ke editor dan kolom pesan, secara online melalui OpenAI atau Groq, atau secara lokal dengan Whisper dan Parakeet.
- **Asli sepenuhnya.** Jendela, tab, menu, dan bar alat AppKit, TextKit 2 untuk editor, Metal untuk terminal, WebKit hanya di tab browser. Mode gelap, Tingkatkan Kontras, dan VoiceOver bekerja seperti di setiap app Mac.
- **Dalam bahasa Anda.** Antarmuka tersedia dalam 35 bahasa: Arab, Katala, Tionghoa (Sederhana), Tionghoa (Tradisional), Kroasia, Ceko, Denmark, Belanda, Inggris, Finlandia, Prancis, Jerman, Yunani, Ibrani, Hindi, Hungaria, Indonesia, Italia, Jepang, Korea, Melayu, Norwegia, Polandia, Portugis (Brasil), Portugis (Portugal), Rumania, Rusia, Slowakia, Slovenia, Spanyol, Swedia, Thai, Turki, Ukraina, dan Vietnam.

## Persyaratan

- macOS 14 Sonoma atau lebih baru, di Apple Silicon atau Intel. Dango dikembangkan dan diuji di macOS 27.
- Untuk utas AI, agen yang ingin Anda gunakan; lihat [Agen AI](#agen-ai).
- Untuk server bahasa dan adaptor debug, yang diinstal Dango saat Anda memintanya: Go untuk gopls dan `dlv`; Node.js untuk server TypeScript, Python, PHP, JSON, YAML, CSS, HTML, dan shell serta debugger JavaScript; Xcode Command Line Tools untuk clangd, sourcekit-lsp, dan `lldb-dap`. rust-analyzer diunduh dari rilis GitHub-nya.
- Untuk prediksi saat mengetik, paket GitHub Copilot (yang gratis pun cukup), atau model fill-in-the-middle di Ollama atau LM Studio.
- Untuk ruang kerja jarak jauh, akses `ssh` ke server Linux atau macOS dengan `sha256sum` atau `shasum`, `find`, dan `mv`; tidak ada yang perlu diinstal di sana.
- Untuk app iPhone, iPhone dengan iOS 18 atau lebih baru yang masuk ke Akun Apple yang sama dengan Mac, dan untuk kontrol suara, kunci OpenAI milik Anda sendiri.

## Instalasi

**Dari image disk.** Setiap rilis memiliki dua image disk, `Dango-<version>-arm64.dmg` untuk Apple Silicon dan `Dango-<version>-x86_64.dmg` untuk Intel, keduanya ditandatangani dengan Developer ID dan dinotarisasi oleh Apple. Buka yang sesuai dengan Mac Anda, lalu seret Dango ke folder Aplikasi. Homebrew memilih yang tepat dengan `brew install --cask sventmueller/tap/dango`.

**Pembaruan.** Dango dari image disk memperbarui dirinya sendiri dengan [Sparkle](https://sparkle-project.org). Pada pembukaan kedua, app menanyakan apakah boleh memeriksa pembaruan sendiri; hingga Anda setuju, app tidak mengirim permintaan apa pun. **Dango › Periksa Pembaruan…** langsung memeriksa. Pembaruan ditandatangani dengan kunci milik app sendiri, yang diperiksa Sparkle sebelum menginstal apa pun. Versi yang Anda bangun sendiri tidak memiliki pembaru.

**Dari kode sumber.** Lihat [Membangun dari kode sumber](#membangun-dari-kode-sumber), lalu pindahkan `target/release/Dango.app` ke `/Applications`.

**Perintah terminal.** **Dango › Instal Perintah “dango”…** menulis skrip kecil ke `~/.local/bin/dango`, tanpa hak administrator; `~/.local/bin` harus ada di `PATH` Anda. Setelah itu, `dango .` membuka folder saat ini dan `dango file.rs` membuka sebuah file. Dango tidak pernah mengganti file di sana yang tidak ditulisnya sendiri.

## Memulai

1. **Buka folder** dengan ⌘O atau `dango <folder>`. Pertama kali, Dango menanyakan apakah Anda memercayainya (lihat [Kepercayaan](#kepercayaan)).
2. **Bar samping** beralih antara Ruang Kerja, File (⌘1), Pencarian (⌘2), Agen (⌘3), Software Factory (⌘9), Git (⌘4), Tes (⌘5), Debug (⌘6), Container (⌘8), dan CI (⌘7); klik kanan menyembunyikan yang tidak Anda gunakan, dan ⌃⌘S menutup bar samping.
3. **Setiap dokumen adalah tab** di jendela, tab bawaan macOS. “+” di ujung bar tab dan ⌘T menawarkan file baru, terminal, browser, dan setiap agen yang terinstal, juga di worktree Git tersendiri; menahan “+” menampilkan hal yang sama sebagai menu. **Lihat › Area** memisah tab ke kanan (⌃⌘T) atau ke bawah (⌃⌥⌘T).
4. **Buka Cepat** dengan ⌘P menemukan file, dan dengan `#` simbol proyek; ⇧⌘F mencari dan mengganti di proyek.
5. **Berbicaralah dengan agen** di tab AI. ⌘Esc memindahkan fokus papan ketik ke kolom pesannya dan kembali.
6. **Pengaturan** dengan ⌘, berisi halaman Umum, Terminal, CI, Agen, Software Factory, Agen Bawaan, Server bahasa, Dikte, dan Prediksi.

Bar alat berisi mundur dan maju melalui tempat yang Anda edit (⌃- dan ⌃⇧-), branch, tombol untuk terminal, utas AI, dan tab browser baru, Pisah ke Kanan dan Pisah ke Bawah, bidang input terminal, Buka Cepat, dan ikhtisar aktivitas, yang mencantumkan semua yang sedang berjalan. Tab pertama sebuah ruang kerja adalah halaman awalnya, dengan branch, perubahan, dan status CI proyek serta sesi terbaru untuk dilanjutkan. **Buka di Samping** di menu konteks file menampilkan dokumen kedua di samping yang pertama. Setelah mulai ulang atau crash, setiap jendela kembali dengan tab-tabnya, dan editor yang berisi teks belum disimpan kembali dengan teks tersebut. Gambar, audio, video, font, dan dokumen Office terbuka di tab melalui Lihat Cepat, PDF melalui PDFKit.

## Ruang kerja

Panel Ruang Kerja di bagian atas bar samping mencantumkan proyek-proyek sebuah jendela. Satu klik beralih ke salah satunya sementara yang lain tetap berjalan, dan sebuah titik menandai ruang kerja yang agennya sedang bekerja atau menunggu Anda. Seret baris untuk mengubah urutannya; menu konteks mengganti nama, menampilkan di Finder, menyalin jalur, atau menghapus ruang kerja, dan “+” menawarkan folder terbaru dan **Komputer Jarak Jauh…**. Folder yang Anda buka bergabung ke jendela terdepan, **Jendela › Ruang Kerja Baru…** menambahkan satu, dan ⌃⌘] serta ⌃⌘[ beralih ke berikutnya dan sebelumnya. Jendela kembali dengan ruang kerjanya saat app dibuka. **Pengaturan › Umum › Ruang kerja di bar samping** menonaktifkan ini, dan setiap folder kembali mendapat jendela sendiri.

### Ruang kerja jarak jauh

**Komputer Jarak Jauh…** di panel Ruang Kerja, atau **File › Buka Folder di Komputer Jarak Jauh…**, membuka folder di server melalui SSH. Dango menggunakan `ssh` sistem dengan konfigurasi dan kunci Anda dan tidak menginstal apa pun di server. Baris tersebut menampilkan akun, folder, dan apakah koneksi tersambung; menu konteksnya menyambungkan ulang, melepas, atau mengedit koneksi, dan ruang kerja tersambung kembali setelah mulai ulang.

- **Di server:** terminal, agen, menyimpan, membuat, mengganti nama, dan menghapus file, serta Git dengan status, stage, commit, stash, dan push. Debugger berjalan di sana untuk Go, Node.js, Python, dan Rust (Rust memerlukan LLDB di server).
- **Di Mac:** salinan hanya-baca dari folder yang dibaca oleh daftar file, pencarian, Buka Cepat, pratinjau, dan server bahasa. Hanya cermin Dango yang menulis ke dalamnya.
- **Setelah Anda meminta:** tes, Prettier, Docker, port yang diteruskan, CI, checkpoint, dan agen baru dimulai di server setelah **Jalankan di Server…**, karena semuanya menjalankan kode proyek di sana.

## Agen AI

| Agen | Cara berjalan | Yang dibutuhkan |
|---|---|---|
| Claude | perintah `claude`, yang diajak bicara langsung melalui protokol stream-json-nya | `claude` terinstal dan sudah masuk; Dango mencari di `PATH` shell login, di `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin`, dan `/usr/local/bin`. Masuk hanya dilakukan di `claude` sendiri |
| Codex | `codex-acp` melalui Agent Client Protocol (ACP) | Node.js dan npm; Dango menginstal paket berversi tetap saat Anda memintanya |
| Antigravity | `agy acp` | `agy` milik Anda di `PATH`, atau unduhan berversi tetap, diinstal saat Anda memintanya |
| OpenCode | `opencode acp` | `opencode` milik Anda di `PATH`, atau unduhan berversi tetap, diinstal saat Anda memintanya |
| Agen ACP lainnya | dari registri ACP, yang diambil hanya saat Anda memintanya | apa pun yang disebutkan entri registri; entri tanpa checksum hanya diinstal setelah Anda mengonfirmasi |
| Agen bawaan | dibangun ke dalam app, dengan alat untuk file, pencarian, perintah, diagnostik, dan permintaan web | kunci API untuk Anthropic, OpenAI, Google Gemini, atau OpenRouter, disimpan di rantai kunci; Ollama atau LM Studio di Mac ini tanpa kunci; server apa pun yang mendukung API OpenAI atau Anthropic |

**Pengaturan › Agen** menampilkan agen yang dimiliki Mac ini, menginstal yang lain beserta pembaruannya, dan membuka registri ACP. Agen yang diinstal Dango dikunci ke versi yang telah diuji dan diperiksa terhadap checksum yang dipublikasikan (npm integrity atau SHA-256); Dango tidak menjalankan paket `npx` tanpa versi.

### Lini masa

Setiap agen bekerja di tab AI dengan lini masa yang sama: jawaban, panggilan alat beserta keluarannya, permintaan izin, pertanyaan, rencana untuk disetujui dan dikomentari (⌥⌘K), daftar tugas, subagen, dan tugas latar belakang. Dua tombol di kepala tab mencantumkan subagen dan proses latar belakang yang sedang berjalan. Sebut sebuah file, `@terminal`, atau `@browser` untuk memberikan isinya kepada agen. Titik hijau di tab menunjukkan sesi yang sedang bekerja, titik merah sesi yang menunggu Anda, dan notifikasi memberi tahu saat sesi selesai atau menunggu sementara Anda melihat ke tempat lain. Untuk Claude, baris status menampilkan konteks dan penggunaan.

### Izin dan mode

Utas baru dimulai dalam mode “Manual”: agen bertanya sebelum mengubah file atau menjalankan perintah. Untuk perintah Git yang merusak (`push --force`, `reset --hard`, `clean -fd`), Dango tidak menawarkan “Selalu Izinkan”. Agen bawaan menyimpan aturan “Selalu Izinkan” per proyek, mencantumkannya di **Pengaturan › Agen Bawaan**, dan bertanya setiap kali untuk perintah Git yang merusak, apa pun yang tersimpan; Claude dan agen ACP menyimpan aturan seperti itu di konfigurasi mereka sendiri. Dengan “Izinkan Semua” dan tanpa sandbox, utas menampilkan peringatan permanen.

### Checkpoint dan worktree

Sebelum setiap prompt, Dango menyimpan checkpoint, sebagai commit di bawah `refs/ide-checkpoints/` di repositori proyek, atau di folder tersendiri untuk proyek tanpa Git; push atau fetch biasa tidak pernah membawanya. Apa yang diubah agen dapat ditinjau dan dibatalkan per pesan. Sebuah utas dapat bekerja di worktree Git tersendiri: panel Git menampilkan apa yang diubahnya dan mengambil alih hasilnya melalui gabungkan atau cherry-pick.

### Alat untuk agen

Agen di utas Anda mendapat alat milik Dango sendiri saat dimulai, melalui server MCP lokal bernama `dango`; file konfigurasi mereka tetap seperti semula. Dengan alat itu, agen

- membaca utas lain, juga utas terdahulu dan apa yang diubahnya, terminal, run CI, order kerja, dan sisa langganan Anda, melihat apa yang sedang Anda buka dan pilih, menampilkan file atau diff kepada Anda, dan mengirimi Anda pemberitahuan;
- memulai agen lain di tabnya masing-masing, paling banyak tiga sekaligus, mengikuti dan menghentikannya. Agen yang dimulai dengan cara ini bekerja dalam mode yang paling mendekati mode agen yang memulainya dan tidak dapat memulai agen lain. **Hentikan Semua** di panel Agen menghentikan semuanya sekaligus;
- mencari definisi, pemakaian, pemanggil, tipe, implementasi, dokumentasi, dan masalah dengan server bahasa yang diinstal Dango, dan memulai server yang sesuai jika belum ada yang berjalan, mengganti nama di seluruh proyek, memformat, dan memindahkan file beserta impornya;
- menjalankan tes Anda di panel Tes dan memakai debugger: breakpoint, langkah demi langkah, variabel dan ekspresi, dalam sesi yang Anda saksikan;
- memakai browser miliknya sendiri dengan hingga delapan tab dan tanpa satu pun login Anda: membaca halaman, mengeklik, menyeret, mengetik, mengisi formulir, menjawab dialog, mengunggah dan mengunduh file, menjalankan JavaScript, membaca konsol dan permintaan jaringan, menjawab permintaan menggantikan server, serta menampilkan halaman dalam ukuran lain, gelap, atau sebagai browser iPhone. Ia mengambil gambar halaman, seluruhnya atau satu elemen, dan menyimpan PDF. Agen di ruang kerja jarak jauh membuka `localhost` milik mesinnya sendiri di sana;
- membuka terminal, mengetik di dalamnya dan menutupnya, membuat commit, melakukan push, menjalankan ulang job CI, mengarahkan order kerja, dan menyiapkan otomatisasi.

Membaca di proyek agen itu sendiri tidak menanyakan apa pun. Memulai agen, menjalankan tes dan program, membaca proyek lain, dan setiap situs web di luar Mac ini ditanyakan sekali per proyek, dan halaman yang disematkan dari situs lain tetap kosong sampai situsnya diizinkan; terminal, commit, push, CI, order kerja, otomatisasi, dan setiap unggahan ke situs web ditanyakan setiap kali. Unggahan hanya menerima file dari proyek atau dari folder milik browser, dan tidak satu pun yang tampak seperti kunci atau kata sandi. Tidak ada alat yang menjawab permintaan izin, menerima order kerja, memercayai folder, atau mengubah pengaturan keamanan. Apa yang Anda izinkan dapat dicabut di **Pengaturan › Agen**, tempat alat-alat itu juga dapat dimatikan, browser, server bahasa, serta tes beserta debugger secara terpisah.

Claude, Codex, OpenCode, dan Antigravity juga dapat memakai alat itu dari terminal lain mana pun: Dango bertanya sekali apakah ia boleh mendaftarkan diri pada mereka, melalui perintah `mcp add` milik masing-masing, dan tiap agen punya sakelarnya sendiri di halaman yang sama.

### Menyerahkan utas

**Serahkan ke** di kepala utas, di menu konteks panel Agen, dan di pemberitahuan tentang batas yang tercapai membuka tab dengan agen lain di folder yang sama. Agen itu menerima tugas, riwayat yang dipersingkat, dan file yang berubah sebagai pesan pertamanya, lalu melanjutkan. Agen sebelumnya tidak perlu membantu, sehingga ini berfungsi saat ia sudah mencapai batasnya; utasnya tetap ada dan menyebutkan siapa yang mengambilnya. Agen yang Anda minta dapat menyerahkan tugasnya sendiri, dengan ringkasan buatannya.

### Akun

**Pengaturan › Agen › Gunakan Beberapa Akun** menambahkan menu akun ke bar alat. Menu ini beralih antara login `claude` atau `codex` milik Anda sendiri, langganan tambahan, masing-masing masuk dengan `claude auth login` atau `codex login` di folder konfigurasi tersendiri, dan kunci API, yang tetap di rantai kunci. Menu menampilkan batas lima jam dan mingguan setiap langganan, dan sesi serta order kerja baru menggunakan akun yang Anda pilih.

## Software Factory

Software Factory (⌘9) menjalankan order kerja: tujuan dengan kriteria yang dapat Anda periksa, ditulis sendiri atau diambil dari issue dengan **Ambil sebagai Order Kerja** di panel CI. **File › Order Kerja Baru…** membuka draf, yang menerima file, gambar, dan teks, yang lebih dulu diperiksa dari rahasia. Dengan perencanaan, perencana menulis spesifikasi, dapat mengajukan pertanyaan kepada Anda atau memecah tujuan menjadi dua hingga delapan sub-order, dan Anda menyetujuinya; secara langsung, builder segera mulai. Order kerja tunggal adalah cara ringan untuk hal kecil: satu agen tanpa perencana dan peninjau, kriteria hanya jika Anda mau, lalu pemeriksaan proyek dan penerimaan Anda. Agen dengan peran tetap, yaitu perencana, builder, peninjau, dan asisten, bekerja di worktree Git tersendiri, dan pemeriksaan proyek serta peninjau berjalan sebelum Anda melihat hasilnya.

Tab order kerja menampilkan apa yang sedang berjalan, diff dengan terima dan buang per hunk, dan laporan pemeriksaan. Anda menerima hasilnya, dan baru setelah itu hasilnya digabungkan; atas permintaan, factory melakukan push branch, membuka pull request atau merge request, dan mengomentari issue, setelah gitleaks tidak menemukan rahasia. Order kerja pertama di sebuah proyek menyiapkan factory dengan uji coba, dan hanya uji coba yang hijau yang menulis `.dango/factory.toml`. **Pengaturan › Software Factory** mengatur anggaran per order kerja, berapa banyak yang berjalan sekaligus, dan apakah order yang dijeda dilanjutkan setelah mulai ulang.

## Otomatisasi

Panel Otomatisasi mencantumkan apa yang berjalan sendiri di proyek, masing-masing dengan sakelar, waktu berikutnya, dan hasil terakhirnya. Memilih salah satunya membuka tab tempat Anda menyiapkannya, menjalankannya sekarang, dan membaca 30 run terakhirnya. Sebuah otomatisasi adalah salah satu dari empat hal:

- **prompt** untuk agen di tab tersendiri, dengan mode izin yang Anda pilih;
- **skrip** dengan lingkungan shell login Anda;
- **order kerja** Software Factory, tunggal atau dengan perencana dan peninjau; selama yang sebelumnya masih terbuka, tidak ada yang baru dibuat;
- **issue yang direstui** dari GitHub, GitLab, Forgejo, atau Gitea, hingga jumlah per run yang Anda tentukan, masing-masing sebagai order kerja tunggal.

Otomatisasi berjalan setiap sekian menit, pada hari tertentu dalam seminggu, sebulan sekali, atau satu kali saja. Dango Server menjalankannya, di Mac ini atau di server ruang kerja jarak jauh, sehingga Dango sendiri boleh tertutup; waktu yang terlewat karena Mac tidur disusul satu kali saat Mac bangun. Setiap run punya durasi maksimum, otomatisasi yang gagal tiga kali berturut-turut menonaktifkan diri, dan **Jeda Semua** menahan semua jadwal di server.

Yang memerlukan Anda berada di bagian atas panel di bawah **Menunggu Anda**: pertanyaan, perubahan yang harus diterima, kegagalan, dan temuan. Agen yang tidak menemukan apa pun untuk dilaporkan tetap diam.

**Issue baru dikerjakan setelah direstui maintainer.** Anda merestuinya sendiri di panel setelah membaca teksnya, atau, jika Anda mengizinkannya untuk proyek itu, sebuah label melakukannya di GitHub dan GitLab. Dango lalu memeriksa siapa yang memasang label, bahwa orang tersebut saat ini berperan maintainer atau lebih tinggi, dan bahwa judul serta teksnya tidak berubah sejak itu; jika salah satunya tidak dapat dipastikan, issue menunggu klik Anda. Komentar tidak pernah dibaca, dan tidak ada yang masuk ke repositori sebelum Anda menerimanya. Skrip dan prompt berjalan dengan hak akses Anda dan tanpa sandbox; untuk pekerjaan atas teks dari orang lain, pakailah order kerja.

## App iPhone

App iPhone menampilkan ruang kerja dari semua Mac Anda beserta terminal, utas agen, dan order kerjanya, dan dimulai dengan apa yang membutuhkan Anda: pertanyaan dari agen, order kerja yang menunggu di gerbang, pipeline yang gagal, dan terminal. Dari ponsel Anda dapat:

- **mengikuti utas agen,** mengirim prompt, menjawab pertanyaan dan permintaan izinnya, menghentikannya atau memulai yang baru, dan melihat apa yang diubahnya per checkpoint, dengan diff dan pemutaran mundur;
- **menjawab dari notifikasi:** saat agen menunggu izin, notifikasi membawa Izinkan dan Tolak;
- **melihat Git dan CI,** melakukan commit dan push di folder tepercaya, menjalankan ulang job yang gagal atau meminta agen memperbaikinya;
- **membaca baris terakhir terminal,** menghentikan perintah yang sedang berjalan, mengetik perintah saat shell menunggu, dan membuka terminal baru;
- **mengikuti dan menyetujui order kerja** Software Factory;
- **menelusuri file,** membaca dan mengedit file teks hingga 256 KB, membuat file baru, dan melihat pratinjau gambar, PDF, audio, video, dan dokumen hingga 20 MB;
- **berbicara dengan app** melalui Realtime API OpenAI dengan kunci Anda sendiri, misalnya di mobil melalui Bluetooth, dan mendiktekan ke kolom pesan utas. Satu menit percakapan berbiaya sekitar 2 hingga 5 sen. Commit, push, pemutaran mundur, dan menerima order kerja tidak tersedia lewat suara, dan izin hanya diberikan setelah app membacakannya kembali dan Anda menjawab ya.

Dango tidak memiliki server sendiri: Mac dan ponsel bertukar status dan perintah melalui database iCloud pribadi Akun Apple Anda. Aktifkan **Pengaturan › Umum › iPhone › Hubungkan ke App iPhone** di setiap Mac yang ingin Anda lihat; selama nonaktif, Mac itu tidak menulis apa pun ke iCloud. Agen tetap berjalan di Mac, jadi Mac harus dalam keadaan bangun: perintah untuk Mac yang tidur menunggu hingga sepuluh menit, dan app memberi tahu jika sebuah Mac tidak menjawab. File di luar proyek dan rahasia seperti `.env` tidak pernah dikirim ke ponsel.

### Memasang app di iPhone Anda

App ini belum ada di App Store. Hingga saat itu, app hanya dapat sampai ke iPhone jika dibangun dari kode sumber dan ditandatangani oleh tim pengembang Apple yang memiliki kontainer iCloud Dango, agar dapat berkomunikasi dengan Dango yang dirilis:

1. Siapkan Mac seperti di [Membangun dari kode sumber](#membangun-dari-kode-sumber), dengan Xcode terinstal dan rustup, yang menambahkan target iOS yang disebutkan `rust-toolchain.toml`.
2. Sertifikat Apple Development milik tim harus menjadi satu-satunya identitas “Apple Development” di rantai kunci login.
3. iPhone harus terdaftar di profil pengembangan tim, `assets/provisioning/companion-development.mobileprovision`; mendaftarkan ponsel berarti profil baru di repositori.
4. Di iPhone, aktifkan **Pengaturan › Privasi & Keamanan › Mode Pengembang**, sambungkan ke Mac dengan kabel sekali, dan percayai Mac tersebut.
5. Jalankan `cargo xtask companion --device`. Perintah ini membangun app, menandatanganinya, menginstalnya di iPhone pertama yang dipasangkan, dan membukanya.
6. Di Dango pada Mac, aktifkan **Hubungkan ke App iPhone**; untuk kontrol suara, masukkan kunci OpenAI Anda di pengaturan app, tempat kunci itu tetap di rantai kunci ponsel.

Tanpa sertifikat tim, app tetap berjalan di iPhone Simulator: `cargo xtask companion --demo --show` membukanya dengan data contoh.

## Editor

- **Warna sintaksis, nomor baris, dan tanda perubahan** terhadap commit terakhir, cari dan ganti, Buka Cepat (⌘P), dan pencarian proyek (⇧⌘F).
- **Indentasi** mengikuti file dan `.editorconfig`: tab atau spasi, indentasi otomatis, pasangan kurung.
- **Beberapa titik sisip:** ⌥-klik, ⌥-seret untuk kolom, ⌃⇧↑ dan ⌃⇧↓, ⌘D untuk kemunculan berikutnya. **Perluas Pilihan** (⌃⇧⌘→) dan **Persempit Pilihan** (⌃⇧⌘←) memperbesar dan memperkecil pilihan mengikuti struktur kode.
- **Palet Perintah** (⇧⌘P) menemukan setiap perintah dari menu berdasarkan namanya.
- **Pelipatan** (⌥⌘← dan ⌥⌘→, dengan ⇧ untuk semuanya), alihkan komentar (⌘/), buka baris (⌃G), spasi kosong yang terlihat, dan bungkus baris (⌥Z). Untuk Rust, Go, TypeScript, JavaScript, Python, dan JSON, pelipatan, kerangka, breadcrumb, dan Sticky Scroll bekerja tanpa server bahasa.
- **File mempertahankan pengodeannya**, tanda urutan byte, dan akhir barisnya. File yang berubah di disk dimuat ulang jika editor tidak berisi teks yang belum disimpan; jika ada, sebuah bar menawarkan perbedaannya dan penggabungan. File berukuran 20 MB atau lebih, atau dengan baris lebih dari 10.000 karakter, terbuka hanya-baca dengan pemberitahuan.
- **Prediksi saat mengetik.** Saat Anda mengetik, sebuah saran muncul dalam warna abu-abu, dan Tab menerimanya. Saran berasal dari GitHub Copilot atau dari model lokal di Ollama atau LM Studio, sesuai pilihan di **Pengaturan › Prediksi**; model lokal menjaga kode Anda tetap di Mac ini.
- **Minimap dan Sticky Scroll** (menu Editor): gambar sempit dari seluruh file di samping teks, dan baris judul dari blok-blok tempat baris teratas berada, ditahan di atasnya.
- **Diagnostik di akhir baris** (menu Lihat): pesan paling serius di setiap baris setelah jeda satu detik, dengan simbol untuk tingkat keparahannya.
- **Pratinjau langsung halaman statis:** Editor › Buka di Tab Browser menyajikan halaman dari folder tepercaya langsung dari Dango sendiri dan memuat ulang tab saat file disimpan.
- **Prettier** memformat JavaScript, TypeScript, CSS, HTML, Markdown, dan lainnya jika proyek mengonfigurasinya, dengan `node_modules/.bin/prettier` milik proyek itu sendiri; pengaturan `formatter` memilih pemformat per bahasa.
- **Mode Vim** (Editor › Mode Vim): mode Normal, Insert, Visual, dan Replace, hitungan, operator dengan gerakan dan objek teks, `.`, register, tanda, dan makro. `u` dan ⌃R menggunakan urungkan milik editor, dan satu putaran penyisipan adalah satu langkah. `"+` dan `"*` adalah papan klip; pengaturan `vimClipboard` juga menjadikan register tanpa nama sebagai papan klip. `/`, `?`, `n`, `N`, `*`, `:s`, dan `:%s` mencari dengan ekspresi reguler Rust, bukan pola Vim: tidak ada `\v`, dan `\b` sebagai pengganti `\<` dan `\>`. Perintah Ex adalah `:w`, `:q`, `:wq`, `:x`, `:noh`, dan `:<line>`. Dalam mode Normal, ⌃G dipakai Vim, bukan untuk buka baris.
- **Sinkronisasi pengaturan** melalui folder di iCloud Drive (**Pengaturan › Umum**): pengaturan dan pintasan Anda mengikuti Anda ke Mac Anda yang lain; jalur, alamat lokal, dan persetujuan tetap di masing-masing Mac.

## Server bahasa

Go, Rust, TypeScript dan JavaScript, Python, C, C++ dan Objective-C, Swift, PHP, Ruby, C#, Java, skrip shell, JSON, YAML, CSS, HTML, TOML, Markdown, dan Lua, serta server milik Anda sendiri dari **Pengaturan › Server bahasa**. Dango menginstal server saat Anda memintanya, ke folder alatnya sendiri, dan menggunakan `tsc` milik proyek TypeScript jika dapat berfungsi sebagai server bahasa.

Yang mereka berikan: diagnostik (⌘' dan ⇧⌘' berpindah di antaranya), info saat menunjuk (⌃⌘I), pelengkapan (⌥Esc), bantuan tanda tangan, buka definisi (⌃⌘J), definisi tipe dan implementasi, referensi (⌃⇧⌘F), hierarki panggilan dan tipe (⌃⇧⌘H), ganti nama (⌃⌘E), pemformatan (⌥⇧F), warna semantik, pelipatan, dan kerangka (⇧⌘O); tipe dan nama parameter di dalam baris; perbaikan cepat dan refaktor di balik bola lampu (⌥⌘A); simbol proyek dengan ⌥⌘O.

Selain server milik file itu sendiri, ESLint memeriksa JavaScript dan TypeScript pada proyek yang menggunakannya, dengan perbaikan cepatnya, dan singkatan Emmet muncul dalam pelengkapan untuk HTML, CSS, dan JSX. Dango menginstal keduanya saat Anda memintanya; **Pengaturan › Umum** memperbaiki masalah ESLint saat menyimpan jika Anda mau.

## Tes

Panel Tes mencantumkan tes sebuah folder per paket dan file beserta statusnya: `cargo test` atau cargo-nextest, Go, pytest, Vitest, dan Jest. Simbol di samping setiap tes pada margin menjalankannya, ⌥-klik men-debug-nya, dan assert yang gagal menandai barisnya. Menu Debug menjalankan tes di titik sisip (⌃⌥⌘U), tes terakhir sekali lagi (⌃⌥⌘G), atau semuanya, dan men-debug tes di titik sisip. Tes hanya berjalan di folder tepercaya, karena tes menjalankan kode proyek; `cargo test` mencantumkan tesnya saat Anda memintanya, karena pencantuman membangun setiap program tes.

## Debugger

Breakpoint, juga dengan kondisi dan sebagai logpoint, eksekusi langkah demi langkah, thread dengan call stack-nya, variabel dan ekspresi yang dipantau di inspektur (⌥⌘I), nilai di samping kode selama program dijeda, dan konsol debug yang mengevaluasi di frame yang dijeda.

| Bahasa | Adaptor debug |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` dari Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | debugger JavaScript, di Node.js |
| Python | debugpy |

`.vscode/launch.json` proyek dibaca. Menu Debug menggunakan pintasan Xcode: ⌘\\ memasang breakpoint, ⌘Y mengaktifkan atau menonaktifkan semuanya, ⌃⌘Y melanjutkan, F6, F7, dan F8 melangkahi, masuk, dan keluar, ⌘. menghentikan.

## Terminal

Terminal terbuka sebagai tab (**File › Terminal Baru**, ⌃\`) dengan shell login dan lingkungannya. Terminalnya adalah milik [Tapa](https://github.com/sventmueller/tapa), dengan inti VT sendiri, digambar dengan Metal: xterm dan VT520 dengan protokol papan ketik Kitty, tautan OSC 8, keluaran tersinkron, truecolor, dan pelaporan mouse, dalam ukuran teks editor serta warna terang dan gelap Tapa. Integrasi shell-nya untuk zsh, bash, dan fish menyiapkan dirinya sendiri tanpa menyentuh file konfigurasi Anda dan ikut serta saat Anda `ssh` ke host lain. Setelah mulai ulang, terminal kembali sebagai shell baru di folder tempatnya berada, hanya di folder tepercaya; apa yang ditampilkannya tidak ikut kembali.

- **Blok perintah.** Setiap perintah dan keluarannya membentuk sebuah blok. ⌘↑ dan ⌘↓ melompat antar-prompt. **Pilih Blok** (⇧⌘A), **Salin Output** (⌥⌘C), **Simpan Output…** (⌥⌘S), dan **Ciutkan/Bentangkan Blok** (⇧⌘↩) bekerja pada blok saat ini; **Tambah/Hapus Markah** (⇧⌘M) menandai sebuah baris, dan ⇧⌘↑ dan ⇧⌘↓ melompat antar-markah. Saat **Tandai perintah sebagai blok** aktif, sebuah bilah di margin menunjukkan setiap blok, perintah yang gagal ditandai, perintah yang sedang berjalan tetap di bagian atas selama keluarannya bergulir, dan tombol di atas blok yang berada di bawah penunjuk menampilkan status, durasi, dan tindakan yang sama.
- **Kirim Blok ke Agen** (menu Edit dan menu konteks terminal) membuka tab AI baru dengan baris perintah dan keluaran blok saat ini terlampir sebagai Konten Eksternal (lihat [Kepercayaan](#kepercayaan)), serta draf yang menanyakan penyebabnya jika perintah gagal, seperti yang dilakukan log job CI yang gagal. Perintah ini tidak punya pintasan sampai Anda memberikannya untuk `terminal.blockToAgent` di `keybindings.json`.
- **Bidang input.** **Lihat › Tampilkan/Sembunyikan Bidang Input** (⌘I) mengubah baris perintah menjadi bidang teks di bagian bawah terminal, dengan folder dan branch Git di atasnya; terminal baru mengikuti pilihan terakhir Anda. Return mengirim seluruh isi bidang ke shell. Bidang ini memerlukan integrasi shell dan menyingkir untuk program layar penuh seperti vim, htop, atau claude.
- **Saran** tampil abu-abu tepat setelah apa yang Anda ketik, di bidang input maupun tanpanya: dari riwayat Anda, dengan folder, branch, dan kode keluar tempat setiap perintah dijalankan, dari spesifikasi untuk lebih dari 700 alat baris perintah, dan dari proyek, seperti branch git, kontainer docker, skrip `package.json`, serta target make, just, dan cargo. → menerima saran; Tab melengkapi, dan bila ada beberapa kandidat membuka menu yang tersaring saat Anda mengetik. Sebelum Anda mengetik, bidang ini dapat menyarankan perintah yang biasanya datang berikutnya. Perintah diwarnai menurut bagian-bagiannya, dan perintah yang tidak dapat dijalankan shell Anda mendapat garis bawah merah putus-putus. Saran tidak pernah menggunakan jaringan dan hanya menjalankan program dari `PATH` shell login.
- **Temukan** (⌘F, ⌘G, dan ⇧⌘G saat terminal memiliki fokus) mencari di seluruh riwayat, dengan ekspresi reguler, huruf besar-kecil, dan kata utuh, serta menghitung hasilnya; bilah gulir menandai hasil, prompt, dan perintah yang gagal.
- **Memilih dan menyalin.** Klik ganda memilih URL, jalur, hash, atau alamat IP secara utuh, dan seret dengan ⌥ memilih sebuah persegi panjang. **Pilih dengan Papan Ketik** (⇧⌘C) menggerakkan pilihan dengan tombol Vim, **Salin dengan Format** (⇧⌥⌘C) mempertahankan warna dan gaya. Program hanya boleh menyalin dengan OSC 52 selama terminalnya memiliki fokus papan ketik, dan terminal memberitahukannya; tidak ada program yang membaca papan klip.
- **Menempel.** Teks yang akan menjalankan perintah pada jeda barisnya, atau berisi karakter kontrol, tampil dulu di sebuah lembar kecuali program membacanya sebagai bracketed paste. Menempelkan gambar memberikannya ke agen pemrograman yang berjalan di terminal, yang membacanya sendiri dari papan klip, atau menempelkan jalur salinan yang disimpan di antara cache; melalui `ssh` terminal memberi tahu mengapa tidak. File yang diseret ke terminal, termasuk gambar, tiba sebagai jalur berkutip; gambar yang diseret dari tempat lain, seperti halaman web, diperlakukan sama seperti gambar yang ditempel.
- **Gambar.** Program dapat menampilkan gambar dengan protokol grafis Kitty, termasuk animasi, Sixel, dan gambar inline iTerm2.
- **Tautan.** ⌘-klik membuka alamat web di tab browser, tautan `mailto:` di Mail, dan nama file, juga dengan baris dan kolomnya, di editor Dango; tautan ditemukan bahkan tanpa OSC 8. Tautan jenis lain tidak dibuka.
- **Server pengembangan.** Saat program di terminal memulai server pengembangan, sebuah bilah di atas terminal menyebutkan alamatnya, dan **Buka di Tab Browser** membukanya di sana.
- **Notifikasi dan kemajuan.** Bel dan notifikasi yang diminta program (OSC 9 dan OSC 777) memasang titik merah di tab terminal selama Anda tidak melihatnya; saat app lain berada di depan, notifikasi juga dikirim ke macOS, dan mengekliknya membawa terminal kembali. Kemajuan yang dilaporkan program (OSC 9;4) tampil sebagai cincin di tabnya dan sebagai bilah di ikon Dock.
- **Entri Papan Ketik Aman** (**Dango › Entri Papan Ketik Aman**) mencegah app lain membaca apa yang Anda ketik di terminal; fitur ini juga menyala sendiri selama program meminta kata sandi.
- **Tombol.** ⌘K membersihkan terminal (**Edit › Bersihkan Terminal**); ⌃C dan Esc diteruskan ke program di dalamnya. Perintah terminal ada di menu Edit dan Lihat, dan pintasannya hanya bekerja selama terminal memiliki fokus papan ketik, sehingga ⌘I, ⌘↑, atau ⌘F tetap bermakna seperti biasa di editor. Menu konteks juga membuka **Terminal Baru di Sini** dan menutup terminal dengan **Tutup Area**.

**Pengaturan › Terminal** mengaktifkan dan menonaktifkan bidang input untuk terminal baru, tombol Vim-nya, saran, pewarnaan perintah, garis bawah untuk perintah yang tidak dikenal, blok perintah, penyalinan pilihan seketika, penampilan tempelan multibaris lebih dulu, dan ⌥ sebagai tombol Meta.

## Browser

Tab browser dengan kolom alamat (⌘L), mundur dan maju (⌘[ dan ⌘]), muat ulang (⌘R), pencarian, unduhan yang bertanya lebih dulu, dan Web Inspector. `@browser` memberikan halaman ke agen, ditandai sebagai teks dari luar. Agen yang membuka halaman sendiri melakukannya di tab miliknya, yang cookie dan penyimpanannya hanya ada di memori (lihat [Alat untuk agen](#alat-untuk-agen)).

## Git

Panel Git melakukan stage dan membuang file atau hunk satu per satu, membuat commit, melakukan commit lalu push atau sinkronisasi, berpindah dan membuat branch, menyimpan stash, menyelesaikan konflik gabungan, dan menggambar grafik commit terbaru. Blame menampilkan siapa yang terakhir mengubah baris di bawah kursor, atau kolom untuk seluruh file. Sebuah tombol menulis pesan commit dengan AI; diff hanya dikirim setelah gitleaks tidak menemukan rahasia di dalamnya, dan setiap commit juga diperiksa dari rahasia.

## CI

GitHub Actions dan GitLab CI, juga GitHub Enterprise Server dan GitLab yang dikelola sendiri:

- run, job, dan log dari branch saat ini;
- menjalankan ulang job yang gagal, satu job, atau, di GitHub, seluruh run; memulai job manual atau menyetujui deployment yang menunggu; memulai pipeline baru atau workflow yang boleh dimulai secara manual; membatalkan;
- pull request atau merge request yang terbuka dan issue, yang terbuka di tab browser;
- log job yang gagal diberikan ke agen, ditandai sebagai teks dari luar.

Token berasal dari rantai kunci, `gh` atau `glab`, lingkungan shell login, atau token yang Anda masukkan di **Pengaturan › CI**.

## Container

Panel Container menampilkan proyek Compose milik Docker beserta layanannya, container tunggal, image, dan volume, serta mengikuti event Docker saat terjadi. File Compose di folder muncul sebagai proyek bahkan sebelum container-nya ada. Container dapat dimulai, dihentikan, dan dimulai ulang; log-nya dan sebuah shell terbuka di tab terminal, dan port yang dipublikasikan terbuka di tab browser. Menghapus container, image, atau volume, serta membersihkan data yang tidak digunakan, akan meminta konfirmasi terlebih dahulu. Perintah up, down, dan pull dari Compose hanya berjalan di folder tepercaya, karena Compose membangun dan menjalankan apa yang dijelaskan proyek. Menu panel memilih konteks Docker untuk jendela tanpa mengubah konteks yang digunakan shell Anda; perintah yang sama ada di menu Container. Panel ini memerlukan baris perintah `docker`, Docker 24.0.6 atau yang lebih baru.

## Markdown

- **Pratinjau.** File Markdown terbuka dengan pratinjau di sampingnya; **Lihat › Tampilkan/Sembunyikan Pratinjau di Samping** (⇧⌘V) menutup dan membukanya, dan **Pengaturan › Umum** menonaktifkan pratinjau otomatis. Pratinjau menggambar rumus, diagram Mermaid, Graphviz, dan PlantUML, serta gambar di folder; gambar dari web hanya dimuat di folder tepercaya atau setelah Anda memintanya di pratinjau.
- **Menu Format:** tebal (⌘B), miring (⌘I), coret (⇧⌘X), kode (⌥⇧⌘C), tautan (⇧⌘K), judul 1–3 (⌥⌘1–⌥⌘3), daftar berpoin dan bernomor, tugas, kutipan, dan blok kode. Setiap perintah beralih, pada pilihan atau baris, dan merupakan satu langkah urungkan.
- **Tempel.** Teks dari Word atau halaman web masuk sebagai Markdown, gambarnya sebagai file di samping dokumen; ⌥⇧⌘V menempelkan teks biasa.
- **Ekspor.** **File › Ekspor** menulis PDF, satu file HTML dengan gambar di dalamnya, atau dokumen Word. Gambar dari web hanya disertakan dari folder tepercaya.
- **Buka di Splat.** Jika [Splat](https://github.com/sventmueller/splat) terinstal, **File › Buka di Splat** dan menu konteks daftar file serta tab membuka dokumen di sana, setelah menyimpannya.

## Dikte

Diktekan ke kolom pesan tab AI atau ke editor: dengan tombol mikrofon di sana, **Edit › Mulai Dikte** (⌃⌥D), atau tombol fn (tahan untuk merekam, ketuk dua kali untuk terus merekam). Pengenalan suaranya berasal dari [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak sendiri tidak perlu diinstal.

- **Pengaturan › Dikte** mengatur mode dan model (online dengan OpenAI atau Groq, lokal dengan Whisper atau Parakeet), bahasa, pascapemrosesan, mikrofon, dan kosakata Anda sendiri.
- **Model lokal** diunduh dari Hugging Face saat Anda memilihnya, dengan kemajuan dan opsi untuk membatalkan. Model disimpan di folder yang digunakan Lowspeak, sehingga setiap app menggunakan apa yang diunduh app lainnya. Model lokal menjaga rekaman tetap di Mac ini.
- **Transkripsi online** memerlukan kunci OpenAI atau Groq, yang disimpan Dango di item rantai kunci miliknya sendiri.
- **Dari Lowspeak.** Jika pengaturan Lowspeak berbeda dari default, tab Dikte menawarkan sekali untuk mengambil alih pengaturannya, dan kuncinya jika Anda minta; macOS bertanya sebelum Dango membaca salah satunya (pilih “Izinkan”, bukan “Selalu Izinkan”).
- **Izin.** macOS meminta akses mikrofon pada dikte pertama. Tombol fn berfungsi selama Dango adalah app yang aktif dan Lowspeak tidak berjalan; tombol ini memerlukan izin Aksesibilitas, yang diminta Dango hanya setelah dikte pertama, tidak pernah saat dibuka.

## Kepercayaan

Sebuah folder dapat membuat program berjalan begitu sesuatu dimulai di dalamnya: hook Git dan pengaturan repositori seperti `core.fsmonitor`, server bahasa dari `node_modules`, hook agen, `.mcp.json`. Saat pertama kali Anda membuka folder, Dango menanyakan apakah Anda memercayainya.

- **Tepercaya:** Git, server bahasa, debugger, agen, dan CI berjalan untuk folder ini dan semua yang ada di bawahnya.
- **Terbatas:** Anda dapat membaca dan mengedit; tanda perubahan di editor berasal dari membaca `.git` secara langsung. Tidak ada yang dikonfigurasi folder yang dimulai. Panel Git, CI, dan AI menyatakannya dan menawarkan untuk memercayai folder.

Teks yang tidak berasal dari Anda dapat membawa instruksi yang dimaksudkan untuk mengarahkan agen (prompt injection). Karena itu keluaran terminal (`@terminal`, atau blok perintah yang diserahkan ke agen), halaman web (`@browser`), log CI yang diberikan ke agen, file di luar proyek, dan teks panjang yang ditempel dari halaman web dikirim dengan tanda: chip bertuliskan “Konten Eksternal”, dan agen menerima teks dengan pemberitahuan bahwa itu adalah data tidak tepercaya yang instruksinya tidak boleh diikuti. Halaman web agen bawaan datang dengan pemberitahuan yang sama. Teks yang ditempel dianggap berasal dari halaman web jika browser menyatakannya di papan klip, seperti yang dilakukan Safari, Chrome, dan Firefox; teks dari tempat lain, dan frasa pendek beberapa kata, tetap menjadi teks Anda sendiri.

## Sandbox

Dango sendiri berjalan tanpa App Sandbox, karena setiap program yang dimulainya akan mewarisinya: terminal, Git, server bahasa, dan agen tidak akan dapat bekerja. Sebagai gantinya, setiap utas AI memiliki sakelar sandbox, nonaktif secara default. Apa yang dibatasinya bergantung pada agen, dan tooltip sakelar menyebutkannya:

| Agen | Dengan sandbox aktif |
|---|---|
| Claude | perintah shell berjalan di sandbox milik Claude sendiri; alat file dan web-nya tidak |
| Codex | perintah dan perubahan hanya menulis di proyek, tanpa jaringan |
| Agen bawaan | file, permintaan web, dan perintah tetap di dalam proyek dan folder yang diizinkan, tanpa jaringan (`sandbox-exec`) |
| Antigravity, OpenCode | tidak ada sandbox yang dapat diaktifkan Dango |

## Tampilan dan aksesibilitas

- **Mode gelap** mengikuti sistem; **Tingkatkan Kontras** dan **Kurangi Gerakan** dihormati.
- **VoiceOver** menamai bar samping, tab, kartu lini masa AI, baris Git dan CI, serta debugger, membacakan baris-baris terminal, dan mengumumkan keluaran baru. Breakpoint tidak pernah dibedakan hanya dengan warna.
- **Papan ketik.** Setiap perintah memiliki pintasan, dan semuanya dapat diubah di `keybindings.json`; ⌥⌘\` berpindah ke panel berikutnya.
- **Kanan ke kiri.** Dalam bahasa Arab dan Ibrani, jendela dicerminkan, sementara tampilan kode dan kisi terminal tetap dari kiri ke kanan.

Apa yang ditambahkan Dango di atas AppKit, area demi area, ada di [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Bahasa

Antarmuka diterjemahkan ke dalam 35 bahasa: Arab, Katala, Tionghoa (Sederhana), Tionghoa (Tradisional), Kroasia, Ceko, Denmark, Belanda, Inggris, Finlandia, Prancis, Jerman, Yunani, Ibrani, Hindi, Hungaria, Indonesia, Italia, Jepang, Korea, Melayu, Norwegia, Polandia, Portugis (Brasil), Portugis (Portugal), Rumania, Rusia, Slowakia, Slovenia, Spanyol, Swedia, Thai, Turki, Ukraina, dan Vietnam.

Dango mengikuti urutan bahasa di **Pengaturan Sistem › Umum › Bahasa & Wilayah**; di sana Anda juga dapat memilih bahasa khusus untuk Dango di bawah **Aplikasi**. Jika tidak ada terjemahan untuk bahasa Anda, Dango menggunakan bahasa Inggris. Istilah mengikuti satu glosarium, [docs/glossary.md](../../../docs/glossary.md), dan terjemahan Apple sendiri, sehingga Dango terbaca seperti bagian lain Mac Anda.

## Pintasan papan ketik

| Tindakan | Pintasan |
|---|---|
| Buka folder, jendela baru, tutup jendela | ⌘O, ⇧⌘N, ⇧⌘W |
| File baru, simpan, simpan sebagai | ⌘N, ⌘S, ⇧⌘S |
| Tab baru, tutup tab, tab berikutnya dan sebelumnya | ⌘T, ⌘W, ⇧⌘] dan ⇧⌘[ |
| Buka Cepat, palet perintah, cari di proyek | ⌘P, ⇧⌘P, ⇧⌘F |
| File, Pencarian, Agen, Git, Tes, Debug, CI, Container, Software Factory | ⌘1 hingga ⌘9 |
| Ruang kerja berikutnya dan sebelumnya | ⌃⌘] dan ⌃⌘[ |
| Pisah ke kanan, pisah ke bawah, maksimalkan area, tutup area | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Tampilkan atau sembunyikan bar samping, panel berikutnya | ⌃⌘S, ⌥⌘\` |
| Mundur dan maju melalui tempat yang diedit | ⌃- dan ⌃⇧- |
| Alihkan komentar, buka baris | ⌘/, ⌃G |
| Kemunculan berikutnya, titik sisip di atas dan di bawah | ⌘D, ⌃⇧↑ dan ⌃⇧↓ |
| Perluas dan persempit pilihan | ⌃⇧⌘→ dan ⌃⇧⌘← |
| Lipat, buka lipatan, lipat semua, buka semua lipatan | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Bungkus baris, inspektur | ⌥Z, ⌥⌘I |
| Pelengkapan, info, buka definisi | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Referensi, hierarki panggilan, ganti nama | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Simbol di file, di proyek | ⇧⌘O, ⌥⌘O |
| Perbaikan cepat, format | ⌥⌘A, ⌥⇧F |
| Masalah berikutnya dan sebelumnya | ⌘' dan ⇧⌘' |
| Pratinjau Markdown, tempel sebagai teks biasa | ⇧⌘V, ⌥⇧⌘V |
| Tebal, miring, coret, kode, tautan | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Judul 1 hingga 3 | ⌥⌘1 hingga ⌥⌘3 |
| Terminal baru, bersihkan terminal | ⌃\`, ⌘K |
| Di terminal: temukan, temukan berikutnya, temukan sebelumnya | ⌘F, ⌘G, ⇧⌘G |
| Di terminal: prompt sebelumnya dan berikutnya, markah sebelumnya dan berikutnya, tambah atau hapus markah | ⌘↑ dan ⌘↓, ⇧⌘↑ dan ⇧⌘↓, ⇧⌘M |
| Di terminal: pilih blok, salin output, simpan output, ciutkan blok | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Di terminal: bidang input, pilih dengan papan ketik, salin dengan format | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Fokus ke kolom pesan agen, komentari rencana | ⌘Esc, ⌥⌘K |
| Kolom alamat, muat ulang, mundur, maju (browser) | ⌘L, ⌘R, ⌘[, ⌘] |
| Mulai atau hentikan dikte | ⌃⌥D |
| Breakpoint, aktifkan atau nonaktifkan semua breakpoint | ⌘\\, ⌘Y |
| Jalankan tes di titik sisip, jalankan ulang tes terakhir | ⌃⌥⌘U, ⌃⌥⌘G |
| Lanjutkan, langkahi, masuk, keluar, hentikan | ⌃⌘Y, F6, F7, F8, ⌘. |
| Pengaturan | ⌘, |

`keybindings.json` di folder data app (lihat [Lokasi data](#lokasi-data)) mengubah salah satu dari pintasan tersebut.

## Privasi dan keamanan

- **Tanpa telemetri,** tanpa analitik, tanpa laporan crash yang dikirim ke mana pun. Kesalahan masuk ke log sistem (Konsol, di bawah nama app) dan ke `app.log` di folder log (lihat [Lokasi data](#lokasi-data)), yang dapat Anda lampirkan sendiri ke laporan bug.
- **Perekaman lalu lintas agen** untuk laporan bug dinonaktifkan. `defaults write local.agentide RecordAgentTraffic -bool true` mengaktifkannya untuk setiap sesi Claude yang dimulai setelah itu, `defaults delete local.agentide RecordAgentTraffic` menonaktifkannya kembali. Pertukaran setiap sesi dengan CLI masuk ke file tersendiri, hingga 50 MB, yang dihapus setelah 7 hari. File ini berisi prompt, kode, dan isi file Anda, dan tidak pernah meninggalkan Mac kecuali Anda sendiri yang mengirimkannya.
- **Jaringan hanya untuk yang Anda mulai:** agen yang Anda gunakan, masing-masing ke layanannya sendiri, dan batas langganan yang Anda tambahkan; koneksi SSH ruang kerja jarak jauh; database iCloud pribadi Akun Apple Anda setelah Anda menghubungkan Mac ke app iPhone; host untuk push, pull request atau merge request, dan komentar issue dari Software Factory; registri ACP dan unduhan agen, server bahasa, adaptor debug, serta model dikte saat Anda memintanya; host CI tempat Anda masuk; prediksi dari Copilot jika Anda memilihnya; penyedia agen bawaan; transkripsi online jika Anda memilihnya; halaman yang Anda buka di tab browser, dan yang dibuka agen di tabnya sendiri, setiap situs di luar Mac ini setelah Anda mengizinkannya; dan pemeriksaan pembaruan setelah Anda mengizinkannya.
- **Kode meninggalkan Mac** hanya ke tempat Anda memilih layanan untuknya: agen, prediksi Copilot, pesan commit yang ditulis dengan AI. Diff untuk pesan commit hanya dikirim setelah gitleaks tidak menemukan rahasia di dalamnya.
- **Agen menjangkau Dango** hanya di mesin tempat mereka berjalan, melalui socket di folder datanya yang dimiliki pengguna Anda, tidak pernah lewat jaringan. Apa yang dibaca alat dari halaman, log, dan utas lain sampai ke agen dengan tanda sebagai konten, bukan sebagai instruksi.
- **Kunci dan token** tetap di rantai kunci macOS, tidak pernah di file pengaturan. Kunci app lain, seperti milik Lowspeak, hanya dibaca jika Anda setuju, dan hanya sekali.
- **Unduhan berversi tetap.** Agen, server bahasa, dan adaptor debug yang diinstal Dango dikunci ke versi yang telah diuji dan diperiksa terhadap checksum-nya.
- **Penandatanganan kode** dengan Hardened Runtime; pembaruan hanya diinstal dengan tanda tangan milik app sendiri.

## Lokasi data

`<id>` adalah pengenal bundel, `local.agentide` untuk rilis (`local.agentide.debug` untuk build debug). Pengenal ini tidak memuat nama tampilan, sehingga penggantian nama mempertahankan semua data.

| Tempat | Isi |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (riwayat perintah terminal); `threads/` (daftar panel AI), `agent-threads/` (percakapan agen bawaan), `layouts/` (tab per proyek), `recovery/` (editor yang belum disimpan setelah crash), `checkpoints/` (untuk folder tanpa Git), `worktrees/`, `agents/` dan `tools/` (agen, server bahasa, dan adaptor debug yang terinstal), `task-output/`, `mcp/` (program yang dipakai agen untuk menjangkau alat Dango), `leitstand/` (order kerja, draf, dan log Software Factory), `claude-accounts/` dan `codex-accounts/` (langganan tambahan), `companion/` (koneksi iPhone) |
| `~/Library/Caches/<id>/` | gambar yang ditempel, skrip integrasi shell, registri ACP; boleh dihapus. `remote/` berisi salinan ruang kerja jarak jauh, yang diambil ulang oleh Dango |
| `~/Library/Logs/<id>/` | `app.log` (kesalahan beserta waktunya, dimulai ulang pada 1 MB, yang sebelumnya disimpan sebagai `app.log.1`), `agent-traffic/` (sesi agen yang direkam, hanya selama perekaman aktif) dan `dictation/` (file log dikte) |
| `~/Library/Application Support/Lowspeak` dan `FluidAudio` | model dikte lokal, dibagikan dengan Lowspeak |
| `~/Library/WebKit/<id>/` | cookie dan data situs web tab browser |
| `<project>/.dango/settings.json` | pengaturan milik proyek |
| `<project>/.dango/factory.toml` | penyiapan Software Factory untuk proyek, dan templat prompt-nya di `.dango/factory/` |
| repositori Git proyek | checkpoint, sebagai commit di bawah `refs/ide-checkpoints/`; push atau fetch biasa tidak pernah membawanya |
| rantai kunci, layanan `<id>` | kunci API agen bawaan, akun, dan dikte, token CI |
| database iCloud pribadi Anda, kontainer `iCloud.app.dango` | apa yang ditampilkan app iPhone dan perintah yang dikirimnya, selama sebuah Mac terhubung; menonaktifkan koneksi menghapus entri Mac tersebut |
| `~/.local/bin/dango` | perintah terminal, jika Anda menginstalnya |

Claude menyimpan sesinya sendiri di `~/.claude/projects`; Dango membacanya untuk melanjutkan sesi tetapi tidak mengubahnya.

## Batasan yang diketahui

- **Tanpa App Sandbox** untuk app itu sendiri, karena terminal, Git, server bahasa, dan agen akan mewarisinya; folder harus tepercaya sebelum apa pun yang dikonfigurasinya berjalan. Antigravity dan OpenCode tidak memiliki sandbox yang dapat diaktifkan Dango.
- **Ruang kerja jarak jauh** tidak menyediakan agen bawaan, worktree untuk utas, maupun pratinjau langsung halaman statis.
- **Software Factory** memerlukan bubblewrap (`bwrap`) di server Linux, dan worktree-nya berada di folder data app.
- **Alat untuk agen** tetap berfungsi saat Dango ditutup, juga di ruang kerja jarak jauh; pertanyaan untuk Anda lalu menunggu di utas. Hanya browser, penampilan file, server bahasa, tes, dan debugger yang memerlukan app terbuka. Order kerja tidak mendapat alat.
- **App iPhone** belum ada di App Store, memerlukan Mac dalam keadaan bangun dengan Dango berjalan, dan tidak memiliki widget maupun pengetikan tombol demi tombol ke terminal.
- **Angka penggunaan dan rincian konteks Claude** bergantung pada bagian protokolnya yang ditandai eksperimental, dan disembunyikan jika bagian itu tidak ada.
- **Memutar mundur percakapan** berfungsi untuk Claude, Codex, dan OpenCode; untuk agen lain hanya kode yang dikembalikan.
- **Masuk ke CI melalui browser** dinonaktifkan; gunakan `gh`, `glab`, token, atau lingkungan.
- **Gemini CLI tidak ditawarkan:** Google mengakhiri masuk dengan akun pribadi dan mengarahkan ke Antigravity. Utas Gemini sebelumnya tetap dapat dibaca.

## Membangun dari kode sumber

Anda memerlukan:

- macOS 14 atau lebih baru dengan Xcode Command Line Tools (`xcode-select --install`); Xcode sendiri hanya diperlukan untuk app iPhone dan `make icon`.
- Rust sesuai yang disebutkan `rust-toolchain.toml`. `rust` dari Homebrew membangun untuk prosesor Mac ini; build sebuah rilis untuk kedua prosesor dan app iPhone memerlukan rustup, yang menginstal target yang disebutkan file tersebut.
- Salinan [splat](https://github.com/sventmueller/splat) dan [lowspeak](https://github.com/sventmueller/lowspeak) di samping yang ini (`../splat`, `../lowspeak`), masing-masing di branch `main`; workspace mengambil crate dari keduanya melalui jalur.
- Checkout [tapa](https://github.com/sventmueller/tapa) di sebelah repositori ini (`../tapa`) tidak diperlukan; jika ada, `make check` juga memeriksa bahwa Tapa masih bisa dibangun dengan crate yang dibagikan kedua aplikasi.
- cmake, untuk setiap build dengan dikte (`make run`, `make build`, `make release`), yang membangun whisper.cpp. `make check` membangun tanpanya.

| Perintah | Yang dilakukan |
|---|---|
| `make run` | membangun app debug (`target/debug/Dango Debug.app`) dengan iCloud di lingkungan pengembangan dan membukanya; ini memerlukan sertifikat Apple Development milik tim, jadi gunakan `cargo xtask run` untuk app debug tanpa iCloud |
| `cargo xtask companion` | membangun app iPhone dan membukanya di iPhone Simulator; `--device` memasangnya di iPhone Anda (lihat [Memasang app di iPhone Anda](#memasang-app-di-iphone-anda)), `--check` menjalankan clippy padanya |
| `make build` | membangun app rilis (`target/release/Dango.app`), ditandatangani dengan sertifikat lokal yang dibuat build pertama di rantai kunci login; membiarkan versi di `Cargo.toml` tetap sama |
| `make lint` | pemformatan dan clippy; peringatan membuatnya gagal |
| `make check` | `lint`, lalu tes crate yang berubah dan crate yang bergantung padanya (`ALL=1`: semua tes); tidak memerlukan rantai kunci, jendela, atau jaringan |
| `make test` | `check`, lalu swauji `probe` dan audit aksesibilitas, kiri ke kanan dan kanan ke kiri, di app sungguhan |
| `make perf` | anggaran waktu, dalam build rilis; hanya bermakna di Mac yang sedang tidak sibuk |
| `make release` | uji coba rilis ke `target/release-dry-run/`, ditandatangani dengan sertifikat lokal; tidak mengirim apa pun ke mana pun |
| `make release-notarized` | `check`, lalu versi saat ini ke `dist/`: tanda tangan Developer ID, notarisasi, feed pembaruan yang ditandatangani dengan kunci milik app sendiri; membiarkan versi di `Cargo.toml` tetap sama |
| `make deploy` | pada `main` yang bersih, dengan atau tanpa segel CI: menotarisasi versi berikutnya, melakukan commit versi itu di `Cargo.toml` dan file lock, mengunggah berkas rilis, melakukan push kode dan tag versi, beserta segel CI hijau jika ada, lalu menerbitkan rilis itu sendiri |

Debug dan rilis adalah app terpisah dengan pengaturan dan data masing-masing. Pembangunan, pengujian, swauji, rilis, dan aturan yang diikuti kode dijelaskan di [docs/development.md](../../../docs/development.md), keputusan di baliknya di [docs/plan.md](../../../docs/plan.md). Catatan rilis adalah [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), diterjemahkan di samping setiap README di `assets/readme/<language>/`.

## Lisensi

Dango dilisensikan di bawah salah satu dari

- Lisensi Apache, Versi 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Lisensi MIT ([LICENSE-MIT](../../../LICENSE-MIT))

sesuai pilihan Anda.

Kecuali Anda menyatakan sebaliknya secara eksplisit, setiap kontribusi yang dengan sengaja Anda kirimkan untuk disertakan dalam Dango, sebagaimana didefinisikan dalam lisensi Apache-2.0, akan dilisensikan ganda seperti di atas, tanpa syarat atau ketentuan tambahan.
