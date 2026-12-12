## Dango Server
- Terminal, phiên tác nhân, Software Factory và kết nối iPhone giờ chạy trong Dango Server, một ứng dụng nền có biểu tượng riêng trên thanh menu. Đóng Dango không còn kết thúc chúng: mở lại Dango và cùng các terminal và luồng đó tiếp tục chạy. Bạn thoát máy chủ từ biểu tượng của nó trên thanh menu, và nó hỏi trước khi vẫn còn tác nhân, terminal có tác nhân hoặc phiếu công việc đang chạy.
- Trang cài đặt mới “Máy chủ” cho biết máy chủ chạy từ khi nào, phiên bản của nó và các máy Mac và iPhone đang kết nối, đồng thời cung cấp khởi động khi đăng nhập, khởi động lại, thoát và nhật ký.
- Các thiết bị khác kết nối trực tiếp qua mạng, chẳng hạn qua Tailscale hoặc một đường hầm ssh, sau khi bạn đã ghép đôi chúng một lần bằng mã sáu chữ số; mọi kết nối đều được mã hóa, và có thể xóa từng thiết bị đã ghép đôi.
- Các chương trình trong terminal giờ chạy dưới “Dango Server”, vì vậy macOS hỏi lại một lần nữa các quyền bạn đã cấp cho Dango.

## Không gian làm việc từ xa
- Trên một máy chủ đã cài máy chủ của Dango, terminal và tác nhân chạy ngay trên máy chủ đó: chúng tiếp tục khi kết nối bị ngắt và vẫn còn đó khi bạn kết nối lại. Dango kết nối trực tiếp qua mạng khi có thể, nếu không thì qua ssh.
- Một máy chủ Linux hiển thị trên iPhone qua iCloud ngay cả khi Mac của bạn đang tắt; Mac tự ghép đôi với nó vào lần kết nối tiếp theo.
- Trên một máy chủ Linux chưa có máy chủ Dango, Dango đề nghị cài đặt nó chỉ với một cú nhấp: Dango mang theo máy chủ cho x86_64 và arm64, khởi động nó bằng systemd khi đăng nhập và giữ nó ở phiên bản của Dango. “Máy chủ Dango…” trong menu của không gian làm việc sẽ cài đặt hoặc gỡ bỏ nó.

## iPhone
- Tác nhân và terminal vẫn hiển thị và có thể trả lời khi Dango đã đóng trên Mac, và “Luồng AI mới” bắt đầu phiên trên máy chủ.
- Các máy chủ kết nối trực tiếp giờ được thiết lập trong cài đặt của ứng dụng thay vì qua một nút riêng trong danh sách.

## Mac
- Cửa sổ cài đặt lớn lên và thu nhỏ theo cỡ chữ của giao diện, và hàng của nó giờ có tên “Giao diện”.
- Các bản cập nhật chỉ tải về những gì đã thay đổi kể từ một trong ba phiên bản gần nhất, và ảnh đĩa nhỏ hơn.
- Chuyển không gian làm việc ở chế độ toàn màn hình không còn khiến cửa sổ bị đứng sau một hình ảnh tĩnh.
- Mục tài khoản trên thanh công cụ hiển thị hình người thay vì đồng hồ đo năm giờ.
- Thư mục nhật ký lưu giữ mọi báo cáo chẩn đoán trong app.log.
