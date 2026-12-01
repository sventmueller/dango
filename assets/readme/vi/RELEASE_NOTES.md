## Terminal
- Thay đổi kích thước cửa sổ khi terminal đang cuộn ngược trong lịch sử không còn khiến Dango gặp sự cố.
- Chương trình gửi hơn 64 KB vào bảng nhớ tạm không còn để lại phần bị cắt ở đó; Dango bỏ qua toàn bộ yêu cầu.
- Đã sửa một trường hợp hiếm gặp, trong đó terminal hiển thị thoáng qua một màn hình cũ hơn sau khi cuộn hoặc thay đổi kích thước.

## Tab AI
- Đăng nhập vào Codex, hoặc vào máy chủ MCP qua Codex, giờ đây cho biết có thành công hay không, và hộp thoại đang mở hiển thị trạng thái mới.

## Git
- Dango đọc tệp `.git` của kho lưu trữ đúng như Git, tối đa 1 MiB và không bao giờ qua liên kết, nên một kho lưu trữ được chuẩn bị sẵn không còn có thể khiến Dango đọc hàng gigabyte hoặc tệp mà liên kết trỏ tới.
