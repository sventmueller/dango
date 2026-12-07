## Editor
- Shift-Tab mengurangkan inden baris yang disentuhnya sebanyak satu tahap, mengekalkan pilihan baris penuh dan merupakan satu langkah buat asal, seperti Tab; baris kosong dalam pilihan kekal seperti asal, jadi Shift-Tab membalikkan kesan Tab.
- Enter menginden selepas perkataan yang membuka blok, dan perkataan yang menutupnya kembali ke kedalaman permulaan blok itu; dalam Python, baris selepas `return`, `pass`, `raise`, `break` atau `continue` kembali satu tahap.
- CSS, SCSS dan Less diwarnakan sepenuhnya: pemilih, sifat, nilai, unit dan at-rule seperti `@font-face`. Lua mengambil warnanya daripada pelayan bahasanya apabila tiada lexer yang mewarnakannya.
- Pemformatan dengan pelayan bahasa atau Prettier milik projek mengekalkan kursor dan pilihan pada aksara yang tidak diubahnya dan mengekalkan pemisah baris di hujung fail; “Format Dokumen” dan “Nama Semula” hanya ditawarkan apabila pelayan atau Prettier boleh melakukannya.
- Fail dibuka dengan kursor di permulaannya; fail Latin-1 menyatakan sebab ia dibuka secara baca sahaja; bar bagi fail yang diubah atau dipadam di luar Dango mengekalkan butangnya di tepi kanan.
- Menaip pada beberapa kursor dibuat asal sama seperti menaip pada satu kursor, ruang berganda dalam kod tidak lagi bertukar menjadi noktah, dan ⌥⇧F memformat dokumen dan bukannya menaip “Ï”.
- Blame di hujung baris muncul sebaik sahaja kursor tiba di situ, bukan hanya selepas baris itu disunting, dan dalam mod terhad warna sintaks muncul serta-merta.
- Pratonton Markdown menunjukkan keseluruhan dokumen selepas “Pergi ke Definisi”, bukan hanya tajuknya.

## Pelayan bahasa
- Teks hover menunjukkan kod, tajuk, penekanan dan aksara HTML sebagaimana adanya, tanpa backtick, asterisk atau `&lt;`; klik pada perkataan di bawah hover yang terbuka meletakkan kursor, dan hover hilang apabila buat asal mengubah teksnya.
- Mesej ralat muncul apabila penuding berhenti pada masalah, bukan hanya apabila anda melompat kepadanya.
- Bantuan tandatangan dibuka selepas pelengkapan meninggalkan kursor di dalam panggilan, mengikut kursor apabila petunjuk sebaris sebelumnya berubah lebar, menunjukkan dokumentasinya sebagai teks berformat, kekal seiring apabila anda menaip lebih pantas daripada jawapan pelayan, dan berfungsi dalam Java.
- Senarai pelengkapan ditutup apabila kursor beralih ke tempat lain, dan fail dengan dua pelayan, seperti CSS dengan Emmet, menyenaraikan entri pelayan kedua apabila pelayan pertama tiada entri. Pelengkapan Lua memasukkan kurungan dan pemegang tempatnya, dan Lua menunjukkan petunjuk sebaris.
- Pembetulan pantas tidak menyertakan pemfaktoran semula yang dinyahdayakan oleh pelayan; pembetulan daripada pelayan CSS berjaya digunakan; nama semula dengan gopls dan clangd sampai ke fail yang tidak dibuka oleh mana-mana editor, juga pada kali kedua.
- “Buka Dengan Pantas” mencari simbol dengan `#` semasa pelayan sesebuah editor berjalan, pergi ke `file:line`, mencari fail yang dijejak oleh Git walaupun peraturan abaikan meliputinya, dan membuka simbol yang dipilih dengan namanya dipilih; “Kembali” selepas “Pergi ke Definisi” ke dalam fail yang baru dibuka hanya mengambil satu langkah.
- Bar status menawarkan untuk memasang pelayan utama HTML dan CSS yang tiada, bukan pelayan kedua.

## Jalankan, uji dan nyahpepijat
- Output ujian daripada go test dan nextest dibaca sebagai teks, dan “Output Larian Ujian” dibuka di permulaannya; ujian yang dihentikan oleh pengguna tidak lagi dikira sebagai gagal.
- “Cari Ujian” dengan nextest menyenaraikan ujian; folder tanpa alat ujian, atau folder yang alatnya tidak dapat menyenaraikan ujian (Python tanpa pytest), menyatakan sebabnya dan bukannya menunjukkan panel kosong; selepas penyenaraian sahaja, panel menyatakan “Belum ada ujian dijalankan”.
- “Nyahpepijat Ujian” membina program ujian Rust daripada pakej ujian itu sendiri dan menghentikan ujian Python yang gagal sekali sahaja, bukan sekali lagi semasa pytest keluar.
- Penyahpepijat berhenti pada panic Rust dengan toolchain semasa, menunjukkan output program Go, memisahkan mesej penyesuai daripada output program, dan kekal responsif dengan 200,000 baris output.
- Dua pemboleh ubah dengan nama yang sama masing-masing muncul dalam barisnya sendiri; penyesuai nyahpepijat yang tiada menamakan bahasanya; `launch.json` yang diubah muncul dalam menu serta-merta, dan konfigurasi yang dipilih ditunjukkan dalam menunya.
- Ikon ujian di jidar tidak lagi terpotong, dan klik padanya menjalankan ujian dan bukannya menetapkan titik henti.

