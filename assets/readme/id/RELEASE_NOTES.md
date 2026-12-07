## Editor
- Shift-Tab mengurangi indentasi baris yang disentuhnya satu tingkat, mempertahankan pilihan seluruh baris, dan merupakan satu langkah urung, seperti Tab; baris kosong dalam pilihan tetap seperti semula, sehingga Shift-Tab membatalkan Tab.
- Enter menambah indentasi setelah kata yang membuka blok, dan kata yang menutup blok kembali ke kedalaman awal blok itu; di Python, baris setelah `return`, `pass`, `raise`, `break`, atau `continue` mundur satu tingkat.
- CSS, SCSS, dan Less kini diwarnai sepenuhnya: selektor, properti, nilai, satuan, dan at-rule seperti `@font-face`. Lua mengambil warnanya dari server bahasanya di tempat yang tidak diwarnai lexer.
- Pemformatan dengan server bahasa atau Prettier milik proyek mempertahankan kursor dan pilihan pada karakter yang tidak diubahnya serta mempertahankan jeda baris di akhir file; “Format Dokumen” dan “Ubah Nama” hanya ditawarkan jika server atau Prettier dapat melakukannya.
- File terbuka dengan kursor di awal; file Latin-1 menjelaskan mengapa file itu terbuka sebagai hanya-baca; bar untuk file yang diubah atau dihapus di luar Dango mempertahankan tombolnya di tepi kanan.
- Mengetik di beberapa kursor diurungkan seperti mengetik di satu kursor, spasi ganda dalam kode tidak lagi berubah menjadi titik, dan ⌥⇧F memformat dokumen alih-alih mengetik “Ï”.
- Blame di akhir baris muncul begitu kursor tiba di sana, bukan hanya setelah baris diedit, dan dalam mode terbatas warna sintaksis langsung muncul.
- Pratinjau Markdown menampilkan seluruh dokumen setelah “Pergi ke Definisi”, bukan hanya judulnya.

## Server bahasa
- Info saat menunjuk menampilkan kode, judul, penekanan, dan karakter HTML sebagaimana mestinya, tanpa backtick, tanda bintang, atau `&lt;`; klik pada kata di bawah info yang terbuka menempatkan kursor, dan info itu hilang saat urung mengubah teksnya.
- Pesan kesalahan muncul saat penunjuk berhenti di atas masalah, bukan hanya saat Anda melompat ke sana.
- Bantuan tanda tangan terbuka setelah pelengkapan meninggalkan kursor di dalam panggilan, mengikuti kursor saat petunjuk sisipan di depannya berubah lebar, menampilkan dokumentasinya sebagai teks berformat, tetap mengikuti saat Anda mengetik lebih cepat daripada jawaban server, dan berfungsi di Java.
- Daftar pelengkapan tertutup saat kursor berpindah ke tempat lain, dan file dengan dua server, seperti CSS dengan Emmet, menampilkan entri server kedua jika server pertama tidak punya entri. Pelengkapan Lua menyisipkan tanda kurung dan placeholder-nya, dan Lua menampilkan petunjuk sisipan.
- Perbaikan cepat tidak lagi menyertakan refaktor yang dinonaktifkan server; perbaikan dari server CSS diterapkan; mengganti nama dengan gopls dan clangd menjangkau file yang tidak terbuka di editor mana pun, juga untuk kedua kalinya.
- “Buka Cepat” menemukan simbol dengan `#` saat server sebuah editor berjalan, pergi ke `file:line`, menemukan file yang dilacak Git meskipun tercakup aturan pengabaian, dan membuka simbol yang dipilih dengan namanya terpilih; “Kembali” setelah “Pergi ke Definisi” ke file yang baru dibuka cukup satu langkah.
- Bar status menawarkan untuk menginstal server utama HTML dan CSS yang belum ada, bukan server kedua.

## Jalankan, tes, dan debug
- Output tes dari go test dan nextest terbaca sebagai teks, dan “Output Pengujian” terbuka dari awal; tes yang dihentikan pengguna tidak lagi dihitung gagal.
- “Temukan Tes” dengan nextest menampilkan daftar tes; folder tanpa alat tes, atau yang alatnya tidak dapat membuat daftar (Python tanpa pytest), menjelaskan alasannya alih-alih menampilkan panel kosong; setelah hanya membuat daftar, panel menampilkan “Belum ada tes yang dijalankan”.
- “Debug Tes” membangun program tes Rust dari paket milik tes itu sendiri dan menghentikan tes Python yang gagal satu kali saja, tidak lagi saat pytest keluar.
- Debugger berhenti pada panic Rust dengan toolchain saat ini, menampilkan output program Go, memisahkan pesan adaptor dari output program, dan tetap responsif dengan 200.000 baris output.
- Dua variabel dengan nama yang sama masing-masing tampil di barisnya sendiri; adaptor debug yang tidak ada menyebutkan bahasanya; `launch.json` yang diubah langsung muncul di menu, dan konfigurasi yang dipilih tampil di menunya.
- Ikon tes di gutter tidak lagi terpotong, dan mengekliknya menjalankan tes alih-alih memasang breakpoint.

