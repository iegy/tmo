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
- [ ] **المرحلة 2:** التخطيط وتقسيم الصفحات، ودمج الخطوط في الملف

مثال من محرك النصوص (الصورة مرسومة بالكامل من مخرجات المحرك):

<p align="center">
  <img src="docs/images/text-engine-arabic.svg" alt="فقرة عربية فيها English وأرقام، مرسومة بمحرك TMO" width="420">
  <img src="docs/images/text-engine-english.svg" alt="English paragraph with an Arabic phrase, drawn by the TMO text engine" width="420">
</p>

الخطة الكاملة في [`ROADMAP.md`](ROADMAP.md).

</div>

## Quick start

```bash
cargo build --release
./target/release/tmo sample demo.tmo     # write an Arabic/English sample document
./target/release/tmo validate demo.tmo   # verify all checksums and document rules
./target/release/tmo text demo.tmo       # print the text, in logical order
./target/release/tmo inspect demo.tmo    # show revisions and chunks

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
crates/tmo-cli/    The `tmo` command-line tool
```

Planned crates: `tmo-layout`
(pagination), `tmo-render`, `tmo-sign`, `tmo-convert` (Markdown/DOCX/HTML to
TMO, TMO to PDF), `tmo-viewer` (web via WASM, and desktop).

## Author

**Mohammed Hussein** (محمد حسين): [iegy.net](https://iegy.net) · [github.com/iegy](https://github.com/iegy)

## License

- Code: [Apache License 2.0](LICENSE), Copyright 2026 Mohammed Hussein
- Specification: [CC BY 4.0](spec/LICENSE.md). Anyone may implement the format.
