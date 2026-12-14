<p align="center"><img src="assets/logo.svg" alt="شعار TMO" width="140"></p>

# TMO — بديل مفتوح المصدر للـ PDF

[![أحدث إصدار](https://img.shields.io/github/v/release/iegy/tmo?label=%D8%A3%D8%AD%D8%AF%D8%AB%20%D8%A5%D8%B5%D8%AF%D8%A7%D8%B1&color=023A46)](https://github.com/iegy/tmo/releases/latest)
[![التنزيلات](https://img.shields.io/github/downloads/iegy/tmo/total?label=%D8%A7%D9%84%D8%AA%D9%86%D8%B2%D9%8A%D9%84%D8%A7%D8%AA&color=023A46)](https://github.com/iegy/tmo/releases)
[![CI](https://github.com/iegy/tmo/actions/workflows/ci.yml/badge.svg)](https://github.com/iegy/tmo/actions/workflows/ci.yml)
[![الموقع](https://img.shields.io/badge/%D8%A7%D9%84%D9%85%D9%88%D9%82%D8%B9-iegy.net%2Ftmo-087A57)](https://iegy.net/tmo/)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Spec](https://img.shields.io/badge/spec-CC%20BY%204.0-lightgrey)](spec/LICENSE.md)

**[الموقع](https://iegy.net/tmo/)** · **[اكتب مستند](https://iegy.net/tmo/create.html)** · **[افتح ملف](https://iegy.net/tmo/view.html)** · **[نزّل الأداة](https://github.com/iegy/tmo/releases/latest)** · **[دليل الاستخدام](https://iegy.net/tmo/guide.html)** · **[المواصفات](spec/tmo-spec-v1.0.md)** · **[English](README.en.md)**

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
- [x] **المرحلة 5:** الاستيراد. ✅ من Word ‏(DOCX)، ✅ الصور (PNG وJPEG وWebP)، ✅ من PDF (أفضل محاولة)، ✅ من HTML، ✅ حواشي سفلية، ✅ رسم متجه (SVG)، ✅ معادلات، ✅ فهرس وروابط داخلية، ✅ تعليقات ومرفقات، ✅ ألوان CMYK للطباعة، ✅ استمارات تتعبّى (من غير أي سكربت)
- [x] **المرحلة 6:** الانتشار. ✅ TMO Studio: محرر مرئي بالعربي، وتطبيق لسطح المكتب ([`desktop/`](desktop/)) بيفتح ملفات .tmo؛ ✅ مكتبة JavaScript ومكتبة Python، ✅ ملفات اختبار التوافق ([`conformance/`](conformance/)، ١٠٤ ملف)، ✅ مواصفات v1.0 النهائية ([`spec/tmo-spec-v1.0.md`](spec/tmo-spec-v1.0.md))

## إزاي تعمل ملف .tmo؟

**من المتصفح، من غير ما تثبّت حاجة:** افتح [iegy.net/tmo/create.html](https://iegy.net/tmo/create.html)، واكتب مستندك، أو دوس «فتح ملف» وافتح ملف .tmo أو Word أو PDF أو صفحة HTML عندك وعدّله، وضيف صور بزرار «صورة» أو بالسحب أو اللصق. هتشوف الصفحات وهي بتتكوّن جنبك وأنت بتكتب، وبعدها تنزّله `.tmo` أو PDF، أو نسخة مقفولة بكلمة سر. كل ده بيحصل جوه المتصفح، والنص مبيترفعش لأي مكان.

**من سطر الأوامر:** نزّل أداة `tmo` الجاهزة لجهازك (ويندوز، ماك، لينكس) من [صفحة الإصدارات](https://github.com/iegy/tmo/releases/latest)، وبعدين:

```
tmo build مستند.md -o مستند.tmo
tmo build تقرير.docx -o تقرير.tmo
tmo build تقرير.pdf -o تقرير.tmo
tmo build صفحة.html -o صفحة.tmo
```

ومقاس الورق بـ `--paper`: ‏`a3` و`a4` و`a5` و`b5` و`letter` و`legal`، وللورق بالعرض زوّد `-landscape` (مثلًا `--paper a4-landscape`).

**الطباعة:** زرار «طباعة» في العارض وصفحة الكتابة (أو Ctrl+P) بيطبع كل صفحة بمقاسها الحقيقي وألوانها، من غير هوامش أو عناوين يضيفها المتصفح، والخطوط حادة لأنها رسوم متجهة. وعلى الكمبيوتر في Chrome وEdge، الزرار بيبعت للطابعة الخطوط الحقيقية للمستند، فالورق بيطلع بنفس حدّة أحسن PDF. ولو اخترت «حفظ كـ PDF» من نافذة الطباعة، النص بيفضل قابل للبحث والنسخ. وملف PDF اللي TMO بيصدّره بيطلب من الطابعة المقاس الفعلي من غير تصغير.

الخط العربي مدمج في الأداة. ولو عندك Rust تقدر تثبّتها كده: `cargo install --git https://github.com/iegy/tmo tmo-cli`.

**من برنامجك:** مكتبة لـ JavaScript ‏([`packages/js`](packages/js)، لـ Node.js والمتصفح) ومكتبة لـ Python ‏([`packages/python`](packages/python))، بنفس كود الأداة: فتح الملف والتحقق منه ومن توقيعاته، والنص والصفحات، والتحويل لـ PDF، والإنشاء من Markdown، والتوقيع والقفل بكلمة سر، والاستيراد من Word وPDF وHTML.

```
npm install @iegy/tmo
pip install tmo-format
```

```python
import tmo
doc = tmo.open("تقرير.tmo")
print(doc.title, doc.signatures, doc.text)
doc.save_pdf("تقرير.pdf")
```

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

**العارض في المتصفح ([iegy.net/tmo/view.html](https://iegy.net/tmo/view.html)):** بيفتح ملف .tmo جوه المتصفح بالكامل (WebAssembly)، من غير ما يرفعه لأي مكان. بيتأكد من سلامة كل جزء في الملف قبل ما يعرضه، والنص قابل للتحديد والنسخ والبحث بالعربي صح، حتى لو الكلمة فيها تشكيل:

<p align="center">
  <img src="docs/images/viewer.png" alt="عارض TMO في المتصفح: صفحة عربية، ونتائج بحث متعلّمة على الكلمات، ولوحة بتقول إن الملف سليم" width="820">
</p>

**وضع القراءة:** زرار «وضع القراءة» في العارض بيعرض نفس المستند كنص مرن على عرض الشاشة، بخط نسخ مريح وحجم بتكبّره وتصغّره، فمش محتاج تكبّر وتسحب الصفحة على الموبايل. والموبايل بيفتح عليه لوحده، والبحث والفهرس شغالين فيه. والملفات اللي معمولة من غير صفحات ثابتة بتتعرض بيه على طول.

**التعديل:** زرار «تعديل» في العارض بيفتح المستند في صفحة الكتابة، وتقدر كمان تفتح أي ملف .tmo من «فتح ملف» هناك. ولو الملف مقفول بكلمة سر بتكتبها وهو بيتفتح جوه متصفحك. والتعديل بيعمل مستند جديد، فالتوقيعات القديمة مبتتنقلش له، والصفحة بتقولك كده.

**تطبيق على جهازك:** تقدر تثبّت الموقع كتطبيق من المتصفح (زرار «ثبّت التطبيق» في الصفحة الرئيسية، أو «تثبيت» في قايمة Chrome وEdge). بعد التثبيت، ملفات .tmo بتتفتح بيه من جهازك على طول، وبيشتغل من غير إنترنت.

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

# Markdown, HTML, Word or PDF -> fixed .tmo with an embedded font subset (Noto Naskh
# Arabic is built in; --font adds your own fonts in front of it), then view it.
# Pictures come along: from the .docx, from data: addresses in an HTML page,
# or files a Markdown or HTML file names in its own folder
# (![description](picture.png), <img src="picture.png">).
./target/release/tmo build examples/report-ar.md -o report.tmo
./target/release/tmo build notes.md --paper a5-landscape -o notes.tmo   # a3 a4 a5 b5 letter legal
./target/release/tmo build some-report.docx -o some-report.tmo
# A PDF exported from TMO gives back the original .tmo it carries
# (--rebuild reads the pages instead); any other PDF is rebuilt from its
# pages: headings, paragraphs, lists, tables and pictures, best effort.
./target/release/tmo build some-report.pdf -o some-report.tmo
./target/release/tmo build saved-page.html -o saved-page.tmo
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
./target/release/tmo shape --font fonts/NotoNaskhArabic-Regular.ttf \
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
crates/tmo-convert/ Markdown, HTML, Word (.docx) and PDF to TMO, TMO content to Markdown
crates/tmo-cli/    The `tmo` command-line tool
crates/tmo-pdf/    PDF export: same look, real text, tagged, original attached
crates/tmo-sign/   Signatures (Ed25519) and password encryption (AES-256-GCM, Argon2id)
crates/tmo-wasm/   The library behind the viewer and both packages (WebAssembly bindings)
packages/js/       The JavaScript package (Node.js, browsers, bundlers)
packages/python/   The Python package (PyO3)
conformance/       Conformance files, their manifest, and the tool that writes and checks them
viewer/            The web viewer and create page (static HTML/CSS/JS, no build step besides the wasm)
fonts/             Noto Naskh Arabic (OFL): the built-in font
examples/          Sample documents
```

Planned: public-key encryption, certificate chains and trusted timestamps
for signatures.

## Author

**Mohammed Hussein** (محمد حسين): [iegy.net](https://iegy.net) · [github.com/iegy](https://github.com/iegy)

## License

Copyright © 2026 Mohammed Hussein (محمد حسين), [iegy.net](https://iegy.net).

- Code: [Apache License 2.0](LICENSE). See [`NOTICE`](NOTICE).
- Specification: [CC BY 4.0](spec/LICENSE.md). Anyone may implement the format.

حقوق المشروع محفوظة لمحمد حسين. الرخصة بتسمح لأي حد يستخدم الكود ويعدّل فيه، بشرط إنه يحافظ على اسم صاحب المشروع وملف `NOTICE` وسطور الحقوق اللي في أول كل ملف. واسم "TMO" مش داخل في الرخصة.
