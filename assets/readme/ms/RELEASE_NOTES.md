## Editor
- Palet Arahan (⇧⌘P) menyenaraikan setiap arahan bar menu bersama pintasan dan laluan menunya, dan menjalankannya seperti yang dilakukan oleh menu.
- “Kembangkan Pilihan” (⌃⇧⌘→) dan “Kecilkan Pilihan” (⌃⇧⌘←) mengembangkan pilihan langkah demi langkah kepada kod di sekelilingnya dan mengecilkannya semula. Lipatan, kerangka, laluan navigasi dan Sticky Scroll kini juga berfungsi tanpa pelayan bahasa untuk Rust, Go, TypeScript, JavaScript, Python dan JSON.
- Dengan beberapa kursor, aksen yang ditaip dengan kekunci mati atau dipilih daripada menu kekunci yang ditahan dimasukkan pada setiap kursor, dan kursor yang ditambah di atas atau di bawah mendarat di tempat yang akan dituju oleh kekunci anak panah, juga di sebelah emoji dan pada baris yang dibalut.
- Fail bersaiz 20 MB dan lebih, serta fail dengan baris yang lebih panjang daripada 10,000 aksara seperti bundle yang diminifikasi, dibuka baca sahaja tanpa warna, lipatan dan pelayan bahasa, dengan notis di atas teks.
- Menaip dalam fail yang sangat besar lebih pantas: dalam fail bersaiz 10 MB, setiap kekunci dipaparkan dalam kira-kira 11 ms.
- TypeScript dan JavaScript memaparkan petunjuk sebaris untuk nama dan jenis parameter.
- Tag binaan Go yang ditetapkan sebagai `goBuildTags` dalam `.dango/settings.json` projek sampai kepada gopls, jadi fail dengan kekangan binaan mendapat ralat dan pelengkapannya.

## Perubahan dari luar
- Git checkout atau ejen yang mengubah banyak fail serentak tidak lagi melambatkan app.
- Fail yang dibuka dalam folder yang tidak pernah dikembangkan oleh senarai fail terus mengikut perubahan pada cakera, bukan hanya apabila Dango dibawa ke hadapan.
- Editor tanpa perubahan yang belum disimpan mengekalkan kursornya, baris di bahagian atas skrin dan sejarah buat asalnya apabila ejen menulis semula failnya.
- Penamaan semula merentas beberapa fail dibuat asal dalam semuanya dengan satu ⌘Z, juga dalam fail yang tidak dipaparkan oleh mana-mana editor, selagi tiada satu pun yang berubah sejak itu.

## Bar Alat
- Butang branch mempunyai lebar tetap, jadi menukar branch tidak lagi membuatkan bar alat tersekat-sekat; nama branch yang panjang dipendekkan.
