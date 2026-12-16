## Không gian làm việc trên máy chủ
- Mỗi không gian làm việc giờ đây nằm trên đúng một máy chủ, máy chủ riêng của máy Mac của bạn hoặc một máy chủ Linux, và mọi ứng dụng khách đều hiển thị danh sách của máy chủ đó: kết nối ứng dụng Mac hoặc ứng dụng iPhone với một máy chủ là các không gian làm việc của nó đã có sẵn ở đó, không cần thêm lại.
- Cả ứng dụng Mac lẫn ứng dụng iPhone đều tạo và xóa không gian làm việc trên máy chủ. Việc xóa một không gian làm việc không bao giờ xóa thư mục của nó; nếu terminal hoặc tác nhân vẫn đang chạy trong đó, Dango sẽ nêu tên chúng và hỏi trước khi dừng chúng.
- Việc thêm máy chủ và tạo không gian làm việc giờ là các bước riêng biệt, nên một máy chủ có thể bắt đầu trống. Trên iPhone, một không gian làm việc mới chọn một thư mục trong thư mục nhà của máy chủ, có thể tạo thư mục mới và yêu cầu Face ID hoặc mật mã của bạn trước khi tin cậy nó.
- Trên Linux, `ide-server workspace list|add|remove|rename|trust` làm điều tương tự từ dòng lệnh.
- Các không gian làm việc hiện có, thư mục được tin cậy và bố cục cửa sổ được chuyển sang ở lần khởi động đầu tiên.
- Trong thanh bên, một không gian làm việc từ xa hiển thị địa chỉ dưới dạng `ssh://account:folder` thay cho công tắc kết nối, màu cam khi đã ngắt kết nối và màu đỏ khi kết nối thất bại; Kết nối lại, Ngắt kết nối và Sửa kết nối nằm trong menu ngữ cảnh của nó.

## iPhone
- PDF, hình ảnh, tài liệu Office và các tệp khác mà iPhone xem trước lại mở được cho các không gian làm việc trên máy chủ mà iPhone tiếp cận trực tiếp; trước đây chúng chỉ đến qua iCloud, thứ mà máy chủ Linux không dùng.

## Tác nhân
- Sau mỗi lượt của tác nhân riêng của Dango, tab AI hiển thị “Đã thay đổi N tệp · Xem xét”: giữ lại hoặc loại bỏ từng thay đổi, hoàn tác một lần loại bỏ và sửa một phần ngay tại chỗ bằng cách bấm hai lần.
- Tác nhân của Dango không còn có thể ghi vào `.git` hay đọc thông tin xác thực đã lưu, kể cả khi mọi quyền đã được cấp, và nó từ chối các lệnh sẽ xóa thư mục nhà của bạn, dự án hoặc ổ đĩa.
- Một lệnh shell của tác nhân Dango có thể yêu cầu quyền truy cập mạng hoặc thêm thư mục có thể ghi cho riêng lệnh đó; bạn cho phép một lần, cho cả luồng hoặc không cho phép.
- Tác nhân của Dango chỉnh sửa đáng tin cậy hơn: nhiều phép thay thế trong một bước, khớp thụt lề linh hoạt và lỗi rõ ràng khi tệp đã thay đổi kể từ lúc nó đọc. Nó cũng tìm định nghĩa và tham chiếu, đổi tên ký hiệu và áp dụng tác vụ mã thông qua các máy chủ ngôn ngữ.
- Đã kiểm tra với Claude Code 2.1.348 và Codex 0.178.0.

## Trình soạn thảo
- Lề hiển thị các thay đổi đã stage và chưa stage bằng hai sắc độ, và cửa sổ bật lên của nó stage, bỏ stage hoặc khôi phục một thay đổi.
- Khung Vấn đề mới thu thập các chẩn đoán của máy chủ ngôn ngữ và các lỗi tìm thấy trong đầu ra terminal, theo từng tệp, có thể lọc theo mức độ nghiêm trọng và nguồn.
- Các vị trí xuất hiện của ký hiệu dưới con trỏ được tô sáng, đọc và ghi bằng hai sắc độ, và code lens xuất hiện phía trên các định nghĩa.
- Đổi tên tệp trong cây tệp sẽ cập nhật các lệnh import tham chiếu đến nó, ở những nơi máy chủ ngôn ngữ hỗ trợ.
- Sao chép liên kết đến dòng hiện tại hoặc đến một commit cho GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps và sourcehut.
- Chế độ Vim nhận biết hàm, lớp, chú thích và thụt lề như các đối tượng văn bản.
- Tác vụ tùy chỉnh với biến từ `tasks.json` trong dự án hoặc cho mọi dự án, với Chạy tác vụ và Chạy lại tác vụ gần nhất; có thể nhập `.vscode/tasks.json`.
- Trình gỡ lỗi thay đổi biến khi đang tạm dừng và hoàn thành dữ liệu nhập trong bảng điều khiển của nó, ở những nơi bộ điều hợp hỗ trợ.

## Git
- Push, pull và fetch hỏi mật khẩu hoặc cụm mật khẩu trong một trang khi Git cần, và có thể lưu mật khẩu HTTPS trong Chuỗi khóa.
- Khi có ít hơn 500 tệp thay đổi, Git chỉ đọc trạng thái của những tệp đó, giúp các kho lưu trữ lớn vẫn phản hồi nhanh.

## Dự án
- Trong các thư mục được tin cậy, Dango tải môi trường của `direnv` (`.envrc`) và `mise` (`mise.toml`) cho terminal, tác vụ và máy chủ ngôn ngữ.
- Khi chưa cài Node phù hợp, Dango đề nghị tải về một phiên bản LTS đã được xác minh cho các máy chủ ngôn ngữ JavaScript và TypeScript và cho trình gỡ lỗi.

## Độ tin cậy
- Dango nhận biết khi nó bị treo hoặc kết thúc bất ngờ, ghi lại vào nhật ký của nó và đề nghị gửi báo cáo ở lần khởi động tiếp theo; mọi thứ vẫn nằm trên máy Mac của bạn.
- Việc thoát không còn phải chờ sau một thông báo lỗi về không gian làm việc xuất hiện trong khi Dango đang thoát.
- Hoàn tác việc đổi tên trên nhiều tệp ngay sau đó cũng khôi phục cả các tệp không được mở.
- Terminal không còn ngừng vẽ khi nhiều cửa sổ cùng lúc yêu cầu phông chữ của chúng.
- Các lệnh đã đổi tên trong phím tắt riêng của bạn được chuyển sang tự động.
- Sau khi mở một tệp bằng cách bấm đúp trong cây tệp, lần bấm tiếp theo không còn bị mất: các tab PDF, tài liệu Word và tệp lưu trữ lại đóng ngay ở lần bấm đầu tiên vào nút đóng.
