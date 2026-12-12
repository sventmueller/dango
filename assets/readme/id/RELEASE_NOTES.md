## Server Linux
- Server Linux kini menyediakan untuk iPhone semua yang disediakan Mac, juga saat Mac Anda mati: status Git, diff, commit dan push, menelusuri, melihat pratinjau, membuat, dan menyimpan file, run CI beserta log-nya, mulai ulang dan perbaikan, setiap agen yang terpasang di host alih-alih tiga agen tetap, dan Software Factory.
- iPhone memberi tahu Anda saat agen di server Linux selesai, order kerja menunggu Anda, atau pipeline gagal, dan meminta izin agen dari Anda di sana.
- Git, CI, dan Software Factory di server Linux menggunakan kredensial milik host itu sendiri (gh, glab, atau variabel lingkungan); tidak ada yang diambil dari Mac Anda.
- Software Factory di server Linux menjalankan langkah pemeriksaan dan perintah agen dalam sandbox bubblewrap. Tanpa bubblewrap yang berfungsi, Software Factory tetap nonaktif, dan iPhone memberi tahu alasannya.
- Di Linux 6.12 dan yang lebih baru, sandbox juga memblokir koneksi ke soket abstrak dan sinyal ke proses di luarnya, serta menyembunyikan file kredensial yang baru dibuat setelah dimulai.

## iPhone
- Ruang kerja server Linux tidak lagi muncul dua kali saat Mac Anda membukanya.
