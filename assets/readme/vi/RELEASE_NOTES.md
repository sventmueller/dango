## Trình soạn thảo
- Shift-Tab giảm thụt lề của các dòng mà nó chạm tới đi một cấp, giữ vùng chọn gồm các dòng trọn vẹn và chỉ là một bước hoàn tác, giống như Tab; các dòng trống trong vùng chọn được giữ nguyên, nên Shift-Tab đảo ngược đúng thao tác của Tab.
- Enter thụt lề sau các từ mở một khối, còn các từ đóng khối quay về độ sâu của điểm bắt đầu khối; trong Python, dòng sau `return`, `pass`, `raise`, `break` hoặc `continue` lùi lại một cấp.
- CSS, SCSS và Less được tô màu đầy đủ: bộ chọn, thuộc tính, giá trị, đơn vị và at-rule như `@font-face`. Lua lấy màu từ máy chủ ngôn ngữ của nó ở những chỗ không có lexer nào tô màu.
- Định dạng bằng máy chủ ngôn ngữ hoặc Prettier của dự án giữ con trỏ và vùng chọn trên các ký tự mà nó không thay đổi, và giữ dấu xuống dòng ở cuối tệp; “Định dạng tài liệu” và “Đổi tên” chỉ được cung cấp ở nơi máy chủ hoặc Prettier làm được.
- Tệp mở ra với con trỏ ở đầu tệp; tệp Latin-1 cho biết lý do nó được mở ở chế độ chỉ đọc; thanh của tệp bị thay đổi hoặc bị xóa bên ngoài Dango giữ các nút ở mép phải.
- Gõ ở nhiều con trỏ được hoàn tác giống như gõ ở một con trỏ, hai lần dấu cách trong mã không còn biến thành dấu chấm, và ⌥⇧F định dạng tài liệu thay vì gõ “Ï”.
- Blame ở cuối dòng hiện ngay khi con trỏ đến đó, không phải chỉ sau khi dòng được sửa, và ở chế độ hạn chế, màu cú pháp hiện ngay lập tức.
- Bản xem trước Markdown hiển thị toàn bộ tài liệu sau “Đi tới định nghĩa”, không chỉ tiêu đề của nó.

## Máy chủ ngôn ngữ
- Văn bản hiện khi di con trỏ chuột lên hiển thị mã, tiêu đề, phần nhấn mạnh và ký tự HTML đúng dạng của chúng, không có dấu backtick, dấu sao hay `&lt;`; bấm vào từ nằm dưới một khung di chuột đang mở sẽ đặt con trỏ, và khung đó biến mất khi thao tác hoàn tác thay đổi văn bản của nó.
- Thông báo lỗi hiện khi con trỏ chuột dừng trên vấn đề, không chỉ khi bạn nhảy tới đó.
- Trợ giúp chữ ký mở ra sau khi một mục hoàn tất để con trỏ bên trong lời gọi, đi theo con trỏ khi gợi ý nội tuyến phía trước thay đổi độ rộng, hiển thị tài liệu dưới dạng văn bản có định dạng, theo kịp khi bạn gõ nhanh hơn máy chủ trả lời, và hoạt động trong Java.
- Danh sách hoàn tất đóng lại khi con trỏ di chuyển sang chỗ khác, và tệp có hai máy chủ, như CSS với Emmet, liệt kê các mục của máy chủ thứ hai khi máy chủ thứ nhất không có mục nào. Mục hoàn tất của Lua chèn dấu ngoặc và phần giữ chỗ, và Lua hiển thị gợi ý nội tuyến.
- Sửa nhanh bỏ qua các thao tác tái cấu trúc mà máy chủ tắt; các bản sửa của máy chủ CSS được áp dụng; đổi tên với gopls và clangd đến được các tệp không mở trong trình soạn thảo nào, cả ở lần thứ hai.
- “Mở nhanh” tìm ký hiệu bằng `#` khi máy chủ của một trình soạn thảo đang chạy, đi tới `file:line`, tìm các tệp Git theo dõi dù một quy tắc bỏ qua bao phủ chúng, và mở ký hiệu đã chọn với tên được chọn sẵn; “Quay lại” sau “Đi tới định nghĩa” vào một tệp vừa mở chỉ cần một bước.
- Thanh trạng thái đề nghị cài đặt máy chủ chính còn thiếu của HTML và CSS thay vì một máy chủ thứ hai.

## Chạy, kiểm thử và gỡ lỗi
- Đầu ra kiểm thử từ go test và nextest hiển thị dưới dạng văn bản, và “Đầu ra của lần chạy kiểm thử” mở từ đầu; kiểm thử mà người dùng dừng không còn bị tính là thất bại.
- “Tìm kiểm thử” với nextest liệt kê các kiểm thử; thư mục không có công cụ kiểm thử, hoặc có công cụ không liệt kê được (Python không có pytest), cho biết lý do thay vì hiện một khung trống; sau khi chỉ liệt kê, khung hiển thị “Chưa chạy kiểm thử nào”.
- “Gỡ lỗi kiểm thử” biên dịch chương trình kiểm thử Rust của chính gói chứa kiểm thử, và dừng một kiểm thử Python thất bại một lần, không dừng lại lần nữa khi pytest thoát.
- Trình gỡ lỗi dừng khi Rust panic với các toolchain hiện tại, hiển thị đầu ra của chương trình Go, tách thông báo của bộ chuyển đổi khỏi đầu ra của chương trình, và vẫn phản hồi tốt với 200.000 dòng đầu ra.
- Hai biến cùng tên hiển thị mỗi biến trên một hàng riêng; bộ chuyển đổi gỡ lỗi bị thiếu sẽ nêu tên ngôn ngữ; `launch.json` đã thay đổi hiện ngay trong menu, và cấu hình đã chọn hiển thị trong menu của nó.
- Biểu tượng kiểm thử ở lề không còn bị cắt, và bấm vào nó sẽ chạy kiểm thử thay vì đặt điểm ngắt.

