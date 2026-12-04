## Software Factory
- “Order Kerja Baru…” membuka tab draf, bukan lembar kecil. Anda menjelaskan tujuannya di kolom penulisan yang sama seperti di tab AI, dengan Markdown, dan dapat menyeret masuk atau menempelkan file, gambar, dan teks; aplikasi menyimpan salinannya bersama order kerja dan memeriksa lampiran teks dari rahasia sebelum mulai.
- Pilih alurnya sendiri: “Dengan Perencanaan” meminta perencana menulis spesifikasi terlebih dahulu, “Langsung” segera mulai membangun.
- Dengan perencanaan, perencana dapat mengajukan pertanyaan yang Anda jawab di tab, atau membagi tujuan besar menjadi dua hingga delapan suborder. Anda dapat menggabungkan, membuang, atau mengomentarinya sebelum dibuat; suborder yang bergantung pada suborder lain menunggu sampai suborder itu diambil alih, lalu mulai dari keadaan yang baru.
- Tab order kerja menampilkan apa yang sedang terjadi: giliran, waktu, biaya, dan panggilan alat terakhir. Pertanyaan dari builder menampilkan teksnya dengan kolom jawaban, permintaan izin menampilkan perintahnya dengan “Izinkan” dan “Tolak”.
- Anda meninjau diff langsung di tab: terima atau buang setiap hunk, tandai file sebagai sudah dilihat, dan lihat temuan peninjau di samping hunk-nya.
- Laporan pemeriksaan hadir dalam dua tingkat: kriteria, langkah pemeriksaan yang lulus, dan biaya lebih dulu, sisanya di bawah “Detail”.
- Proyek tanpa perintah pemeriksaan yang dikonfirmasi dimulai dengan penyiapan yang mendeteksinya, membiarkan Anda memilih apa yang ikut disalin, dan menjalankan uji coba di worktree tersendiri; hanya uji coba yang hijau yang mengonfirmasi penyiapan.
- Nama yang lebih jelas: “Laporan Pemeriksaan”, “Langkah Pemeriksaan”, “Path yang diizinkan”, dan “Asisten”. Ringkasan yang kosong menjelaskan empat langkah sebuah order kerja.

## Tab AI
- Di tab Claude, subagen atau perintah shell yang berjalan lebih dari 10 detik pindah ke latar belakang, sehingga percakapan berlanjut selama ia bekerja.
- Tautan ke pekerjaan latar belakang hanya muncul di tab Claude, satu-satunya tempat tautan itu berfungsi.
- Perintah Codex yang ditolak sandbox kini tampil sebagai kartu perintah tersendiri, juga ketika Codex menjalankannya dari skrip.
- Dengan langganan Claude, percakapan yang dikosongkan tidak lagi menampilkan biaya dalam dolar.

## Ruang Kerja
- Tab sambutan sebuah ruang kerja adalah halaman awal proyek: nama, path, branch, file yang berubah, dan status CI-nya, “Mulai” dengan thread AI baru, terminal, Buka Cepat, dan order kerja, serta “Lanjutkan” dengan sesi agen terbaru di folder tersebut.
- Jendela tampil setelah setengah detik saat aplikasi dibuka, juga dengan banyak ruang kerja: ruang kerja di luar layar kembali tepat setelahnya.
- Pilihan di daftar ruang kerja tetap abu-abu ketika daftar memegang fokus keyboard.

## Editor
- Petunjuk sisipan dari rust-analyzer muncul segera setelah ia memuat proyek, tanpa perlu menggulir atau mengetik dulu.
