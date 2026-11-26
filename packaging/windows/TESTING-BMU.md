# BMU PDF: ทดสอบบน Windows x64 (สำหรับ Claude บนเครื่อง Windows)

> สถานะ: รอทดสอบ | เขียนเมื่อ 2026-11-26 บน Mac | ช่วงโค้ด: `2325e9411..a237445f1` บน `bmu/rebrand`

note นี้เขียนให้ Claude ที่รันบนเครื่อง Windows x64 ในออฟฟิศ ใช้ทดสอบ BMU PDF รุ่นที่ build จากโค้ดวันที่ 26 พ.ย. 2026
ก่อนปล่อยให้ทุกคนผ่าน NAS ตอบผู้ใช้เป็นภาษาไทย

## กติกา

- **ห้ามปล่อยรุ่นใหม่ขึ้น NAS** (`bmu-deploy-update.ps1`) จนกว่าผู้ใช้จะสั่งเอง note นี้มีไว้ทดสอบเท่านั้น
- ใช้เอกสารสาธารณะหรือเอกสารสมมติเท่านั้น ถ้าจะใช้เอกสารจริงของออฟฟิศ (เช่น PDF ที่เซ็นแล้ว) ให้ผู้ใช้เลือกไฟล์ให้เอง และห้าม commit หรืออัปโหลดไฟล์พวกนั้นไปที่ไหน
- ห้าม commit PDF, รูปหน้าจอ หรือไฟล์ที่ดาวน์โหลดมา เก็บไว้ในโฟลเดอร์ชั่วคราว
- ห้ามแก้โค้ดใน `bmu/rebrand` โดยตรง ถ้าเจอบัคแล้วผู้ใช้อยากให้แก้ ให้แตก branch `bmu/<ชื่อ>` ตามวิธีใน `CLAUDE.md`
- การพิมพ์ต้องมีคนไปดูกระดาษที่เครื่องพิมพ์ ให้ถามผู้ใช้ทุกครั้งว่าออกมาถูกไหม อย่าสรุปเองว่าผ่านเพราะงานเข้าคิวแล้ว

## เตรียมเครื่อง

1. **ดาวน์โหลดตัวติดตั้ง** จาก build ล่าสุดที่ผ่าน (workflow "BMU PDF for Windows") บน commit นี้หรือใหม่กว่า:
   ```powershell
   gh run list -R Siraphop-IT/pdfcraft --workflow bmu-windows.yml --limit 3
   gh run download <run id> -R Siraphop-IT/pdfcraft -n bmu-pdf-windows-x64 -D "$env:TEMP\bmu-test"
   ```
   ถ้า build fail ให้หยุด แล้วรายงานขั้นตอนที่ fail ให้ผู้ใช้ก่อน
