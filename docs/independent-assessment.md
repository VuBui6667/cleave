# Đánh giá độc lập về Cleave

Viết ngày 26/12/2026, dựa trên commit `2d17c0f`. Mọi số dòng trong bài là của commit đó. Phần đánh giá này không sửa dòng
mã nào của chương trình.

## Dành cho AI đọc file này

**Việc cần làm: đánh giá, chưa triển khai.** Đây là ý kiến của một người đọc độc lập, không phải đặc tả và không phải lộ
trình đã duyệt. Hãy phản biện nó. Chỉ viết mã khi chủ dự án yêu cầu.

Quy ước trong bài:

- **[KC]** đã kiểm chứng, bằng cách đọc mã hoặc bằng thí nghiệm trong [Phụ lục A](#phụ-lục-a-chạy-lại-thí-nghiệm).
- **[GT]** giả thuyết kỹ thuật, chưa ai thử.
- **[KN]** khuyến nghị của người viết.

Hãy đọc trước: `README.md`, `docs/design.md`, `src/split.rs`, `src/held.rs`, `src/valve.rs`, `bpf/valve.bpf.c`. Phần cuối
([mục 9](#9-câu-hỏi-cho-người-đánh-giá)) liệt kê những câu cần trả lời và dạng câu trả lời.

**Giới hạn của bằng chứng.** Thí nghiệm chạy trên harness `tests/split.py` của repo: network namespace đóng vai máy, một
script đóng vai `vx`, và bản sao được dựng lại bằng `TCP_REPAIR` chứ không phải bằng cách sao chép bộ nhớ. Chương trình
`cleave` là bản thật, không sửa. Chưa có gì ở đây được thử trên Virtax thật.

---

## Tóm tắt

1. Phần giá trị nhất của Cleave không phải là chuyển kết nối TCP, mà là một **giao thức commit cho máy đang chạy đã bị
   fork**. `split`, `lift` và `off` là ba chính sách trên cùng một lõi đó.
2. Hai chính sách mới gần như đã nằm sẵn trong mã: **`try`** (transaction trên máy đang phục vụ) và **`deploy`** (nâng cấp
   tại chỗ mà client cũ không rớt).
3. Có **một lỗi mới, tái lập được**, trong `split`: client mới nằm sau đường có MTU nhỏ hơn sẽ treo khi rơi vào bản sao.
4. Demo LLM đẹp nhất nhưng có lập luận yếu nhất. Không nên lấy GPU/LLM làm hướng chính.
5. Ẩn số lớn nhất cần thử trên Virtax thật: kết nối có sống không khi bản sao nhận hẳn địa chỉ của bản gốc.

## 1. Cleave thực chất là gì

Fork một máy đang chạy giờ đã rẻ, và nhiều nền tảng làm được. Thứ còn thiếu là câu trả lời an toàn cho câu hỏi: sau khi
fork, bên nào được nói chuyện với thế giới thật? Chẳng hạn,
[tài liệu của Firecracker](https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md)
không bảo đảm kết nối mạng của máy khách còn nguyên sau khi resume.

**[KC]** Cleave trả lời câu hỏi đó, với cấu trúc khớp gần như từng mục với transaction của cơ sở dữ liệu:

| Transaction | Trong Cleave |
| --- | --- |
| Khóa | `hold`: không ai được nói trên kết nối (`src/valve.rs:463`) |
| Cô lập | fence `copy_out` trên tap của bản sao (`bpf/valve.bpf.c:616`) |
| Bản ghi commit | một lần ghi `owner` (`give`, `src/valve.rs:513`) |
| Rollback | `home` (`src/valve.rs:534`), `undo` (`src/split.rs:518`) |
| Redo, làm lại được nhiều lần | `after` (`src/split.rs:447`) |
| Nhật ký và tiến trình khôi phục | `Cut::begin`, `come_after` (`src/cut.rs:101`, `274`) |

## 2. Điểm mạnh nhất

- **Một quyết định duy nhất, sống sót qua crash.** Đây là phần khó nhất. Với `off`, quyết định được đưa ra ngay cả khi bên
  quyết định cũng bị sao chép.
- **"Những người khác đã cúp máy."** Cleave dùng việc đóng kết nối làm API chung: mỗi nửa được kernel báo rằng client của
  nửa kia đã đi. Server nào cũng xử lý được, nên không cần server hợp tác.
- **Cách ly trước khi quyết định.** Bản sao không nói được gì ra ngoài cho đến lúc commit. Hiện điều này chỉ được dùng để
  chờ, dù nó đủ để làm nhiều hơn (mục 4A, 4D).
- **Văn hóa kiểm chứng.** Có model checker qua 1.533 trạng thái cho `off`, 315 lỗi cố ý, và log của cả những lần thử hỏng.

## 3. Hạn chế đáng kể nhất

### 3.1. Lỗi mới: client sau đường có MTU nhỏ hơn bị treo ở bản sao [KC]

Gói ICMP "need to frag" cho một kết nối mà bản sao sở hữu luôn đi về bản gốc, vì `original_in` cho qua mọi thứ không phải
TCP (`segment()` trả về rỗng, `bpf/valve.bpf.c:580`). Bản sao không bao giờ biết phải gửi gói nhỏ hơn, và cứ gửi lại gói
lớn.

Thí nghiệm: đường đi có một chặng MTU 1300, client mới đến sau khi `split` xong, mỗi client chờ 400 câu trả lời.

| | Client mới | Kết quả |
| --- | --- | --- |
| Vào bản gốc | 8 trong 2 lần chạy | đủ 400, trong 0,01 s |
| Vào bản sao, `split` như hiện nay | 4 trong 2 lần chạy | **0/400 sau 8 s, cả bốn** |
| Vào bản sao, có `tcp_mtu_probing=1` | 8 trong 2 lần chạy | đủ 400, trong 6,4 đến 6,7 s |

Bốn client bị treo không nhận được byte nào, nên việc họ ở bản sao là suy ra: mọi client vào bản gốc đều được phục vụ, và
"need to frag" xuất hiện trên đường truyền 19 lần.

`lift` đã biết chuyện này và bật `tcp_mtu_probing` trong bản sao (`src/backend.rs:564`). `split` thì không.

- **Sửa nhanh [KN]:** bật cùng sysctl đó trong `take` (`src/clients.rs:426`). Hết treo, nhưng client vẫn chờ vài giây.
- **Sửa đúng [KN]:** trong `original_in`, đọc ICMP loại 3 mã 4, lấy header TCP nằm bên trong làm khóa tra `FLOWS`, và nếu
  bản sao sở hữu thì dẫn gói đó sang bản sao. Đường xa (`--to`) phải dịch cả header bên trong, nên khó hơn.
- **Chưa biết:** ICMP từ ngoài có đến được máy trên Virtax thật không, nhất là khi client đến qua cổng công khai.

### 3.2. Các hạn chế khác

- **Chỉ chia được, không gộp lại được [KC].** Trạng thái của một client ở bản sao không có đường về bản gốc. Không có
  `--within` thì `drain` chờ đến khi người cuối cùng cúp máy, nên một phiên SSH sống ba ngày giữ nguyên cả một máy ba ngày.
  Vì vậy `split` không hợp làm autoscaling.
- **Yêu cầu đang xử lý chạy hai lần [KC]**, như `docs/design.md` đã nói. Vô hại khi chỉ đọc hoặc tính, nguy hiểm khi gọi ra
  ngoài.
- **Client mới luôn được chia đều [KC]**, kể cả khi dùng `--take 1/3`: `whose = mixed % (copies + 1)`
  (`bpf/valve.bpf.c:316`). Không có trọng số.
- **Chọn ai rời đi theo thứ tự địa chỉ [KC]**, cứ hai người lấy một (`src/clients.rs:205` và `221`), không theo tải hay theo
  việc đang làm.
- **Giả định "kernel biết từng kết nối"** không đúng với QUIC/HTTP3. Ở đó mọi client chung một socket UDP, và không có gì để
  `shutdown` riêng từng người.
- **Giữ kết nối không có hạn chót trong kernel [KC].** `docs/design.md:467` thừa nhận: nếu lệnh và tiến trình thứ hai cùng
  chết khi đang giữ, kết nối bị giữ đến khi có người chạy `cleave settle`.
- **Dính chặt vào một nhà cung cấp [KC].** Có 62 lời gọi hàm `vx::` nằm ngoài `src/vx.rs`. Tên tap và địa chỉ MAC được suy từ
  chi tiết nội bộ của Virtax (`src/valve.rs:269` và `275`).

### 3.3. Thời gian giữ kết nối nằm ở đâu

Trung vị, tính từ `docs/trials/20-two-servers.log` **[KC]**:

| Server | Kết nối rời đi | Số lần thử | Giữ trong |
| --- | --- | --- | --- |
| nginx, httpd, Tomcat (tải file) | 6 | 7 | 380 ms |
| Máy cộng số | 100 | 17 | 546 ms |
| OpenSSH | 4 | 4 | 841 ms |
| Jupyter | **1** | 3 | **1.094 ms** |
| Máy cộng số | **1.000** | 3 | **1.331 ms** |

Jupyter chỉ chuyển một kết nối mà giữ gần lâu bằng ca chuyển 1.000. Vậy số kết nối không phải yếu tố duy nhất, và có lẽ không
phải yếu tố chính. Trong máy thử của bài này, riêng bước `take` của Cleave mất 9 ms với 100 kết nối, 34 ms với 1.000 và 91 ms
với 4.000 **[KC]**, trên phần cứng khác với bảng trên.

**[GT]** Phần lớn thời gian nằm ở việc bản sao thức dậy: nạp bộ nhớ từ đĩa, trong khi CPU duy nhất của nó đang bận với việc của
server. `docs/split.md` cũng ghi rằng chưa ai xem phần nào mất bao lâu. **[KN]** Đo từng bước trên Virtax thật trước khi tối ưu
bất cứ thứ gì.

## 4. Các cơ hội hứa hẹn nhất

### A. `cleave try`: transaction trên máy đang phục vụ

**Vấn đề.** Các thao tác rủi ro như reload cấu hình, đổi sysctl, vá nóng hay DDL không có nút hoàn tác khi client đang kết
nối.

**Cleave liên quan thế nào [KC].** Mã hiện tại đã gần làm được. `--first` chạy trong bản sao khi kết nối đang bị giữ, và nếu
nó thất bại thì mọi thứ được hoàn tác (`src/split.rs:401`). Chạy `cleave split --take 1/1 --first LỆNH` với 12 client, ba lần
mỗi ca:

| | Kết quả | Im lặng lâu nhất |
| --- | --- | --- |
| Lệnh thất bại | 12/12 ở lại bản gốc, không sót máy, đĩa hay nhật ký nào | 1,0 đến 1,2 s |
| Lệnh thành công | 12/12 đi tiếp trên bản đã sửa, bản gốc không đổi | 1,0 đến 1,2 s |

**Vì sao nó mạnh hơn `split` [GT].** Nếu giữ mọi kết nối và chỉ một máy thắng trọn vẹn, sẽ không còn hai nửa phân kỳ. Khi đó
lý do cấm database và server ghi file (`--apart`) không còn.

**Cần thêm gì:**

1. Giữ mọi kết nối của máy, kể cả kết nối đi ra và các cổng khác. `FLOWS` không phân biệt chiều mở kết nối, nên phần eBPF có
   thể dùng lại.
2. Dừng việc nền của bản gốc trong lúc giữ, và của bên thua sau quyết định.
3. Cho bản sao **nhận hẳn địa chỉ cũ**. Hiện nay bản sao là máy tạm và bản gốc phải ở lại làm điểm neo. Virtax có `--address`
   cho `vx machine plug`, và địa chỉ phải là duy nhất trong cụm. **[GT]** Kết nối có thể sống qua bước này vì địa chỉ cũ còn
   nằm trên loopback.
4. Diễn tập trước (mục D), rồi mới giữ kết nối và làm thật. Nhờ vậy lệnh chậm hay hỏng bị loại từ trước.

**Giới hạn.** Lệnh phải xong trong `--patience`, mặc định 10 s. Lệnh restart server vẫn làm rớt kết nối, việc đó thuộc về
mục B.

**Độ phức tạp:** trung bình. **Rủi ro chính:** bước 3.

**Kiểm chứng:** một máy có một client `psql` và một client SSH; giữ, dừng bản gốc, `plug` bản sao với địa chỉ cũ, thả. Đạt nếu
cả hai phiên còn sống và gỡ được valve.

### B. `cleave deploy`: nâng cấp tại chỗ, client cũ không rớt

**Vấn đề.** Mỗi lần triển khai một server có kết nối dài (WebSocket, SSH, streaming), người ta phải chờ rút hết client hoặc
cắt họ. Việc này xảy ra thường xuyên hơn nhiều so với việc một máy quá tải và phải chia.

**Hướng làm.** Mọi client cũ đi theo bản sao đang chạy phiên bản cũ. Bản gốc giữ địa chỉ và khởi động phiên bản mới. Bản sao
tự biến mất khi người cuối cùng cúp máy.

**Bằng chứng [KC].** `split --take 1/1 --then RESTART` rồi `drain --detach`, với server thật sự được thay bằng một chương
trình khác. Cứ khoảng 5 ms có client mới đến trên mỗi luồng, ba luồng, ba lần chạy:

| | Client cũ bị mất | Client mới bị từ chối |
| --- | --- | --- |
| Restart thường | 12/12, cả ba lần | 32, 39, 31 |
| `split` rồi restart | **0/12, cả ba lần** | 18, 14, 14 |

**Chỗ còn hở [KC].** `after()` bắt đầu chia client mới (`src/split.rs:469`) trước khi chạy `--then` (dòng 488). Một phần client
mới rơi vào bản sao và được phục vụ, phần còn lại gặp server đang restart.

**Đề xuất [KN].** Thêm `--new copy|original|both` kèm trọng số trong `struct share`:

- trong lúc restart, client mới vào bản sao, nên không ai bị từ chối;
- sau đó chuyển dần sang bản gốc, tức là canary;
- nếu phiên bản mới hỏng, chuyển hết về bản sao, tức là rollback với trạng thái còn nóng.

**Phản biện.** Ai đã có load balancer thì dựng máy mới phía sau nó đơn giản hơn. nginx, HAProxy và Envoy cũng tự làm được hot
restart. Hướng này chỉ thắng khi không có LB, server không hỗ trợ, hoặc trạng thái trong RAM đáng giá. Server ghi file vẫn cần
`--apart`.

**Độ phức tạp:** thấp. **Kiểm chứng:** chạy thí nghiệm trên với server thật (sshd, nginx, một server WebSocket) trên Virtax,
mục tiêu là không client nào bị từ chối.

### C. `lift` đang được giới thiệu thiếu

**Cơ hội.** Tài liệu của Cleave chỉ nói về khóa. Nhưng transaction dài còn giữ chân `VACUUM`, khiến dòng chết không được dọn.
[Tài liệu PostgreSQL](https://www.postgresql.org/docs/current/routine-vacuuming.html) khuyên kết thúc các transaction mở lâu,
và GitLab có hẳn
[một runbook cảnh báo](https://runbooks.gitlab.com/patroni/pg_xid_xmin_age_alert/) cho việc này.

**[GT, suy từ cơ chế PostgreSQL]** Khi phiên rời bản gốc và backend ở đó kết thúc, snapshot của nó cũng thôi giữ chân `VACUUM`.
Bản backup vẫn chạy tiếp trong bản sao.

**Việc cần làm.** Gần như không có mã mới, chỉ cần một benchmark: `pg_dump` dài cùng nhiều `UPDATE`, đo số dòng chết mà
`VACUUM` chưa dọn được, trước và sau `lift`.

**Điểm yếu.** Bản sao cần RAM bằng bản gốc. Database lớn, nơi cần nhất, cũng là nơi khó dùng nhất.

### D. `--rehearse`: diễn tập trước khi làm thật

**Vấn đề.** `split` đoán một server có chia được không bằng cách nhìn các file đang mở. Tài liệu đã thừa nhận cách này sót
SQLite mở theo từng yêu cầu, PHP sau nginx, và mọi trạng thái chung trong RAM.

**Hướng làm [KN].** Fork sau fence khi mọi thứ vẫn chạy, làm mọi bước trong bản sao, báo cáo rồi vứt bản sao đi. Báo cáo gồm:
bản sao định nói với ai, mỗi bước mất bao lâu, `--first` có thành công không, và server có xử lý tốt việc một nửa client cúp
máy không.

**Cleave đã có gì [KC].** Fence và bộ đếm gói bị chặn (`FENCED` trong `SEEN`). Bộ đếm này chỉ theo tap, nên phải thêm một map
theo địa chỉ và cổng đích.

**Giới hạn.** Diễn tập cho thấy tác động ra ngoài trong vài giây, không chứng minh được rằng không có trạng thái chung trong
RAM.

**Độ phức tạp:** thấp đến trung bình. Nó phục vụ cho cả A và B.

### E. Hạn chót trong kernel

**[KN]** Ghi thời hạn vào `struct cut`. Khi quá hạn mà `owner` vẫn là `NOBODY`, chính chương trình eBPF trả kết nối về bản gốc.
Khi đó không tiến trình nào cần sống để kết nối được an toàn.

**Cạm bẫy.** `give` hiện đọc rồi ghi đè cả giá trị từ userspace. Nếu nó bị đứng giữa hai bước và hạn chót trôi qua, bản gốc đã
nói rồi mà `give` vẫn trao cho bản sao, tức là hai bên cùng nói. Vì vậy cả hai chuyển trạng thái phải là compare-and-swap
trong kernel. Cập nhật hash map từ userspace thay cả phần tử, nên không thể trộn với CAS phía eBPF.

**Kiểm chứng:** một model checker cho valve như của `off`, và một ca trong `tests/split.py` giết cả hai tiến trình khi đang
giữ.

### F. Chỉ chuyển kết nối đang rảnh

**[KN]** `--idle` chỉ chọn những kết nối nằm giữa hai yêu cầu, để không có gì chạy hai lần. Kernel cho biết hàng đợi có trống
không và ai nói sau cùng, qua `TCP_INFO`.

**Điểm yếu.** Kernel không phân biệt được "rảnh" với "đang nghĩ giữa hai token". Cách này hợp với kiểu hỏi rồi đáp, không hợp
với streaming.

## 5. Ý tưởng mở rộng tận gốc

### Cổng chặn tác động cho AI agent [GT]

Bài [Fork, Explore, Commit](https://arxiv.org/html/2602.08199v2) đề xuất cho agent thử nhiều nhánh rồi commit một nhánh. Các
tác giả viết rằng prototype của họ "isolates only filesystem state", và "A complete solution requires effect gating:
buffering external actions until commit and discarding them on abort."

Fence cộng `owner` chính là nửa mạng của thứ đó. Mở rộng `owner` từ hai bên thành "chọn 1 trong N" sẽ cho phép N bản sao cùng
thử và một bản được nhận client.

**Phần khó:** agent vẫn phải gọi API ra ngoài trong lúc thử, ít nhất là mô hình ngôn ngữ. Cleave hiện chỉ biết chặn, chưa biết
đệm hay cho qua có chọn lọc.

### Fork cả một nhóm máy [GT]

App, database và cache cùng được sao chép tại một điểm nhất quán, và kết nối giữa chúng còn sống ở cả hai bên. Dùng để dựng
staging từ trạng thái thật, gỡ lỗi, hoặc làm môi trường cho agent. Nó cũng gỡ một giới hạn của `split`: kết nối của server đến
database không còn bị đứt trong bản sao.

- **Cách làm:** giữ các kết nối giữa thành viên, capture tất cả, khởi động các bản sao, rồi dịch địa chỉ giữa chúng.
  `bpf/far.bpf.c` đã làm một phần việc dịch này.
- **Trở ngại:** Virtax đòi địa chỉ duy nhất toàn cụm, và tài liệu không nói gì về capture nhiều máy cùng lúc.
- **Không hoàn toàn mới:** VNsnap của Purdue đã chụp nhất quán cả mạng máy ảo. Phần có thể mới là cho nhóm bản sao chạy bên cạnh
  bản gốc với kết nối còn sống. Cần khảo sát kỹ trước khi tuyên bố.
- **Độ phức tạp:** cao.

## 6. Những thứ nên tránh

- **Lấy GPU/LLM làm hướng chính.** README nói những gì đã tính sẽ mất nếu client phải hỏi lại. Điều đó chỉ đúng khi phía trước
  không có thành phần hiểu giao thức. NVIDIA Dynamo có
  [Request Migration](https://docs.nvidia.com/dynamo/v1.3.0/user-guides/fault-tolerance/request-migration): khi một worker hỏng,
  các token đã sinh được phát lại sang worker khác và client nhận tiếp trên cùng luồng. Cách đó không cần nhân đôi bộ nhớ GPU.
  Virtax cũng mới để GPU trong roadmap. Demo LLM vẫn nên giữ, vì nó dễ hiểu, nhưng không nên là lý do tồn tại.
- **Điều phối tự động theo tải.** Chia là thao tác một chiều, nên hiếm, và người vận hành nên bấm nút.
- **Chia một database đang ghi thành hai.** Đó là bài toán replication.
- **QUIC/UDP lúc này.** Nó đòi một mô hình khác, không phải một phần mở rộng.
- **Chạy đua giảm thêm mili giây giữ kết nối**, trước khi biết thời gian đó nằm ở đâu (mục 3.3).
- **Port sang Firecracker hoặc Kubernetes ngay.** Nên gom phụ thuộc vào Virtax sau một interface trước, và chỉ port khi đã có
  một trường hợp dùng được chứng minh.

## 7. Thách thức các giả định

| Giả định | Đánh giá |
| --- | --- |
| Bài toán đáng giá nhất là máy quá tải | Có lẽ không. Triển khai và thao tác rủi ro xảy ra thường xuyên hơn nhiều |
| Mỗi kết nối cần một chủ | Đúng cho `split`. Với `try`, đơn vị sở hữu nên là cả máy, và nhiều giới hạn tự mất đi |
| Bản sao là máy tạm | Đúng cho `split`, `lift` và `deploy`. Sai cho `try` và `off` |
| Valve phải nằm trên tap | Là lựa chọn đúng khi chưa có điểm tích hợp. Về lâu dài nên nằm trong mạng của Virtax, để lưu lượng không phải vòng qua worker cũ |
| Chuyển VM là cách duy nhất | Không. Khi cả container có thể rời đi và kernel có CRIU thì CRIU nhẹ hơn, như `docs/criu.md` đã nói |

## 8. Tầm nhìn và thứ tự đề xuất

**Cleave là lớp `begin / try / commit / abort` cho máy đang chạy, có client thật đang kết nối.** Các lệnh hiện có và các lệnh
mới là những chính sách khác nhau trên cùng một lõi.

| Bước | Việc | Vì sao ở đây |
| --- | --- | --- |
| 1 | Sửa lỗi MTU (3.1), hạn chót trong kernel (4E) | Độ tin cậy là điều kiện để ai đó dám dùng |
| 2 | `--rehearse` (4D), `--new` (4B) | Rẻ, và cần cho các bước sau |
| 3 | `deploy` (4B), benchmark `VACUUM` cho `lift` (4C) | Gần như đã có, dễ chứng minh giá trị |
| 4 | Thử nhận địa chỉ trên Virtax thật | Quyết định `try` có làm được không |
| 5 | `try` (4A), nếu bước 4 đạt | Khác biệt nhất |
| 6 | Nhóm máy, 1 trong N (mục 5) | Chỉ khi có người dùng thật cần đến |

**Điểm yếu của chính đề xuất này:**

- Chưa có bằng chứng về nhu cầu cho `try` và `deploy`, chỉ có lập luận.
- Đội có load balancer sẽ không cần `deploy`.
- Toàn bộ `try` phụ thuộc vào bước nhận địa chỉ, là thứ chưa ai thử.
- Máy thử của dự án có 512 MB đến 2 GB RAM (`docs/split.md:4`). Chưa biết thời gian giữ kết nối thay đổi thế nào ở 16 đến 64 GB.
- Chưa rõ Cleave nên là công cụ riêng hay cuối cùng thành tính năng của Virtax. Roadmap của họ có nhắc đến điểm tích hợp eBPF.

## 9. Câu hỏi cho người đánh giá

1. Lỗi MTU ở mục 3.1 có đúng không? Cách sửa nào phù hợp, và đường xa thì xử lý thế nào?
2. Lập luận "chỉ một máy thắng thì không cần cấm ghi file" (4A) có lỗ hổng nào không? Hãy nghĩ đến việc nền, kết nối đi ra và
   đồng hồ.
3. Thử nhận địa chỉ trên Virtax thật bằng cách ít tốn công nhất như thế nào?
4. `--new` có làm hỏng `--together`, hoặc việc chia thành nhiều bản sao không? Xem `begun()` trong `bpf/valve.bpf.c` và `share`,
   `unshare` trong `src/valve.rs`.
5. Phân tích cạnh tranh giữa `give` và hạn chót (4E) có đúng không? Có cách nào đơn giản hơn CAS trong kernel không?
6. Đề xuất nào nên bỏ? Điều gì quan trọng bị bỏ sót?

**Dạng câu trả lời mong muốn.** Với mỗi mục 3.1 và 4A đến 4F: *đồng ý*, *đồng ý một phần* hoặc *không đồng ý*; lý do kèm tham
chiếu `file:dòng`; ước lượng công sức; và phép thử nhỏ nhất có thể bác bỏ nó. Nói rõ điều gì bạn đã tự kiểm chứng và điều gì chỉ
suy ra. Cuối cùng là thứ tự ưu tiên của riêng bạn, và chỗ nó khác với mục 8.

---

## Phụ lục A: chạy lại thí nghiệm

Bản vá dưới đây chỉ thêm các ca thử vào `tests/`, không đụng đến chương trình. **Đừng commit nguyên trạng:** ca `x_narrow`
cố ý thất bại cho đến khi lỗi MTU được sửa, và `tests/split.py` không có tham số sẽ chạy mọi ca.

Cần Linux 6.6 trở lên trên x86-64, quyền root, và các gói `iproute2 psmisc nftables tcpdump clang libbpf-dev`. Chạy từ gốc
repo:

```bash
cargo build --release
sed -n '/^````diff$/,/^````$/p' docs/independent-assessment.md | sed '1d;$d' | git apply
sudo tests/split.py target/x86_64-unknown-linux-musl/release/cleave x_try_fails x_try_works x_deploy
sudo tests/split.py target/x86_64-unknown-linux-musl/release/cleave x_gap_plain x_gap_split
sudo tests/split.py target/x86_64-unknown-linux-musl/release/cleave x_narrow x_narrow_probing
for n in 100 1000 4000; do sudo tests/split.py target/x86_64-unknown-linux-musl/release/cleave x_many_$n; done
git checkout tests/split.py tests/repair.py
```

| Ca | Cho mục | Kết quả đã thấy |
| --- | --- | --- |
| `x_try_fails`, `x_try_works` | 4A | đạt, 3 lần |
| `x_deploy` | 4B | đạt, 3 lần |
| `x_gap_plain`, `x_gap_split` | 4B | 3 lần, số liệu trong bảng |
| `x_narrow` | 3.1 | **thất bại như dự đoán**, 2 lần |
| `x_narrow_probing` | 3.1 | đạt, 2 lần |
| `x_many_*` | 3.3 | 1 lần mỗi cỡ |

````diff
diff --git a/tests/repair.py b/tests/repair.py
index 4905c41..c2baa17 100644
--- a/tests/repair.py
+++ b/tests/repair.py
@@ -37,6 +37,7 @@ def take(sock):
     state["window"] = sock.getsockopt(TCP, WINDOW, 20)
     state["ends"] = (sock.getsockname(), sock.getpeername())
     sock.setsockopt(TCP, REPAIR, -1)
+    sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)  # repair took it away
     return state
 
 
diff --git a/tests/split.py b/tests/split.py
index 9dd67f4..375954f 100755
--- a/tests/split.py
+++ b/tests/split.py
@@ -68,6 +68,9 @@ class Server:
                 with open(f"{PLAY}/point.new", "wb") as file:
                     pickle.dump(state, file)
                 os.rename(f"{PLAY}/point.new", f"{PLAY}/point")
+            elif what == "restart":  # a real one: another program image in the same process
+                os.unlink(order)
+                os.execv(ME, [ME, "serve2"])
             elif what == "sleep":
                 self.asleep = True
                 self.select.unregister(self.door)
@@ -1177,6 +1180,206 @@ def crowd(address, many, seconds, later=0):
         result("everybody has got everything", not clients.wrong() and len(is_there) == len(clients.all), "no")
 
 
+# ---- experiments (scratch only)
+
+def world_x_try_fails():
+    print("== TRY: everybody would leave, but what the copy does first fails")
+    clients = world(12)
+    ended, said = split("--take", "1/1", "--first", f"echo changed >{PLAY}/in-the-copy; echo the check does not pass >&2; exit 3")
+    result("the command fails", ended != 0, ended)
+    has("it says nothing has changed", said, "nothing has changed")
+    print("     | " + "\n     | ".join(said.strip().splitlines()))
+    settled()
+    same("all 12 are with the original", count(clients.by()), {"original": 12})
+    same("nobody has noticed", clients.wrong(), [])
+    print(f"     longest silence {max(one.longest for one in clients.all):.2f} s")
+
+
+def world_x_try_works():
+    print("== TRY: everybody leaves for a copy that was changed first")
+    clients = world(12)
+    ended, said = split("--take", "1/1", "--first", "echo 77 >/proc/sys/net/ipv4/ip_default_ttl")
+    same("it is done", ended, 0)
+    by = count(clients.by())
+    same("all 12 are with the changed copy", by, {copy(): 12})
+    ttl = lambda id: run(*inside(id, "cat", "/proc/sys/net/ipv4/ip_default_ttl"))
+    same("the change is only there", [ttl("mch_0"), ttl(copy())], ["64", "77"])
+    same("nobody has noticed", clients.wrong(), [])
+    print(f"     longest silence {max(one.longest for one in clients.all):.2f} s")
+
+
+def world_x_deploy():
+    print("== DEPLOY: all leave with the old server, the original starts the new one, the old one drains")
+    clients = world(12)
+    ended, said = split("--take", "1/1", "--then", f"touch {PLAY}/order-original-restart; while [ -e {PLAY}/order-original-restart ]; do sleep 0.01; done; sleep 0.3")
+    same("it is done", ended, 0)
+    print("     | " + "\n     | ".join(said.strip().splitlines()))
+    old = copy()
+    same("drain", cleave("drain", 1, "--detach")[0], 0)
+    same("the 12 old clients are with the old server", count(clients.by()), {old: 12})
+    news = Clients(20)
+    same("20 new ones get the new version, by the same address and port", count(news.by()), {"v2": 20})
+    same("nobody has noticed", clients.wrong() + news.wrong(), [])
+    for one in clients.all:
+        one.leaves = True
+    wait(lambda: not journals(), 20)
+    same("when the old clients have gone the old server is removed", [made("machine"), journals()], [["web"], []])
+    same("new ones go on", count(news.by()), {"v2": 20})
+
+
+def x_gap(name, act):
+    """Somebody new comes every 5 ms while the server is started anew: how many are refused."""
+    clients, over, tries = world(12), threading.Event(), []
+    def come():
+        while not over.is_set():
+            begun = time.monotonic()
+            try:
+                one = socket.create_connection((ORIGINAL, PORT), timeout=5)
+                one.settimeout(5); one.sendall(b"7\n"); by = one.recv(4096).split(b" ")[1].decode(); one.close()
+            except (OSError, IndexError) as error:
+                by = f"refused ({type(error).__name__})"
+            tries.append((begun, "old copy" if by.startswith("mch") else by))
+            time.sleep(0.005)
+    threads = [threading.Thread(target=come, daemon=True) for _ in range(3)]
+    for one in threads: one.start()
+    time.sleep(0.5)
+    act()
+    time.sleep(1)
+    over.set()
+    for one in threads: one.join()
+    counted = {}
+    for _, by in tries: counted[by] = counted.get(by, 0) + 1
+    print(f"     {name}: {len(tries)} new ones came: {counted}")
+    print(f"     of the 12 who were there before, lost: {len(clients.wrong())}")
+
+
+RESTART = "touch {0}/order-original-restart; while [ -e {0}/order-original-restart ]; do sleep 0.005; done; sleep 0.4"
+
+
+def world_x_gap_plain():
+    print("== GAP: the server is simply started anew")
+    x_gap("plain restart", lambda: run("sh", "-c", RESTART.format(PLAY)))
+
+
+def world_x_gap_split():
+    print("== GAP: split --take 1/1 --then RESTART, then drain")
+    x_gap("split and restart", lambda: (split("--take", "1/1", "--then", RESTART.format(PLAY)), cleave("drain", 1, "--detach")))
+
+
+def far_away(narrow):
+    """Clients behind two routers, between which only smaller packets go."""
+    def ns():
+        one = subprocess.Popen(["unshare", "--net", "sleep", "infinity"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
+        wait(lambda: os.stat(f"/proc/{one.pid}/ns/net").st_ino != os.stat("/proc/self/ns/net").st_ino)
+        return one.pid
+    router, home = ns(), ns()
+    at = lambda who, *words: run("nsenter", "--target", who, "--net", *words)
+    open("/proc/sys/net/ipv4/ip_forward", "w").write("1")
+    run("ip", "link", "add", "narrow", "mtu", narrow, "type", "veth", "peer", "name", "narrow", "mtu", narrow, "netns", router)
+    run("ip", "addr", "add", "10.8.1.1/24", "dev", "narrow"); run("ip", "link", "set", "narrow", "up")
+    at(router, "ip", "addr", "add", "10.8.1.2/24", "dev", "narrow"); at(router, "ip", "link", "set", "narrow", "up")
+    at(router, "sh", "-c", "echo 1 >/proc/sys/net/ipv4/ip_forward")
+    at(router, "ip", "link", "add", "wide", "type", "veth", "peer", "name", "wide", "netns", home)
+    at(router, "ip", "addr", "add", "10.8.2.1/24", "dev", "wide"); at(router, "ip", "link", "set", "wide", "up")
+    at(home, "ip", "addr", "add", "10.8.2.2/24", "dev", "wide"); at(home, "ip", "link", "set", "wide", "up")
+    at(home, "ip", "link", "set", "lo", "up")
+    at(home, "ip", "route", "add", "default", "via", "10.8.2.1")
+    at(router, "ip", "route", "add", "default", "via", "10.8.1.1")
+    run("ip", "route", "add", "10.8.2.0/24", "via", "10.8.1.2")
+    return home
+
+
+ASKS = """
+import socket, sys, time
+def one(port):
+    s = socket.create_connection(("10.9.0.2", 7000), timeout=8, source_address=("", port))
+    s.settimeout(8)
+    # Many numbers at once: the answers come in full-sized segments.
+    s.sendall(b"5\\n" * 400)
+    got, begun = b"", time.monotonic()
+    try:
+        while got.count(b"\\n") < 400:
+            more = s.recv(1 << 16)
+            if not more: break
+            got += more
+    except OSError: pass
+    by = got.split(b" ", 2)[1].decode() if got.count(b" ") > 1 else "nobody"
+    print(by, got.count(b"\\n"), round(time.monotonic() - begun, 2))
+for _ in range(int(sys.argv[1])): one(0)
+"""
+
+
+def x_narrow(first):
+    world(4)
+    for id in ("mch_0",):
+        run(*inside(id, "ip", "route", "add", "default", "via", OUTSIDE))
+    home = far_away(1300)
+    asks = lambda many: [line.split() for line in run("nsenter", "--target", home, "--net", "python3", "-c", ASKS, many).splitlines()]
+    before = asks(2)
+    print("     before the split:", before)
+    same("the original serves a client behind a narrower way", [one[1] for one in before], ["400"] * 2)
+    ended, said = split("--first", first)
+    same("it is divided", ended, 0)
+    run(*inside(copy(), "ip", "route", "replace", "default", "via", OUTSIDE))
+    run(*inside("mch_0", "ip", "route", "flush", "cache"))
+    out = open(f"{PLAY}/dump", "w")
+    dump = subprocess.Popen(["tcpdump", "-lnni", "wire", "icmp"], stdout=out, stderr=subprocess.DEVNULL)
+    time.sleep(0.5)
+    after = asks(6)
+    dump.terminate(); dump.wait()
+    icmp = [line for line in open(f"{PLAY}/dump") if "need to frag" in line]
+    for one in after:
+        print("     after the split: served by %-9s answers %6s of 400 in %s s" % tuple(one))
+    print(f"     {len(icmp)} times 'need to frag' on the wire; e.g. {icmp[0].strip() if icmp else None}")
+    return [one for one in after if one[0] != "original"], [one for one in after if one[0] == "original"]
+
+
+def world_x_narrow():
+    print("== PMTU: new clients behind a path with a smaller MTU, some of whom are sent to the copy (split as it is)")
+    of_copy, of_original = x_narrow("true")
+    result("whoever is served by the copy gets everything", all(one[1] == "400" for one in of_copy), of_copy)
+    result("whoever is served by the original gets everything", all(one[1] == "400" for one in of_original), of_original)
+
+
+def world_x_narrow_probing():
+    print("== PMTU: the same, with tcp_mtu_probing=1 in the copy, as lift does")
+    of_copy, of_original = x_narrow("echo 1 >/proc/sys/net/ipv4/tcp_mtu_probing")
+    result("whoever is served by the copy gets everything", all(one[1] == "400" for one in of_copy), of_copy)
+
+
+def x_many(many):
+    """How long Cleave's own errands in the machine take, by the number of connections, when nothing else happens."""
+    world(0)
+    holder = subprocess.Popen(["python3", "-c", f"""
+import socket, time
+all = []
+for i in range({many}):
+    s = socket.socket()
+    s.connect(("{ORIGINAL}", {PORT})); all.append(s)
+open("{PLAY}/all-there", "w").close()
+time.sleep(1000)
+"""])
+    wait(lambda: os.path.exists(f"{PLAY}/all-there"), 40)
+    ask, here = asked()
+    at = ("--address", ORIGINAL, "--port", PORT)
+    times = {}
+    def timed(name, *words):
+        begun = time.monotonic(); said = ask(*words); times[name] = (time.monotonic() - begun) * 1000; return said
+    timed("nothing", "can-go-far")
+    chosen = json.loads(timed("choose", "choose", here, *at))
+    begun = time.monotonic()
+    taken = timed("take", "take", here, "--address", ORIGINAL, "--own", ORIGINAL, "--patience", 5)
+    kept = lambda: log("original").count("over")
+    wait(lambda: kept() >= many - len(chosen["leave"]), 20)
+    times["server notices all"] = (time.monotonic() - begun) * 1000
+    print(f"     {many:6} connections: " + ", ".join(f"{name} {time:.0f} ms" for name, time in times.items()) + f"  (kept {taken})")
+    holder.kill()
+
+
+for _many in (100, 1000, 4000):
+    globals()[f"world_x_many_{_many}"] = lambda many=_many: x_many(many)
+
+
 # --- all worlds, each with its own network, mounts and processes, of which nothing stays
 
 
@@ -1192,6 +1395,8 @@ def main():
             return play(*words)
         case ["machine", *words]:
             return machine(*words)
+        case ["serve2"]:
+            return Server(b"v2").go()
         case ["serve", who]:
             os.makedirs(PLAY := "/tmp/play", exist_ok=True)
             return Server(who.encode()).go()
````
