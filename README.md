# Chụp Màn Hình cho Windows

*Lightweight screenshot and annotation tool for Windows, available in Vietnamese and English.*

Ứng dụng chụp và ghi chú ảnh màn hình viết bằng Rust. Một tệp `.exe` khoảng 400 KB, không cần
cài đặt, nằm im ở khay hệ thống tới khi bạn nhấn **PrtSc**.

![Chọn vùng, ghi chú và thanh công cụ](docs/minh-hoa.png)

Yêu cầu: Windows 10 (1703) trở lên, 64 bit.

## Cách dùng

1. Tải [`dist/ChupManHinh.exe`](dist/ChupManHinh.exe) rồi chạy. Biểu tượng hiện ở khay hệ thống.
2. Nhấn **PrtSc** (hoặc bấm vào biểu tượng khay).
3. Kéo để chọn vùng, hoặc bấm một cái để chọn cả cửa sổ.
4. Ghi chú nếu cần, rồi **Enter** để sao chép và dán vào chat, hoặc **Ctrl+S** để lưu tệp.

> **Windows 11:** phím PrtSc mặc định dành cho Snipping Tool. Lần chạy đầu, app sẽ hỏi có muốn
> nhận phím này không; đổi lại được ở mục *Dùng PrtSc thay Snipping Tool* trong menu khay. Nếu
> Snipping Tool vẫn hiện, hãy đăng xuất Windows rồi đăng nhập lại.

### Phím tắt

| Phím | Việc |
|---|---|
| `PrtSc` / `Ctrl+PrtSc` / `Alt+PrtSc` | Chụp vùng / toàn màn hình / cửa sổ đang mở |
| `Shift+PrtSc` | Chụp lại đúng vùng vừa rồi |
| `Enter`, `Ctrl+C`, bấm đúp | Sao chép ảnh |
| `Ctrl+S` | Lưu PNG, JPG hoặc BMP |
| `G` | Ghim ảnh nổi trên màn hình |
| `Ctrl+Z` / `Ctrl+Y` | Hoàn tác / làm lại |
| `V` `P` `L` `A` `R` `E` `H` `T` `N` `M` | Di chuyển, bút, đường thẳng, mũi tên, chữ nhật, elip, dạ quang, chữ, đánh số, che mờ |
| `1` `2` `3` hoặc lăn chuột | Độ đậm nét |
| Giữ `Shift` khi vẽ | Đường thẳng góc, hình vuông, hình tròn |
| Phím mũi tên | Dời 1 điểm (`Ctrl`: 10 điểm, `Shift`: đổi cỡ vùng) |
| `C` khi chưa chọn vùng | Sao chép mã màu dưới con trỏ |
| `Delete` | Xoá hình đang chọn bằng công cụ Di chuyển |
| `Esc` / chuột phải | Đóng / lùi một bước |

Khi viết chữ: `Enter` để xong, `Shift+Enter` để xuống dòng. Bấm lại vào chữ để sửa.

Ảnh ghim: kéo để dời, lăn chuột để phóng to hoặc thu nhỏ, bấm đúp để đóng, bấm chuột phải để
sao chép hoặc lưu.

Bấm chuột phải vào biểu tượng khay để chụp sau 3 giây (khi cần chụp menu đang mở), tự lưu một
bản mỗi lần sao chép, đổi phím chụp, hoặc cho chạy cùng Windows. Cấu hình nằm ở
`%APPDATA%\ChupManHinh\config.ini`; có thể sửa tay để dùng tổ hợp phím bất kỳ, rồi mở lại ứng dụng.

> **Che mờ** đủ để không đọc được bằng mắt, nhưng với mật khẩu hay mã OTP hãy cắt hẳn khỏi vùng
> chụp hoặc phủ nhiều lớp: ảnh ghép ô vẫn giữ lại chút thông tin về nội dung gốc.

Giao diện có tiếng Việt và tiếng Anh, đổi ở *Ngôn ngữ / Language* trong menu khay. Lần chạy đầu
app tự chọn theo ngôn ngữ và vùng của Windows.

## Biên dịch

Trên Windows, cài [Rust](https://rustup.rs) rồi chạy:

```
cargo build --release
```

Từ Linux (cần `gcc-mingw-w64-x86-64`):

```
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

`cargo test` chạy được trên mọi hệ điều hành, vì phần lõi không gọi API Windows.

## Cấu trúc

| Tệp | Vai trò |
|---|---|
| `geom.rs`, `model.rs`, `textedit.rs`, `toolbar.rs`, `config.rs`, `lang.rs` | Lõi thuần Rust, có test |
| `gfx.rs`, `render.rs` | Vẽ bằng GDI/GDI+ có sẵn trong Windows |
| `capture.rs`, `output.rs` | Chụp màn hình; clipboard và lưu tệp |
| `overlay.rs` | Cửa sổ chọn vùng và ghi chú |
| `pin.rs` | Ảnh ghim |
| `app.rs` | Khay hệ thống, phím tắt, cấu hình |

## Tác giả

Premiumvns, <https://premiumvns.com>
