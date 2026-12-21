<!--
Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
SPDX-License-Identifier: Apache-2.0
-->

# Changelog

Each version's section is also its release notes on GitHub.

## v1.0.3

<div dir="rtl">

- **المحرر بقى سريع:** في المستندات الطويلة المحرر كان بيعلّق بعد كل وقفة في الكتابة (مستند 98 صفحة: 9 ثواني على الكمبيوتر، وعلى أندرويد الصفحة كانت بتموت). دلوقتي الصفحات بتتجهّز في الخلفية وبيترسم بس اللي على الشاشة، فالكتابة مابتقفش خالص.
- **المستندات:** كل اللي بتكتبه بيتحفظ في المتصفح، وزرار «المستندات» بيعمل مستند جديد أو يفتح واحد قديم. فتح ملف مابقاش يمسح المستند اللي كنت فيه.
- **الحفظ زي Word:** أول مرة «حفظ» بيسألك المكان، وبعدها بيحفظ في نفس الملف، ومعاه «حفظ باسم…». ده في التطبيق وفي Chrome وEdge على الكمبيوتر؛ في المتصفحات التانية الحفظ بينزّل نسخة زي الأول.
- **عدد الكلمات** في شريط الحالة، وعدد الكلمات المحددة.
- **الكتابة على الموبايل:** خيارات الملف بقت في قايمة، والكتابة بتبدأ تحت الشريط على طول.

</div>

The editor no longer stalls on long documents: pages are set in the
background and only those on screen are drawn. Everything written in the
editor is kept in the browser, with a Documents list to start a new
document or open an earlier one. Save asks where the first time and then
saves into the same file (the app, and Chrome and Edge on a computer), with
Save as… beside it. The status line counts words, and on a phone the file
options fold into a menu so writing starts right under the top bar.

## v1.0.2

<div dir="rtl">

- **TMO Studio على أندرويد:** نفس العارض والمحرر كتطبيق أندرويد (`TMO-Studio-…-android.apk` مع كل إصدار). بيفتح ملفات `.tmo` من مدير الملفات أو من "مشاركة"، وبيحفظ من شاشة الحفظ بتاعة أندرويد، ومن غير إنترنت.
- **العارض على الموبايل:** بعد فتح مستند على شاشة موبايل، الصفحة كلها كانت بتتزق لجنب وحتة منها تختفي، بسبب شريط الأدوات اللي كان أعرض من الشاشة. دلوقتي خانة البحث بتصغر على قد المساحة، وسطور الكود الطويلة بتتلف.

</div>

TMO Studio for Android: the same viewer and editor as an Android app
(`TMO-Studio-…-android.apk` with each release). It opens `.tmo` files from a
file manager or from Share, saves through Android's save screen, and works
offline. On a phone, the viewer no longer slides sideways after a document
opens: the toolbar fits the screen and long lines of code wrap.

## v1.0.1

<div dir="rtl">

- **المرفق اللي بتمسحه بيتمسح بجد:** `tmo detach` كان بيشيل الملف في مراجعة جديدة والمراجعة القديمة فاضلة فيها نسخته، فأي حد يقدر يطلّعها. دلوقتي الملف بيتكتب من غير المراجعات القديمة. ولو المستند موقّع، الأداة بتسألك تختار: `--purge` يمسح القديم والتوقيعات معاه، أو `--keep-history` يحافظ على التوقيعات والملف يفضل قابل للاسترجاع.
- **الـ PDF مبقاش بيشيل تاريخ المستند:** الملف الأصلي اللي جوه الـ PDF المصدَّر بقى آخر نسخة بس، فأي مرفق أو إجابة أو تعليق اتشال قبل كده مبيروحش مع الـ PDF. المستند الموقّع بس هو اللي بيتحط كامل، علشان توقيعاته تفضل تتأكد.
- **إجابات الـ PDF مبقتش بتضيع:** لو استمارة اتصدّرت PDF واتملت في Acrobat أو أي قارئ، استيرادها في المحرر أو بـ `tmo build` بيرجّع الأصل ومعاه الإجابات اللي اتكتبت في الـ PDF (كمراجعة جديدة، فالتوقيعات القديمة بتفضل تتأكد).
- **الاستمارة المقفولة بكلمة سر بتتحفظ:** في العارض، حفظ استمارة مقفولة بعد تعبئتها كان بيفشل. دلوقتي بيتحفظ نسخة معبّأة مقفولة بنفس كلمة السر وبنفس قوة القفل، وتنزيلها PDF بالإجابات بقى شغال.

