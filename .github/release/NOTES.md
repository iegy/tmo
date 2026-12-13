<div dir="rtl">

أداة `tmo` جاهزة للتشغيل، من غير ما تحتاج Rust.

| الجهاز | الملف |
|---|---|
| ويندوز | `tmo-…-windows-x64.zip` |
| ماك (M1 وأحدث) | `tmo-…-macos-arm64.tar.gz` |
| ماك (Intel) | `tmo-…-macos-x64.tar.gz` |
| لينكس | `tmo-…-linux-x64.tar.gz` أو `linux-arm64` |

فك الضغط، وبعدين:

```
tmo build مستند.md -o مستند.tmo
tmo build تقرير.docx -o تقرير.tmo
tmo build تقرير.pdf -o تقرير.tmo
```

الخط العربي مدمج في الأداة، فمش محتاج `--font`. والتفاصيل في `README.txt` جوه الملف.

ولو مش عايز تثبّت أي حاجة: اكتب مستندك في المتصفح على [iegy.net/tmo/create.html](https://iegy.net/tmo/create.html).

</div>

Ready-to-run `tmo` for Windows, macOS and Linux. Unpack and run `tmo build document.md -o document.tmo`.
Checksums are in `SHA256SUMS.txt`.

Copyright (c) 2026 Mohammed Hussein (https://iegy.net). Apache-2.0.