## Tác nhân
- Khung tác nhân hiển thị “Chưa có phiên nào” cùng cách để bắt đầu một phiên khi thư mục chưa có phiên nào.
- Sau khi tua lại, một tệp duy nhất được báo là “Đã khôi phục 1 tệp”, một cuộc hội thoại chỉ hiện một lần dưới “Tiếp tục”, lỗi OpenCode chỉ hiện một lần, và tab Codex hoặc OpenCode đã tua lại sẽ trở lại sau khi khởi động lại với chính tác nhân của nó.
- Phiên Claude được tiếp tục giữ thời gian riêng của từng mục; phiên Claude đã đổi tên và tab AI đã lưu trữ nhưng vẫn mở sẽ trở lại sau các lần khởi động lại; lần khởi động Claude thất bại chỉ hiện lỗi một lần.
- Trường nhập AI lấy vùng chọn hiện tại của trình soạn thảo sau khi chuyển tab, và lỗi OpenCode không còn đề nghị đăng nhập vào Claude.
- Trong tab Claude, /mcp mở lớp phủ MCP và /config không kèm tham số mở phần cài đặt; tên dài trong các lớp phủ của tác nhân được xuống dòng thay vì bị cắt ngắn.

## Software Factory
- Dải trạm của một phiếu công việc rộng đúng bằng các trạm của nó, tính “Nghiệm thu” là đã đạt khi đã nghiệm thu, và “9 phút trước” của nó tiếp tục đếm khi không có phiếu công việc nào chạy.
- Biểu mẫu “Phiếu công việc mới” vừa với cửa sổ mà không làm cửa sổ rộng ra, hiển thị màu xám những gì còn thiếu cho đến khi bạn nhập gì đó, và trường “Lệnh kiểm tra” còn trống giữ lại những gì bạn gõ.
- Các nút của bảng xếp hạng chỉ được bật ở nơi chúng có tác dụng, và nút xác nhận của phần thiết lập chỉ trông như nút chính khi nó có tác dụng.

## Tệp, tab và cửa sổ
- Khung Tệp hiển thị “Không tìm thấy thư mục” khi thư mục đang mở bị đổi tên hoặc bị xóa và liệt kê lại khi thư mục trở lại; thư mục không có quyền đọc sẽ báo như vậy; bấm đúp giữ tệp trong tab riêng của nó.
- Các lần bấm trên thanh tab đến đúng tab dưới con trỏ chuột sau khi khởi động lại với các không gian làm việc được khôi phục hoặc sau khi mở một tệp vào không gian làm việc ở nền, và các tab giữ biểu tượng của chúng; tab ở nền hiển thị các thay đổi chưa lưu.
- Tab mới từ “+” mở ở vị trí hiện tại của cửa sổ; “Nhập Tất cả Cửa sổ” hợp nhất mọi cửa sổ cùng nội dung của chúng; ⌘W đóng phần cài đặt và cửa sổ sổ đăng ký ACP.
- Các không gian làm việc được khôi phục khi khởi chạy giữ thứ tự tab và đưa lại các tab hình ảnh, PDF và bản vẽ; câu hỏi về sự tin cậy của một không gian làm việc ở nền sẽ chờ đến khi nó được đưa lên trước.
- Thay thế trong dự án đến được các tệp có tab được khôi phục nhưng chưa từng hiển thị, và bảng lệnh mở phía trước thanh bên và bộ kiểm tra trong tab hiện tại.

## Terminal và Git
- “⋯ 3 dòng bị ẩn” của khối đã thu gọn mở rộng khi bấm, và thanh của khối lệnh không còn che lệnh.
- Sau khi chuyển nhánh bị từ chối, khung Git hiển thị nhánh hiện tại; hoàn tác thông điệp commit do AI viết cũng xóa ghi chú của nó.

## Cài đặt
- Giá và ngân sách hiển thị với dấu phẩy thập phân ở nơi khu vực của bạn dùng dấu phẩy; cửa sổ cài đặt đang mở hiển thị ngay các thay đổi được thực hiện trên máy Mac khác, trong menu hoặc trong thanh bên.
- “Quy tắc đã lưu của Claude” hiển thị đầy đủ cột “Áp dụng cho”.

## Ứng dụng
- Mở lại Dango ngay sau khi thoát sẽ khởi động ứng dụng, thay vì hiện một cửa sổ biến mất ngay lập tức; việc thoát không còn báo kết thúc kết nối của không gian làm việc từ xa, và hộp thoại về các thay đổi chưa lưu nêu tên một tệp duy nhất và ghi “Lưu”.
- Sau khi bạn tin cậy một thư mục, thanh trạng thái không còn báo rằng đề xuất chỉ chạy trong thư mục tin cậy.
- Hộp thoại kết nối từ xa cho biết Git, kiểm thử, container và trình gỡ lỗi chạy trên máy chủ khi bạn cho phép, và khung Container luôn cập nhật thời gian tồn tại của container.
- Văn bản tiếng Anh viết “…” không có dấu cách phía trước, như macOS, và trong các ngôn ngữ viết từ phải sang trái, mũi tên của cây tệp và của tìm kiếm chỉ đúng hướng.
- JSON được đọc bằng serde_json 1.0.157, phiên bản khắc phục hai lỗ hổng đã công bố khi phân tích dữ liệu đầu vào không đáng tin cậy.