2. **ติดตั้ง** `bmu-pdf-0.18.<run>-windows-x64.msi` (ติดตั้งให้ user ปัจจุบัน ไม่ต้องใช้สิทธิ์ admin) โปรแกรมจะอยู่ที่
   `%LOCALAPPDATA%\Programs\BMU PDF\` มีทั้ง `pdfcraft.exe` (ตัวแอป) และ `pdfcraft-cli.exe` (สั่งงานจาก command line)
3. **สิ่งที่ต้องมีในเครื่อง** (ถามผู้ใช้ก่อนติดตั้งอะไรเพิ่ม):
   - **OCR ภาษาไทย:** Settings ▸ Time & language ▸ Language & region ▸ เพิ่มภาษาไทย (ต้องมีส่วน OCR)
   - **ฟอนต์ไทย:** TH Sarabun PSK / TH Sarabun New / Angsana New ตามที่ออฟฟิศใช้จริง
   - **LibreOffice:** ใช้กับเทสต์ข้อ 6 เท่านั้น ถ้าไม่มีให้ข้ามข้อนั้น
4. **ดูหน้าจอแอปได้:** เปิดแอปด้วย `pdfcraft.exe --control C:\temp\ctl file.pdf` แล้วใช้ `pdfcraft-cli ui --control C:\temp\ctl screenshot --out x.png`
   (คำสั่งอื่นที่ใช้ได้: `state`, `inspect`, `click`, `command`, `key`, `set`, `quit`)

## ทางเลือก: build บน PC เอง (เร็วกว่ารอ GitHub)

build บน GitHub ใช้เวลาราว 1 ชั่วโมงทุกรอบ ถ้า build บน PC เอง ครั้งแรกใช้ราว 20–40 นาที
ครั้งต่อไป build เฉพาะส่วนที่แก้ เหลือไม่กี่นาที เหมาะกับช่วงทดสอบและแก้บัค

**ตัวที่จะปล่อยขึ้น NAS ต้องมาจาก GitHub เสมอ** เพราะ build จากเครื่องสะอาด เลขรุ่น `0.18.<เลขรอบ>` เรียงต่อกันถูกต้องให้ระบบอัปเดตเปรียบเทียบ
และรันเทสต์ Windows ครบก่อนแพ็ก ตัวที่ build บน PC ไม่ได้ตั้ง `PDFCRAFT_VERSION` จะได้เลข `0.18.0` **ห้ามเอาขึ้น NAS**

**เตรียมเครื่อง (ครั้งเดียว ถามผู้ใช้ก่อนติดตั้ง):**
1. **Visual Studio Build Tools:** เลือก workload "Desktop development with C++" (มี MSVC และ Windows SDK ซึ่งมี rc.exe และ signtool.exe)
2. **Rust:** จาก https://rustup.rs ใช้ toolchain stable แบบ MSVC (ค่าเริ่มต้นบน Windows) ต้องเป็นเวอร์ชันไม่ต่ำกว่า `rust-version` ใน `Cargo.toml` ถ้าเก่ากว่าให้ `rustup update`
3. **Git** และ **.NET SDK**
4. **WiX v5:** `dotnet tool install --global wix --version 5.0.2` (ใช้เฉพาะตอนสร้าง .msi)
5. **ภาษาไทยสำหรับ OCR และฟอนต์ไทยของ Windows** ให้ตรงกับที่ build บน GitHub ใช้ (PowerShell แบบ admin):
   ```powershell
   Add-WindowsCapability -Online -Name "Language.OCR~~~th-TH~0.0.1.0"
   Add-WindowsCapability -Online -Name "Language.Fonts.Thai~~~und-THAI~0.0.1.0"
   ```

**clone และ build:**
```powershell
git clone -b bmu/rebrand https://github.com/Siraphop-IT/pdfcraft.git
# craft-fonts ต้องเป็น commit เดียวกับที่ build บน GitHub ใช้ (.github/workflows/bmu-windows.yml)
git clone https://github.com/storytold/craft-fonts.git
git -C craft-fonts checkout b076417b5880bd4154bd22f00695b1d28c6bea83
$env:CRAFT_FONTS_DIR = (Resolve-Path craft-fonts).Path
cd pdfcraft
```
**ต้องตั้ง `CRAFT_FONTS_DIR` ทุกครั้งที่ build** ไม่อย่างนั้นแอปจะไม่มี Noto Sans Thai และผลทดสอบแก้ข้อความไทย (ข้อ 3) จะไม่ตรงกับตัวที่ปล่อยจริง
อยากให้ค่าติดตัวไว้ใช้ `setx CRAFT_FONTS_DIR <path>` แล้วเปิด terminal ใหม่

**รันเพื่อทดสอบ (เร็วสุด ไม่ต้องสร้างตัวติดตั้ง):**
```powershell
cargo run --release -p pdfcraft -- "C:\path\file.pdf"
cargo run --release -p pdfcraft-cli -- text "C:\path\file.pdf" --page 1
# หรือ build ครั้งเดียวแล้วใช้ไฟล์ใน target\release\ (pdfcraft.exe, pdfcraft-cli.exe)
cargo build --release -p pdfcraft -p pdfcraft-cli
```

**สร้าง .msi เหมือนของจริง** (ไฟล์ออกที่ `dist\release\`):
```powershell
pwsh packaging/windows/package.ps1 -Arch x64
```
ไม่มีกุญแจเซ็นโค้ดก็ไม่เป็นไร สคริปต์จะข้ามการเซ็นและเตือนไว้เฉย ๆ

**รันเทสต์ฝั่ง Windows ชุดเดียวกับบน GitHub:**
```powershell
cargo test -p pdfcraft-ocr
cargo test -p pdfcraft-engine --test windows_ocr --test windows_fonts --test thai_edit_fallback --test thai_comments --test added_text_fonts
cargo test -p pdfcraft --bin pdfcraft single_instance
```
build ทีละ crate ตามที่ `CLAUDE.md` กำหนด อย่ารัน `--workspace` ทั้งหมด เพราะเครื่องจะค้าง

**เวลา pull โค้ดใหม่:** `git pull` แล้ว build ซ้ำ ระบบจะ build เฉพาะส่วนที่เปลี่ยน

## สิ่งที่ต้องทดสอบ

แต่ละข้อมีที่มา เช่น หมายเลข issue หรือชื่อการแก้ ไว้ให้รู้ว่ากำลังยืนยันอะไร

### 1. การพิมพ์ (สำคัญที่สุด)

ใช้เครื่องพิมพ์จริงในออฟฟิศ และให้ผู้ใช้ไปดูกระดาษทุกงาน

| # | ทำอะไร | ที่ควรได้ |
|---|---|---|
| 1.1 | พิมพ์ PDF ที่ใช้ฟอนต์ไทยฝังมา (TH Sarabun / Angsana) | ตัวอักษรไม่เพี้ยน ไม่สลับตัว (#3132: เปลี่ยนชื่อฟอนต์ที่ฝังในสำเนาที่ส่งพิมพ์) |
| 1.2 | พิมพ์เอกสารสแกนความละเอียดสูง (300 dpi เต็มหน้า) | ภาพคมเท่าต้นฉบับ ไม่เบลอ (#5131: วาดรูปใหญ่เป็นชิ้น ๆ) |
| 1.3 | หน้าต่าง Print ▸ Paper ▸ **F4 (210 x 330 mm)** แล้วพิมพ์ลงกระดาษ F4 | ขนาดถูก ไม่ถูกย่อ (#4777) |
| 1.4 | Two-sided: Printer default และ Long edge | ได้สองหน้าตามที่ตั้ง (#5130) |
| 1.5 | กดพิมพ์ปกติ | งานออกจริง ไม่ใช่กดแล้วเงียบ (เดิมเจอ error 0x80070005 บางเครื่อง) |
| 1.6 | Print in grayscale และ Advanced ▸ Print as image | ออกเป็นขาวดำ (#5806 ได้มาบางส่วน ดูหัวข้อข้อจำกัด) |
| 1.7 | ตั้งค่า Two-sided, grayscale, collate แล้วปิดแอป เปิดใหม่ แล้วเปิดหน้าต่าง Print | ค่าที่ตั้งยังอยู่ ส่วน copies, ช่วงหน้า และแนวกระดาษกลับเป็นค่าเริ่มต้น (#2001) |

### 2. ลายเซ็นดิจิทัล

- เปิด PDF ที่ออฟฟิศเซ็นด้วยใบรับรองจริง (ให้ผู้ใช้เลือกไฟล์ให้) แผง Signatures ต้องขึ้น **Valid** และเชื่อ Thailand National Root CA
- เปิดสำเนาของไฟล์นั้น เอา field ในฟอร์มออกหนึ่งตัว แล้ว save แผง Signatures ต้องขึ้นว่ามีการแก้ไขหลังเซ็น และลายเซ็น**ไม่** Valid (#6013, #6757)

### 3. แก้ข้อความไทย

**เอกสารราชการจริง:** ดาวน์โหลดคู่มือวิธีกรอก ภ.ง.ด.91 จากกรมสรรพากร
`https://www.rd.go.th/fileadmin/tax_pdf/pit/Ins91_111262.pdf`

