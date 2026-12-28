<p><img src="../../readme-icon.png" alt="Biểu tượng ứng dụng Dango" width="147" height="147"></p>

# Dango

**Trình soạn thảo gốc cho macOS để làm việc với các tác nhân lập trình.**

Dango đặt mã, các tác nhân thay đổi mã và mọi thứ xung quanh chúng vào một cửa sổ, với mỗi dự án là một không gian làm việc trong thanh bên của cửa sổ, trên máy Mac này hoặc trên một máy chủ qua SSH: trình soạn thảo với máy chủ ngôn ngữ và dự đoán chỉnh sửa, terminal, trình duyệt, Git, CI, trình gỡ lỗi và các luồng AI với Claude, Codex, Antigravity, OpenCode hoặc một tác nhân tích hợp sẵn trong ứng dụng. Software Factory biến một mục tiêu thành một phiếu công việc mà các tác nhân lập kế hoạch, xây dựng và kiểm tra, trong khi bạn phê duyệt kế hoạch và nghiệm thu kết quả, còn ứng dụng iPhone giúp bạn theo dõi các tác nhân khi bạn không ở bên máy Mac. Mọi tác nhân đều làm việc trong cùng một dòng thời gian, hỏi trước khi thay đổi tệp hoặc chạy lệnh, và để lại một điểm kiểm tra trước mỗi prompt, nên bạn có thể xem lại và tua lại những gì nó đã làm theo từng tin nhắn. Không có gì do thư mục cấu hình được chạy trước khi bạn tin cậy thư mục đó, và văn bản từ bên ngoài đến với tác nhân kèm dấu không đáng tin cậy. Đọc chính tả vào trình soạn thảo và trường tin nhắn, và tính năng nhận dạng giọng nói có thể ở lại trên máy Mac của bạn. Dango được viết bằng Rust trên các điều khiển AppKit thực thụ, không dùng Electron, có 35 ngôn ngữ và không có dữ liệu đo từ xa.

