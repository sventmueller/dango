## Editor
- Prettier hanya mengubah teks Anda jika telah membaca seluruh file dan menjawab dengan lengkap; jika tidak, teks tetap seperti semula dan Dango memberi tahu Anda alasannya. Pemformatan dihitung di latar belakang dan diterapkan sebagai satu langkah urung, dan apa pun yang Anda ketik sementara itu tidak pernah ditimpa.
- Memformat file besar dan mengurungkan penggantian nama di beberapa file kini memakai jauh lebih sedikit memori: memformat file 6 MB membutuhkan sekitar sepertiga lebih sedikit pada puncaknya.
- Diagnostik, warna semantik, dan kerangka mengikuti pengetikan di awal file besar tanpa menggeser setiap tanda satu per satu.
- Ganti di Proyek dan perubahan server bahasa di beberapa file mencari file-filenya di luar thread utama dan, sebelum diterapkan, memeriksa lagi bahwa setiap file tidak berubah dan foldernya masih tepercaya, sehingga Anda tetap bisa mengetik dan perubahan yang belum disimpan tetap terjaga.

## Agen dan terminal
- Saat agen melakukan streaming, terminal mencetak keluaran, dan diagnostik masuk, ketikan dan klik Anda didahulukan; pembaruan di latar belakang menunggu paling lama beberapa frame dan tetap berjalan.
- Editor, tab AI, dan terminal yang ditutup langsung membebaskan memorinya, dan lini waktu agen serta mode salin terminal tidak lagi menyimpan salinan kedua dari apa yang ditampilkan.

## Docker, Git, dan Prettier
- Keluaran yang terpotong atau melebihi batasnya dihitung sebagai kesalahan, bukan keberhasilan sebagian, dan program yang membiarkan keluarannya tetap terbuka dihentikan saat tenggatnya tiba.

## Pengaturan
- Pengaturan yang diubah berlaku begitu disimpan; jika penyimpanan gagal, nilai sebelumnya tetap berlaku di mana pun.

## Dango Server
- Pesan antara Dango dan server serta keluaran terminal dibatasi menurut ukuran, bukan hanya jumlah, sehingga koneksi yang lambat tidak dapat memenuhi memori, dan perintah menghentikan sesi selalu sampai.
- Untuk setiap jenis permintaan ditetapkan secara eksplisit apakah permintaan itu boleh datang melalui jaringan.

## iPhone
- Permintaan izin dari sesi Claude dapat dijawab dari iPhone dengan setiap opsi yang ditawarkan kartu, seperti mengizinkan perintah untuk seluruh sesi, bahkan sebelum agen memberi nama sesinya.