## Agen
- Panel agen menampilkan “Belum ada sesi” beserta cara untuk memulai sesi selama folder belum memiliki sesi.
- Setelah putar balik, satu file disebut “1 file dipulihkan”, percakapan muncul sekali di bawah “Lanjutkan”, kesalahan OpenCode muncul sekali, dan tab Codex atau OpenCode yang diputar balik kembali setelah mulai ulang dengan agennya sendiri.
- Sesi Claude yang dilanjutkan mempertahankan waktu setiap entri; sesi Claude yang diganti namanya dan tab AI yang diarsipkan tetapi masih terbuka kembali setelah mulai ulang; Claude yang gagal dimulai menampilkan kesalahannya sekali.
- Bidang input AI mengambil pilihan editor saat ini setelah berpindah tab, dan kesalahan OpenCode tidak lagi menawarkan untuk masuk ke Claude.
- Di tab Claude, /mcp membuka overlay MCP dan /config tanpa argumen membuka pengaturan; nama panjang di overlay agen berlanjut ke baris berikutnya alih-alih terpotong.

## Software Factory
- Bar tahap pada order kerja selebar tahap-tahapnya, menghitung “Penerimaan” sebagai tercapai begitu order diterima, dan “9 mnt lalu” miliknya terus berjalan meskipun tidak ada order kerja yang berjalan.
- Formulir “Order Kerja Baru” muat di jendela tanpa melebarkannya, menampilkan apa yang masih kurang dengan warna abu-abu sampai Anda memasukkan sesuatu, dan bidang “Perintah pemeriksaan” yang kosong menyimpan apa yang Anda ketik.
- Tombol daftar peringkat hanya aktif jika melakukan sesuatu, dan tombol konfirmasi penyiapan baru tampak sebagai tombol utama setelah tombol itu melakukan sesuatu.

## File, tab, dan jendela
- Panel File menampilkan “Folder tidak ditemukan” saat folder yang terbuka diganti namanya atau dihapus, dan mencantumkannya lagi begitu folder itu kembali; folder tanpa akses baca menyatakannya; klik dua kali mempertahankan file di tabnya sendiri.
- Klik pada bar tab mengenai tab di bawah penunjuk setelah mulai ulang dengan ruang kerja yang dipulihkan atau setelah file dibuka ke ruang kerja di latar belakang, dan tab mempertahankan ikonnya; tab di latar belakang menampilkan perubahan yang belum disimpan.
- Tab baru dari “+” terbuka di tempat jendela berada sekarang; “Gabungkan Semua Jendela” menggabungkan setiap jendela beserta isinya; ⌘W menutup pengaturan dan jendela registri ACP.
- Ruang kerja yang dipulihkan saat peluncuran mempertahankan urutan tabnya dan mengembalikan tab gambar, PDF, dan sketsa; pertanyaan kepercayaan dari ruang kerja di latar belakang menunggu sampai ruang kerja itu tampil di depan.
- Ganti di proyek menjangkau file yang tab pulihannya belum ditampilkan, dan palet perintah terbuka di depan bar samping dan Inspektur di tab saat ini.

## Terminal dan Git
- “⋯ 3 baris disembunyikan” pada blok yang diciutkan terbuka dengan satu klik, dan bar blok perintah tidak lagi menutupi perintahnya.
- Setelah peralihan branch ditolak, panel Git menampilkan branch saat ini; mengurungkan pesan commit yang ditulis AI juga menghapus catatannya.

## Pengaturan
- Harga dan anggaran ditampilkan dengan koma desimal jika format wilayah Anda menggunakannya; jendela pengaturan yang terbuka langsung menampilkan perubahan yang dibuat di Mac lain, di menu, atau di bar samping.
- “Aturan Tersimpan Claude” menampilkan kolom “Berlaku Untuk” secara utuh.

## Aplikasi
- Membuka Dango lagi tepat setelah keluar akan memulainya, alih-alih menampilkan jendela yang langsung menghilang; keluar tidak lagi melaporkan berakhirnya koneksi ruang kerja jarak jauh, dan dialog untuk perubahan yang belum disimpan menyebut nama satu file dan bertuliskan “Simpan”.
- Setelah Anda memercayai folder, bar status tidak lagi menyatakan bahwa saran hanya berjalan di folder tepercaya.
- Dialog koneksi jarak jauh menyatakan bahwa Git, tes, container, dan debugger berjalan di server setelah Anda mengizinkannya, dan panel Container terus memperbarui umur container.
- Teks bahasa Inggris menulis “…” tanpa spasi di depannya, seperti macOS, dan dalam bahasa yang ditulis dari kanan ke kiri, panah pohon file dan pencarian menunjuk ke arah yang benar.
- JSON dibaca dengan serde_json 1.0.157, yang memperbaiki dua kerentanan yang telah dipublikasikan dalam mengurai input yang tidak tepercaya.