| # | ทำอะไร | ที่ควรได้ |
|---|---|---|
| 3.1 | `pdfcraft-cli text Ins91_111262.pdf --page 1` | ได้ "สำหรับ" และ "ชำระ" **ไม่มี "�"** (ทั้งเอกสารเหลือไม่เกินราว 2 ตัว จากเดิม 573) |
| 3.2 | ในแอป: Edit a PDF ▸ แก้ปี "2562" ที่หัวกระดาษเป็น "2568" แล้ว save | ตัวเลขอยู่ที่เดิม ฟอนต์เดิม |
| 3.3 | แก้หัวเรื่อง "สำหรับผู้มีเงินได้…" เป็น "สำหรับผู้มีรายได้…" | วาดเป็น "สำหรับ" (**ไม่ใช่** "สํหรับ") และ copy ข้อความออกมาได้ถูก |
| 3.4 | แก้ย่อหน้าเนื้อหา (ฟอนต์ TH Sarabun PSK) โดยที่เครื่องติดตั้ง TH Sarabun PSK ไว้ | แก้ได้เลย ไม่ต้องโหลดฟอนต์เอง (บน Mac ทดสอบไม่ได้เพราะไม่มีฟอนต์นี้) |
| 3.5 | กล่องแก้ข้อความของย่อหน้าที่มี "ำ" | **ไม่มี "�"** ในกล่อง และ save ได้ |

