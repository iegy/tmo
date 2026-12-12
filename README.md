# TMO — بديل مفتوح المصدر للـ PDF

<div dir="rtl">

**TMO** (`.tmo`) صيغة مستندات مفتوحة هدفها تحل محل PDF في المستندات النهائية اللي بنتبادلها:
عقود، تقارير، فواتير، كتب، أبحاث.

الاسم: **T** = Text، و **MO** = محمد، مؤسس المشروع **محمد حسين** ([iegy.net](https://iegy.net)).

## ليه TMO؟

| مشكلة PDF | الحل في TMO |
|---|---|
| نسخ النص العربي بيطلع حروف مقطعة أو معكوسة | النص الحقيقي محفوظ بترتيبه الصحيح، فالنسخ والبحث شغالين لأي لغة |
| ممكن يكون جواه JavaScript وكود خبيث | مفيش أي كود قابل للتنفيذ، نهائياً |
| تعديله صعب جداً | بنية المستند محفوظة كاملة (عناوين، فقرات، جداول) |
| مش مريح على الموبايل | طبقتين في ملف واحد: شكل ثابت زي PDF، ونص بيترتب على مقاس الشاشة |
| بنية المستند لقارئات الشاشة اختيارية ونادراً ما بتتحط | بنية المستند إجبارية |
| مواصفاته حوالي 1000 صفحة | مواصفات قصيرة وواضحة |
| التوقيع والتعديلات معقدين | توقيع Ed25519 حديث، وتعديلات بتتضاف في آخر الملف فتحافظ على صحة التوقيع |
| لو سبت PDF تخاف تتحبس في صيغة جديدة | أي ملف .tmo يتحول لـ PDF من غير ما يتغير شكله |

## حالة المشروع

- [x] **المرحلة 0:** مسودة المواصفات v0.1 ([`spec/tmo-spec-v0.1.md`](spec/tmo-spec-v0.1.md))، ومكتبة `tmo-core` لقراءة وكتابة الملفات والتحقق منها، وأداة `tmo`
- [x] **المرحلة 1:** محرك النصوص `tmo-text`: تشكيل الحروف العربية، العربي والإنجليزي والأرقام في نفس السطر، تقسيم السطور، وربط كل حرف مرسوم بمكانه في النص
- [x] **المرحلة 2:** تقسيم الصفحات (`tmo-layout`)، ودمج الخطوط بالحروف المستخدمة بس، ورسم الصفحات من الملف لوحده (`tmo-render`)، والتحويل من Markdown (`tmo-convert`)
- [x] **المرحلة 3:** عارض للمتصفح ([`viewer/`](viewer/))، والتحويل لـ PDF بنفس الشكل والنص الحقيقي (`tmo-pdf`)
- [x] **المرحلة 4:** التوقيع الرقمي والتشفير (`tmo-sign`)

**أول نسخة شغالة:** ملف Markdown عربي ([`examples/report-ar.md`](examples/report-ar.md)) اتحول لملف [`examples/report-ar.tmo`](examples/report-ar.tmo) من صفحتين، حجمه **29 KB بالخط المدمج**. الصفحات دي مرسومة من الملف لوحده، من غير أي خط من على الجهاز:

<p align="center">
  <img src="docs/images/report-ar-page-1.png" alt="الصفحة الأولى من تقرير TMO: عناوين وقوائم وجدول بالعربي" width="400">
  <img src="docs/images/report-ar-page-2.png" alt="الصفحة الثانية: اقتباس وكود ونص مختلط عربي وإنجليزي" width="400">
</p>

محرك النصوص لوحده:

<p align="center">
  <img src="docs/images/text-engine-arabic.svg" alt="فقرة عربية فيها English وأرقام، مرسومة بمحرك TMO" width="400">
  <img src="docs/images/text-engine-english.svg" alt="English paragraph with an Arabic phrase, drawn by the TMO text engine" width="400">
</p>

**العارض في المتصفح ([iegy.net/Mega](https://iegy.net/Mega/)):** بيفتح ملف .tmo جوه المتصفح بالكامل (WebAssembly)، من غير ما يرفعه لأي مكان. بيتأكد من سلامة كل جزء في الملف قبل ما يعرضه، والنص قابل للتحديد والنسخ والبحث بالعربي صح، حتى لو الكلمة فيها تشكيل:

<p align="center">
  <img src="docs/images/viewer.png" alt="عارض TMO في المتصفح: صفحة عربية، ونتائج بحث متعلّمة على الكلمات، ولوحة بتقول إن الملف سليم" width="820">
</p>

**التحويل لـ PDF:** أي ملف .tmo بيتحول لـ PDF بنفس الشكل بالظبط ([`examples/report-ar.pdf`](examples/report-ar.pdf))، من سطر الأوامر أو من زرار "تنزيل PDF" في العارض. والفرق عن أي PDF عربي عادي إن النص بيتنسخ صح: جربناه بمحرك Chrome (PDFium) وبـ poppler، والنص العربي بيطلع بترتيبه الصحيح ومعاه الإنجليزي والأرقام. وكمان الـ PDF:
- **Tagged**: فيه العناوين والفقرات والقوائم والجداول، عشان قارئات الشاشة.
- فيه فهرس جانبي (bookmarks) من العناوين.
- **شايل ملف الـ .tmo الأصلي جواه كمرفق**، فتقدر ترجع له في أي وقت.

**التوقيع والتشفير:**
- **التوقيع (Ed25519):** التوقيع بيتضاف كمراجعة جديدة في آخر الملف، فالبايتات اللي اتوقّعت مبتتغيرش، وأكتر من حد يقدر يوقّع ورا بعض. والعارض بيفرّق بين 3 حالات PDF بيخلطهم كتير: **موقّع وسليم**، و**التوقيع صحيح بس الملف اتعدّل بعده** (وبيقولك إيه اللي اتغير)، و**توقيع غير صالح**. وبيعرض بصمة المفتاح، لأن اسم الموقّع أي حد يقدر يكتبه.
- **التشفير بكلمة سر:** AES-256-GCM، والمفتاح بيتولّد من كلمة السر بـ Argon2id. كل جزء مربوط بنوعه ورقمه وحجمه، فمحدش يقدر يبدّل الأجزاء أو يضيف أو يشيل جزء من غير كلمة السر. والعارض بيفك التشفير جوه المتصفح، وكلمة السر مبتخرجش من الجهاز.
- التوقيع على ملف مشفّر يتحقق منه أي حد من غير كلمة السر.
- جرّبهم: [`examples/report-ar-signed.tmo`](examples/report-ar-signed.tmo) (موقّع) و[`examples/report-ar-locked.tmo`](examples/report-ar-locked.tmo) (مشفّر وموقّع، كلمة السر `tmo-2026`). التوقيع على الملفين ده مثال للتجربة، ومفتاحه اتمسح.

الخطة الكاملة في [`ROADMAP.md`](ROADMAP.md).

</div>

## Quick start

```bash
cargo build --release
./target/release/tmo sample demo.tmo     # write an Arabic/English sample document
./target/release/tmo validate demo.tmo   # verify all checksums and document rules
./target/release/tmo text demo.tmo       # print the text, in logical order
./target/release/tmo inspect demo.tmo    # show revisions and chunks

# Markdown -> fixed .tmo with an embedded font subset, then view it
./target/release/tmo build examples/report-ar.md \
    --font crates/tmo-text/tests/fonts/NotoNaskhArabic-Regular.ttf -o report.tmo
./target/release/tmo render report.tmo -o report.html          # all pages
./target/release/tmo render report.tmo -o page1.svg --page 1   # one page
./target/release/tmo convert report.tmo -o report.pdf          # tagged PDF, same look, real text

# Sign and verify (Ed25519); encrypt with a password (AES-256-GCM + Argon2id)
./target/release/tmo keygen -o me.key                  # me.key (private) + me.key.pub
./target/release/tmo sign report.tmo --key me.key --name "Mohammed Hussein"
./target/release/tmo verify report.tmo --key me.key.pub
./target/release/tmo encrypt report.tmo -o locked.tmo  # asks for a password
./target/release/tmo decrypt locked.tmo -o open.tmo

# The web viewer (needs the wasm32 target and wasm-bindgen-cli, see viewer/build.sh)
./viewer/build.sh && python3 -m http.server -d viewer 8000   # open http://localhost:8000

# Shape a paragraph with the text engine and write an SVG preview
./target/release/tmo shape --font crates/tmo-text/tests/fonts/NotoNaskhArabic-Regular.ttf \
    --size 20 --width 260 --svg preview.svg "مرحبا بالعالم، Hello 2026"
cargo test                               # run the test suite
```

## Repository layout

```
spec/              The TMO format specification (CC BY 4.0)
crates/tmo-core/   Container read/write/verify, document model (Apache-2.0)
crates/tmo-text/   Text engine: shaping, bidi, line breaking, fallback
crates/tmo-layout/ Pagination into fixed pages, font subsetting
crates/tmo-render/ Draws fixed pages from the file alone (SVG/HTML), text layer, outline
crates/tmo-convert/ Markdown to TMO
crates/tmo-cli/    The `tmo` command-line tool
crates/tmo-pdf/    PDF export: same look, real text, tagged, original attached
crates/tmo-sign/   Signatures (Ed25519) and password encryption (AES-256-GCM, Argon2id)
crates/tmo-wasm/   WebAssembly bindings used by the web viewer
viewer/            The web viewer (static HTML/CSS/JS, no build step besides the wasm)
examples/          Sample documents
```

Planned: import from PDF and DOCX, public-key encryption, a desktop viewer.

## Author

**Mohammed Hussein** (محمد حسين): [iegy.net](https://iegy.net) · [github.com/iegy](https://github.com/iegy)

## License

Copyright © 2026 Mohammed Hussein (محمد حسين), [iegy.net](https://iegy.net).

- Code: [Apache License 2.0](LICENSE). See [`NOTICE`](NOTICE).
- Specification: [CC BY 4.0](spec/LICENSE.md). Anyone may implement the format.

حقوق المشروع محفوظة لمحمد حسين. الرخصة بتسمح لأي حد يستخدم الكود ويعدّل فيه، بشرط إنه يحافظ على اسم صاحب المشروع وملف `NOTICE` وسطور الحقوق اللي في أول كل ملف. واسم "TMO" مش داخل في الرخصة.
