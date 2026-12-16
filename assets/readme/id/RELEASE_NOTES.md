## Ruang kerja di server
- Setiap ruang kerja kini berada di tepat satu server, server milik Mac Anda sendiri atau host Linux, dan setiap klien menampilkan daftar server tersebut: sambungkan app Mac atau app iPhone ke sebuah server dan ruang kerjanya langsung ada di sana, tanpa perlu menambahkannya lagi.
- App Mac dan app iPhone sama-sama dapat membuat dan menghapus ruang kerja di server. Menghapus ruang kerja tidak pernah menghapus foldernya; jika terminal atau agen masih berjalan di dalamnya, Dango menyebutkannya dan bertanya sebelum menghentikannya.
- Menambahkan server dan membuat ruang kerja kini merupakan langkah terpisah, sehingga server bisa dimulai dalam keadaan kosong. Di iPhone, ruang kerja baru memilih folder di folder rumah server, dapat membuat folder baru, dan meminta Face ID atau kode Anda sebelum memercayainya.
- Di Linux, `ide-server workspace list|add|remove|rename|trust` melakukan hal yang sama dari baris perintah.
- Ruang kerja, folder tepercaya, dan tata letak jendela yang sudah ada ikut terbawa pada mulai pertama.
- Di bar samping, ruang kerja jarak jauh menampilkan alamatnya sebagai `ssh://account:folder` sebagai ganti sakelar koneksi, berwarna oranye saat terputus dan merah saat koneksi gagal; Sambungkan Ulang, Putuskan, dan Edit Koneksi ada di menu konteksnya.

## iPhone
- PDF, gambar, dokumen Office, dan file lain yang dipratinjau iPhone kembali terbuka untuk ruang kerja di server yang dijangkau iPhone secara langsung; sebelumnya file tersebut hanya datang melalui iCloud, yang tidak digunakan oleh server Linux.

## Agen
- Setelah setiap giliran agen bawaan Dango, tab AI menampilkan “N file diubah · Tinjau”: simpan atau buang setiap perubahan, batalkan pembuangan, dan edit sebagian di tempat dengan klik dua kali.
- Agen Dango tidak lagi dapat menulis ke `.git` atau membaca kredensial yang tersimpan, bahkan ketika semua izin diberikan, dan agen menolak perintah yang akan menghapus folder rumah Anda, proyek, atau disk.
- Perintah shell dari agen Dango dapat meminta akses jaringan atau folder tambahan yang dapat ditulisi untuk perintah itu saja; Anda mengizinkannya sekali, untuk thread tersebut, atau tidak sama sekali.
- Agen Dango mengedit dengan lebih andal: beberapa penggantian dalam satu langkah, pencocokan indentasi yang toleran, dan galat yang jelas ketika file berubah sejak dibacanya. Agen juga menemukan definisi dan referensi, mengganti nama simbol, dan menerapkan tindakan kode melalui server bahasa.
- Diperiksa terhadap Claude Code 2.1.348 dan Codex 0.178.0.

## Editor
- Gutter menampilkan perubahan yang di-stage dan yang belum di-stage dalam dua warna, dan popover-nya melakukan stage, batalkan stage, atau memulihkan perubahan.
- Panel Masalah yang baru mengumpulkan diagnostik server bahasa dan galat yang ditemukan di output terminal, per file, dapat difilter menurut tingkat keparahan dan sumber.
- Kemunculan simbol di bawah kursor disorot, pembacaan dan penulisan dalam dua warna, dan code lens muncul di atas definisi.
- Mengganti nama file di pohon file memperbarui impor yang merujuk padanya, jika server bahasa mendukungnya.
- Salin tautan ke baris saat ini atau ke commit untuk GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps, dan sourcehut.
- Mode Vim mengenali fungsi, kelas, komentar, dan indentasi sebagai objek teks.
- Tugas khusus dengan variabel dari `tasks.json` di proyek atau untuk semua proyek, dengan Jalankan Tugas dan Jalankan Lagi Tugas Terakhir; `.vscode/tasks.json` dapat diimpor.
- Debugger mengubah variabel saat dijeda dan melengkapi input di konsolnya, jika adaptor mendukungnya.

## Git
- Push, pull, dan fetch meminta kata sandi atau frasa sandi dalam sebuah lembar ketika Git membutuhkannya, dan dapat menyimpan kata sandi HTTPS di Rantai Kunci.
- Ketika kurang dari 500 file berubah, Git hanya membaca status file-file tersebut, sehingga repositori besar tetap responsif.

## Proyek
- Di folder tepercaya, Dango memuat lingkungan dari `direnv` (`.envrc`) dan `mise` (`mise.toml`) untuk terminal, tugas, dan server bahasa.
- Jika tidak ada Node yang sesuai terinstal, Dango menawarkan untuk mengunduh versi LTS yang terverifikasi untuk server bahasa JavaScript dan TypeScript serta debugger.

## Keandalan
- Dango menyadari ketika ia macet atau berhenti secara tidak terduga, mencatatnya di log, dan menawarkan laporan pada mulai berikutnya; semuanya tetap di Mac Anda.
- Keluar tidak lagi tertahan oleh pesan galat tentang ruang kerja yang muncul saat Dango keluar.
- Membatalkan penggantian nama di beberapa file tepat setelahnya juga mengembalikan file yang tidak terbuka.
- Terminal tidak lagi berhenti menggambar ketika beberapa jendela meminta fontnya pada saat yang sama.
- Perintah yang diganti namanya dalam pintasan tombol Anda sendiri ikut terbawa secara otomatis.
- Setelah file dibuka dengan klik ganda di pohon file, klik berikutnya tidak lagi hilang: tab PDF, dokumen Word, dan arsip kembali tertutup dengan klik pertama pada tombol tutupnya.