</div>

Fixes from an outside review: removing an attached file really removes it
(`tmo detach` rewrites the file without the earlier revisions, and asks a
signed document's owner to choose `--purge` or `--keep-history`); an
exported PDF carries only the latest revision of an unsigned document;
answers filled into a PDF exported from TMO come back when it is imported;
and a password-locked form can be saved, locked again with the same
password.

## v1.0.0

<div dir="rtl">

- **تحكم كامل في الصور:** اضغط على أي صورة في المحرر يظهر حواليها إطار: اسحب ركن علشان تكبّرها أو تصغّرها، واسحب الدايرة اللي فوقها علشان تلفّها. وفي لوحة الصورة: العرض بالسنتيمتر أو ربع/نص/كامل السطر، واللف بالدرجة أو ربع لفة، والوصف، والتعليق، والمسح.
- **أمام النص أو خلفه:** الصورة تقدر تبقى مع النص (زي الأول)، أو فوق الكلام، أو تحته زي العلامة المائية أو الختم. والصورة اللي أمام النص أو خلفه بتسحبها على الصفحة اللي جنب المحرر لأي مكان.
- **أدوات الجدول:** أول ما تقف في جدول يظهر فوقه شريط: صف فوق أو تحت، عمود يمين أو شمال، دمج الخانات (حدّدها بالسحب عليها) وفصلها، التظليل، مكان الكلام في الخانة (فوق، في النص، تحت)، صف العناوين، الحدود (عادية، سميكة، من غير خطوط)، وأعمدة متساوية، ومسح صف أو عمود أو الجدول كله. وتقدر تسحب حافة أي عمود علشان تغيّر عرضه، وTab بينقلك للخانة اللي بعدها ويزوّد صف في الآخر.
- **قايمة «إدراج»:** حاشية (رقمها بيظهر مكان المؤشر وكلامها تحت الصفحة، والأرقام بتترتب لوحدها، ولو مسحت الرقم الحاشية بتتمسح)، وفهرس محتويات بيتعمل لوحده من العناوين، ومعادلة مع لوحة رموز (² √ π ∑ ≤ …)، وحقل استمارة (سطر، كذا سطر، اختيار من قائمة، مربع صح). ودبل كليك على أي حاجة منهم (أو على رقم الحاشية) بيفتحها للتعديل.
- **بحث واستبدال (Ctrl+F):** بيلوّن كل الأماكن، وEnter بينقلك من واحد للتاني، واستبدال واحد أو الكل مرة واحدة. والبحث بيتجاهل التشكيل والفرق بين أ وإ وآ وا، وة وه، وى وي (وتقدر تقفل الاختيار ده)، وفيه اختيار «كلمة كاملة».
- **تعليقات القرّاء مبقتش بتضيع:** لو عدّلت في فقرة عليها تعليق أو تظليل، التعليق بيفضل على نفس الكلام حتى لو كتبت قبله أو بعده. بيتشال بس لو الكلام اللي عليه نفسه اتمسح.
- **التراجع بقى بيرجّع كل حاجة:** Ctrl+Z وزرار التراجع بيرجّعوا أي تغيير، مش الكتابة بس: الصور، والجداول، والمسافات، والتنسيق.
- **المواصفات بقت نهائية (1.0):** صيغة الملف اتثبّتت، وأي ملف بيتعمل دلوقتي بيتكتب بالإصدار 1.0، وأي قارئ للإصدار 1.0 هيفتحه بنفس الشكل.
- الصور الملفوفة واللي قدام النص أو وراه بتطلع زي ما هي في PDF وفي الطباعة، وملفات Word اللي فيها صور ملفوفة أو عائمة بتتفتح بنفس الشكل.
- **الواجهة بالإنجليزي كمان:** الصفحة الرئيسية والعارض والمحرر بقوا باللغتين، وزرار بيبدّل بينهم واختيارك بيتفتكر. وفي README بالإنجليزي.
- **دليل الاستخدام:** دليل كامل بالعربي والإنجليزي بالصور، من أول مستند لحد التوقيع والاستمارات وأداة `tmo`.
- مكتبة JavaScript ‏(`@iegy/tmo`) ومكتبة Python ‏(`tmo-format`) جاهزين للنشر على npm وPyPI.

</div>

**TMO 1.0.** The format is final and this is the first stable release.
New since v0.6.0: full picture controls in the editor (resize, rotate, in
line with the text, in front of it or behind it, dragged anywhere), a table
bar, an Insert menu (footnotes, contents, equations, form fields), find and
replace that ignores diacritics and hamza forms, reader notes that follow
their words through edits, undo for every change, an English interface for
the home page, the viewer and the editor, and a user guide in Arabic and
English. A hand-run Publish workflow is ready to send `@iegy/tmo` to npm and
`tmo-format` to PyPI.

An `image` block may now have `rotate` (degrees), `wrap` (`inline`,
`front` or `behind`) and `position` (`[x, y]` in tu from the corner of the
text area) — spec §4.2. A picture in front of or behind the text takes no
room; layout draws it after or before the page's text. `LAYT` image items
gained `rotate`. The SVG renderer, the PDF writer and Word import (rotation,
`behindDoc`, `wrapNone` and margin-relative anchors) follow.

The create page has a table bar (`viewer/tables.js` keeps tables as a grid
of cells with their spans, so rows and columns can be added and removed
around merged cells) and its own undo history (`viewer/history.js`), which
covers changes made directly to the page as well as typing.

Notes kept from an opened document now follow their words: when a noted
block's text changes, a note on part of it moves to the same words in the
new text (nearest to where they were) and is dropped only when they are
gone (`tmo_wasm::reanchor`); a note on a whole block stays with the block.

The specification is final: `spec/tmo-spec-v1.0.md` (was `-rc2`). Writers
now write format version 1.0. Readers refuse an image `rotate` outside
0–359 and a `position` beyond ±2^30 tu; the conformance suite gained
`image-placement`, `image-rotate-out-of-range` and `image-wrap-unknown`
(104 files). A new test, `crates/tmo-wasm/tests/robust.rs`, changes one
value of every valid file thousands of ways and flips random bytes; every
result must be refused or drawn, as pages, text and PDF, without a crash.

## v0.6.0

<div dir="rtl">

- **المحرر بقى بيعدّل المستند نفسه:** صفحة الإنشاء مبقتش بتحوّل النص لـ Markdown وترجعه، فأي ملف ‎.tmo‎ تفتحه وتعدّله بيفضل فيه كل حاجة: إجابات الاستمارة، والملفات المرفقة، وتعليقات القرّاء وتظليلهم (إلا اللي على فقرة غيّرت كلامها)، والرسومات والمعادلات والحواشي وحقول الاستمارة (بتظهر كأجزاء ثابتة تقدر تمسحها أو تكتب قبلها وبعدها)، والخانات المدموجة والملوّنة، والمسافات، وإعداد الصفحة. ورسالة "الحاجات دي هتضيع" اختفت لأنها مبقتش بتضيع.
- **اختيار الخط:** نسخ، أو أميري، أو كوفي، أو سانس، للكلام المحدّد أو للفقرة كلها. الخط بيتحمّل أول مرة تستخدمه، والحروف اللي في المستند بس هي اللي بتتدمج في الملف.
- **المسافات زي Word:** زيادة وتقليل المسافة البادئة، والمسافة قبل الفقرة وبعدها، وبداية السطر الأول.
- **فاصل صفحة** من الشريط: اللي بعده يبدأ في صفحة جديدة. والخط الفاصل بقى بيتحفظ كخط مرسوم.
- **إعداد الصفحة:** الهوامش، والنص في عمود أو اتنين أو تلاتة، ورأس الصفحة وتذييلها، وأرقام الصفحات ("رقم الصفحة" أو "صفحة ٣ من ١٠" أو من غير أرقام)، ورقم أول صفحة.
- المسودة بتتحفظ بشكل المستند الجديد، والمسودات القديمة بتتنقل له لوحدها. والكتابة بـ Markdown لسه موجودة للمتقدمين، والمحرر بيقولك قبل ما تكتب بيها لو المستند فيه حاجات مبتتكتبش بـ Markdown.

</div>

**The create page edits the content tree.** The visual editor shows the
`CONT` tree as a page and reads the page back into it (`viewer/tree.js`):
every block keeps its id, paragraph settings are the element's style, and
blocks the page does not edit (equations, drawings, form fields, footnotes,
the table of contents, page breaks) are locked boxes that keep their JSON.
The builder gained `buildTree`, `keep` and `keepAttachment`, which carry a
document's form answers, notes (those on unchanged text) and attached files
into every save, and `addFont`/`fontFamilies` for the font list (Amiri,
Noto Kufi Arabic and Noto Sans Arabic, all OFL, fetched on first use).
Importing for the editor now also returns the tree, its picture names, the
kept answers and notes, and the attachments. `markdownToTree`,
`treeToMarkdown` and `markdownKeepsTree` serve the Markdown view, and
`tmo_convert::markdown::to_tree`/`from_tree` and
`tmo_convert::content_document` are new.

## v0.5.1

<div dir="rtl">

- **إجابات الاستمارات بتظهر في كل قارئات PDF:** لما تحفظ استمارة متعبّية كـ PDF، الإجابات بتترسم جوه خاناتها بخط عربي متشبّك ومحاذاة صح، فبتظهر في كل البرامج. قبل كده كانت بتظهر فاضية في برامج زي Poppler (عارض لينكس)، وبحروف مقطّعة في Chrome.
- **الحفظ بياخد آخر حاجة كتبتها:** لو حفظت على طول بعد ما تكتب، الملف بيتعمل من النص اللي قدامك دلوقتي مش من نسخة أقدم بشوية. ولو فيه خطأ في البناء، الحفظ بيرفض بدل ما يحفظ نسخة قديمة.
- **الملفات المقفولة بباسورد مبتسيبش نسخة مكشوفة:** لما تفتح ملف مقفول عشان تعدّله، المسودة مبتتحفظش في المتصفح، والصفحة بتنبّهك قبل ما تقفلها لو فيه تعديل محفوظش.
- **تنبيه قبل التعديل:** لو الملف فيه حاجات المحرر لسه مبيحفظهاش (إجابات استمارة، مرفقات، ملاحظات، رسومات، فواصل صفحات، خلايا مدموجة، مسافات وإزاحات، إعدادات الصفحة)، المحرر بيقولك إيه اللي هيضيع قبل ما يفتحه.
- رسالة "اتحفظ" بتظهر بس لما الحفظ يتم فعلًا.

</div>

**Form answers in PDF.** `tmo convert` and the viewer (web and desktop) shape the
answers of text and choice fields and draw them into each widget's
appearance stream (`/AP`), as glyph outlines clipped to the box, so the PDF
no longer relies on `/NeedAppearances` and the reader's own fonts. A long
answer is made smaller to fit (down to 60 %), a multi-line one is broken
into the lines that fit. The answers stay the fields' values (`/V`) and the
fields stay editable; no script is involved. In the viewer, the module with
the shaper is loaded only when a document has form fields.
`tmo_layout::shape_answers` and `tmo_pdf::PdfOptions::fields` are new.

## v0.5.0

<div dir="rtl">

- **محرر زي Word:** شريط أدوات كامل في TMO Studio: نوع الفقرة (عنوان، اقتباس، كود)، حجم الخط، عريض ومائل ومسطّر ومشطوب، رفع وخفض النص، لون الخط والتمييز بلون، التوسيط وضبط الطرفين والمحاذاة لبداية السطر ولنهايته، تباعد الأسطر، القوائم، جدول بحجم تختاره، صورة ورابط وخط فاصل، تراجع وإعادة ومسح التنسيق. الأزرار بتبيّن اللي محدّد (عريض، موسّط...) وكل ده من غير ما تكتب أي كود.
- **التنسيق بيوصل للملف:** التوسيط واللون والحجم والتسطير والتمييز وتباعد الأسطر بتتحفظ في الملف وبتظهر في الصفحات وفي PDF. وبتتحفظ كمان لما تفتح ملف Word أو PDF أو HTML وتعدّله.
- صفحة الكتابة بقت ورقة على مكتب، والمستند التجريبي بقى بيشرح الأزرار بدل ما يشرح رموز.

</div>

**Formatting in Markdown.** Alignment, colour, highlight, size, underline and
line spacing are written as a small, fixed set of HTML that the typesetter
reads: `<div style="text-align:center">` around a block, and
`<span style="color:#C62828;font-size:14pt">`, `<u>`, `<mark>`, `<sup>`,
`<sub>` around text. Only these tags and properties are read, every colour
and size is checked, and all other raw HTML is still dropped. TMO to
Markdown writes the same back, so a document round-trips with its look. The
editor's buttons write all of it; nobody has to type a tag.

## v0.4.1

**Linux installer registers the `.tmo` file type**, so file managers
recognise the files and offer TMO Studio for them.

## v0.4.0

<div dir="rtl">

- **استمارات تتعبّى:** حقول نص وسطور وخانة اختيار وقائمة. الإجابات بتتحفظ كنسخة جديدة من الملف، فالتوقيعات القديمة تفضل سليمة. بتتصدّر لـ PDF بحقول حقيقية، ومفيش أي سكربت. من سطر الأوامر: `tmo fields` و`tmo fill`.
- **TMO Studio:** صفحة الكتابة بقت محرر مرئي بالعربي (من اليمين لليسار)، والـ Markdown اختيار. الرسم والمعادلة والاستمارة بتتحفظ زي ما هي وتتفتح بضغطتين.
- **تطبيق سطح المكتب:** بيفتح ملفات .tmo بضغطتين، من غير إنترنت، ويحفظ بنافذة النظام. مثبّتات ويندوز وماك ولينكس مع الإصدار.
- **ألوان CMYK للطباعة، حواشي سفلية، رسم متجه (SVG)، معادلات، فهرس وروابط داخلية، تعليقات، ومرفقات.**

</div>

**Forms.** A `field` block (text, multiline, checkbox, choice) and the
`form` chunk that holds the answers, added as a new revision so earlier
signatures stay valid. PDF export writes real AcroForm fields with no
script. `tmo fields` and `tmo fill`; Markdown ` ```form ` blocks.

**TMO Studio.** The create page edits visually, right to left by default;
Markdown stays a choice. Drawings, fields, equations, footnotes and the
table of contents stay locked, byte for byte.

**Desktop app.** A Tauri shell around the viewer and editor that opens
`.tmo` files, saves through the system dialog and opens links in the
user's browser. Installers for Windows, macOS and Linux are attached to
the release (not code-signed yet).

**Also.** CMYK print colours, footnotes, vector drawings, equations,
tables of contents with internal links, comments and attached files
(specification 1.0 candidate, 101 conformance files).

## v0.3.3

<div dir="rtl">

- **تحويل PDF لـ tmo:** كتب كتير معمولة بـ LibreOffice كانت بتطلع فيها حروف إنجليزي مالهاش لازمة (G وZ وu)، وتشكيل على الحرف الغلط، وعلامات تنصيص وأقواس مقلوبة، وكل سطر فقرة لوحده. اتصلّحوا كلهم: البرنامج بقى يقرا النص الحقيقي اللي الملف حافظه لكل حرف عليه تشكيل، ويعرف اتجاه علامات التنصيص من الملف نفسه، ويجمع سطور الفقرة حتى لو الكلام متوسّط في الصفحة أو المسافة بين السطور كبيرة.

</div>

**PDF import reads /ActualText.** LibreOffice gives a letter and its
marks as one run with /ActualText, draws the mark as a glyph its font
maps to nothing (which came through as a stray Latin letter) and maps the
letter to whatever marks it first carried. The run's text now stands for
all its glyphs.

**Quotes and brackets as the PDF gives them.** Brackets in Arabic lines
were always mirrored back, which reversed them in PDFs that give the
characters typed rather than the shapes drawn. Each document is now
judged by which way its Arabic lines start.

**Paragraphs in centred and double-spaced text.** The distance between a
paragraph's lines is now measured from the document, and a line that
starts further in is a first-line indent only if it ends where the line
before it does.

## v0.3.2

<div dir="rtl">

- **ويندوز:** لو فتحت `tmo.exe` بدبل كليك وبعدين سحبت ملف جوه النافذة السودا، كان الملف بيتكتب اسمه بس ومفيش حاجة بتحصل. دلوقتي دوس Enter بعد ما ترميه فيتحول لـ `.tmo` جنب الأصلي، وتقدر ترمي ملف ورا التاني في نفس النافذة. Enter على سطر فاضي بيقفلها.
- **مسودة المواصفات 1.0** للمراجعة.

</div>

**The tool on Windows takes files dropped into its window.** Dropping a
file into a console window types its path; the window that a
double-click opens now reads those paths and converts or checks each
file, one drop after another, until an empty line closes it.

**Specification 1.0, release candidate 1** (`spec/tmo-spec-v1.0-rc1.md`).
The file layout is that of 0.1, so every 0.1 file is a 1.0 file. The text
now states the rules that 0.1 left implicit and the reference reader
already enforced, sets a policy for minor versions, and makes the
conformance suite part of what conformance means. The suite gains two
files (62).

## v0.3.1

<div dir="rtl">

- **ويندوز:** فتح `tmo.exe` بدبل كليك كان بيفتح نافذة وتقفل على طول. دلوقتي بيشرح إزاي تستخدمه ويستنى لحد ما تدوس Enter. وتقدر تسحب ملف Word أو PDF أو HTML أو Markdown وترميه على `tmo.exe` فيطلع ملف `.tmo` جنبه، أو ترمي ملف `.tmo` فيتأكد منه ومن توقيعاته.
- **الطباعة:** على الكمبيوتر في Chrome وEdge، زرار الطباعة بيبعت الخطوط الحقيقية للطابعة، والورق بيطلع بنفس حدّة الـ PDF. وفي باقي المتصفحات اتشالت الشفافية اللي كانت بتخلّي الصفحة تتطبع كصورة باهتة.
- **مكتبات JavaScript وPython**، و**٦٠ ملف لاختبار التوافق** مع المواصفات.

</div>

**Libraries for JavaScript and Python.** `packages/js` (Node.js, browsers
and bundlers, from the WebAssembly build) and `packages/python` (PyO3)
open and verify documents and their signatures, give the text, pages as
SVG, the outline and content, export PDF, typeset Markdown with pictures,
sign, lock with a password and import Word, PDF and HTML. Both use the
same native API in `tmo-wasm`, so they give the same answers as the
viewer.

**The tool on Windows.** Double-clicking `tmo.exe` used to flash a window
that closed at once, so it seemed not to open. It now shows how to use it
and waits for Enter. Dropping a Word, PDF, HTML or Markdown file on it
makes a `.tmo` file next to the original; dropping a `.tmo` file checks it
and its signatures.

**A conformance suite.** `conformance/` holds 60 files with a manifest of
what a reader must do with each: 17 valid files (fixed and reflow
documents, mixed page sizes, revisions, signatures, encryption) and 43
invalid ones (wrong passwords included), each breaking exactly one rule of the specification with
CRCs otherwise intact. The reference reader, the JavaScript package and
the Python package pass all of them; `cargo test` checks the reference
reader on every change.

## v0.3.0

<div dir="rtl">

**الجديد: الطباعة، ووضع القراءة، والتعديل، وتطبيق على جهازك.**

- **الطباعة:** كل صفحة بتتطبع بمقاس ورقها، رسم متجه بجودة كاملة، والألوان محفوظة، ومن غير أي حاجة يزوّدها المتصفح. على الكمبيوتر، زرار الطباعة بيبعت للطابعة الخطوط الحقيقية للمستند، فالورق بيطلع بنفس حدّة الـ PDF. والمقاسات: A3 وA4 وA5 وB5 وLetter وLegal، بالطول أو بالعرض.
- **وضع القراءة:** أي مستند بيتعرض كنص مرن على عرض الشاشة، بخط نسخ وحجم بتختاره، والبحث والفهرس شغالين. والموبايل بيفتح عليه لوحده.
- **تعديل ملفات ‎.tmo:** صفحة الكتابة بتفتح ملفات ‎.tmo (والمقفول بكلمة السر)، وبتحافظ على مقاس الورق. وزرار «تعديل» في العارض بيبعتلها المستند.
- **تطبيق:** الموقع بيتثبّت كتطبيق بيفتح ملفات ‎.tmo من الجهاز على طول، وبيشتغل من غير نت.
- **النسخ من الـ PDF المُصدَّر:** التشكيل بيفضل مع حرفه، و‎.tmo‎ جوه الجملة العربية بتتكتب صح.

</div>

**New: printing, reading mode, editing .tmo files, and an app.**

**Printing.** The viewer and the create page print every page at its own
paper size, as vector drawings, with colours kept and nothing added by the
browser; "Save as PDF" keeps the text searchable. Documents can use A3,
A4, A5, B5, Letter or Legal, portrait or landscape (`--paper
a4-landscape`). Exported PDFs ask readers to print at actual size. The
specification gains a section on printing. On a computer, Chrome, Edge
and other Chromium browsers print the document's PDF, built in the page,
so the printer gets real fonts at full sharpness; elsewhere the page
copy has no transparency, which some browsers printed as a blurred
picture.

**Reading mode.** The viewer can show any document as text that flows to
the width of the screen, in a Naskh face at a size you choose, with search
and the outline still working. Phones open in reading mode; documents
without fixed pages always use it, and print on the chosen paper.

**Editing .tmo files.** The create page opens `.tmo` files (asking for the
password of a locked one) and keeps their paper size; "Edit" in the viewer
hands the open document over. Editing makes a new document, so signatures
do not carry over, and the page says so. When the viewer's toolbar runs
short of room, its actions keep only their icons rather than spilling out.

**An app that opens .tmo files.** The site can be installed as an app: it
opens `.tmo` files from the device (double-click, or "Open with") and works
offline. The create page hands files to the viewer through IndexedDB, so
large documents with pictures no longer hit the session storage limit.

**Text that copies right from exported PDFs.** Inline code is laid out as
a directional isolate, so `.tmo` in an Arabic sentence reads `.tmo` on the
page, not `tmo.` (the specification now says so). In exported PDFs, the
text of a glyph that stands for several Arabic characters (a letter and
its vowel mark) is stored the way readers such as poppler and PDFium
(Chrome) expect, so a mark no longer lands before its letter when text is
copied; the PDF importer reads both orders. The examples are rebuilt.

## v0.2.0

<div dir="rtl">

**الجديد: الاستيراد من أي حاجة عندك.**

- **من Word ‏(.docx):** العناوين والفقرات والقوائم والجداول والحواشي والروابط، والعريض والمائل (والعربي منهم زي Word بالظبط)، والصور بمقاسها.
- **من PDF:** لو الـ PDF متصدّر من TMO، الملف الأصلي بيرجع زي ما هو. وأي PDF تاني بيتبني من صفحاته: النص العربي بترتيبه الصحيح، والتشكيل، والعناوين والقوائم والجداول والعمودين والصور.
- **من HTML:** صفحات الويب والصفحات المحفوظة: العناوين والقوائم والجداول والتنسيق والروابط والصور، ومن غير قوائم الموقع وتذييله. والصفحات القديمة بترميز Windows-1256 بتتقري صح.
- **الصور:** PNG وJPEG وWebP جوه الملف، في الصفحات وفي الـ PDF المُصدَّر بوصفها لقارئات الشاشة.
- **صفحة الإنشاء:** زرار «استيراد ملف» (Word وPDF وHTML)، وإضافة الصور بالزرار أو السحب أو اللصق. والاستيراد بيحصل جوه المتصفح، والملف مبيترفعش لأي مكان.
- **الأمان:** الصور بتتقري من فولدر المستند بس، ومفيش أي حاجة بتتنزّل من النت، وحدود ضد الملفات الخبيثة في كل قارئ.

</div>

**New: import from Word, PDF and HTML, and pictures.**

- `tmo build file.docx | file.pdf | page.html -o out.tmo`. A PDF exported
  from TMO gives back its original file (`--rebuild` reads the pages
  instead).
- PNG, JPEG and WebP pictures in documents, the viewer and exported PDFs.
- The create page imports Word, PDF and HTML files in the browser.
- Building from source needs Rust 1.85 or newer.

## v0.1.0

First release: the format (spec v0.1), fixed pages with embedded fonts,
the web viewer and create page, PDF export, Ed25519 signatures and password
encryption, and the `tmo` tool for Windows, macOS and Linux.
