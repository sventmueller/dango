## Editor
- Teks yang Anda ketik saat file sedang disimpan tidak bisa lagi hilang setelah crash: salinan pemulihan baru dihapus setelah dokumen benar-benar tersimpan, dan tugas penyalinan yang lebih lama tidak dapat menghapus salinan yang lebih baru maupun mengembalikan salinan yang sudah dihapus.
- Penyimpanan selalu tuntas: saat disk sibuk atau tidak tersedia, Dango mencoba lagi selama waktu terbatas tanpa membeku, lalu memberi tahu Anda alasannya dan menyimpan perubahan yang belum disimpan di editor alih-alih macet atau melaporkan berhasil.
- Membuka dan menyimpan file kini didahulukan daripada pratinjau dan pemeliharaan di latar belakang, sehingga pratinjau Markdown yang lambat atau folder yang sibuk tidak lagi menahan ⌘S; pengaturan dan tata letak jendela tidak lagi ditulis di thread utama saat disk sibuk.
- Pergi ke Definisi, Temukan Penggunaan, dan daftar simbol menyiapkan hasilnya di luar thread utama, mencari setiap baris secara langsung alih-alih membaca ulang file, dan mengabaikan jawaban yang tiba setelah Anda mengetik atau berpindah tab.
- Saat Anda menerima saran prediksi, hanya bagian dokumen yang berubah yang diganti, dan pemeriksaan rahasia sebelum teks dikirim ke penyedia eksternal kini berlaku tepat pada teks yang dikirim, bahkan saat file dibuka ulang dengan isi yang berbeda.

## Agen
- Melampirkan file ke pesan tidak lagi membacanya di thread utama; file besar dan kutipan baris hanya dibaca sejauh yang diperlukan, dan lampiran tetap berurutan berapa pun lama masing-masing diproses.
- Kunci API dibaca dari Rantai Kunci saat digunakan alih-alih disimpan di memori sepanjang sesi, kemudian dihapus dari memori dan tidak dimasukkan ke keluaran diagnostik.
- Dango memantau memori yang dipakai terminal, editor, linimasa agen, dan gambarnya, dan saat memori menipis membebaskan data tab yang sudah beberapa saat tidak terlihat, tanpa menyentuh riwayat, scrollback, pilihan, atau teks yang belum disimpan.

## Keamanan
- Kepercayaan pada proyek kini mengikuti folder yang dituju oleh tautan: tautan yang dipindahkan ke folder lain diperiksa ulang, dan file kepercayaan yang tidak terbaca memblokir perubahan alih-alih ditimpa.

## Dango Server
- Permintaan ke agen selalu mendapat jawaban: kegagalan saat memulai, crash di tengah permintaan, atau koneksi yang terputus mengakhiri permintaan yang menunggu dengan alasan yang jelas, proses baru mengambil alih, dan tidak ada perintah yang berjalan dua kali; antrean dibatasi ukurannya dan selalu menyisakan ruang untuk menghentikan sesi.

## iPhone
- Thread dianggap sedang bekerja selama agen latar belakangnya berjalan, juga setelah jawabannya sendiri selesai.
- Run dan job CI yang dilewati, dibatalkan, atau berakhir tanpa hasil ditampilkan apa adanya dengan warna abu-abu alih-alih sebagai berhasil, dan job yang dilewati menyatakan bahwa ia tidak memiliki log alih-alih mengklaim repositori tidak ada.
- Draf Software Factory dapat ditampilkan, diedit, dimulai, dan dibuang di iPhone; tab draf yang terbuka menerima suntingan dari iPhone, dan iPhone terhubung ke server yang dimulai ulang alih-alih server yang usang.
