## Trình soạn thảo
- Văn bản bạn gõ trong lúc tệp đang được lưu không còn có thể bị mất sau sự cố: bản sao khôi phục chỉ bị xóa khi tài liệu thực sự đã được lưu, và một tác vụ sao chép cũ hơn không thể xóa bản sao mới hơn cũng như không thể khôi phục bản sao đã bị xóa.
- Việc lưu luôn đi đến kết thúc: khi ổ đĩa bận hoặc không khả dụng, Dango thử lại trong một khoảng thời gian giới hạn mà không bị treo, sau đó cho bạn biết lý do và giữ các thay đổi chưa lưu trong trình soạn thảo thay vì đứng im hoặc báo thành công.
- Mở và lưu tệp được ưu tiên hơn bản xem trước và công việc bảo trì nền, nên bản xem trước Markdown chậm hay một thư mục đang bận không còn làm chậm ⌘S; cài đặt và bố cục cửa sổ không còn được ghi trên luồng chính khi ổ đĩa bận.
- Đi tới định nghĩa, Tìm chỗ sử dụng và danh sách ký hiệu chuẩn bị kết quả bên ngoài luồng chính, tra từng dòng trực tiếp thay vì đọc lại tệp và bỏ qua các câu trả lời đến sau khi bạn đã gõ hoặc chuyển tab.
- Khi bạn chấp nhận một đề xuất của tính năng dự đoán, chỉ phần đã thay đổi của tài liệu được thay thế, và bước kiểm tra thông tin bí mật trước khi gửi văn bản đến nhà cung cấp bên ngoài giờ áp dụng đúng cho văn bản được gửi, kể cả khi một tệp được mở lại với nội dung khác.

## Tác nhân
- Đính kèm tệp vào tin nhắn không còn đọc chúng trên luồng chính; tệp lớn và các đoạn trích dòng chỉ được đọc đến mức cần thiết, và các tệp đính kèm giữ nguyên thứ tự dù mỗi tệp mất bao lâu.
- Khóa API được đọc từ Chuỗi khóa khi được dùng thay vì được giữ trong bộ nhớ suốt phiên, sau đó được xóa khỏi bộ nhớ và không xuất hiện trong đầu ra chẩn đoán.
- Dango theo dõi lượng bộ nhớ mà terminal, trình soạn thảo, dòng thời gian của tác nhân và hình ảnh của nó chiếm, và khi bộ nhớ bị thiếu sẽ giải phóng dữ liệu của các tab đã khuất tầm nhìn một lúc, mà không đụng đến lịch sử, scrollback, vùng chọn hay văn bản chưa lưu.

## Bảo mật
- Sự tin cậy đối với dự án giờ đi theo thư mục mà một liên kết trỏ tới: liên kết được chuyển sang thư mục khác sẽ được kiểm tra lại, và một tệp tin cậy không đọc được sẽ chặn thay đổi thay vì bị ghi đè.

## Dango Server
- Yêu cầu gửi đến tác nhân luôn nhận được câu trả lời: khởi động thất bại, sự cố giữa chừng một yêu cầu hay mất kết nối đều kết thúc các yêu cầu đang chờ với lý do rõ ràng, một tiến trình mới tiếp quản và không lệnh nào chạy hai lần; hàng đợi có kích thước giới hạn và luôn chừa chỗ để dừng một phiên.

## iPhone
- Một luồng được tính là đang làm việc khi các tác nhân nền của nó còn chạy, kể cả sau khi câu trả lời của chính nó đã kết thúc.
- Các lần chạy và job CI bị bỏ qua, bị hủy hoặc kết thúc mà không có kết quả được hiển thị đúng như vậy bằng màu xám thay vì là thành công, và một job bị bỏ qua cho biết nó không có nhật ký thay vì khẳng định kho lưu trữ không tồn tại.
- Có thể hiển thị, chỉnh sửa, bắt đầu và loại bỏ các bản nháp của Software Factory trên iPhone; một tab bản nháp đang mở sẽ nhận các chỉnh sửa từ iPhone, và iPhone kết nối với máy chủ đã khởi động lại thay vì máy chủ cũ.