[![Tải Dango (Apple Silicon)](https://img.shields.io/badge/T%E1%BA%A3i_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Tải Dango (Intel)](https://img.shields.io/badge/T%E1%BA%A3i_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): được ký và được Apple công chứng, dành cho macOS 14 trở lên trên Apple Silicon và Intel.

**Phát hiện lỗi?** [Mở một issue](https://github.com/sventmueller/dango/issues/new) và cho biết lỗi xảy ra với tác nhân nào và trong loại dự án nào.

[![Rust phiên bản 2024](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 trở lên](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon và Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit qua objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 ngôn ngữ giao diện](https://img.shields.io/badge/languages-35-4C9A2A) ![Không có dữ liệu đo từ xa](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Được ký với Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![Giấy phép: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#giấy-phép)

[Bahasa Indonesia](../id/README.md) · [Bahasa Melayu](../ms/README.md) · [Català](../ca/README.md) · [Čeština](../cs/README.md) · [Dansk](../da/README.md) · [Deutsch](../de/README.md) · [English](../../../README.md) · [Español](../es/README.md) · [Français](../fr/README.md) · [Hrvatski](../hr/README.md) · [Italiano](../it/README.md) · [Magyar](../hu/README.md) · [Nederlands](../nl/README.md) · [Norsk](../no/README.md) · [Polski](../pl/README.md) · [Português (Brasil)](../pt_BR/README.md) · [Português (Portugal)](../pt_PT/README.md) · [Română](../ro/README.md) · [Slovenčina](../sk/README.md) · [Slovenščina](../sl/README.md) · [Suomi](../fi/README.md) · [Svenska](../sv/README.md) · **Tiếng Việt** · [Türkçe](../tr/README.md) · [Ελληνικά](../el/README.md) · [Русский](../ru/README.md) · [Українська](../uk/README.md) · [עברית](../he/README.md)‎ · [العربية](../ar/README.md)‎ · [हिन्दी](../hi/README.md) · [ไทย](../th/README.md) · [한국어](../ko/README.md) · [日本語](../ja/README.md) · [简体中文](../zh-Hans/README.md) · [繁體中文](../zh-Hant/README.md)

## Mục lục

- [Tóm tắt tính năng](#tóm-tắt-tính-năng)
- [Yêu cầu](#yêu-cầu)
- [Cài đặt](#cài-đặt)
- [Bắt đầu](#bắt-đầu)
- [Không gian làm việc](#không-gian-làm-việc)
  - [Không gian làm việc từ xa](#không-gian-làm-việc-từ-xa)
- [Tác nhân AI](#tác-nhân-ai)
  - [Dòng thời gian](#dòng-thời-gian)
  - [Quyền và chế độ](#quyền-và-chế-độ)
  - [Điểm kiểm tra và worktree](#điểm-kiểm-tra-và-worktree)
  - [Công cụ cho tác nhân](#công-cụ-cho-tác-nhân)
  - [Chuyển giao một luồng](#chuyển-giao-một-luồng)
  - [Tài khoản](#tài-khoản)
- [Software Factory](#software-factory)
- [Tự động hóa](#tự-động-hóa)
- [Ứng dụng iPhone](#ứng-dụng-iphone)
  - [Cài ứng dụng lên iPhone của bạn](#cài-ứng-dụng-lên-iphone-của-bạn)
- [Trình soạn thảo](#trình-soạn-thảo)
- [Máy chủ ngôn ngữ](#máy-chủ-ngôn-ngữ)
- [Kiểm thử](#kiểm-thử)
- [Trình gỡ lỗi](#trình-gỡ-lỗi)
- [Terminal](#terminal)
- [Trình duyệt](#trình-duyệt)
- [Git](#git)
- [CI](#ci)
- [Container](#container)
- [Markdown](#markdown)
- [Đọc chính tả](#đọc-chính-tả)
- [Tin cậy](#tin-cậy)
- [Sandbox](#sandbox)
- [Giao diện và trợ năng](#giao-diện-và-trợ-năng)
- [Ngôn ngữ](#ngôn-ngữ)
- [Phím tắt](#phím-tắt)
- [Quyền riêng tư và bảo mật](#quyền-riêng-tư-và-bảo-mật)
- [Nơi lưu dữ liệu](#nơi-lưu-dữ-liệu)
- [Giới hạn đã biết](#giới-hạn-đã-biết)
- [Biên dịch từ mã nguồn](#biên-dịch-từ-mã-nguồn)
- [Giấy phép](#giấy-phép)

## Tóm tắt tính năng

- **Mọi tác nhân trong một dòng thời gian.** Claude qua lệnh `claude` riêng của nó, Codex, Antigravity và OpenCode qua Agent Client Protocol, thêm nhiều tác nhân khác từ sổ đăng ký ACP, và một tác nhân tích hợp sẵn trong ứng dụng cho Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama và LM Studio. Câu trả lời, lệnh gọi công cụ, yêu cầu cấp quyền, kế hoạch, việc cần làm, tác nhân phụ và tác vụ nền trông giống nhau dù tác nhân nào đang chạy.
- **Xem lại và tua lại.** Trước mỗi prompt, Dango lưu một điểm kiểm tra. Những gì tác nhân đã thay đổi có thể được xem lại và tua lại theo từng tin nhắn, và một luồng có thể làm việc trong Git worktree riêng rồi bàn giao công việc bằng hợp nhất hoặc cherry-pick.
- **Tác nhân dùng được Dango.** Mọi tác nhân đều có các công cụ của Dango mà không cần thiết lập: nó khởi động và theo dõi các tác nhân khác, hỏi các máy chủ ngôn ngữ, xem trang của bạn trong tab trình duyệt riêng và đọc terminal cùng nhật ký CI. Bất cứ việc gì gây tác động đều hỏi bạn trước. Một luồng chạm giới hạn thì tiếp tục với tác nhân khác.
- **Không gian làm việc, cục bộ và từ xa.** Mỗi dự án là một không gian làm việc trong thanh bên của cửa sổ; một cú bấm để chuyển, và các không gian khác vẫn tiếp tục chạy. Một không gian làm việc cũng có thể nằm trên máy chủ: Dango kết nối bằng `ssh` của chính bạn, chạy terminal, Git và tác nhân ở đó và giữ một bản sao chỉ đọc trên máy Mac. Tệp, terminal, trang trình duyệt, luồng AI, diff và bản xem trước là các tab macOS, và một tab có thể chia thành các ngăn. Thanh bên chứa Không gian làm việc, Tệp, Tìm kiếm, Tác nhân, Software Factory, Tự động hóa, Git, Kiểm thử, Gỡ lỗi, Container và CI.
- **Software Factory.** Một phiếu công việc là một mục tiêu với các tiêu chí có thể kiểm tra. Các tác nhân trong những vai trò cố định lập kế hoạch, xây dựng và xem xét nó trong một worktree riêng; bạn phê duyệt kế hoạch và nghiệm thu kết quả, và không có gì được hợp nhất nếu không có bạn.
- **Tự động hóa.** Prompt cho tác nhân, tập lệnh hoặc phiếu công việc vào những thời điểm bạn đặt, trên máy Mac này hoặc trên máy chủ, kể cả khi Dango đã đóng. Issue của GitHub và GitLab chỉ được thực hiện sau khi maintainer bật đèn xanh.
- **Ứng dụng iPhone.** Không gian làm việc, luồng tác nhân, phiếu công việc, Git, CI, terminal và tệp của bạn trên điện thoại, qua iCloud của chính bạn: trả lời câu hỏi của tác nhân, gửi prompt, xem những gì nó đã thay đổi, hoặc nói chuyện với ứng dụng khi đang lái xe. Ứng dụng chưa có trên App Store; xem [Cài ứng dụng lên iPhone của bạn](#cài-ứng-dụng-lên-iphone-của-bạn).
- **Một trình soạn thảo mã thực thụ.** Tô màu cú pháp, nhiều con trỏ, thu gọn khối mã, `.editorconfig`, máy chủ ngôn ngữ cho 21 ngôn ngữ với tự động hoàn thành, đi tới định nghĩa, tham chiếu, đổi tên, sửa nhanh và phân cấp, cùng dự đoán chỉnh sửa từ GitHub Copilot hoặc một mô hình cục bộ.
- **Tích hợp sẵn trình gỡ lỗi, Git và CI.** Điểm ngắt và chạy từng bước cho Rust, C, C++, Swift, Go, JavaScript, TypeScript và Python; stage từng khối thay đổi, nhánh, stash, xung đột và biểu đồ commit; các lần chạy, job và nhật ký từ GitHub Actions và GitLab CI.
- **Terminal của Tapa.** Khối lệnh với đầu ra mà bạn có thể sao chép, lưu hoặc gửi cho một tác nhân, trường nhập với đề xuất từ lịch sử của bạn và từ dự án, tìm kiếm trong toàn bộ lịch sử, hình ảnh từ Kitty, Sixel và iTerm2, cùng thông báo và tiến trình từ các chương trình chạy trong đó.
- **Cẩn trọng với thư mục của bạn.** Thư mục bạn chưa tin cậy không khởi động gì cả: không tiến trình Git, máy chủ ngôn ngữ, hook hay tác nhân nào. Các lệnh Git mang tính phá hủy không bao giờ được cho phép vĩnh viễn, và commit được kiểm tra thông tin bí mật.
- **Đọc chính tả.** Nói vào trình soạn thảo và trường tin nhắn, trực tuyến qua OpenAI hoặc Groq, hoặc cục bộ với Whisper và Parakeet.
- **Gốc đến tận lõi.** Cửa sổ, tab, menu và thanh công cụ AppKit, TextKit 2 cho trình soạn thảo, Metal cho terminal, WebKit chỉ trong tab trình duyệt. Chế độ tối, Tăng độ tương phản và VoiceOver hoạt động như trong mọi ứng dụng Mac.
- **Bằng ngôn ngữ của bạn.** Giao diện có sẵn bằng 35 ngôn ngữ: Ả Rập, Catalan, Trung Quốc (Giản thể), Trung Quốc (Phồn thể), Croatia, Séc, Đan Mạch, Hà Lan, Anh, Phần Lan, Pháp, Đức, Hy Lạp, Do Thái, Hindi, Hungary, Indonesia, Ý, Nhật, Hàn, Mã Lai, Na Uy, Ba Lan, Bồ Đào Nha (Brazil), Bồ Đào Nha (Bồ Đào Nha), Romania, Nga, Slovakia, Slovenia, Tây Ban Nha, Thụy Điển, Thái, Thổ Nhĩ Kỳ, Ukraina và Việt Nam.

## Yêu cầu

- macOS 14 Sonoma trở lên, trên Apple Silicon hoặc Intel. Dango được phát triển và kiểm thử trên macOS 27.
- Với các luồng AI, cần tác nhân bạn muốn dùng; xem [Tác nhân AI](#tác-nhân-ai).
- Với máy chủ ngôn ngữ và bộ chuyển đổi gỡ lỗi, những thứ Dango cài khi bạn yêu cầu: Go cho gopls và `dlv`; Node.js cho các máy chủ TypeScript, Python, PHP, JSON, YAML, CSS, HTML và shell cùng trình gỡ lỗi JavaScript; Xcode Command Line Tools cho clangd, sourcekit-lsp và `lldb-dap`. rust-analyzer được tải xuống từ các bản phát hành của nó trên GitHub.
- Với dự đoán chỉnh sửa, cần gói đăng ký GitHub Copilot (gói miễn phí là đủ), hoặc một mô hình fill-in-the-middle trong Ollama hay LM Studio.
- Với không gian làm việc từ xa, cần quyền truy cập `ssh` vào một máy chủ Linux hoặc macOS có `sha256sum` hoặc `shasum`, `find` và `mv`; không cần cài gì trên đó.
- Với ứng dụng iPhone, cần một iPhone chạy iOS 18 trở lên, đăng nhập cùng Tài khoản Apple với máy Mac, và với điều khiển bằng giọng nói, cần khóa OpenAI của riêng bạn.

## Cài đặt

**Từ ảnh đĩa.** Mỗi bản phát hành có hai ảnh đĩa, `Dango-<version>-arm64.dmg` cho Apple Silicon và `Dango-<version>-x86_64.dmg` cho Intel, cả hai đều được ký bằng Developer ID và được Apple công chứng. Mở ảnh đĩa dành cho máy Mac của bạn và kéo Dango vào thư mục Ứng dụng. Homebrew chọn đúng ảnh đĩa bằng `brew install --cask sventmueller/tap/dango`.

**Cập nhật.** Dango cài từ ảnh đĩa tự cập nhật bằng [Sparkle](https://sparkle-project.org). Ở lần mở thứ hai, ứng dụng hỏi xem có được tự tìm bản cập nhật không; cho đến khi bạn đồng ý, ứng dụng không gửi yêu cầu nào. **Dango › Kiểm tra Bản cập nhật…** kiểm tra ngay lập tức. Bản cập nhật được ký bằng khóa riêng của ứng dụng, và Sparkle kiểm tra khóa đó trước khi cài bất cứ thứ gì. Bản build do bạn tự biên dịch không có trình cập nhật.

**Từ mã nguồn.** Xem [Biên dịch từ mã nguồn](#biên-dịch-từ-mã-nguồn), sau đó chuyển `target/release/Dango.app` vào `/Applications`.

**Lệnh terminal.** **Dango › Cài đặt lệnh “dango”…** ghi một tập lệnh nhỏ vào `~/.local/bin/dango`, không cần quyền quản trị; `~/.local/bin` phải nằm trong `PATH` của bạn. Sau đó `dango .` mở thư mục hiện tại và `dango file.rs` mở một tệp. Dango không bao giờ thay thế một tệp ở đó mà không phải do chính nó ghi.

## Bắt đầu

1. **Mở một thư mục** bằng ⌘O hoặc `dango <folder>`. Lần đầu tiên, Dango hỏi bạn có tin cậy thư mục đó không (xem [Tin cậy](#tin-cậy)).
2. **Thanh bên** chuyển giữa Không gian làm việc, Tệp (⌘1), Tìm kiếm (⌘2), Tác nhân (⌘3), Software Factory (⌘9), Git (⌘4), Kiểm thử (⌘5), Gỡ lỗi (⌘6), Container (⌘8) và CI (⌘7); bấm chuột phải để ẩn những mục bạn không dùng, và ⌃⌘S thu gọn thanh bên.
3. **Mỗi tài liệu là một tab** trong cửa sổ, chính là tab của macOS. Nút “+” ở cuối thanh tab và ⌘T cung cấp tệp mới, terminal, trình duyệt và từng tác nhân đã cài, kể cả trong một Git worktree riêng; giữ nút “+” sẽ hiện các mục đó dưới dạng menu. **Xem › Ngăn** chia một tab sang phải (⌃⌘T) hoặc xuống dưới (⌃⌥⌘T).
4. **Mở nhanh** bằng ⌘P tìm tệp, và với `#` tìm ký hiệu của dự án; ⇧⌘F tìm và thay thế trong dự án.
5. **Trò chuyện với tác nhân** trong một tab AI. ⌘Esc chuyển tiêu điểm bàn phím vào trường tin nhắn của nó và quay lại.
6. **Cài đặt** bằng ⌘, chứa các trang Cài đặt chung, Terminal, CI, Tác nhân, Software Factory, Tác nhân tích hợp, Máy chủ ngôn ngữ, Đọc chính tả và Dự đoán.

Thanh công cụ chứa nút lùi và tiến qua những chỗ bạn đã sửa (⌃- và ⌃⇧-), nhánh, các nút cho terminal, luồng AI và tab trình duyệt mới, Chia sang Phải và Chia xuống Dưới, trường nhập của terminal, Mở nhanh và tổng quan Hoạt động, nơi liệt kê mọi thứ đang chạy. Tab đầu tiên của một không gian làm việc là trang bắt đầu của nó, với nhánh, các thay đổi và trạng thái CI của dự án cùng các phiên gần đây để tiếp tục. **Mở ở Bên cạnh** trong menu ngữ cảnh của một tệp hiển thị tài liệu thứ hai bên cạnh tài liệu đầu tiên. Sau khi khởi động lại hoặc gặp sự cố, mọi cửa sổ trở lại cùng các tab của nó, và các trình soạn thảo có văn bản chưa lưu sẽ trở lại cùng văn bản đó. Hình ảnh, âm thanh, video, phông chữ và tài liệu Office mở trong một tab qua Quick Look, PDF qua PDFKit.

## Không gian làm việc

Khung Không gian làm việc ở đầu thanh bên liệt kê các dự án của một cửa sổ. Một cú bấm chuyển sang một dự án trong khi các dự án khác vẫn tiếp tục chạy, và một dấu chấm cho biết không gian làm việc có tác nhân đang làm việc hoặc đang chờ bạn. Kéo các hàng để sắp xếp lại; menu ngữ cảnh đổi tên, hiện trong Finder, sao chép đường dẫn hoặc xóa một không gian làm việc, và “+” cung cấp các thư mục gần đây và **Máy tính từ xa…**. Thư mục bạn mở sẽ gia nhập cửa sổ phía trước, **Cửa sổ › Không gian làm việc mới…** thêm một không gian, và ⌃⌘] và ⌃⌘[ chuyển sang không gian tiếp theo và trước đó. Khi khởi chạy, các cửa sổ trở lại cùng các không gian làm việc của chúng. **Cài đặt › Cài đặt chung › Không gian làm việc trong thanh bên** tắt tính năng này, và mỗi thư mục lại có cửa sổ riêng.

### Không gian làm việc từ xa

**Máy tính từ xa…** trong khung Không gian làm việc, hoặc **Tệp › Mở thư mục trên máy tính từ xa…**, mở một thư mục trên máy chủ qua SSH. Dango dùng `ssh` của hệ thống với cấu hình và khóa của bạn và không cài gì trên máy chủ. Hàng hiển thị tài khoản, thư mục và việc kết nối có đang được duy trì hay không; menu ngữ cảnh của nó kết nối lại, ngắt hoặc sửa kết nối, và không gian làm việc tự kết nối lại sau khi khởi động lại.

- **Trên máy chủ:** terminal, tác nhân, lưu, tạo, đổi tên và xóa tệp, và Git với trạng thái, stage, commit, stash và push. Trình gỡ lỗi chạy ở đó cho Go, Node.js, Python và Rust (Rust cần LLDB trên máy chủ).
- **Trên máy Mac:** một bản sao chỉ đọc của thư mục, được danh sách tệp, tìm kiếm, Mở nhanh, bản xem trước và máy chủ ngôn ngữ đọc. Chỉ bản phản chiếu của Dango ghi vào đó.
- **Sau khi bạn yêu cầu:** kiểm thử, Prettier, Docker, cổng được chuyển tiếp, CI, điểm kiểm tra và tác nhân chỉ khởi động trên máy chủ sau **Chạy trên máy chủ…**, vì chúng chạy mã của dự án ở đó.

## Tác nhân AI

| Tác nhân | Cách chạy | Cần gì |
|---|---|---|
| Claude | lệnh `claude`, giao tiếp trực tiếp qua giao thức stream-json của nó | `claude` đã cài và đã đăng nhập; Dango tìm trong `PATH` của login shell, trong `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` và `/usr/local/bin`. Việc đăng nhập chỉ diễn ra trong chính `claude` |
| Codex | `codex-acp` qua Agent Client Protocol (ACP) | Node.js và npm; Dango cài gói đã ghim phiên bản khi bạn yêu cầu |
| Antigravity | `agy acp` | `agy` của riêng bạn trong `PATH`, hoặc bản tải xuống đã ghim phiên bản, được cài khi bạn yêu cầu |
| OpenCode | `opencode acp` | `opencode` của riêng bạn trong `PATH`, hoặc bản tải xuống đã ghim phiên bản, được cài khi bạn yêu cầu |
| Các tác nhân ACP khác | từ sổ đăng ký ACP, chỉ được tải về khi bạn yêu cầu | những gì mục trong sổ đăng ký nêu ra; các mục không có tổng kiểm tra chỉ được cài sau khi bạn xác nhận |
| Tác nhân tích hợp | tích hợp sẵn trong ứng dụng, với công cụ cho tệp, tìm kiếm, lệnh, chẩn đoán và yêu cầu web | khóa API cho Anthropic, OpenAI, Google Gemini hoặc OpenRouter, được giữ trong Chuỗi khóa; Ollama hoặc LM Studio trên máy Mac này mà không cần khóa; bất kỳ máy chủ nào dùng API của OpenAI hoặc Anthropic |

**Cài đặt › Tác nhân** cho biết máy Mac này có những tác nhân nào, cài các tác nhân khác cùng bản cập nhật của chúng, và mở sổ đăng ký ACP. Các tác nhân Dango cài được ghim vào các phiên bản đã kiểm thử và được đối chiếu với tổng kiểm tra đã công bố của chúng (npm integrity hoặc SHA-256); Dango không chạy gói `npx` nào không có phiên bản.

### Dòng thời gian

Mọi tác nhân đều làm việc trong một tab AI với cùng một dòng thời gian: câu trả lời, lệnh gọi công cụ cùng đầu ra, yêu cầu cấp quyền, câu hỏi, kế hoạch để phê duyệt và nhận xét (⌥⌘K), việc cần làm, tác nhân phụ và tác vụ nền. Hai nút trong phần đầu tab liệt kê các tác nhân phụ và tiến trình nền đang chạy. Nhắc đến một tệp, `@terminal` hoặc `@browser` để chuyển nội dung của chúng cho tác nhân. Chấm xanh lá trên tab cho biết phiên đang làm việc, chấm đỏ cho biết phiên đang chờ bạn, và một thông báo cho bạn biết khi phiên hoàn tất hoặc đang chờ trong lúc bạn xem chỗ khác. Với Claude, dòng trạng thái hiển thị ngữ cảnh và mức sử dụng.

### Quyền và chế độ

Luồng mới bắt đầu ở chế độ “Thủ công”: tác nhân hỏi trước khi thay đổi tệp hoặc chạy lệnh. Với các lệnh Git mang tính phá hủy (`push --force`, `reset --hard`, `clean -fd`), Dango không cung cấp “Luôn cho phép”. Tác nhân tích hợp giữ các quy tắc “Luôn cho phép” theo từng dự án, liệt kê chúng trong **Cài đặt › Tác nhân tích hợp** và luôn hỏi đối với lệnh Git mang tính phá hủy, bất kể đã lưu gì; Claude và các tác nhân ACP giữ các quy tắc như vậy trong cấu hình riêng của chúng. Với “Cho phép mọi thứ” và không có sandbox, luồng hiển thị một cảnh báo thường trực.

### Điểm kiểm tra và worktree

Trước mỗi prompt, Dango lưu một điểm kiểm tra, dưới dạng commit trong `refs/ide-checkpoints/` của kho lưu trữ dự án, hoặc trong thư mục riêng của nó đối với dự án không dùng Git; một lần push hoặc fetch thông thường không bao giờ mang chúng theo. Những gì tác nhân đã thay đổi có thể được xem lại và tua lại theo từng tin nhắn. Một luồng có thể làm việc trong Git worktree riêng: khung Git hiển thị những gì luồng đó đã thay đổi và tiếp nhận công việc bằng hợp nhất hoặc cherry-pick.

### Công cụ cho tác nhân

Các tác nhân trong luồng của bạn nhận công cụ riêng của Dango ngay khi khởi động, qua một máy chủ MCP cục bộ tên là `dango`; tệp cấu hình của chúng vẫn giữ nguyên. Với các công cụ này, một tác nhân

- đọc các luồng khác, kể cả các luồng trước đó và những gì chúng đã thay đổi, terminal, lần chạy CI, phiếu công việc và phần còn lại của các gói đăng ký của bạn, thấy những gì bạn đang mở và chọn, hiển thị cho bạn một tệp hoặc diff và gửi thông báo cho bạn;
- khởi động các tác nhân khác trong tab riêng, tối đa ba tác nhân cùng lúc, theo dõi và dừng chúng. Tác nhân được khởi động theo cách này làm việc ở chế độ gần nhất với chế độ của tác nhân đã khởi động nó và không thể khởi động tác nhân khác. **Dừng tất cả** trong khung Tác nhân dừng chúng cùng lúc;
- tìm định nghĩa, nơi sử dụng, nơi gọi, kiểu, phần triển khai, tài liệu và vấn đề bằng các máy chủ ngôn ngữ Dango đã cài, khởi động máy chủ phù hợp nếu chưa có máy chủ nào chạy, đổi tên trên toàn dự án, định dạng và di chuyển tệp cùng các import của chúng;
- chạy các bài kiểm thử của bạn trong bảng Kiểm thử và dùng trình gỡ lỗi: điểm dừng, từng bước, biến và biểu thức, trong một phiên mà bạn theo dõi được;
- dùng trình duyệt riêng với tối đa tám tab và không có thông tin đăng nhập nào của bạn: đọc trang, nhấp, kéo, gõ, điền biểu mẫu, trả lời hộp thoại, tải tệp lên và xuống, chạy JavaScript, đọc bảng điều khiển và các yêu cầu mạng, trả lời yêu cầu thay cho máy chủ, và hiển thị trang ở kích thước khác, chế độ tối hoặc như trình duyệt của iPhone. Nó chụp ảnh trang, cả trang hoặc một phần tử, và lưu PDF. Tác nhân trong không gian làm việc từ xa mở `localhost` của chính máy mình ở đó;
- mở terminal, gõ vào và đóng chúng, commit, push, chạy lại các job CI, điều khiển phiếu công việc và thiết lập các tự động hóa.

Việc đọc trong dự án của chính tác nhân không hỏi gì. Khởi động tác nhân, chạy kiểm thử và chương trình, đọc dự án khác và mỗi trang web bên ngoài máy Mac này được hỏi một lần cho mỗi dự án, và các trang nhúng từ trang web khác vẫn để trống cho đến khi trang web của chúng được cho phép; terminal, commit, push, CI, phiếu công việc, tự động hóa và mỗi lần tải lên một trang web hỏi mọi lần. Chỉ tải lên được tệp của dự án hoặc của thư mục riêng của trình duyệt, và không tệp nào trông giống khóa hay mật khẩu. Không công cụ nào trả lời yêu cầu cấp quyền, nghiệm thu phiếu công việc, tin cậy thư mục hay thay đổi cài đặt bảo mật. Những gì bạn đã cho phép có thể được thu hồi trong **Cài đặt › Tác nhân**, nơi cũng có thể tắt các công cụ, riêng trình duyệt, máy chủ ngôn ngữ và kiểm thử cùng trình gỡ lỗi tắt được độc lập.

Claude, Codex, OpenCode và Antigravity cũng dùng được các công cụ này từ bất kỳ terminal nào khác: Dango hỏi một lần xem có nên tự đăng ký với chúng qua lệnh `mcp add` của chính chúng hay không, và mỗi tác nhân có công tắc riêng trên cùng trang đó.

### Chuyển giao một luồng

**Chuyển giao cho** ở phần đầu của luồng, trong menu ngữ cảnh của khung Tác nhân và trong ghi chú về việc đã chạm giới hạn sẽ mở một tab với tác nhân khác trong cùng thư mục. Tác nhân đó nhận tác vụ, lịch sử rút gọn và các tệp đã thay đổi trong tin nhắn đầu tiên, rồi tiếp tục làm. Tác nhân trước không cần hỗ trợ, nên cách này dùng được cả khi nó đã chạm giới hạn; luồng của nó vẫn còn và ghi rõ ai đã tiếp nhận. Tác nhân mà bạn yêu cầu có thể tự chuyển giao tác vụ của mình, kèm bản tóm tắt do nó viết.

### Tài khoản

**Cài đặt › Tác nhân › Dùng nhiều tài khoản** thêm một menu tài khoản vào thanh công cụ. Menu này chuyển giữa lần đăng nhập `claude` hoặc `codex` của chính bạn, các gói đăng ký khác, mỗi gói được đăng nhập bằng `claude auth login` hoặc `codex login` trong một thư mục cấu hình riêng, và các khóa API, được giữ trong Chuỗi khóa. Menu hiển thị giới hạn năm giờ và giới hạn hằng tuần của từng gói đăng ký, và các phiên cũng như phiếu công việc mới dùng tài khoản bạn đã chọn.

## Software Factory

Software Factory (⌘9) thực hiện các phiếu công việc: một mục tiêu với các tiêu chí có thể kiểm tra, do bạn tự viết hoặc lấy từ một issue bằng **Chuyển thành phiếu công việc** trong khung CI. **Tệp › Phiếu công việc mới…** mở một bản nháp, nhận tệp, hình ảnh và văn bản, sau khi kiểm tra thông tin bí mật trước. Khi có lập kế hoạch, người lập kế hoạch viết bản đặc tả, có thể hỏi bạn hoặc chia mục tiêu thành hai đến tám phiếu con, và bạn phê duyệt nó; khi làm trực tiếp, người xây dựng bắt đầu ngay. Phiếu công việc đơn là cách làm gọn nhẹ cho việc nhỏ: một tác nhân, không có người lập kế hoạch hay người xem xét, tiêu chí chỉ khi bạn muốn, rồi đến các bước kiểm tra của dự án và việc bạn nghiệm thu. Các tác nhân trong những vai trò cố định, người lập kế hoạch, người xây dựng, người xem xét và người trợ giúp, làm việc trong một Git worktree riêng, và các bước kiểm tra của dự án cùng người xem xét chạy trước khi bạn thấy kết quả.

Tab của phiếu công việc hiển thị những gì đang chạy, diff với nút nhận và bỏ cho từng khối thay đổi, và báo cáo kiểm tra. Bạn nghiệm thu kết quả, và chỉ khi đó nó mới được hợp nhất; theo yêu cầu, factory đẩy nhánh lên, mở một pull request hoặc merge request và bình luận trên issue, sau khi gitleaks không tìm thấy thông tin bí mật nào. Phiếu công việc đầu tiên trong một dự án thiết lập factory bằng một lần chạy thử, và chỉ một lần chạy thành công mới ghi `.dango/factory.toml`. **Cài đặt › Software Factory** đặt ngân sách cho mỗi phiếu công việc, số phiếu chạy cùng lúc, và việc các phiếu đang tạm dừng có tiếp tục sau khi khởi động lại hay không.

## Tự động hóa

Khung Tự động hóa liệt kê những gì tự chạy trong dự án, mỗi mục có một công tắc, thời điểm tiếp theo và kết quả lần gần nhất. Chọn một mục sẽ mở một tab để bạn thiết lập, chạy ngay và đọc 30 lần chạy gần nhất. Một mục tự động hóa là một trong bốn thứ:

- **một prompt** gửi cho tác nhân trong tab riêng, ở chế độ quyền bạn chọn;
- **một tập lệnh** với môi trường của shell đăng nhập của bạn;
- **một phiếu công việc** của Software Factory, đơn hoặc có người lập kế hoạch và người xem xét; không phiếu mới nào được tạo khi phiếu trước còn mở;
- **các issue đã bật đèn xanh** của GitHub, GitLab, Forgejo hoặc Gitea, tối đa theo số lượng mỗi lần chạy bạn đặt, mỗi issue là một phiếu công việc đơn.

Mục này chạy sau mỗi số phút nhất định, vào các ngày trong tuần, mỗi tháng một lần hoặc chỉ một lần. Dango Server chạy nó, trên máy Mac này hoặc trên máy chủ của một không gian làm việc từ xa, nên có thể đóng Dango; thời điểm bị lỡ vì máy Mac đang ngủ sẽ được chạy bù một lần khi máy thức dậy. Mỗi lần chạy có thời lượng tối đa, mục tự động hóa thất bại ba lần liên tiếp sẽ tự tắt, và **Tạm dừng tất cả** giữ lại mọi lịch chạy của máy chủ.

Những gì cần đến bạn nằm ở đầu khung, dưới **Đang chờ bạn**: câu hỏi, thay đổi cần nghiệm thu, thất bại và phát hiện. Tác nhân không thấy gì cần báo thì giữ im lặng.

**Issue chỉ được thực hiện sau khi maintainer bật đèn xanh.** Hoặc bạn tự bật đèn xanh trong khung sau khi đọc nội dung, hoặc, nếu bạn cho phép đối với dự án, một nhãn sẽ làm việc đó trên GitHub và GitLab. Khi đó Dango kiểm tra ai đã gắn nhãn, người đó hiện có vai trò maintainer trở lên, và tiêu đề cùng nội dung không thay đổi từ đó; nếu không xác định được bất kỳ điều nào, issue sẽ chờ bạn bấm. Nhận xét không bao giờ được đọc, và không gì được đưa vào kho lưu trữ trước khi bạn nghiệm thu. Tập lệnh và prompt chạy với quyền của bạn và không có sandbox; với công việc trên văn bản của người khác, hãy dùng phiếu công việc.

## Ứng dụng iPhone

Ứng dụng iPhone hiển thị không gian làm việc của tất cả máy Mac của bạn cùng terminal, luồng tác nhân và phiếu công việc của chúng, và bắt đầu bằng những gì cần đến bạn: câu hỏi từ tác nhân, phiếu công việc đang chờ ở một cổng duyệt, pipeline thất bại và terminal. Từ điện thoại, bạn có thể:

- **theo dõi một luồng tác nhân,** gửi prompt, trả lời câu hỏi và yêu cầu cấp quyền của nó, dừng nó hoặc bắt đầu luồng mới, và xem những gì nó đã thay đổi theo từng điểm kiểm tra, kèm diff và tua lại;
- **trả lời từ thông báo:** khi tác nhân chờ cấp quyền, thông báo có Cho phép và Từ chối;
- **xem Git và CI,** commit và push trong thư mục được tin cậy, chạy lại job thất bại hoặc để một tác nhân sửa chúng;
- **đọc các dòng cuối của terminal,** dừng lệnh đang chạy, gõ một lệnh khi shell đang chờ, và mở terminal mới;
- **theo dõi và phê duyệt phiếu công việc** của Software Factory;
- **duyệt tệp,** đọc và sửa tệp văn bản đến 256 KB, tạo tệp mới, và xem trước hình ảnh, PDF, âm thanh, video và tài liệu đến 20 MB;
- **nói chuyện với ứng dụng** qua Realtime API của OpenAI bằng khóa của riêng bạn, chẳng hạn trong xe hơi qua Bluetooth, và đọc chính tả vào trường tin nhắn của một luồng. Một phút hội thoại tốn khoảng 2 đến 5 xu Mỹ. Commit, push, tua lại và nghiệm thu phiếu công việc không làm được bằng giọng nói, và quyền chỉ được cấp sau khi ứng dụng đã đọc lại nó và bạn nói đồng ý.

Dango không có máy chủ riêng: máy Mac và điện thoại trao đổi trạng thái và lệnh qua cơ sở dữ liệu iCloud riêng tư trong Tài khoản Apple của bạn. Bật **Cài đặt › Cài đặt chung › iPhone › Kết nối với ứng dụng iPhone** trên mỗi máy Mac bạn muốn thấy; khi tùy chọn này tắt, máy Mac đó không ghi gì vào iCloud. Các tác nhân vẫn chạy trên máy Mac, nên máy phải thức: một lệnh gửi tới máy Mac đang ngủ sẽ chờ tối đa mười phút, và ứng dụng cho biết khi một máy Mac không phản hồi. Tệp nằm ngoài dự án và thông tin bí mật như `.env` không bao giờ được gửi tới điện thoại.

### Cài ứng dụng lên iPhone của bạn

Ứng dụng chưa có trên App Store. Cho đến lúc đó, nó chỉ đến được iPhone khi được biên dịch từ mã nguồn và được ký bởi nhóm nhà phát triển Apple sở hữu vùng chứa iCloud của Dango, để nó có thể giao tiếp với bản Dango đã phát hành:

1. Chuẩn bị máy Mac như trong [Biên dịch từ mã nguồn](#biên-dịch-từ-mã-nguồn), với Xcode đã cài và rustup, công cụ thêm các target iOS mà `rust-toolchain.toml` nêu.
2. Chứng chỉ Apple Development của nhóm phải là danh tính “Apple Development” duy nhất trong chuỗi khóa đăng nhập.
3. iPhone phải được đăng ký trong hồ sơ phát triển của nhóm, `assets/provisioning/companion-development.mobileprovision`; đăng ký một điện thoại nghĩa là có một hồ sơ mới trong kho lưu trữ.
4. Trên iPhone, bật **Cài đặt › Quyền riêng tư & Bảo mật › Chế độ nhà phát triển**, kết nối iPhone với máy Mac bằng cáp một lần và tin cậy máy Mac.
5. Chạy `cargo xtask companion --device`. Lệnh này biên dịch ứng dụng, ký nó, cài nó lên iPhone đã ghép nối đầu tiên và khởi động nó.
6. Trong Dango trên máy Mac, bật **Kết nối với ứng dụng iPhone**; với điều khiển bằng giọng nói, nhập khóa OpenAI của bạn trong phần cài đặt của ứng dụng, nơi khóa được giữ trong chuỗi khóa của điện thoại.

Không có chứng chỉ của nhóm, ứng dụng vẫn chạy trong iPhone Simulator: `cargo xtask companion --demo --show` khởi động nó với dữ liệu mẫu.

## Trình soạn thảo

- **Tô màu cú pháp, số dòng và dấu thay đổi** so với commit gần nhất, tìm và thay thế, Mở nhanh (⌘P) và tìm kiếm trong dự án (⇧⌘F).
- **Thụt lề** theo tệp và `.editorconfig`: tab hoặc dấu cách, tự động thụt lề, cặp dấu ngoặc.
- **Nhiều con trỏ:** ⌥-bấm, ⌥-kéo để chọn một cột, ⌃⇧↑ và ⌃⇧↓, ⌘D cho lần xuất hiện tiếp theo. **Mở rộng lựa chọn** (⌃⇧⌘→) và **Thu hẹp lựa chọn** (⌃⇧⌘←) mở rộng và thu hẹp vùng chọn theo cấu trúc của mã.
- **Bảng lệnh** (⇧⌘P) tìm mọi lệnh trong các menu theo tên.
- **Thu gọn khối mã** (⌥⌘← và ⌥⌘→, kèm ⇧ cho tất cả), bật/tắt chú thích (⌘/), đi tới dòng (⌃G), hiển thị khoảng trắng và ngắt dòng (⌥Z). Với Rust, Go, TypeScript, JavaScript, Python và JSON, thu gọn khối mã, dàn ý, thanh đường dẫn và Cuộn cố định hoạt động mà không cần máy chủ ngôn ngữ.
- **Tệp giữ nguyên bảng mã**, dấu thứ tự byte và ký tự xuống dòng. Tệp bị thay đổi trên ổ đĩa sẽ được tải lại khi trình soạn thảo không có văn bản chưa lưu; nếu không, một thanh thông báo sẽ đưa ra các khác biệt và tùy chọn hợp nhất. Tệp từ 20 MB trở lên, hoặc có một dòng dài hơn 10.000 ký tự, được mở ở chế độ chỉ đọc kèm một thông báo.
- **Dự đoán chỉnh sửa.** Khi bạn gõ, một đề xuất xuất hiện bằng chữ xám, và Tab sẽ nhận đề xuất đó. Đề xuất đến từ GitHub Copilot hoặc từ một mô hình cục bộ trong Ollama hay LM Studio, tùy lựa chọn trong **Cài đặt › Dự đoán**; mô hình cục bộ giữ mã của bạn trên máy Mac này.
- **Bản đồ thu nhỏ và Cuộn cố định** (menu Trình soạn thảo): hình hẹp của toàn bộ tệp bên cạnh văn bản, và các dòng tiêu đề của những khối chứa dòng trên cùng, được giữ cố định phía trên dòng đó.
- **Chẩn đoán ở cuối dòng** (menu Xem): thông báo nghiêm trọng nhất của mỗi dòng sau một giây không gõ, kèm biểu tượng cho mức độ nghiêm trọng.
- **Xem trước trực tiếp trang tĩnh:** Trình soạn thảo › Mở trong tab trình duyệt phục vụ các trang của một thư mục được tin cậy ngay từ Dango và tải lại tab khi một tệp được lưu.
- **Prettier** định dạng JavaScript, TypeScript, CSS, HTML, Markdown và nhiều loại khác ở nơi dự án cấu hình nó, bằng `node_modules/.bin/prettier` riêng của dự án; cài đặt `formatter` chọn trình định dạng cho từng ngôn ngữ.
- **Chế độ Vim** (Trình soạn thảo › Chế độ Vim): chế độ Normal, Chèn, Visual và Thay thế, số đếm, toán tử với chuyển động và đối tượng văn bản, `.`, thanh ghi, dấu và macro. `u` và ⌃R dùng chức năng hoàn tác của trình soạn thảo, và một lượt chèn là một bước. `"+` và `"*` là bảng nhớ tạm; cài đặt `vimClipboard` biến cả thanh ghi không tên thành bảng nhớ tạm. `/`, `?`, `n`, `N`, `*`, `:s` và `:%s` tìm kiếm bằng biểu thức chính quy của Rust, không phải mẫu của Vim: không có `\v`, và `\b` thay cho `\<` và `\>`. Lệnh Ex là `:w`, `:q`, `:wq`, `:x`, `:noh` và `:<line>`. Ở chế độ Normal, ⌃G thuộc về Vim thay vì đi tới dòng.
- **Đồng bộ hóa cài đặt** qua một thư mục trong iCloud Drive (**Cài đặt › Cài đặt chung**): cài đặt và phím tắt của bạn theo bạn sang các máy Mac khác; đường dẫn, địa chỉ cục bộ và các sự đồng ý vẫn ở riêng trên từng máy.

## Máy chủ ngôn ngữ

Go, Rust, TypeScript và JavaScript, Python, C, C++ và Objective-C, Swift, PHP, Ruby, C#, Java, shell script, JSON, YAML, CSS, HTML, TOML, Markdown và Lua, cùng các máy chủ riêng của bạn từ **Cài đặt › Máy chủ ngôn ngữ**. Dango cài máy chủ khi bạn yêu cầu, vào thư mục công cụ riêng của nó, và dùng `tsc` riêng của một dự án TypeScript khi nó có thể làm máy chủ ngôn ngữ.

Những gì chúng mang lại: chẩn đoán (⌘' và ⇧⌘' di chuyển giữa các chẩn đoán), thông tin khi di chuột (⌃⌘I), tự động hoàn thành (⌥Esc), trợ giúp chữ ký hàm, đi tới định nghĩa (⌃⌘J), định nghĩa kiểu và triển khai, tham chiếu (⌃⇧⌘F), phân cấp lệnh gọi và phân cấp kiểu (⌃⇧⌘H), đổi tên (⌃⌘E), định dạng (⌥⇧F), màu ngữ nghĩa, thu gọn khối mã và dàn ý (⇧⌘O); kiểu và tên tham số ngay trong dòng; sửa nhanh và tái cấu trúc sau biểu tượng bóng đèn (⌥⌘A); ký hiệu của dự án bằng ⌥⌘O.

Bên cạnh máy chủ riêng của tệp, ESLint kiểm tra JavaScript và TypeScript của những dự án dùng nó, kèm các bản sửa nhanh của nó, và các viết tắt của Emmet xuất hiện trong tự động hoàn thành cho HTML, CSS và JSX. Dango cài cả hai khi bạn yêu cầu; **Cài đặt › Cài đặt chung** sửa các vấn đề của ESLint khi lưu nếu bạn muốn.

## Kiểm thử

Khung Kiểm thử liệt kê các kiểm thử của một thư mục theo gói và tệp cùng trạng thái của chúng: `cargo test` hoặc cargo-nextest, Go, pytest, Vitest và Jest. Một biểu tượng cạnh mỗi kiểm thử ở lề sẽ chạy kiểm thử đó, ⌥-bấm để gỡ lỗi nó, và một assert thất bại đánh dấu dòng của nó. Menu Gỡ lỗi chạy kiểm thử tại con trỏ (⌃⌥⌘U), chạy lại các kiểm thử gần nhất (⌃⌥⌘G) hoặc tất cả, và gỡ lỗi kiểm thử tại con trỏ. Kiểm thử chỉ chạy trong thư mục được tin cậy, vì chúng chạy mã của dự án; `cargo test` chỉ liệt kê các kiểm thử của nó khi bạn yêu cầu, vì việc liệt kê sẽ build mọi chương trình kiểm thử.

## Trình gỡ lỗi

Điểm ngắt, kể cả có điều kiện và dưới dạng điểm ghi nhật ký, chạy từng bước, các luồng thực thi cùng ngăn xếp lệnh gọi của chúng, biến và biểu thức theo dõi trong Bộ kiểm tra (⌥⌘I), giá trị bên cạnh mã khi chương trình đang tạm dừng, và bảng điều khiển gỡ lỗi để tính biểu thức trong khung đang tạm dừng.

| Ngôn ngữ | Bộ chuyển đổi gỡ lỗi |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` từ Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | trình gỡ lỗi JavaScript, chạy trên Node.js |
| Python | debugpy |

Tệp `.vscode/launch.json` của dự án được đọc. Menu Gỡ lỗi dùng các phím tắt của Xcode: ⌘\\ đặt điểm ngắt, ⌘Y bật hoặc tắt tất cả, ⌃⌘Y tiếp tục, F6, F7 và F8 bước qua, bước vào và bước ra, ⌘. dừng.

## Terminal

Terminal mở dưới dạng tab (**Tệp › Terminal mới**, ⌃\`) với login shell và môi trường của nó. Terminal là của [Tapa](https://github.com/sventmueller/tapa), với lõi VT riêng, vẽ bằng Metal: xterm và VT520 với giao thức bàn phím Kitty, liên kết OSC 8, đầu ra đồng bộ, truecolor và báo cáo chuột, theo cỡ chữ của trình soạn thảo và các màu sáng và tối của Tapa. Tích hợp shell của nó cho zsh, bash và fish tự thiết lập mà không đụng tới các tệp cấu hình của bạn và đi theo khi bạn `ssh` sang máy chủ khác. Sau khi khởi động lại, terminal trở lại dưới dạng một shell mới trong thư mục mà nó đã ở, chỉ trong các thư mục được tin cậy; những gì nó đã hiển thị thì không trở lại.

- **Khối lệnh.** Mỗi lệnh và đầu ra của nó tạo thành một khối. ⌘↑ và ⌘↓ nhảy giữa các dấu nhắc. **Chọn khối** (⇧⌘A), **Sao chép đầu ra** (⌥⌘C), **Lưu đầu ra…** (⌥⌘S) và **Thu gọn/mở rộng khối** (⇧⌘↩) tác động lên khối hiện tại; **Đặt/bỏ dấu trang** (⇧⌘M) đánh dấu một dòng, và ⇧⌘↑ và ⇧⌘↓ nhảy giữa các dấu trang. Khi **Đánh dấu lệnh thành khối** được bật, một thanh ở lề cho thấy từng khối, lệnh thất bại được đánh dấu, lệnh đang chạy vẫn ở trên cùng trong khi đầu ra của nó cuộn đi, và các nút trên khối nằm dưới con trỏ chuột hiển thị trạng thái, thời lượng và cùng những thao tác đó.
- **Gửi khối cho tác nhân** (menu Sửa và menu ngữ cảnh của terminal) mở một tab AI mới với dòng lệnh và đầu ra của khối hiện tại được đính kèm dưới dạng Nội dung bên ngoài (xem [Tin cậy](#tin-cậy)), cùng một bản nháp hỏi nguyên nhân khi lệnh thất bại, giống như nhật ký của một job CI thất bại. Lệnh này không có phím tắt cho tới khi bạn gán cho `terminal.blockToAgent` một phím tắt trong `keybindings.json`.
- **Trường nhập.** **Xem › Hiện/ẩn trường nhập** (⌘I) biến dòng lệnh thành một trường văn bản ở cuối terminal, với thư mục và nhánh Git ở phía trên; các terminal mới theo lựa chọn gần nhất của bạn. Return gửi toàn bộ trường tới shell. Nó cần tích hợp shell và tự nhường chỗ cho các chương trình toàn màn hình như vim, htop hay claude.
- **Đề xuất** hiển thị bằng màu xám ngay sau những gì bạn gõ, trong trường nhập lẫn khi không có nó: từ lịch sử của bạn, kèm thư mục, nhánh và mã thoát mà mỗi lệnh đã chạy cùng, từ đặc tả của hơn 700 công cụ dòng lệnh, và từ dự án, như nhánh git, container docker, script trong `package.json` và các target của make, just và cargo. → nhận một đề xuất; Tab hoàn thành, và khi có nhiều ứng viên thì mở một menu được lọc khi bạn gõ. Trước khi bạn gõ, trường có thể đề xuất lệnh thường đi tiếp theo. Lệnh được tô màu theo từng phần, và lệnh mà shell của bạn không chạy được sẽ có gạch chân đỏ nét đứt. Đề xuất không bao giờ dùng mạng và chỉ khởi chạy chương trình từ `PATH` của login shell.
- **Tìm** (⌘F, ⌘G và ⇧⌘G khi terminal có tiêu điểm) tìm trong toàn bộ lịch sử, bằng biểu thức chính quy, phân biệt chữ hoa chữ thường và nguyên từ, và đếm số kết quả; thanh cuộn đánh dấu các kết quả, dấu nhắc và lệnh thất bại.
- **Chọn và sao chép.** Nhấp đúp chọn trọn một URL, một đường dẫn, một mã băm hoặc một địa chỉ IP, và kéo với ⌥ chọn một vùng chữ nhật. **Chọn bằng bàn phím** (⇧⌘C) di chuyển vùng chọn bằng các phím của Vim, **Sao chép kèm định dạng** (⇧⌥⌘C) giữ màu và kiểu chữ. Một chương trình chỉ được sao chép bằng OSC 52 khi terminal của nó có tiêu điểm bàn phím, và terminal cho bạn biết điều đó; không chương trình nào đọc được bảng nhớ tạm.
- **Dán.** Văn bản sẽ chạy một lệnh tại chỗ xuống dòng, hoặc chứa ký tự điều khiển, được hiển thị trước trong một bảng, trừ khi chương trình đọc nó dưới dạng bracketed paste. Dán một hình ảnh sẽ chuyển nó cho tác nhân lập trình đang chạy trong terminal, tác nhân này tự đọc nó từ bảng nhớ tạm, hoặc dán đường dẫn của một bản sao được lưu trong bộ nhớ đệm; qua `ssh`, terminal cho biết vì sao không làm vậy. Tệp thả vào terminal, kể cả hình ảnh, đến dưới dạng đường dẫn trong dấu ngoặc kép; hình ảnh thả từ nơi khác, chẳng hạn từ một trang web, được xử lý như hình ảnh được dán.
- **Hình ảnh.** Chương trình có thể hiển thị hình ảnh bằng giao thức đồ họa Kitty, kể cả ảnh động, Sixel và hình ảnh nội dòng của iTerm2.
- **Liên kết.** ⌘-bấm mở một địa chỉ web trong tab trình duyệt, một liên kết `mailto:` trong Mail, và một tên tệp, kể cả kèm dòng và cột, trong trình soạn thảo của Dango; liên kết được nhận ra ngay cả khi không có OSC 8. Liên kết thuộc loại khác không được mở.
- **Máy chủ phát triển.** Khi một chương trình trong terminal khởi động máy chủ phát triển, một thanh phía trên terminal cho biết địa chỉ của nó, và **Mở trong tab trình duyệt** mở nó ở đó.
- **Thông báo và tiến trình.** Chuông và thông báo mà một chương trình yêu cầu (OSC 9 và OSC 777) đặt chấm đỏ lên tab của terminal khi bạn không nhìn thấy nó; khi một ứng dụng khác ở phía trước, thông báo cũng được gửi tới macOS, và bấm vào đó sẽ đưa terminal trở lại. Tiến trình mà chương trình báo cáo (OSC 9;4) hiển thị dưới dạng một vòng tròn trên tab và một thanh trên biểu tượng Dock.
- **Nhập dùng Bàn phím An Toàn** (**Dango › Nhập dùng Bàn phím An Toàn**) ngăn các ứng dụng khác đọc những gì bạn gõ vào terminal; nó cũng tự bật khi một chương trình hỏi mật khẩu.
- **Phím.** ⌘K xóa nội dung terminal (**Sửa › Xóa nội dung terminal**); ⌃C và Esc được gửi tới chương trình trong đó. Các lệnh của terminal nằm trong menu Sửa và Xem, và phím tắt của chúng chỉ có tác dụng khi terminal có tiêu điểm bàn phím, nên ⌘I, ⌘↑ hay ⌘F vẫn giữ ý nghĩa của chúng trong trình soạn thảo. Menu ngữ cảnh còn mở **Terminal mới tại đây** và đóng terminal bằng **Đóng Ngăn**.

**Cài đặt › Terminal** bật tắt trường nhập cho các terminal mới, phím Vim của nó, các đề xuất, việc tô màu lệnh, việc gạch chân lệnh không xác định, khối lệnh, việc sao chép ngay vùng chọn, việc hiển thị trước khi dán nhiều dòng và ⌥ làm phím Meta.

## Trình duyệt

Tab trình duyệt với trường địa chỉ (⌘L), lùi và tiến (⌘[ và ⌘]), tải lại (⌘R), tìm kiếm, tải xuống có hỏi trước, và Trình kiểm tra web. `@browser` chuyển trang cho tác nhân, kèm dấu là văn bản từ bên ngoài. Tác nhân tự mở trang thì mở trong tab riêng, có cookie và bộ lưu trữ chỉ nằm trong bộ nhớ (xem [Công cụ cho tác nhân](#công-cụ-cho-tác-nhân)).

## Git

Khung Git stage và hủy thay đổi của tệp hoặc từng khối thay đổi, commit, commit rồi push hoặc đồng bộ, chuyển và tạo nhánh, giữ stash, giải quyết xung đột hợp nhất và vẽ biểu đồ các commit gần đây. Blame cho biết ai đã sửa dòng tại con trỏ lần cuối, hoặc hiển thị một cột cho cả tệp. Một nút viết thông điệp commit bằng AI; diff chỉ được gửi đi sau khi gitleaks không tìm thấy thông tin bí mật nào trong đó, và mọi commit cũng được kiểm tra thông tin bí mật.

## CI

GitHub Actions và GitLab CI, kể cả GitHub Enterprise Server và GitLab tự quản lý:

- các lần chạy, job và nhật ký của nhánh hiện tại;
- chạy lại job thất bại, một job riêng lẻ hoặc, trên GitHub, cả một lần chạy; khởi động job thủ công hoặc phê duyệt các lần triển khai đang chờ; khởi động pipeline mới hoặc workflow có thể chạy thủ công; hủy;
- các pull request hoặc merge request đang mở và các issue, mở trong tab trình duyệt;
- nhật ký của job thất bại được chuyển cho tác nhân, kèm dấu là văn bản từ bên ngoài.

Token lấy từ Chuỗi khóa, `gh` hoặc `glab`, môi trường của login shell, hoặc token bạn nhập trong **Cài đặt › CI**.

## Container

Khung Container hiển thị các dự án Compose của Docker cùng các service của chúng, các container riêng lẻ, image và volume, đồng thời theo dõi sự kiện của Docker ngay khi chúng xảy ra. Tệp Compose của thư mục xuất hiện như một dự án ngay cả trước khi có container nào của nó. Container có thể khởi động, dừng và khởi động lại; nhật ký của chúng và một shell mở trong các tab terminal, còn cổng đã công bố mở trong tab trình duyệt. Việc xóa một container, image hoặc volume, và dọn dẹp dữ liệu không dùng, đều hỏi trước. Các lệnh up, down và pull của Compose chỉ chạy trong thư mục được tin cậy, vì Compose build và chạy những gì dự án mô tả. Menu của khung chọn ngữ cảnh Docker cho cửa sổ mà không thay đổi ngữ cảnh shell của bạn đang dùng; các lệnh tương tự có trong menu Container. Khung cần dòng lệnh `docker`, Docker 24.0.6 trở lên.

## Markdown

- **Xem trước.** Tệp Markdown mở cùng bản xem trước bên cạnh; **Xem › Hiện/Ẩn Bản xem trước ở Bên cạnh** (⇧⌘V) đóng và mở bản xem trước, và **Cài đặt › Cài đặt chung** tắt xem trước tự động. Bản xem trước vẽ công thức, sơ đồ Mermaid, Graphviz và PlantUML và hình ảnh trong thư mục; hình ảnh từ web chỉ tải trong thư mục được tin cậy hoặc sau khi bạn yêu cầu trong bản xem trước.
- **Menu Định dạng:** in đậm (⌘B), in nghiêng (⌘I), gạch ngang (⇧⌘X), mã (⌥⇧⌘C), liên kết (⇧⌘K), tiêu đề 1–3 (⌥⌘1–⌥⌘3), danh sách dấu đầu dòng và đánh số, việc cần làm, trích dẫn và khối mã. Mỗi lệnh bật hoặc tắt định dạng, trên vùng chọn hoặc các dòng, và là một bước hoàn tác.
- **Dán.** Văn bản từ Word hoặc trang web đến dưới dạng Markdown, hình ảnh của nó thành các tệp bên cạnh tài liệu; ⌥⇧⌘V dán văn bản thuần.
- **Xuất.** **Tệp › Xuất** ghi ra PDF, một tệp HTML duy nhất chứa sẵn hình ảnh, hoặc tài liệu Word. Hình ảnh từ web chỉ được đưa vào khi xuất từ thư mục được tin cậy.
- **Mở trong Splat.** Nếu đã cài [Splat](https://github.com/sventmueller/splat), **Tệp › Mở trong Splat** và menu ngữ cảnh của cây tệp và các tab sẽ mở tài liệu trong đó, sau khi lưu tài liệu.

## Đọc chính tả

Đọc chính tả vào trường tin nhắn của tab AI hoặc trình soạn thảo: bằng nút micrô ở đó, **Sửa › Bắt đầu đọc chính tả** (⌃⌥D), hoặc phím fn (giữ để ghi âm, chạm hai lần để tiếp tục ghi âm). Tính năng nhận dạng giọng nói là của [Lowspeak](https://github.com/sventmueller/lowspeak); không cần cài chính Lowspeak.

- **Cài đặt › Đọc chính tả** đặt chế độ và mô hình (trực tuyến với OpenAI hoặc Groq, cục bộ với Whisper hoặc Parakeet), ngôn ngữ, hậu xử lý, micrô và từ vựng riêng của bạn.
- **Mô hình cục bộ** được tải xuống từ Hugging Face khi bạn chọn, có hiển thị tiến trình và cách để hủy. Chúng được đặt trong các thư mục Lowspeak dùng, nên mỗi ứng dụng đều dùng được những gì ứng dụng kia đã tải xuống. Mô hình cục bộ giữ bản ghi âm trên máy Mac này.
- **Chép lời trực tuyến** cần khóa OpenAI hoặc Groq, được Dango giữ trong mục Chuỗi khóa riêng của nó.
- **Từ Lowspeak.** Nếu Lowspeak được thiết lập khác với mặc định, tab Đọc chính tả đề nghị một lần việc lấy cài đặt của nó, và lấy khóa của nó khi bạn yêu cầu; macOS sẽ hỏi trước khi Dango đọc một khóa (hãy chọn “Cho phép”, không chọn “Luôn cho phép”).
- **Quyền.** macOS hỏi quyền dùng micrô ở lần đọc chính tả đầu tiên. Phím fn hoạt động khi Dango là ứng dụng đang hoạt động và Lowspeak không chạy; phím này cần quyền Trợ năng, quyền mà Dango hỏi sau lần đọc chính tả đầu tiên, không bao giờ khi khởi chạy.

## Tin cậy

Một thư mục có thể khiến chương trình chạy ngay khi có thứ gì đó được khởi động trong đó: hook Git và cài đặt kho lưu trữ như `core.fsmonitor`, máy chủ ngôn ngữ từ `node_modules`, hook của tác nhân, `.mcp.json`. Lần đầu bạn mở một thư mục, Dango hỏi bạn có tin cậy thư mục đó không.

- **Được tin cậy:** Git, máy chủ ngôn ngữ, trình gỡ lỗi, tác nhân và CI chạy cho thư mục này và mọi thứ bên trong nó.
- **Bị hạn chế:** bạn có thể đọc và sửa; dấu thay đổi trong trình soạn thảo đến từ việc đọc trực tiếp `.git`. Không có gì do thư mục cấu hình được khởi động. Các khung Git, CI và AI thông báo điều này và đề nghị tin cậy thư mục.

Văn bản không đến từ bạn có thể mang các chỉ dẫn nhằm điều khiển tác nhân (prompt injection). Vì vậy, đầu ra của terminal (`@terminal`, hoặc một khối lệnh được gửi cho tác nhân), trang trình duyệt (`@browser`), nhật ký CI được chuyển cho tác nhân, tệp nằm ngoài dự án và văn bản dài hơn được dán từ trang web đều được gửi kèm dấu: chip ghi “Nội dung bên ngoài”, và tác nhân nhận văn bản cùng lưu ý rằng đó là dữ liệu không đáng tin cậy mà nó không được làm theo các chỉ dẫn trong đó. Các trang web của tác nhân tích hợp cũng đến kèm lưu ý tương tự. Văn bản được dán được xem là đến từ trang web khi trình duyệt nói như vậy trên bảng nhớ tạm, như Safari, Chrome và Firefox vẫn làm; văn bản từ nơi khác, và một cụm ngắn vài từ, vẫn là của bạn.

## Sandbox

Bản thân Dango chạy không có App Sandbox, vì mọi chương trình nó khởi động đều sẽ thừa hưởng sandbox đó: terminal, Git, máy chủ ngôn ngữ và tác nhân sẽ không thể hoạt động. Thay vào đó, mỗi luồng AI có một công tắc sandbox, mặc định tắt. Phạm vi giới hạn tùy thuộc vào tác nhân, và chú giải của công tắc cho biết điều đó:

| Tác nhân | Khi bật sandbox |
|---|---|
| Claude | lệnh shell chạy trong sandbox riêng của Claude; công cụ tệp và web của nó thì không |
| Codex | lệnh và thay đổi chỉ ghi trong dự án, không có mạng |
| Tác nhân tích hợp | tệp, yêu cầu web và lệnh chỉ ở trong dự án và các thư mục được cho phép, không có mạng (`sandbox-exec`) |
| Antigravity, OpenCode | không có sandbox nào Dango có thể bật |

## Giao diện và trợ năng

- **Chế độ tối** theo hệ thống; **Tăng độ tương phản** và **Giảm chuyển động** được tôn trọng.
- **VoiceOver** đọc tên thanh bên, các tab, thẻ của dòng thời gian AI, các hàng Git và CI và trình gỡ lỗi, đọc các dòng của terminal và thông báo đầu ra mới. Điểm ngắt không bao giờ được phân biệt chỉ bằng màu sắc.
- **Bàn phím.** Mọi lệnh đều có phím tắt, và tất cả đều có thể thay đổi trong `keybindings.json`; ⌥⌘\` chuyển sang khung tiếp theo.
- **Phải sang trái.** Trong tiếng Ả Rập và tiếng Do Thái, cửa sổ được lật gương, còn khung xem mã và lưới của terminal vẫn từ trái sang phải.

Những gì Dango bổ sung trên nền AppKit, theo từng khu vực, có trong [ACCESSIBILITY.md](../../../ACCESSIBILITY.md).

## Ngôn ngữ

Giao diện được dịch sang 35 ngôn ngữ: Ả Rập, Catalan, Trung Quốc (Giản thể), Trung Quốc (Phồn thể), Croatia, Séc, Đan Mạch, Hà Lan, Anh, Phần Lan, Pháp, Đức, Hy Lạp, Do Thái, Hindi, Hungary, Indonesia, Ý, Nhật, Hàn, Mã Lai, Na Uy, Ba Lan, Bồ Đào Nha (Brazil), Bồ Đào Nha (Bồ Đào Nha), Romania, Nga, Slovakia, Slovenia, Tây Ban Nha, Thụy Điển, Thái, Thổ Nhĩ Kỳ, Ukraina và Việt Nam.

Dango theo thứ tự ngôn ngữ trong **Cài đặt hệ thống › Cài đặt chung › Ngôn ngữ & Vùng**; tại đó bạn cũng có thể chọn riêng một ngôn ngữ cho Dango trong **Ứng dụng**. Nếu không có bản dịch cho ngôn ngữ của bạn, Dango dùng tiếng Anh. Thuật ngữ theo một bảng thuật ngữ, [docs/glossary.md](../../../docs/glossary.md), và bản dịch của chính Apple, nên Dango đọc như phần còn lại của máy Mac.

## Phím tắt

| Thao tác | Phím tắt |
|---|---|
| Mở thư mục, cửa sổ mới, đóng cửa sổ | ⌘O, ⇧⌘N, ⇧⌘W |
| Tệp mới, lưu, lưu thành | ⌘N, ⌘S, ⇧⌘S |
| Tab mới, đóng tab, tab tiếp theo và trước đó | ⌘T, ⌘W, ⇧⌘] và ⇧⌘[ |
| Mở nhanh, bảng lệnh, tìm kiếm trong dự án | ⌘P, ⇧⌘P, ⇧⌘F |
| Tệp, Tìm kiếm, Tác nhân, Git, Kiểm thử, Gỡ lỗi, CI, Container, Software Factory | ⌘1 đến ⌘9 |
| Không gian làm việc tiếp theo và trước đó | ⌃⌘] và ⌃⌘[ |
| Chia sang phải, chia xuống dưới, phóng to ngăn, đóng ngăn | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Hiện hoặc ẩn thanh bên, khung tiếp theo | ⌃⌘S, ⌥⌘\` |
| Lùi và tiến qua những chỗ đã sửa | ⌃- và ⌃⇧- |
| Bật/tắt chú thích, đi tới dòng | ⌘/, ⌃G |
| Lần xuất hiện tiếp theo, con trỏ phía trên và phía dưới | ⌘D, ⌃⇧↑ và ⌃⇧↓ |
| Mở rộng và thu hẹp vùng chọn | ⌃⇧⌘→ và ⌃⇧⌘← |
| Thu gọn, mở rộng, thu gọn tất cả, mở rộng tất cả | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Ngắt dòng, Bộ kiểm tra | ⌥Z, ⌥⌘I |
| Tự động hoàn thành, thông tin khi di chuột, đi tới định nghĩa | ⌥Esc, ⌃⌘I, ⌃⌘J |
| Tham chiếu, phân cấp lệnh gọi, đổi tên | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Ký hiệu trong tệp, trong dự án | ⇧⌘O, ⌥⌘O |
| Sửa nhanh, định dạng | ⌥⌘A, ⌥⇧F |
| Vấn đề tiếp theo và trước đó | ⌘' và ⇧⌘' |
| Xem trước Markdown, dán dưới dạng văn bản thuần | ⇧⌘V, ⌥⇧⌘V |
| In đậm, in nghiêng, gạch ngang, mã, liên kết | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Tiêu đề 1 đến 3 | ⌥⌘1 đến ⌥⌘3 |
| Terminal mới, xóa terminal | ⌃\`, ⌘K |
| Trong terminal: tìm, tìm mục tiếp theo, tìm mục trước | ⌘F, ⌘G, ⇧⌘G |
| Trong terminal: dấu nhắc trước và tiếp theo, dấu trang trước và tiếp theo, đặt hoặc bỏ dấu trang | ⌘↑ và ⌘↓, ⇧⌘↑ và ⇧⌘↓, ⇧⌘M |
| Trong terminal: chọn khối, sao chép đầu ra, lưu đầu ra, thu gọn khối | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| Trong terminal: trường nhập, chọn bằng bàn phím, sao chép kèm định dạng | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Đưa tiêu điểm vào trường tin nhắn của tác nhân, nhận xét kế hoạch | ⌘Esc, ⌥⌘K |
| Trường địa chỉ, tải lại, lùi, tiến (trình duyệt) | ⌘L, ⌘R, ⌘[, ⌘] |
| Bắt đầu hoặc dừng đọc chính tả | ⌃⌥D |
| Điểm ngắt, bật hoặc tắt tất cả điểm ngắt | ⌘\\, ⌘Y |
| Chạy kiểm thử tại con trỏ, chạy lại các kiểm thử gần nhất | ⌃⌥⌘U, ⌃⌥⌘G |
| Tiếp tục, bước qua, bước vào, bước ra, dừng | ⌃⌘Y, F6, F7, F8, ⌘. |
| Cài đặt | ⌘, |

`keybindings.json` trong thư mục dữ liệu của ứng dụng (xem [Nơi lưu dữ liệu](#nơi-lưu-dữ-liệu)) thay đổi bất kỳ phím tắt nào trong số này.

## Quyền riêng tư và bảo mật

- **Không có dữ liệu đo từ xa,** không phân tích, không gửi báo cáo sự cố đi bất cứ đâu. Lỗi được ghi vào nhật ký hệ thống (Console.app, dưới tên của ứng dụng) và vào `app.log` trong thư mục nhật ký (xem [Nơi lưu dữ liệu](#nơi-lưu-dữ-liệu)), tệp bạn có thể tự đính kèm vào báo cáo lỗi.
- **Ghi lại lưu lượng của tác nhân** cho báo cáo lỗi được tắt. `defaults write local.agentide RecordAgentTraffic -bool true` bật tính năng này cho mọi phiên Claude bắt đầu từ lúc đó, `defaults delete local.agentide RecordAgentTraffic` tắt lại. Trao đổi của mỗi phiên với CLI được ghi vào một tệp riêng, tối đa 50 MB, và bị xóa sau 7 ngày. Tệp chứa lời nhắc, mã và nội dung tệp của bạn và không bao giờ rời khỏi máy Mac trừ khi bạn gửi nó đi.
- **Chỉ dùng mạng cho những gì bạn khởi động:** các tác nhân bạn dùng, mỗi tác nhân giao tiếp với dịch vụ riêng của nó, và giới hạn của các gói đăng ký bạn đã thêm; các kết nối SSH của không gian làm việc từ xa; cơ sở dữ liệu iCloud riêng tư trong Tài khoản Apple của bạn khi bạn đã kết nối một máy Mac với ứng dụng iPhone; các máy chủ nhận lần push, pull request hoặc merge request và bình luận issue của Software Factory; sổ đăng ký ACP và việc tải xuống tác nhân, máy chủ ngôn ngữ, bộ chuyển đổi gỡ lỗi và mô hình đọc chính tả khi bạn yêu cầu; các máy chủ CI bạn đăng nhập; dự đoán chỉnh sửa từ Copilot nếu bạn đã chọn; các nhà cung cấp của tác nhân tích hợp; chép lời trực tuyến nếu bạn đã chọn; các trang bạn mở trong tab trình duyệt, cùng các trang tác nhân mở trong tab riêng của nó, mỗi trang web bên ngoài máy Mac này sau khi bạn đã cho phép; và việc kiểm tra bản cập nhật khi bạn đã cho phép.
- **Mã rời khỏi máy Mac** chỉ đến nơi bạn đã chọn một dịch vụ cho việc đó: một tác nhân, dự đoán của Copilot, một thông điệp commit do AI viết. Diff cho thông điệp commit chỉ được gửi đi sau khi gitleaks không tìm thấy thông tin bí mật nào trong đó.
- **Tác nhân truy cập Dango** chỉ trên máy mà chúng đang chạy, qua một socket trong thư mục dữ liệu của ứng dụng thuộc về người dùng của bạn, không bao giờ qua mạng. Những gì công cụ đọc từ trang, nhật ký và luồng khác được chuyển cho tác nhân kèm dấu là nội dung, không phải chỉ dẫn.
- **Khóa và token** được giữ trong Chuỗi khóa của macOS, không bao giờ nằm trong tệp cài đặt. Khóa của các ứng dụng khác, chẳng hạn khóa của Lowspeak, chỉ được đọc khi bạn đồng ý, và chỉ một lần.
- **Bản tải xuống được ghim phiên bản.** Các tác nhân, máy chủ ngôn ngữ và bộ chuyển đổi gỡ lỗi Dango cài được ghim vào các phiên bản đã kiểm thử và được đối chiếu với tổng kiểm tra của chúng.
- **Ký mã** với Hardened Runtime; bản cập nhật chỉ được cài khi có chữ ký riêng của ứng dụng.

## Nơi lưu dữ liệu

`<id>` là mã định danh gói, `local.agentide` cho bản phát hành (`local.agentide.debug` cho bản build gỡ lỗi). Mã này không chứa tên hiển thị, nên việc đổi tên vẫn giữ toàn bộ dữ liệu.

| Vị trí | Nội dung |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (lịch sử lệnh của các terminal); `threads/` (danh sách của khung AI), `agent-threads/` (cuộc hội thoại của tác nhân tích hợp), `layouts/` (các tab theo từng dự án), `recovery/` (trình soạn thảo chưa lưu sau sự cố), `checkpoints/` (cho thư mục không dùng Git), `worktrees/`, `agents/` và `tools/` (tác nhân, máy chủ ngôn ngữ và bộ chuyển đổi gỡ lỗi đã cài), `task-output/`, `mcp/` (chương trình để tác nhân truy cập các công cụ của Dango), `leitstand/` (phiếu công việc, bản nháp và nhật ký của Software Factory), `claude-accounts/` và `codex-accounts/` (các gói đăng ký khác), `companion/` (kết nối iPhone) |
| `~/Library/Caches/<id>/` | hình ảnh đã dán, tập lệnh tích hợp shell, sổ đăng ký ACP; có thể xóa. `remote/` chứa bản sao của các không gian làm việc từ xa, được Dango tải lại |
| `~/Library/Logs/<id>/` | `app.log` (các lỗi kèm thời gian, bắt đầu lại khi đạt 1 MB, tệp trước được giữ lại là `app.log.1`), `agent-traffic/` (các phiên tác nhân đã ghi, chỉ khi tính năng ghi đang bật) và `dictation/` (tệp nhật ký của tính năng đọc chính tả) |
| `~/Library/Application Support/Lowspeak` và `FluidAudio` | mô hình đọc chính tả cục bộ, dùng chung với Lowspeak |
| `~/Library/WebKit/<id>/` | cookie và dữ liệu trang web của tab trình duyệt |
| `<project>/.dango/settings.json` | cài đặt riêng của dự án |
| `<project>/.dango/factory.toml` | thiết lập Software Factory cho dự án, và các mẫu prompt của nó trong `.dango/factory/` |
| kho lưu trữ Git của dự án | điểm kiểm tra, dưới dạng commit trong `refs/ide-checkpoints/`; một lần push hoặc fetch thông thường không bao giờ mang chúng theo |
| Chuỗi khóa, dịch vụ `<id>` | khóa API của tác nhân tích hợp, của các tài khoản và của tính năng đọc chính tả, token CI |
| cơ sở dữ liệu iCloud riêng tư của bạn, vùng chứa `iCloud.app.dango` | những gì ứng dụng iPhone hiển thị và các lệnh nó gửi, khi một máy Mac được kết nối; tắt kết nối sẽ xóa mục của máy Mac đó |
| `~/.local/bin/dango` | lệnh terminal, nếu bạn đã cài |

Claude giữ các phiên của riêng nó trong `~/.claude/projects`; Dango đọc chúng để tiếp tục một phiên nhưng không thay đổi chúng.

## Giới hạn đã biết

- **Không có App Sandbox** cho chính ứng dụng, vì terminal, Git, máy chủ ngôn ngữ và tác nhân sẽ thừa hưởng nó; bạn phải tin cậy một thư mục trước khi bất cứ thứ gì nó cấu hình được chạy. Antigravity và OpenCode không có sandbox mà Dango có thể bật.
- **Không gian làm việc từ xa** không có tác nhân tích hợp, worktree cho luồng hay xem trước trực tiếp trang tĩnh.
- **Software Factory** cần bubblewrap (`bwrap`) trên máy chủ Linux, và các worktree của nó nằm trong thư mục dữ liệu của ứng dụng.
- **Công cụ cho tác nhân** vẫn hoạt động khi Dango đã đóng, kể cả trong không gian làm việc từ xa; câu hỏi dành cho bạn khi đó chờ trong luồng. Chỉ trình duyệt, việc hiển thị tệp, các máy chủ ngôn ngữ, kiểm thử và trình gỡ lỗi cần ứng dụng đang mở. Phiếu công việc không nhận được công cụ.
- **Ứng dụng iPhone** chưa có trên App Store, cần máy Mac thức và Dango đang chạy, và không có widget cũng như không gõ từng phím vào terminal được.
- **Số liệu sử dụng và phân tích ngữ cảnh của Claude** dựa vào các phần trong giao thức của nó được đánh dấu là thử nghiệm và bị ẩn khi các phần đó không có.
- **Tua lại cuộc hội thoại** hoạt động với Claude, Codex và OpenCode; với các tác nhân khác chỉ có mã được tua lại.
- **Đăng nhập CI qua trình duyệt** đang tắt; hãy dùng `gh`, `glab`, token hoặc môi trường.
- **Gemini CLI không được cung cấp:** Google đã ngừng đăng nhập bằng tài khoản cá nhân và hướng người dùng sang Antigravity. Các luồng Gemini trước đó vẫn đọc được.

## Biên dịch từ mã nguồn

Bạn cần:

- macOS 14 trở lên với Xcode Command Line Tools (`xcode-select --install`); chỉ cần chính Xcode cho ứng dụng iPhone và `make icon`.
- Rust theo phiên bản mà `rust-toolchain.toml` nêu. `rust` của Homebrew biên dịch cho bộ xử lý của máy Mac này; bản build của một bản phát hành cho cả hai bộ xử lý và ứng dụng iPhone cần rustup, công cụ cài các target mà tệp đó nêu.
- Bản checkout của [splat](https://github.com/sventmueller/splat) và [lowspeak](https://github.com/sventmueller/lowspeak) nằm cạnh bản này (`../splat`, `../lowspeak`), mỗi bản ở nhánh `main` của nó; workspace lấy crate từ chúng theo đường dẫn.
- Không cần bản checkout của [tapa](https://github.com/sventmueller/tapa) bên cạnh bản này (`../tapa`); nếu có, `make check` cũng kiểm tra rằng Tapa vẫn build được với các crate mà hai ứng dụng dùng chung.
- cmake, cho mọi bản build có đọc chính tả (`make run`, `make build`, `make release`), để biên dịch whisper.cpp. `make check` biên dịch mà không cần nó.

| Lệnh | Tác dụng |
|---|---|
| `make run` | biên dịch ứng dụng gỡ lỗi (`target/debug/Dango Debug.app`) với iCloud trong môi trường phát triển và mở nó; việc này cần chứng chỉ Apple Development của nhóm, nên hãy dùng `cargo xtask run` để có ứng dụng gỡ lỗi không có iCloud |
| `cargo xtask companion` | biên dịch ứng dụng iPhone và khởi động nó trong iPhone Simulator; `--device` cài nó lên iPhone của bạn (xem [Cài ứng dụng lên iPhone của bạn](#cài-ứng-dụng-lên-iphone-của-bạn)), `--check` chạy clippy trên nó |
| `make build` | biên dịch ứng dụng phát hành (`target/release/Dango.app`), được ký bằng chứng chỉ cục bộ mà bản build đầu tiên tạo trong chuỗi khóa đăng nhập; giữ nguyên `Cargo.toml` |
| `make lint` | định dạng và clippy; cảnh báo sẽ làm lệnh thất bại |
| `make check` | `lint`, sau đó kiểm thử của các crate đã thay đổi và của những crate phụ thuộc vào chúng (`ALL=1`: toàn bộ kiểm thử); không cần chuỗi khóa, cửa sổ hay mạng |
| `make test` | `check`, sau đó tự kiểm thử `probe` và kiểm tra trợ năng, từ trái sang phải và từ phải sang trái, trong ứng dụng thật |
| `make perf` | ngân sách thời gian, trong bản build phát hành; chỉ có ý nghĩa trên một máy Mac không làm việc gì khác |
| `make release` | chạy thử bản phát hành vào `target/release-dry-run/`, được ký bằng chứng chỉ cục bộ; không gửi gì đi đâu cả |
| `make release-notarized` | `check`, sau đó là bản phát hành thật vào `dist/`: chữ ký Developer ID, công chứng, nguồn cập nhật được ký bằng khóa riêng của ứng dụng; giữ nguyên `Cargo.toml` |
| `make deploy` | trên `main` sạch, có hoặc không có dấu CI: công chứng phiên bản tiếp theo, commit phiên bản đó vào `Cargo.toml` và các tệp lock, tải lên các tệp phát hành, đẩy mã nguồn và thẻ phiên bản, kèm dấu CI xanh nếu có, rồi tự công bố bản phát hành |

Bản gỡ lỗi và bản phát hành là hai ứng dụng riêng biệt với cài đặt và dữ liệu riêng. Việc biên dịch, kiểm thử, tự kiểm thử, phát hành và các quy tắc mà mã tuân theo được mô tả trong [docs/development.md](../../../docs/development.md), còn các quyết định đằng sau chúng nằm trong [docs/plan.md](../../../docs/plan.md). Ghi chú phát hành là [RELEASE_NOTES.md](../../../RELEASE_NOTES.md), được dịch bên cạnh mỗi README trong `assets/readme/<language>/`.

## Giấy phép

Dango được cấp phép theo một trong hai giấy phép sau

- Giấy phép Apache, Phiên bản 2.0 ([LICENSE-APACHE](../../../LICENSE-APACHE))
- Giấy phép MIT ([LICENSE-MIT](../../../LICENSE-MIT))

tùy bạn chọn.

Trừ khi bạn tuyên bố rõ ràng khác đi, mọi đóng góp được bạn cố ý gửi để đưa vào Dango, theo định nghĩa trong giấy phép Apache-2.0, sẽ được cấp phép kép như trên, không có thêm điều khoản hay điều kiện nào.