**Statement สมมติ:** สร้างจาก HTML ด้านล่างด้วย Edge แบบ headless:
`msedge --headless --print-to-pdf=mock.pdf mock.html`
ใช้ฟอนต์ที่มีในเครื่อง เช่น Tahoma หรือ TH Sarabun New

```html
<!doctype html><html lang="th"><head><meta charset="utf-8"><style>
body{font-family:"TH Sarabun New",Tahoma;font-size:16pt} td{padding:3pt 8pt} .b{font-weight:bold}
</style></head><body>
<h2>ธนาคารทดสอบสมมติ จำกัด</h2><p style="color:#b00">ตัวอย่างสำหรับทดสอบโปรแกรมเท่านั้น — ไม่ใช่เอกสารจริง</p>
<table><tr><td>ชื่อบัญชี</td><td>นายสมมติ ทดสอบระบบ</td></tr>
<tr><td>08/10/68</td><td>ชำระค่าน้ำประปา</td><td>350.75</td></tr></table>
<p>ยอดคงเหลือ ณ วันที่ 31 ตุลาคม 2568 : <span class="b">35,134.25 บาท</span></p></body></html>
```

| # | ทำอะไร | ที่ควรได้ |
|---|---|---|
| 3.6 | แก้**ทีละบรรทัด**: ชื่อเป็น "นางสาวทดลอง แก้ไขข้อความ", รายการเป็น "ชำระค่าไฟฟ้าเดือนตุลาคม", ยอดเป็น "1,234.50" | ได้ทุกช่อง สระและวรรณยุกต์ถูกตำแหน่ง (เดิม error เรื่อง BIZ UDPGothic) |
| 3.7 | แก้ยอดตัวหนา "35,134.25 บาท" ทีละบรรทัด ให้เป็นเลขที่มี 9 เช่น "99,999.99 บาท" | ถ้าฟอนต์ไม่มีตัว 9 แอปจะแจ้งให้แก้ทั้งย่อหน้า (ตั้งใจให้เป็นแบบนี้ ไม่ใช่บัค) ข้อความต้องเขียนว่า BMU PDF ไม่ใช่ PdfCraft |

### 4. OCR ภาษาไทย (Tesseract ที่มากับ BMU PDF)

Windows ไม่มี OCR ภาษาไทยให้ติดตั้ง (`Language.OCR~~~th-TH` ไม่มีอยู่จริง, ตรวจแล้ว 27 พ.ย. 2026) BMU PDF จึงแนบ
`tesseract\tesseract.exe` มาเอง และข้อมูลภาษาไทยอยู่ที่ `models\tha.traineddata` ไม่ต้องติดตั้งอะไรเพิ่มในเครื่อง

| # | ทำอะไร | ที่ควรได้ |
|---|---|---|
| 4.1 | Scan & OCR ▸ Recognize text ▸ Document language | มี "ไทย" ให้เลือก (ถ้า UI เป็นภาษาไทยจะเลือกไว้ให้แล้ว) |
| 4.2 | OCR เอกสารสแกนภาษาไทยจากเครื่องถ่ายเอกสาร 2–3 ไฟล์ | ค้นหาคำที่มี "ำ" เช่น "จำนวน" เจอ, copy ออกมาเป็นภาษาไทยถูกต้อง |
| 4.3 | `pdfcraft-cli run ocr_status` | `th` อยู่ในรายการ engine เป็น `tesseract` |

