## Terminal
- Chương trình có thể hiển thị hình ảnh: giao thức đồ họa của kitty với ảnh động và ký tự giữ chỗ Unicode, Sixel và ảnh nội tuyến của iTerm2. Các công cụ như `kitten icat`, `timg`, `chafa` và `img2sixel` hoạt động mà không cần thiết lập. Tệp hình ảnh được giải mã trong bộ giải mã cách ly.
- Chương trình có thể đăng ký biểu tượng riêng qua Glyph Protocol và đặt mô hình 3D (OBJ, STL, glTF) vào terminal qua Ratty Graphics Protocol.
- Thông báo mà chương trình gửi qua OSC 99, như `kitten notify`, có thể có nút và đến mà không phát âm thanh. Cú nhấp, nút được chọn và việc đóng thông báo được gửi lại cho chương trình, nên `kitten notify -w` kết thúc.
- Đầu ra nhiều màu nhanh hơn đáng kể, lịch sử dài giữ nguyên mọi màu, kết xuất giảm thao tác lặp và việc gõ phím được ưu tiên khi có nhiều đầu ra.

## Tab AI
- Cài đặt tác nhân từ Sổ đăng ký ACP không còn làm chậm tab AI trong lúc tải về: tiến độ giờ cập nhật năm lần mỗi giây thay vì mỗi khi đọc được một phần.
