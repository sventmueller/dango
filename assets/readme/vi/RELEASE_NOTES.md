## Trình soạn thảo
- Prettier chỉ thay đổi văn bản của bạn khi đã đọc toàn bộ tệp và trả lời đầy đủ; nếu không, văn bản giữ nguyên như cũ và Dango cho bạn biết lý do. Việc định dạng được tính toán trong nền và áp dụng như một bước hoàn tác duy nhất, và những gì bạn gõ trong lúc đó không bao giờ bị ghi đè.
- Định dạng một tệp lớn và hoàn tác việc đổi tên trên nhiều tệp chiếm ít bộ nhớ hơn nhiều: định dạng một tệp 6 MB cần ít hơn khoảng một phần ba ở mức cao nhất.
- Chẩn đoán, màu ngữ nghĩa và dàn ý theo kịp việc gõ ở đầu một tệp lớn mà không phải dịch chuyển từng dấu một.
- Thay thế trong dự án và các thay đổi của máy chủ ngôn ngữ trên nhiều tệp tìm tệp của chúng bên ngoài luồng chính và trước khi áp dụng sẽ kiểm tra lại rằng mỗi tệp không thay đổi và thư mục của nó vẫn được tin cậy, nhờ đó bạn vẫn gõ được và các thay đổi chưa lưu được giữ lại.

## Tác nhân và terminal
- Trong khi một tác nhân đang truyền phát, một terminal đang in ra và chẩn đoán đang đến, thao tác gõ và nhấp của bạn được ưu tiên; các cập nhật trong nền chờ tối đa vài khung hình và vẫn tiếp tục tiến lên.
- Trình soạn thảo, tab AI và terminal đã đóng giải phóng bộ nhớ ngay lập tức, và dòng thời gian của tác nhân cũng như chế độ sao chép của terminal không còn giữ bản sao thứ hai của những gì chúng hiển thị.

## Docker, Git và Prettier
- Đầu ra bị cắt ngắn hoặc lớn hơn giới hạn của nó được tính là lỗi thay vì thành công một phần, và một chương trình giữ đầu ra của nó mở sẽ bị dừng khi hết hạn.

## Cài đặt
- Một cài đặt đã thay đổi có hiệu lực ngay khi được lưu; nếu lưu không thành công, giá trị trước đó vẫn giữ nguyên ở mọi nơi.

## Dango Server
- Tin nhắn giữa Dango và máy chủ cũng như đầu ra của terminal được giới hạn theo kích thước chứ không chỉ theo số lượng, nên một kết nối chậm không thể làm đầy bộ nhớ, và lệnh dừng một phiên luôn đến được đích.
- Với mỗi loại yêu cầu, việc yêu cầu đó có được đến qua mạng hay không đều được quyết định rõ ràng.

## iPhone
- Có thể trả lời yêu cầu quyền của các phiên Claude từ iPhone bằng mọi tùy chọn mà thẻ đưa ra, chẳng hạn cho phép một lệnh trong suốt cả phiên, kể cả trước khi tác nhân đặt tên cho phiên của mình.
