## Editor
- Palet Perintah (⇧⌘P) mencantumkan setiap perintah dari bar menu beserta pintasan dan jalur menunya, lalu menjalankannya seperti yang dilakukan menu.
- “Perluas Pilihan” (⌃⇧⌘→) dan “Persempit Pilihan” (⌃⇧⌘←) memperluas pilihan selangkah demi selangkah ke kode di sekitarnya dan mempersempitnya lagi. Pelipatan, kerangka, jalur navigasi, dan Sticky Scroll kini juga berfungsi tanpa server bahasa untuk Rust, Go, TypeScript, JavaScript, Python, dan JSON.
- Dengan beberapa kursor, aksen yang diketik dengan tombol mati atau dipilih dari menu tombol yang ditahan masuk di setiap kursor, dan kursor yang ditambahkan di atas atau di bawah mendarat di tempat yang akan dituju tombol panah, juga di samping emoji dan pada baris yang terbungkus.
- File berukuran 20 MB atau lebih, dan file dengan baris lebih dari 10.000 karakter seperti bundle yang diminifikasi, terbuka hanya-baca tanpa warna, pelipatan, dan server bahasa, dengan pemberitahuan di atas teks.
- Mengetik di file yang sangat besar lebih cepat: di file berukuran 10 MB, setiap tombol muncul dalam sekitar 11 ms.
- TypeScript dan JavaScript menampilkan petunjuk sisipan untuk nama dan tipe parameter.
- Tag build Go yang diatur sebagai `goBuildTags` di `.dango/settings.json` proyek sampai ke gopls, sehingga file dengan batasan build mendapatkan error dan pelengkapannya.

## Perubahan dari luar
- Git checkout atau agen yang mengubah banyak file sekaligus tidak lagi menahan app.
- File yang terbuka di folder yang tidak pernah dibentangkan daftar file langsung mengikuti perubahan di disk, tidak hanya saat Dango berada di depan.
- Editor tanpa perubahan yang belum disimpan mempertahankan kursornya, baris di bagian atas layar, dan riwayat urungnya saat agen menulis ulang filenya.
- Penggantian nama di beberapa file dapat diurungkan di semuanya dengan satu ⌘Z, juga di file yang tidak ditampilkan editor mana pun, selama tidak ada yang berubah sejak itu.

## Bar Alat
- Tombol branch memiliki lebar tetap, sehingga berpindah branch tidak lagi membuat bar alat tersendat; nama branch yang panjang dipersingkat.
