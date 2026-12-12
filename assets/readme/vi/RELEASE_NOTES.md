## Máy chủ Linux
- Giờ đây máy chủ Linux cung cấp cho iPhone mọi thứ mà Mac cung cấp, kể cả khi Mac của bạn đang tắt: trạng thái Git, diff, commit và push, duyệt, xem trước, tạo và lưu tệp, các lần chạy CI cùng nhật ký của chúng, khởi động lại và sửa lỗi, mọi tác nhân được cài trên máy chủ thay vì ba tác nhân cố định, và Software Factory.
- iPhone báo cho bạn khi một tác nhân trên máy chủ Linux đã xong, một phiếu công việc đang chờ bạn hoặc một pipeline thất bại, và hỏi bạn tại đó về quyền của một tác nhân.
- Git, CI và Software Factory trên máy chủ Linux dùng thông tin xác thực riêng của máy chủ (gh, glab hoặc biến môi trường); không có gì được lấy từ Mac của bạn.
- Software Factory trên máy chủ Linux chạy các bước kiểm tra và lệnh của tác nhân trong một sandbox bubblewrap. Nếu không có bubblewrap hoạt động được, Software Factory vẫn tắt và iPhone cho biết lý do.
- Trên Linux 6.12 trở lên, sandbox còn chặn kết nối tới socket trừu tượng và tín hiệu gửi tới các tiến trình bên ngoài nó, đồng thời giữ ẩn các tệp thông tin xác thực chỉ được tạo sau khi khởi động.

## iPhone
- Không gian làm việc của máy chủ Linux không còn xuất hiện hai lần khi Mac của bạn đang mở chúng.