ข้อจำกัด: คำที่มีสระล่าง+วรรณยุกต์ซ้อนกันแน่น ๆ (เช่น "ผู้", "น้ำ") อาจอ่านผิดบ้าง ขึ้นกับฟอนต์และความคมของสแกน

### 5. เปิดไฟล์และหน้าต่าง

| # | ทำอะไร | ที่ควรได้ |
|---|---|---|
| 5.1 | เปิดเอกสารสแกนจากเครื่องถ่ายเอกสารของออฟฟิศ 2–3 ไฟล์ | ไม่มีหน้าขาว (แก้ JBIG2 แล้ว) |
| 5.2 | ลากแท็บออกจากแถบแท็บ แล้วลากกลับไปรวมกับอีกหน้าต่าง | แยกหน้าต่างและรวมแท็บได้ |
| 5.3 | ปุ่มหมุน ⟳ บนแถบขวา ▸ save ▸ ปิดแล้วเปิดใหม่ | หน้ายังหมุนอยู่ |
| 5.4 | pin ไอคอนไว้ที่ taskbar | ไอคอนเป็นสีส้มของ BMU และคมชัด |
| 5.5 | เปิดแอปตอนที่ตั้งตัวแปร `OPENSSL_ia32cap=~0x200000200000000` ไว้ | แอปเปิดได้ปกติ (#2916) |

### 6. ไฟล์ Office (ต้องติดตั้ง LibreOffice)

- File ▸ Open ไฟล์ `.docx`, `.xlsx`, `.pptx` ต้องได้เป็น PDF ใหม่ที่ยังไม่ได้ save
- ถ้าเอา LibreOffice ออกแล้วเปิดไฟล์ .docx แอปต้องบอกว่าต้องติดตั้ง LibreOffice
- Combine และ Insert Pages ยังไม่รับไฟล์ Office (ตั้งใจให้เป็นแบบนี้)

### 7. อัปเดตจาก NAS

- Help ▸ Check for updates: ต้องตอบได้ โดยไม่ error หรือค้าง
- ห้ามปล่อยรุ่นทดสอบนี้ขึ้น NAS (ดูหัวข้อกติกา)

## ข้อจำกัดที่รู้อยู่แล้ว (ไม่ต้องรายงานเป็นบัคใหม่)

- ฟอนต์ไทยแบบเก่า (TF Pimpakarn): พอพิมพ์ข้อความใหม่ วรรณยุกต์บางตัวลอยสูงกว่าต้นฉบับนิดหน่อย เช่นไม้โทใน "ได้"
- แก้ทั้งย่อหน้าในเอกสารราชการต้องมีฟอนต์ตัวเต็มในเครื่อง หรือเลือก Noto Sans Thai เอง
- ตัวเลขที่แก้แล้วชิดซ้าย ต้องเลือก align right เอง
- "Load font" ยังไม่รับไฟล์ `.ttc`
- พิมพ์ขาวดำแบบเวกเตอร์บนไดรเวอร์ที่ไม่มีตัวเลือกขาวดำ ยังถูกปฏิเสธ ต้องใช้ Print as image แทน
- ลากเลือกข้อความข้ามหน้ายังทำไม่ได้

## รายงานผล

ตอบผู้ใช้เป็นตารางสั้น ๆ: หมายเลขข้อ | ผ่าน / ไม่ผ่าน / ข้าม | สิ่งที่เห็นจริง (ถ้าไม่ผ่าน ให้ใส่ข้อความ error เต็ม และรูปหน้าจอ)
บอกรุ่นที่ทดสอบ (Help ▸ About หรือชื่อไฟล์ MSI), รุ่นของ Windows, ยี่ห้อและรุ่นเครื่องพิมพ์ ถ้าทุกข้อผ่าน ให้บอกผู้ใช้ว่าพร้อมปล่อยผ่าน NAS ได้
แต่**อย่าปล่อยเอง**