## Ejen
- Panel ejen menyatakan “Belum ada sesi” beserta cara untuk memulakan sesi selagi folder belum mempunyai sesi.
- Selepas putar balik, satu fail dinyatakan sebagai “1 fail dipulihkan”, perbualan muncul sekali di bawah “Teruskan”, ralat OpenCode muncul sekali, dan tab Codex atau OpenCode yang diputar balik kembali selepas mula semula dengan ejennya sendiri.
- Sesi Claude yang disambung semula mengekalkan masa setiap entri; sesi Claude yang dinamakan semula dan tab AI yang diarkibkan tetapi masih terbuka kembali selepas mula semula; permulaan Claude yang gagal menunjukkan ralatnya sekali.
- Medan input AI mengambil pilihan semasa editor selepas bertukar tab, dan ralat OpenCode tidak lagi menawarkan untuk daftar masuk ke Claude.
- Dalam tab Claude, /mcp membuka tindanan MCP dan /config tanpa argumen membuka seting; nama panjang dalam tindanan ejen dibalut dan bukannya dipotong.

## Software Factory
- Jalur peringkat bagi pesanan kerja hanya selebar peringkatnya, mengira “Penerimaan” sebagai telah dicapai sebaik sahaja diterima, dan “9 min lalu” padanya terus mengira semasa tiada pesanan kerja berjalan.
- Borang “Pesanan Kerja Baharu” muat dalam tetingkap tanpa melebarkannya, menunjukkan apa yang masih kurang dalam warna kelabu sehingga anda memasukkan sesuatu, dan medan “Perintah pemeriksaan” yang kosong mengekalkan apa yang anda taip.
- Butang senarai kedudukan hanya didayakan apabila ia melakukan sesuatu, dan butang pengesahan persediaan hanya kelihatan sebagai butang utama sebaik sahaja ia melakukan sesuatu.

## Fail, tab dan tetingkap
- Panel Fail menyatakan “Folder tidak ditemui” apabila folder yang terbuka dinamakan semula atau dipadam dan menyenaraikannya semula sebaik sahaja ia kembali; folder tanpa akses baca menyatakannya; dwiklik mengekalkan fail dalam tabnya sendiri.
- Klik pada bar tab sampai ke tab di bawah penuding selepas mula semula dengan ruang kerja yang dipulihkan atau selepas fail dibuka ke dalam ruang kerja di latar belakang, dan tab mengekalkan ikonnya; tab di latar belakang menunjukkan perubahan yang belum disimpan.
- Tab baharu daripada “+” dibuka di tempat tetingkap berada sekarang; “Gabungkan Semua Tetingkap” menggabungkan setiap tetingkap beserta kandungannya; ⌘W menutup seting dan tetingkap Registry ACP.
- Ruang kerja yang dipulihkan semasa pelancaran mengekalkan susunan tabnya dan membawa kembali tab imej, PDF dan lukisan; soalan kepercayaan bagi ruang kerja di latar belakang menunggu sehingga ruang kerja itu dibawa ke hadapan.
- Ganti dalam projek sampai ke fail yang tab dipulihkannya belum ditunjukkan, dan palet arahan dibuka di hadapan bar sisi dan Pemeriksa dalam tab semasa.

## Terminal dan Git
- “⋯ 3 baris disembunyikan” pada blok yang dikuncupkan dikembangkan apabila diklik, dan bar blok perintah tidak lagi menutup perintah itu.
- Selepas penukaran branch ditolak, panel Git menunjukkan branch semasa; membuat asal mesej commit yang ditulis oleh AI turut membuang notanya.

## Seting
- Harga dan bajet ditunjukkan dengan koma perpuluhan jika tempatan anda menggunakannya; tetingkap seting yang terbuka serta-merta menunjukkan perubahan yang dibuat pada Mac lain, dalam menu atau dalam bar sisi.
- “Peraturan Tersimpan Claude” menunjukkan lajur “Terpakai Untuk” sepenuhnya.

## Apl
- Membuka Dango semula sejurus selepas keluar daripadanya akan memulakannya, dan bukannya menunjukkan tetingkap yang terus hilang; keluar tidak lagi melaporkan tamatnya sambungan ruang kerja jauh, dan dialog bagi perubahan yang belum disimpan menamakan fail tunggal dan menyatakan “Simpan”.
- Selepas anda mempercayai folder, bar status tidak lagi menyatakan bahawa cadangan hanya berjalan dalam folder yang dipercayai.
- Dialog sambungan jauh menyatakan bahawa Git, ujian, container dan penyahpepijat berjalan pada pelayan sebaik sahaja anda membenarkannya, dan panel Container sentiasa mengemas kini umur container.
- Teks bahasa Inggeris menulis “…” tanpa ruang sebelumnya, seperti macOS, dan bahasa kanan ke kiri menghalakan anak panah pepohon fail dan carian ke arah yang betul.
- JSON dibaca dengan serde_json 1.0.157, yang membaiki dua kelemahan yang telah diterbitkan dalam penghuraian input yang tidak dipercayai.
