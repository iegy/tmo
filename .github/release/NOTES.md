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

**TMO Studio** (العارض والمحرر كتطبيق، من غير إنترنت، وبيفتح ملفات `.tmo`):

| الجهاز | الملف |
|---|---|
| ويندوز | `TMO-Studio-…-windows-x64.exe` |
| ماك | `TMO-Studio-…-macos-arm64.dmg` أو `macos-x64.dmg` |
| لينكس | `TMO-Studio-…-linux-x64.deb` أو `.AppImage` |
| أندرويد | `TMO-Studio-…-android.apk` |

على أندرويد: نزّل الـ APK وافتحه، والموبايل هيطلب منك تسمح بالتثبيت من المصدر ده أول مرة.

</div>

Ready-to-run `tmo` for Windows, macOS and Linux. Unpack and run `tmo build document.md -o document.tmo`.
TMO Studio, the viewer and editor as an app, comes as installers for Windows, macOS and Linux and as an APK for Android.
Checksums are in `SHA256SUMS.txt`.

Copyright (c) 2026 Mohammed Hussein (https://iegy.net). Apache-2.0.
