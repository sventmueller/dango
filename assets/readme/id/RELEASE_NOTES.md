## Terminal
- Program dapat menampilkan gambar: protokol grafis kitty dengan animasi dan placeholder Unicode, Sixel, serta gambar inline iTerm2. Alat seperti `kitten icat`, `timg`, `chafa`, dan `img2sixel` langsung berfungsi tanpa pengaturan. Berkas gambar didekode di dekoder yang terisolasi.
- Program dapat mendaftarkan ikonnya sendiri lewat Glyph Protocol dan menempatkan model 3D (OBJ, STL, glTF) di terminal lewat Ratty Graphics Protocol.
- Notifikasi yang dikirim program lewat OSC 99, seperti yang dilakukan `kitten notify`, dapat memiliki tombol dan datang tanpa suara. Klik, tombol yang dipilih, dan penutupan dikirim kembali ke program, sehingga `kitten notify -w` selesai.
- Keluaran dengan banyak warna jauh lebih cepat, riwayat panjang mempertahankan semua warnanya, perenderan mengurangi pekerjaan berulang, dan ketikan diprioritaskan saat keluaran sedang banyak.

## Tab AI
- Memasang agen dari Registri ACP tidak lagi memperlambat tab AI selama unduhan berjalan: kemajuan kini diperbarui lima kali per detik, bukan pada setiap potongan yang dibaca.
