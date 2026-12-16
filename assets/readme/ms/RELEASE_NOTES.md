## Ruang kerja pada pelayan
- Setiap ruang kerja kini berada pada tepat satu pelayan, pelayan Mac anda sendiri atau hos Linux, dan setiap klien menunjukkan senarai pelayan itu: sambungkan app Mac atau app iPhone ke pelayan dan ruang kerjanya sudah ada di situ, tanpa perlu menambahkannya semula.
- App Mac dan app iPhone kedua-duanya mencipta dan mengalih keluar ruang kerja pada pelayan. Mengalih keluar ruang kerja tidak sekali-kali memadamkan foldernya; jika terminal atau ejen masih berjalan di dalamnya, Dango menamakannya dan bertanya sebelum menghentikannya.
- Menambah pelayan dan mencipta ruang kerja kini merupakan langkah berasingan, jadi pelayan boleh bermula kosong. Pada iPhone, ruang kerja baharu memilih folder dalam folder rumah pelayan, boleh mencipta folder baharu, dan meminta Face ID atau kod anda sebelum mempercayainya.
- Pada Linux, `ide-server workspace list|add|remove|rename|trust` melakukan perkara yang sama dari baris perintah.
- Ruang kerja, folder dipercayai dan susun atur tetingkap sedia ada dibawa bersama pada permulaan pertama.
- Dalam bar sisi, ruang kerja jauh menunjukkan alamatnya sebagai `ssh://account:folder` menggantikan suis sambungan, berwarna jingga semasa terputus dan merah apabila sambungan gagal; Sambung Semula, Putuskan dan Edit Sambungan berada dalam menu konteksnya.

## iPhone
- PDF, gambar, dokumen Office dan fail lain yang dipratonton oleh iPhone dibuka semula untuk ruang kerja pada pelayan yang dicapai terus oleh iPhone; sebelum ini fail itu hanya datang melalui iCloud, yang tidak digunakan oleh pelayan Linux.

## Ejen
- Selepas setiap giliran ejen terbina dalam Dango, tab AI menunjukkan “N fail diubah · Semak”: simpan atau buang setiap perubahan, buat asal pembuangan, dan edit sebahagian di tempatnya dengan klik dua kali.
- Ejen Dango tidak lagi boleh menulis ke dalam `.git` atau membaca kelayakan yang disimpan, walaupun setiap kebenaran diberikan, dan ia menolak perintah yang akan memadamkan folder rumah anda, projek atau cakera.
- Perintah shell ejen Dango boleh meminta akses rangkaian atau folder tambahan yang boleh ditulis untuk perintah itu sahaja; anda membenarkannya sekali, untuk thread itu, atau tidak langsung.
- Ejen Dango mengedit dengan lebih andal: beberapa penggantian dalam satu langkah, padanan inden yang bertolak ansur, dan ralat yang jelas apabila fail berubah sejak ia membacanya. Ia juga mencari definisi dan rujukan, menamakan semula simbol dan menggunakan tindakan kod melalui pelayan bahasa.
- Disemak dengan Claude Code 2.1.348 dan Codex 0.178.0.

## Editor
- Gutter menunjukkan perubahan yang di-stage dan yang belum di-stage dalam dua rona, dan popovernya melakukan stage, nyahstage atau memulihkan perubahan.
- Panel Masalah baharu mengumpulkan diagnostik pelayan bahasa dan ralat yang ditemui dalam output terminal, mengikut fail, boleh ditapis mengikut keterukan dan sumber.
- Kemunculan simbol di bawah kursor diserlahkan, bacaan dan tulisan dalam dua rona, dan code lens muncul di atas definisi.
- Menamakan semula fail dalam pepohon fail mengemas kini import yang merujuk kepadanya, jika pelayan bahasa menyokongnya.
- Salin pautan ke baris semasa atau ke commit untuk GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps dan sourcehut.
- Mod Vim mengenali fungsi, kelas, ulasan dan inden sebagai objek teks.
- Tugas tersuai dengan pemboleh ubah daripada `tasks.json` dalam projek atau untuk semua projek, dengan Jalankan Tugas dan Jalankan Semula Tugas Terakhir; `.vscode/tasks.json` boleh diimport.
- Penyahpepijat mengubah pemboleh ubah semasa dijeda dan melengkapkan input dalam konsolnya, jika penyesuai menyokongnya.

## Git
- Push, pull dan fetch meminta kata laluan atau frasa laluan dalam helaian apabila Git memerlukannya, dan boleh menyimpan kata laluan HTTPS dalam Rantai Kunci.
- Apabila kurang daripada 500 fail berubah, Git hanya membaca status fail-fail itu, jadi repositori besar kekal responsif.

## Projek
- Dalam folder dipercayai, Dango memuatkan persekitaran `direnv` (`.envrc`) dan `mise` (`mise.toml`) untuk terminal, tugas dan pelayan bahasa.
- Apabila tiada Node yang sesuai dipasang, Dango menawarkan untuk memuat turun versi LTS yang disahkan untuk pelayan bahasa JavaScript dan TypeScript serta penyahpepijat.

## Kebolehpercayaan
- Dango menyedari apabila ia tergantung atau tamat tanpa diduga, merekodkannya dalam lognya dan menawarkan laporan pada permulaan seterusnya; semuanya kekal pada Mac anda.
- Keluar tidak lagi menunggu di belakang mesej ralat tentang ruang kerja yang muncul semasa Dango keluar.
- Membuat asal penamaan semula merentas beberapa fail sejurus selepasnya juga mengembalikan fail yang tidak dibuka.
- Terminal tidak lagi berhenti melukis apabila beberapa tetingkap meminta fonnya pada masa yang sama.
- Perintah yang dinamakan semula dalam ikatan kekunci anda sendiri dibawa bersama secara automatik.
- Selepas fail dibuka dengan dwiklik dalam pepohon fail, klik seterusnya tidak lagi hilang: tab PDF, dokumen Word dan arkib ditutup semula dengan klik pertama pada butang tutupnya.
