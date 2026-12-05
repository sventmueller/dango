## Trình soạn thảo
- Bảng lệnh (⇧⌘P) liệt kê mọi lệnh của thanh menu cùng phím tắt và đường dẫn menu của lệnh, và chạy lệnh giống như menu.
- “Mở rộng lựa chọn” (⌃⇧⌘→) và “Thu hẹp lựa chọn” (⌃⇧⌘←) mở rộng vùng chọn từng bước ra mã xung quanh và thu hẹp lại. Thu gọn khối mã, dàn ý, đường dẫn điều hướng và cuộn cố định giờ cũng hoạt động mà không cần máy chủ ngôn ngữ cho Rust, Go, TypeScript, JavaScript, Python và JSON.
- Với nhiều con trỏ, dấu được gõ bằng phím chết hoặc chọn từ menu của một phím được nhấn giữ sẽ được chèn tại mọi con trỏ, và con trỏ được thêm bên trên hoặc bên dưới sẽ đến đúng chỗ mà phím mũi tên sẽ đưa tới, kể cả cạnh emoji và trên các dòng được ngắt.
- Các tệp từ 20 MB trở lên, và các tệp có một dòng dài hơn 10.000 ký tự như các bundle đã thu nhỏ, được mở ở chế độ chỉ đọc, không có màu, thu gọn khối mã và máy chủ ngôn ngữ, với một thông báo phía trên văn bản.
- Gõ trong các tệp rất lớn nhanh hơn: trong một tệp 10 MB, mỗi phím hiện ra trong khoảng 11 ms.
- TypeScript và JavaScript hiển thị gợi ý nội tuyến cho tên và kiểu của tham số.
- Các build tag của Go được đặt là `goBuildTags` trong `.dango/settings.json` của dự án sẽ đến được gopls, nên các tệp có ràng buộc build nhận được lỗi và gợi ý hoàn thành của chúng.

## Thay đổi từ bên ngoài
- Một lần git checkout hoặc một tác nhân thay đổi nhiều tệp cùng lúc không còn làm ứng dụng bị chậm lại.
- Các tệp đang mở trong những thư mục mà danh sách tệp chưa từng mở rộng sẽ theo kịp thay đổi trên ổ đĩa ngay lập tức, chứ không chỉ khi Dango được đưa ra phía trước.
- Một trình soạn thảo không có thay đổi chưa lưu sẽ giữ con trỏ, dòng ở đầu màn hình và lịch sử hoàn tác khi một tác nhân viết lại tệp của nó.
- Một thao tác đổi tên trên nhiều tệp được hoàn tác ở tất cả bằng một ⌘Z, kể cả trong các tệp không trình soạn thảo nào hiển thị, miễn là không tệp nào thay đổi kể từ đó.

## Thanh công cụ
- Nút nhánh có chiều rộng cố định, nên việc chuyển nhánh không còn làm thanh công cụ bị giật; tên nhánh dài được rút gọn.
