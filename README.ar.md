<p align="center">
  <a href="README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.ja.md">日本語</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.hi.md">हिंदी</a> ·
  <a href="README.ml.md">മലയാളം</a> ·
  <a href="README.gu.md">ગુજરાતી</a> ·
  <a href="README.es.md">Español</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.pt-BR.md">Português (Brasil)</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.tr.md">Türkçe</a> ·
  <b>العربية</b>
</p>
<p align="center"><sub>هذه ترجمة؛ النص المرجعي هو <a href="README.md">README</a> الإنجليزي.</sub></p>

<div dir="rtl">

<img alt="rustyfiles: مدير ملفات (file manager) لنظامي Windows و macOS لا يتجمد أبدًا. مكتوب بلغة Rust. رسم لنافذة rustyfiles على مجلد يضم 100,000 ملف، فُتح في 105 ms" src="docs/readme/cover.png" width="100%">

<p align="center">
  <b>مدير ملفات لا ينتظر القرص أبدًا.</b><br>
  علامات تبويب (tabs)، ولوحة مزدوجة (dual pane)، وأرشيفات (archives) تُفتح كالمجلدات، ومعاينة (preview) بالضغط على <kbd>Space</kbd>.<br>
  مكتوب من الصفر بلغة Rust، لنظام Windows والآن لنظام macOS.
</p>

<table align="center">
  <tr>
    <td align="center" dir="rtl" width="25%"><h3>0.1 s</h3>لفتح مجلد يضم 100,000 ملف<br><sub>File Explorer: 1.15 s</sub></td>
    <td align="center" dir="rtl" width="25%"><h3>17×</h3>أسرع في نسخ 10,000 ملف صغير<br><sub>1.0 s، أما File Explorer: 17 s</sub></td>
    <td align="center" dir="rtl" width="25%"><h3>0.02 s</h3>لإرسال 20,000 ملف إلى سلة المهملات (Recycle Bin)<br><sub>محرك Windows نفسه: 2.3 s</sub></td>
    <td align="center" dir="rtl" width="25%"><h3>10×</h3>أسرع في فك RAR من UnRAR الرسمي<br><sub>محركنا الخاص، rarchive</sub></td>
  </tr>
</table>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="أحدث إصدار" src="https://img.shields.io/github/v/release/gelenmedya/rustyfiles?label=download&labelColor=232326&color=ff6a1a"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases"><img alt="التنزيلات" src="https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2Fgelenmedya%2Frustyfiles%2Fbadges%2Fdownloads.json"></a>
  <img alt="Windows 11، بمعماريتي x64 و ARM64" src="https://img.shields.io/badge/Windows_11-x64_%7C_ARM64-3d3d44?labelColor=232326">
  <img alt="macOS 26 على معالجات Apple silicon و Intel، نسخة تجريبية" src="https://img.shields.io/badge/macOS_26-Apple_silicon_and_Intel_(beta)-3d3d44?labelColor=232326">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest"><img alt="يُفحص كل إصدار على VirusTotal: تجد روابط التقارير في نهاية ملاحظات الإصدار" src="https://img.shields.io/badge/VirusTotal-every_release_scanned-3d3d44?labelColor=232326"></a>
  <a href="LICENSE"><img alt="ترخيص MIT" src="https://img.shields.io/badge/license-MIT-3d3d44?labelColor=232326"></a>
</p>

<p align="center">
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe"><img alt="تنزيل لنظام Windows" src="https://img.shields.io/badge/Download_for_Windows-FF6A1A?style=for-the-badge&logo=windows11&logoColor=white"></a>
  <a href="https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg"><img alt="تنزيل لنظام macOS (نسخة تجريبية)" src="https://img.shields.io/badge/Download_for_macOS_(beta)-232326?style=for-the-badge&logo=apple&logoColor=white"></a>
  <a href="https://sourceforge.net/projects/rustyfiles/"><img alt="التنزيل من SourceForge" src="https://img.shields.io/badge/SourceForge-232326?style=for-the-badge&logo=sourceforge&logoColor=white"></a>
  <br>
  <a href="https://rustyfiles.com"><img alt="الموقع الإلكتروني" src="https://img.shields.io/badge/rustyfiles.com-232326?style=flat-square&logo=googlechrome&logoColor=white"></a>
  <a href="https://discord.gg/rustyfiles"><img alt="انضم إلى Discord" src="https://img.shields.io/badge/Discord-5865F2?style=flat-square&logo=discord&logoColor=white"></a>
  <a href="https://github.com/sponsors/gelenmedya"><img alt="ادعم المشروع على GitHub" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://www.buymeacoffee.com/ozerguzel"><img alt="اشترِ لي قهوة" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
  <br>
  <sub>من تطوير شخص واحد. إذا أصبح rustyfiles مدير ملفاتك اليومي، فيرجى التفكير في دعمه.</sub>
</p>

> [!WARNING]
> **قد يصنّف Microsoft Defender وبعض برامج مكافحة الفيروسات الأخرى الملف الذي نزّلته على أنه حصان طروادة (trojan)، مثل "Trojan:Win32/Wacatac.B!ml".
> هذا إنذار كاذب.** إنه تخمين من نموذج تعلّم آلي بشأن أداة الإطلاق (launcher) الصغيرة التي يضعها المثبّت (Velopack) بجوار
> التطبيق. منذ الإصدار 1.1.6 صارت أداة الإطلاق هذه من صنعنا، ومبنية من هذا المستودع (`crates/rf-launcher`)، في المثبّت
> وفي ملف zip المحمول وفي كل نسخة محدّثة. ما زلنا ننتظر شهادة توقيع الشيفرة من SignPath Foundation لتوقيع كل إصدار. أُبلغ
> Microsoft عن الملفات. التفاصيل والمستجدات في [#1200](https://github.com/gelenmedya/rustyfiles/issues/1200). إذا حذف Defender أو متصفحك الملف الذي نزّلته، فجرّب [النسخة المرآة على SourceForge](https://sourceforge.net/projects/rustyfiles/): أفاد عدة أشخاص بأن الإصدار نفسه يُنزَّل من هناك دون تحذير.

> [!IMPORTANT]
> **احصل على rustyfiles من [الإصدارات (Releases)](https://github.com/gelenmedya/rustyfiles/releases) في هذا المستودع فقط، أو من
> [rustyfiles.com](https://rustyfiles.com) (الذي يشير إلى هنا)، أو من [Scoop bucket](https://github.com/gelenmedya/scoop-rustyfiles) الخاص به، أو من [النسخة المرآة على SourceForge](https://sourceforge.net/projects/rustyfiles/).**
> تحدّث النسخ المثبّتة نفسها من Releases. أما مواقع مثل rustyfiles.org ونسخ هذا المستودع تحت حسابات أخرى
> فليست لي، والملف الذي عرضه rustyfiles.org لم يكن ملفنا. لن يطلب أحد من فريق rustyfiles منك لصق أمر في
> PowerShell أو في مربع Run لتثبيته أو إصلاحه: أي تعليق أو رسالة تطلب ذلك هي برمجية خبيثة. يعرض GitHub قيمة SHA-256 لكل ملف إصدار
> بجانبه، وتنتهي ملاحظات كل إصدار بنتائج فحوص VirusTotal.

<p align="center">
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles على Trendshift: مستودع اليوم" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily" width="250" height="55"></a>
  <a href="https://trendshift.io/repositories/346358?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-346358"><img alt="rustyfiles على Trendshift: مستودع Rust لهذا اليوم" src="https://trendshift.io/api/badge/trendshift/repositories/346358/daily?language=Rust" width="250" height="55"></a>
</p>

<table>
  <tr>
    <td dir="rtl" width="33%" valign="top">
      <b>لا ينتظر القرص أبدًا</b><br>
      عرض المحتويات والأيقونات والصور المصغّرة (thumbnails) وقائمة السياق (context menu) وكل عمليات النسخ تجري خارج خيط (thread) النافذة.
      فلا يمكن لمشاركة شبكية بطيئة أو مجلد يضم 100,000 ملف أن يجمّدها.
    </td>
    <td dir="rtl" width="33%" valign="top">
      <b>عمل Explorer، بسرعة أكبر</b><br>
      علامات تبويب، ولوحة مزدوجة، وأرشيفات تُعامل كمجلدات، وفهرس أسماء للبحث الفوري، وإعادة تسمية مجمعة، وتراجع،
      ومحرك نسخ خاص به: أسرع بـ 17 مرة من File Explorer في الملفات الصغيرة.
    </td>
    <td dir="rtl" width="33%" valign="top">
      <b>مجاني وملكك</b><br>
      بلا حساب، وبلا إعلانات، ولا شيء يُرسل إلى أي مكان. مرخّص بترخيص MIT، وكل سطر هنا متاح للقراءة.
      تُثبَّت التحديثات بهدوء في الخلفية.
    </td>
  </tr>
</table>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/readme/projects-dark.png">
  <img alt="rustyfiles يعرض مجلد Projects بعرض التفاصيل (details view)، مع علامات تبويب وشريط مسار التنقل (breadcrumb bar) ومجلدات مثبّتة في الشريط الجانبي؛ والنافذة زجاجية فوق خلفية سطح المكتب" src="docs/readme/projects-light.png" width="100%">
</picture>

<sub>على Windows، مع تأثير الخلفية (backdrop) التجريبي HyperGlass (Settings › Appearance). التأثير الافتراضي هو Mica كما في Explorer.</sub>

## ما مدى سرعته

<img alt="فتح المجلدات: rustyfiles مقابل File Explorer و Files و Arke و Sigma" src="docs/readme/compare-speed.png" width="100%">

يُفتح مجلد يضم 100,000 ملف في 101 ms بينما يعمل rustyfiles في الخلفية (Settings › Advanced)، وفي 237 ms عند
بدء التطبيق من الصفر؛ أما File Explorer فيستغرق 1.15 s. كان rustyfiles الأسرع بين كل مديري الملفات التي قسناها، بما فيها Arke،
في كل مجلد، سواء عند البدء من الصفر أو أثناء العمل في الخلفية. تأتي الأرقام من اختبار السرعة المدمج في
التطبيق، Settings › Speed test، فيمكنك التحقق منها على حاسوبك.

<details>
<summary><b>كل القياسات، وكيف أُخذت</b></summary>

#### فتح مجلد

الزمن من تشغيل التطبيق حتى تستقر قائمة المجلد، في نافذة جديدة. الوسيط (median) لثلاث تجارب بعد إحماء؛ المجلد
والبرامج موجودة أصلًا في ذاكرة التخزين المؤقت للملفات (file cache) في Windows لكل تطبيق. «في الخلفية»: كانت عملية التطبيق تعمل أصلًا،
كما تُبقيها rustyfiles و Arke و Files افتراضيًا (rustyfiles: Settings › Advanced › Keep running in the background when the window is closed). «من الصفر»:
لم تكن أي عملية للتطبيق تعمل.

| المجلد | rustyfiles، في الخلفية | rustyfiles، من الصفر | File Explorer | [Files](https://files.community) (في الخلفية) | [Arke](https://github.com/Koimsurai/Arke)، في الخلفية | Arke، من الصفر | [Explorer++](https://explorerplusplus.com) | [Double Commander](https://doublecmd.sourceforge.io) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| مجلد فارغ | **52 ms** | 180 ms | 972 ms | 700 ms | 74 ms | 291 ms | 494 ms | 544 ms |
| 1,000 ملف | **52 ms** | 195 ms | 1,147 ms | 1,489 ms | 78 ms | 300 ms | 824 ms | 590 ms |
| 10,000 ملف | **55 ms** | 216 ms | 1,088 ms | 1,707 ms | 84 ms | 313 ms | 1,986 ms | 589 ms |
| 100,000 ملف | **101 ms** | 237 ms | 1,148 ms | 3,962 ms | 111 ms | 362 ms | 14,913 ms | 1,395 ms |
| 2,000 صورة | **49 ms** | 191 ms | 1,152 ms | 1,401 ms | 51 ms | 302 ms | 839 ms | 548 ms |
| الذاكرة مع عرض 100,000 ملف | 52 MB | 63 MB | 87 MB | 278 MB | 73 MB | 66 MB | 226 MB | 140 MB |

يبدأ [Sigma File Manager](https://github.com/aleksey-hoffman/sigma-file-manager) في 346 ms؛ ولا يمكن إخباره بالمجلد الذي يجب فتحه،
لذلك ليس له صف خاص. القياس على جهاز واحد (Ryzen 7 9800X3D، 32 GB، قرص NVMe SSD، Windows 11): rustyfiles 1.1.5 و Files 4.3 و
Arke 0.12 بتاريخ 2026-12-08؛ و File Explorer (باستثناء المجلد الفارغ) و Explorer++ و Double Commander بتاريخ 2026-12-02. الذاكرة هي مجموعة العمل الخاصة (private working set) لعملية
النافذة نفسها (الرقم الذي يعرضه Task Manager)؛ وفي التطبيقات متعددة العمليات تُحتسب تلك العملية وحدها.

#### مجلد يضم 100,000 ملف ويتغير باستمرار

المجلد مفتوح، وملف واحد محدد، ثم إعادة تسمية نحو 1,000 ملف في الثانية في الخلفية
لمدة 5 ثوانٍ:

| | |
|---|--:|
| التشغيل حتى عرض المجلد (100,001 ملف) | 315 ms |
| تتابع القائمة التغييرات | كل ~750 ms |
| إعادة قراءة المجلد (خيط في الخلفية) | ~70 ms |
| العمل على خيط الواجهة لكل تحديث | 7–8 ms |
| التحديد والمؤشر | يبقيان على الملف المحدد |

أزمنة الإطارات أثناء تمرير المجلد نفسه إلى الأسفل ثم إلى الأعلى مدة 7.7 s، مع انتقال التحديد (ومعه
لوحة المعاينة) كل نصف ثانية، وإعادة تسمية نحو 680 ملفًا في الثانية في الخلفية، على
شاشة بتردد 200 Hz:

| | الوسيط | p95 | p99 | الأسوأ |
|---|--:|--:|--:|--:|
| كلفة الإطار على خيط الواجهة | 2.1 ms | 4.6 ms | 7.9 ms | 16.8 ms |
| الزمن بين الإطارات | 3.3 ms | 5.3 ms | 9.9 ms | 17.3 ms |

2,182 إطارًا في 7.7 s؛ وفجوة واحدة أطول من إطار بتردد 60 Hz. يمكنك قياسها بنفسك باستخدام
`RUSTYFILES_TRACE_LIVE=1` و `RUST_LOG=warn,rf_app=info`، وتسجيل الإطارات باستخدام
`GPUI_FRAME_LOG=frames.tsv`.

#### علامة تبويب جديدة في نافذة مفتوحة

| المجلد | الزمن حتى استقرار القائمة |
|---|--:|
| 1,000 ملف | ~48 ms |
| 10,000 ملف | ~46 ms |
| 100,000 ملف | ~129 ms |

تكلّف كل علامة تبويب إضافية نحو 3 MB من الذاكرة (علامة تبويب واحدة: ~32 MB، و25 علامة تبويب: ~103 MB).

#### البحث باسم الملف

يحتفظ rustyfiles بفهرس أسماء للأقراص المحلية ويجيب عن عمليات البحث منه. البحث في كل
المجلدات الفرعية لمجلد مستخدم يضم 3.6 مليون ملف ومجلد عن "rapor"، مع احتساب الزمن حتى توقفت النتائج
على الشاشة عن التغيّر:

| | الزمن |
|---|--:|
| rustyfiles 0.4 | **0.38 s** |
| File Explorer | 1.8 s (أسرع تجاربه الأربع؛ واستغرقت الأخرى 11–32 s) |

يخزّن الفهرس كل اسم مختلف مرة واحدة: فقرص يضم 4.8 مليون عنصر لكن 490 ألف اسم
مختلف فقط يستهلك 61 MB. يبقيه مراقب المجلدات محدّثًا أثناء عمل rustyfiles؛ وبين مرات التشغيل،
يحدّد سجل تغييرات NTFS (الذي يُقرأ دون صلاحيات المسؤول) المجلدات التي تغيّرت، فيعيد البدء
سرد تلك المجلدات وحدها: 0.2 s للقرص C: هنا، بينما يستغرق المسح الكامل 30 s. تُستثنى بيانات التطبيقات وذاكرات التخزين المؤقت (caches) و
`node_modules` و `.git`؛ وأي بحث يبدأ داخل أحدها يمسح القرص:

| `*.dll` تحت `C:\Windows` (342,492 عنصرًا، و116,851 مجلدًا، والبيانات في ذاكرة التخزين المؤقت) | الزمن |
|---|--:|
| rustyfiles | **7.8 s** |
| `dir /s /b` | 53 s |
| PowerShell `Get-ChildItem -Recurse` | 105 s |

يبحث على ستة خيوط ذات أولوية خلفية، فيبقى بقية الجهاز سريع الاستجابة، ولا
يتتبّع نقاط الوصل (junctions)، ولهذا يجد 454 نتيجةً مكررة أقل.

#### المعاينة بالضغط على Space (DirectLook)

| الملف | جاهزية المحتوى، منذ الضغط على المفتاح |
|---|--:|
| JPEG، 3840 × 2160 | 24–86 ms |
| شيفرة مصدرية مع تلوين الصياغة | 23–44 ms |
| أرشيف 7z (عرض المحتويات) | 19–31 ms |
| MP3 (الوسوم والكلمات) | 27–32 ms |
| فيديو H.264، بدقة 1080p | أول إطار في 146–185 ms |

#### الأرشيفات

قراءة RAR بواسطة [rarchive](https://github.com/gelenmedya/rarchive)، محركنا الخاص، مقابل
UnRAR الرسمي (فك الترميز والتحقق من كل CRC، والأرشيفات في ذاكرة التخزين المؤقت للملفات):

| الأرشيف | UnRAR | rarchive |
|---|--:|--:|
| 1.3 GB، قاموس 32 MB، 195 ملفًا | 2.79 s | **0.28 s** (10×) |
| 400 MB مصمت (solid) | 0.95 s | **0.21 s** (4.5×) |
| 400 MB، 520 ملفًا | 1.03 s | **0.063 s** (16×) |

#### النسخ

<img alt="النسخ: rustyfiles مقابل File Explorer و robocopy و FastCopy و TeraCopy" src="docs/readme/copy-speed.png" width="100%">

من قرص NVMe SSD إلى آخر (من C: إلى E:)، ولكل أداة الزمن حتى تعلن انتهاءها، والوسيط لثلاث تجارب:

| | rustyfiles | File Explorer / Files (محرك Windows) | robocopy /MT:16 | FastCopy 5.12 | TeraCopy |
|---|--:|--:|--:|--:|--:|
| 10,000 ملف صغير (40 MB) | **1.0 s** | 17.0 s | **1.0 s** | 5.1 s | 5.3 s |
| 150 صورة ومقطعًا (3.3 GB) | **0.70 s** | 1.32 s | 0.82 s | 0.98 s | 3.02 s |
| ملف واحد بحجم 4.3 GB | 1.53 s | 1.92 s | 1.66 s | **1.35 s** | 3.41 s |
| 10,000 ملف صغير إلى SSD بلا DRAM (exFAT) | 3.9 s | 44.9 s | **2.0 s** | 32.5 s | 17.4 s |

على قرص دوّار (وكذلك داخل حاوية USB) ينسخ rustyfiles ملفًا واحدًا في كل مرة، كما يفعل File Explorer.

#### الحذف والاستخراج

| | rustyfiles | محرك Windows (File Explorer) |
|---|--:|--:|
| 20,000 ملف (2.48 GB) إلى سلة المهملات | **0.02 s** | 2.3 s |
| استخراج ZIP يضم 10,000 ملف | **3.2 s** | 26.2 s |

سباق سلة المهملات هو [سباق Arke نفسه](https://github.com/Koimsurai/Arke/blob/main/docs/benchmarks.md): 20 مجلدًا يضم كل منها 1,000 ملف،
والزمن من الضغط على مفتاح Delete حتى اختفاء المجلد. استغرق Arke 0.12 مدة 22 ms على الملفات نفسها (الوسيط لثلاث تجارب؛ و rustyfiles 19 ms).

يتعامل محرك النسخ مع تعارضات الأسماء بنفسه
(استبدال أو تخطٍّ أو الإبقاء على الاثنين)، ويدعم الإيقاف المؤقت والاستئناف، ويمكنه التحقق من كل نسخة بايتًا ببايت، ويمكنه تحديد
سرعته. النص البرمجي (script) لاختبار النسخ هو `crates/rf-win/examples/copybench.rs`.

كل الأرقام: جهاز واحد (Ryzen 7 9800X3D، 32 GB، قرص NVMe SSD، Windows 11)، نوفمبر وديسمبر 2026.

</details>

## ماذا يفعل

- **التصفح.** علامات تبويب يمكن سحبها إلى نافذة مستقلة، وجلسات محفوظة، ولوحة مزدوجة، وعروض التفاصيل والشبكة والقائمة
  والأعمدة والصور، والتجميع، ولوحة معاينة، وعلامات ملونة، والرف (Shelf)، ومشاركات الشبكة، و FTP و SFTP.
- **الملفات.** التراجع والإعادة، وإعادة التسمية المجمعة، وأحجام المجلدات عند الطلب، واستخدام القرص مع خريطة شجرية (treemap)، وقائمة سياق
  Explorer الكاملة، والسحب والإفلات مع كل التطبيقات الأخرى.
- **الأرشيفات.** تُفتح ZIP و7z و RAR و tar و ISO كالمجلدات؛ ويمكن تعديل ZIP و7z و tar من الداخل.
- **التحويل.** الأمر Right-click › Convert يحوّل الصور والصوت والفيديو والمستندات والجداول والأرشيفات إلى
  تنسيقات أخرى.
- **البحث.** فهرس أسماء لأقراصك، وبحث سريع (<kbd>Alt</kbd>+<kbd>Space</kbd>) عن
  التطبيقات والملفات والإشارات المرجعية (bookmarks) وإعدادات Windows.
- **Windows.** يمكن اختياريًا جعله مدير الملفات الافتراضي، بما في ذلك <kbd>Win</kbd>+<kbd>E</kbd> ومربعات الحوار (dialogs)
  Open و Save في التطبيقات الأخرى. تجريبي: Dock و Start وسطح المكتب، حتى بدلًا من Explorer.
- **49 لغة**، تتبع لغة النظام.

<details>
<summary><b>كل الميزات بالتفصيل</b></summary>

**التصفح.** علامات تبويب يمكن سحبها لإعادة ترتيبها أو إخراجها إلى نافذة جديدة؛ ويمكن تثبيت علامة التبويب
وتسميتها. احفظ علامات تبويب نافذة،
بما فيها اللوحات المقسّمة، كجلسة مسماة وافتحها مرة أخرى لاحقًا. تفتح علامة التبويب الجديدة Home أو المجلد
الذي أنت فيه (Settings › General). لوحة مزدوجة. عروض التفاصيل والشبكة والقائمة والأعمدة (ويمكن للقائمة أن تمتلئ
عمودًا بعد عمود كما في Explorer)، وعرض الصور الذي يرتّب الصور بأشكالها الأصلية
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>6</kbd>)، وعناصر مدمجة مثل العرض المدمج في Explorer، والتجميع،
ولوحة معاينة، والبحث، وعلامات ملونة، والرف، والمكتبات (libraries)، ومشاركات الشبكة، و FTP و SFTP (تُفتح
مجلدات الخادم في علامة تبويب). يمكن فرز عرض التفاصيل حسب عدة أعمدة: استخدم <kbd>Shift</kbd>+نقرة على
عنوان عمود ثانٍ. تُحفظ الصور المصغّرة على القرص، فيُفتح المجلد أسرع في المرة الثانية (Settings › Files).
عمود حالة Git. أحجام المجلدات عند الطلب: انقر «Calculate size»؛ وتُحفظ عبر إعادة التشغيل ويمكنها
عرض الحجم على القرص. الأمر «Show disk usage» على مجلد أو قرص يسرد ما يشغل المساحة، الأكبر أولًا،
بجانب خريطة شجرية يمكنك التنقل فيها بالنقر، ويعثر على الملفات المتطابقة المحتوى لكي تُرسل النسخ الزائدة
إلى سلة المهملات مع الإبقاء على نسخة واحدة من كل ملف. تُفتح المجلدات الافتراضية مثل Libraries و Gallery داخل
rustyfiles، وتظهر الأجهزة التي يسردها Windows تحت This PC (الهواتف عبر USB أو Phone Link) تحت
Devices في صفحة Home. المجلدات السحابية التي يعرفها Windows (OneDrive و Proton Drive و Dropbox و MEGA
وغيرها) موجودة في الشريط الجانبي.

**الملفات.** التراجع والإعادة في عمليات إعادة التسمية والنسخ والنقل والحذف إلى سلة المهملات وتسطيح
المجلدات. إعادة تسمية مجمعة. التكرار أو النسخ أو النقل إلى اللوحة الأخرى، ولصق نص منسوخ أو
صورة كملف جديد. مقارنة مجلدَي اللوحتين (<kbd>Shift</kbd>+<kbd>F2</kbd>): يُعلَّم ما ينقص المجلد
الآخر أو ما فيه أحدث أو أقدم أو بحجم مختلف، ويحدّد «Select what's different» ما يجب
نسخه، ويقرأ «Compare the panes' contents too» الملفات التي تبدو متطابقة بعد. تُعدّ الأزمنة المتباعدة بثانيتين
متطابقة (إذ يحتفظ FAT بها إلى أقرب ثانيتين)، لكن قرص FAT أو exFAT قد يخزّن التوقيت المحلي:
فالملفات المنسوخة إليه قبل تغيير التوقيت الصيفي قد تظهر حينها أحدث أو أقدم بساعة. قائمة سياق Explorer الكاملة مع Send to، والسحب والإفلات مع Explorer
وسطح المكتب والمتصفحات و Outlook، ووجهات الإفلات على علامات التبويب والمجلدات المثبّتة والمجلدات والبرامج. أرسل
الملفات إلى حواسيبك الأخرى عبر [Ferry](#ferry)، ونزّل عبر [HyperDownload](#hyperdownload).

**الأرشيفات.** تُفتح ZIP و7z و RAR وعائلة tar و ISO كالمجلدات، بما فيها ZIP و7z
و RAR المحمية بكلمة مرور. إضافة وحذف وإعادة تسمية داخل ZIP و7z و tar. إنشاء ZIP و7z و tar.zst على كل
نواة. تتولى القراءة [rarchive](https://github.com/gelenmedya/rarchive)، محركنا الخاص المكتوب بلغة Rust الصرفة
(وهو أيضًا [على crates.io](https://crates.io/crates/rarchive)): يفك ترميز أرشيف WinRAR بحجم 1.3 GB
أسرع بعشر مرات من UnRAR.

**التحويل.** الأمر Right-click › Convert يكتب الصور (JPEG و PNG و WebP و AVIF و GIF و ICO و JPEG XL و SVG
و RAW الخاص بالكاميرات كمدخلات)، والصوت (MP3 و AAC و FLAC و WAV و AIFF و OGG و Opus كمدخلات)، والفيديو (MP4، وصوت فقط، وصورة
GIF متحركة، وإطار واحد كصورة)، والمستندات (Markdown و HTML والنص إلى PDF و DOCX، والصور
في ملف PDF واحد، وصفحات PDF إلى صور)، والجداول (CSV و TSV و XLSX و ODS و JSON و HTML و Markdown) والأرشيفات
(إلى ZIP أو 7z أو tar.zst) بتنسيقات أخرى، بجوار الملفات الأصلية. الشيفرة من صنعنا؛ أما AAC والفيديو
فتستخدم مرمّزات Windows نفسها. النقر بالزر الأوسط على ملف يفتح حلقة بالتنسيقات التي يمكن أن يتحول إليها؛
و <kbd>Shift</kbd>+نقرة يطلب خيارات التنسيق (الجودة ومعدل البت وغيرها) ويمكنه حفظها
كخيارات افتراضية. الأمر `rustyfiles convert <files> --to <format>` يفعل الشيء نفسه من الطرفية (terminal).

**Windows.** يمكن اختياريًا جعله مدير الملفات الافتراضي: تُفتح المجلدات و <kbd>Win</kbd>+<kbd>E</kbd> و This PC
وسلة المهملات في rustyfiles. واختياريًا، تُفتح مربعات الحوار Open و Save و Select folder في التطبيقات الأخرى
في rustyfiles أيضًا (Settings › Advanced)، وزر تثبيت هناك يحفظ مجلد بدء لكل
تطبيق. تأتي الصور ومقاطع الفيديو المفتوحة في Photos أو أي تطبيق آخر من Store مع مجلدها، فيعمل
Previous و Next فيه. يعمل `/select,` ومسارات `shell:` الخاصة بـ Explorer. و Mica والوضع الداكن ولون
التمييز (accent colour) في النظام. حين تستنزف لعبة أو عملية تصيير وحدة GPU، ينتقل الرسم إلى CPU ويعود
دون وميض. في Settings اثنتا عشرة فئة، وفي Quick setup على Home قائمة بما يحقق أقصى استفادة من
rustyfiles، وكل واحد منها على بعد نقرة. تقرأ قارئات الشاشة قائمة الملفات وعلامات التبويب والشريط الجانبي
وشريط الأدوات ونافذة Open و Save.

**الأوامر في شريط العنوان.** كما في Explorer: اضغط <kbd>Ctrl</kbd>+<kbd>L</kbd>، واكتب `cmd` أو
`powershell` أو `wt` أو `code .` ثم اضغط <kbd>Enter</kbd>. يُعامل النص أولًا على أنه مكان (مسار
أو قرص أو `%VAR%` أو `shell:`)؛ وأي مجلد أو ملف بهذا الاسم في المجلد المفتوح له الأولوية دائمًا.
وفقط حين لا يوجد مكان كهذا يُبحث عن الكلمة الأولى على أنها برنامج، كما يفعل مربع Run،
ويُشغَّل في المجلد المفتوح. لا يُشغَّل شيء من الإكمال التلقائي، ولا تُطلب
صلاحيات المسؤول. مفتاح تبديل في Settings › Files and folders › Behaviors يوقف ذلك.

**التنظيم.** قواعد للمجلد: شروط على الاسم والامتداد والنوع والحجم والعمر، وإجراء واحد
(النقل، أو النقل إلى مجلد مبني من قالب، أو إعادة التسمية، أو سلة المهملات). يعرض التشغيل اليدوي
كل خطوة في معاينة ولا ينقل شيئًا قبل Apply، ويمكن التراجع عن أي تشغيل. لا يُحذف شيء
نهائيًا ولا يُستبدل شيء. القواعد التي تعمل من تلقاء نفسها معطّلة افتراضيًا.

**البحث.** يعثر البحث السريع (<kbd>Alt</kbd>+<kbd>Space</kbd>) على التطبيقات والملفات والمجلدات والإشارات المرجعية في المتصفح
وصفحات إعدادات Windows. ما تفتحه كثيرًا يأتي أولًا، وما اخترته
للأحرف نفسها سابقًا هو الصف الأول.

**اللغات.** 49 لغة، تتبع لغة عرض النظام (أو اخترها في Settings ›
General). كُتبت الواجهة بالتركية والإنجليزية؛ وبدأت اللغات الأخرى من صياغة مجتمع Files
ثم تُرجمت آليًا انطلاقًا منها. تُعرض الأسماء والنصوص المكتوبة من اليمين إلى اليسار
بالاتجاه الصحيح (بفضل @ialhabbal)؛ أما الواجهة نفسها فلم تُعكس بعد. التصحيحات مرحّب بها:
كل لغة ملف JSON واحد في `crates/rf-app/locales/`.

</details>

<img alt="rustyfiles يعرض مجلدًا لخلفيات Windows بعرض الشبكة، وإحداها محددة وتظهر في لوحة المعاينة على اليمين، مع تأثير الخلفية HyperGlass" src="docs/readme/grid.png" width="100%">

## DirectLook

حدّد ملفًا واضغط <kbd>Space</kbd>: فيديو وصوت بمشغّلهما الخاص، وصور، ونصوص وشيفرة
مصدرية، ومحتويات الأرشيفات، وبطاقة تفاصيل لكل ما عدا ذلك. تنقلك مفاتيح الأسهم بين ملفات
المجلد والمعاينة ما زالت مفتوحة؛ وحدّد ملفين واضغط <kbd>Space</kbd> لمقارنتهما. يمكن
تحديد النص ونسخه. يعمل كبرنامج مستقل، فلا يثقل فيديو كبير على مدير
الملفات أبدًا، وإذا فعّلته فهو يعمل في Explorer وعلى سطح المكتب أيضًا (Settings › DirectLook).

## Ferry

أرسل الملفات والمجلدات إلى rustyfiles على حواسيبك الأخرى في الشبكة نفسها، كما يفعل
AirDrop: Right-click › **Send with Ferry**. معطّل حتى تفعّله من Settings › Ferry.

<img alt="Settings › Ferry مع جهازين قريبين، حاسوب Windows مقترن تظهر سرعته المقاسة وحاسوب MacBook بسرعة تقديرية؛ وإشعار من Windows يسأل هل تقبل ملفات من MacBook، وشريط الحالة يعرض عملية نقل عند 61 بالمئة" src="docs/readme/ferry.png" width="100%">

<sub>رسم لـ Settings › Ferry بأجهزة وهمية، بكلمات التطبيق نفسه وتخطيطه.</sub>

<details>
<summary><b>كيف يعمل Ferry</b></summary>

- تشفير من طرف إلى طرف (QUIC مع TLS 1.3)، مباشرة من جهاز إلى جهاز: بلا خادم، وبلا حساب،
  ولا يغادر شيء شبكتك.
- اقرن أجهزتك كما تقرن أجهزة Bluetooth: يعرض الجهازان الرمز المكوّن من ستة أرقام نفسه. يمكن لملفات الجهاز المقترن
  أن تصل دون سؤال؛ وأي شيء آخر يُسأل عنه أولًا في إشعار.
- أنت تختار من يستطيع رؤية حاسوبك: لا أحد، أو أجهزتك المقترنة (الافتراضي)، أو الجميع
  لعشر دقائق. وما دام Settings › Ferry مفتوحًا يراه الجميع، ليتمكن جهاز جديد من العثور عليه.
- النقل الذي ينقطع يُستأنف من حيث توقف، ويُفحص كل ملف قبل أن يأخذ
  اسمه. تُعلَّم الملفات المستلمة بأنها منزَّلة، فيسأل SmartScreen قبل تشغيل أي برنامج بينها.
- يعرض كل جهاز سرعة تقديرية، ويقيسها **Test speed** في الاتجاهين خلال ثوانٍ قليلة.
- يتحدث تطبيق macOS البروتوكول نفسه، وهو موثّق في [docs/nearby-protocol.md](docs/nearby-protocol.md).
  قد يسأل Windows Firewall عن Ferry: اسمح به في الشبكات الخاصة.

</details>

## HyperDownload

مدير التنزيلات الخاص بـ rustyfiles، وهو إضافة: Settings › Add-ons › HyperDownload › **Install**. ملف واحد
عبر اتصالات متعددة في وقت واحد، مع الإيقاف المؤقت والاستئناف من حيث توقف، وملفات التورنت وروابط magnet،
وصفحة Downloads، ومقاطع فيديو تُشغَّل في DirectLook قبل أن تكتمل. وهو برنامج منفصل
([المصدر](https://github.com/gelenmedya/hyperdownload)، MIT)، لا يُنزَّل إلا حين تنقر
Install، ويُفحص أولًا مقابل SHA-256، ويمكن إزالته في أي وقت.

## الإضافات

في Settings › Add-ons إضافتان أخريان، تُثبَّتان بالطريقة نفسها وهما من صنعنا (MIT): **HyperTask**، وهو مدير
مهام لا تتجمد نافذته ([المصدر](https://github.com/gelenmedya/hypertask))، ويمكن لـ Dock
فتحه بدلًا من Task Manager في Windows، و **inalterm**، وهي طرفية تعمل على GPU لنظام Windows (تجريبية،
[المصدر](https://github.com/gelenmedya/inalterm)). الصفحة متجر: قائمة
تُفتح صفوفها لعرض التفاصيل، وعلى كل إضافة علامة rustyfiles أو Community، مع قسم Themes
يثبّت سمة ألوان ويطبّقها.

## تجريبي على Windows: HyperGlass و Dock وسطح المكتب

معطّل افتراضيًا ومبكر: بُني وجُرّب على حاسوب واحد بشاشتين. توقّع بعض النواقص، ويرجى
الإبلاغ بما تجده. في ثلاث من الطرق الأربع لتشغيل rustyfiles (Settings › General › How rustyfiles
runs) يبقى Explorer يعمل تحته ولا يُزال أو يُستبدل شيء من Windows على القرص. أما
الطريقة الرابعة، أي rustyfiles بوصفه صدفة Windows (shell)، فلا تشغّل Explorer عند تسجيل الدخول؛ ويعيد حارس صغير Explorer
إذا حدث خطأ ما، ويُعيد إلغاء التثبيت كل شيء كما كان.

<img alt="سطح مكتب يظهر عليه Dock الخاص بـ rustyfiles في الأسفل (ثلاث جزر: Start والبحث، والتطبيقات المثبّتة والعاملة، وعلبة النظام والساعة)، ولوحة Start الخاصة بـ Dock مفتوحة على اليسار مع التطبيقات المثبّتة والملفات الأخيرة، و HyperSearch في الوسط مع التطبيقات التي عُثر عليها لكلمة adobe، ومركز التحكم على اليمين مع Wi-Fi و Bluetooth و Ethernet والأغنية قيد التشغيل والصوت والسطوع" src="docs/readme/shell.png" width="100%">

<sub>Start و HyperSearch ومركز التحكم، مجمّعة من ثلاث لقطات شاشة لسطح المكتب نفسه (فهي لا تُفتح كلها في وقت واحد).</sub>

<details>
<summary><b>ما تفعله كل ميزة</b></summary>

- **HyperGlass** (Settings › Appearance) هي تأثير خلفية خامس: خلفية النافذة زجاج
  يحني ما خلفه ويضبّبه.
- **Dock** (Settings › Dock، مفتاح واحد) يضع ثلاث جزر زجاجية في أسفل كل شاشة
  بدلًا من شريط مهام Windows: لوحة Start وبحث خاصان به، والتطبيقات العاملة والمثبّتة مع
  معاينات النوافذ، وأيقونات علبة النظام، ومركز تحكم ولوحة إشعارات. وما دام مفعّلًا، تفتح
  نقرة على مفتاح Windows لوحة Start الخاصة بـ Dock، ويفتح <kbd>Alt</kbd>+<kbd>Tab</kbd> مبدّله.
  أوقف Dock فتعود عناصر Windows الأصلية.
- **سطح المكتب** الذي يرسمه rustyfiles يأتي مع Dock: خلفيتك وأيقوناتك، مع خيار
  للزوايا المستديرة.
- **نمط Dock** (Settings › Dock): جزر منفصلة أو شريط واحد، ويمكن وضع التطبيقات بجوار
  Start والبحث مباشرة.
- **HyperIsland** (Settings › Dock › HyperIsland، معطّل افتراضيًا): تنمو الجزيرة الوسطى إلى الأعلى
  لتعرض ما تغيّر للتو: الصوت، والسطوع، والأغنية التي بدأت، وسماعة الرأس، والشاحن،
  ولغة لوحة المفاتيح، ومحرك USB الذي يمكن إزالته بأمان.
- **بوصفه الصدفة.** من دون Explorer تعمل <kbd>Win</kbd>+<kbd>R</kbd> و <kbd>Win</kbd>+<kbd>I</kbd> و
  <kbd>Win</kbd>+<kbd>Space</kbd>، وتُفتح إعدادات Windows، وتُلتقط لقطة الشاشة بـ
  <kbd>Win</kbd>+<kbd>Shift</kbd>+<kbd>S</kbd> أو بزر مركز التحكم أو بالأمر `rustyfiles --snip`؛ ويمكن
  لإشعارها نسخ نص الصورة، المقروء بواسطة OCR الخاص بـ Windows.
- **HyperMouse** (معطّل افتراضيًا): تتضبّب حركة المؤشر، ويكبر المؤشر
  عند هز الفأرة.
- **السطوع لكل شاشة.** لا يوفر Windows شريط تمرير إلا لشاشة الحاسوب المحمول نفسها؛ أما مركز
  التحكم في Dock فيوفر واحدًا لكل شاشة. تُضبط الشاشات الخارجية عبر DDC/CI، الذي تدعمه تقريبًا كل
  شاشة مكتبية من السنوات الخمس عشرة الأخيرة عبر DisplayPort و HDMI و DVI. إذا لم يظهر شريط تمرير
  لإحدى الشاشات، فتأكد من تفعيل DDC/CI في قائمتها الخاصة؛ فبعض المحطات (docks) ومحولات KVM والمهايئات لا
  تمرّره.

</details>

## macOS (نسخة تجريبية)

مدير الملفات نفسه، مرسومًا بأسلوب أصلي باستخدام AppKit و Liquid Glass فوق نواة Rust نفسها: علامات تبويب،
ولوحة مزدوجة، وكل العروض، و Quick Look بالضغط على <kbd>Space</kbd>، والأرشيفات كمجلدات، وإعادة التسمية المجمعة، واستخدام القرص،
والرف، والعلامات الملونة، وحالة Git، و Connect to Server، و Ferry، واللغات الـ 49 نفسها. تبقى Dock وسطح
المكتب و HyperSearch و DirectLook على Windows حاليًا، وستأتي نسخة Mac من HyperDownload
في إصدار مستقل. يعمل على أجهزة Mac بمعالجات Apple silicon و Intel مع macOS 26 (Tahoe). ويحدّث نفسه كتطبيق Windows.

## التثبيت

> **لا تنزّل rustyfiles إلا من Releases في هذا المستودع، أو [rustyfiles.com](https://rustyfiles.com)، أو Scoop، أو Homebrew، أو [SourceForge](https://sourceforge.net/projects/rustyfiles/).** إن rustyfiles.org والمواقع المشابهة الأخرى ليست من عندنا: يقدّم rustyfiles.org نسخة تحوي برنامج تعدين عملات مشفرة مخفيًا ([#1204](https://github.com/gelenmedya/rustyfiles/issues/1204)).

**Windows.** [نزّل rustyfiles-win-Setup.exe](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-win-Setup.exe)
(نحو 50 MB) وافتحه. إذا قال Windows «Windows protected your PC»، فانقر **More info**، ثم
**Run anyway**: فالمثبّت غير موقّع بعد، ويُفحص كل إصدار على
[VirusTotal](https://www.virustotal.com) (روابط التقارير في نهاية ملاحظات إصداره).
يفتح rustyfiles من تلقاء نفسه ويظهر في قائمة Start. بلا كلمة مرور للمسؤول؛ وتُثبَّت التحديثات
بهدوء في الخلفية.

**macOS (نسخة تجريبية).** [نزّل rustyfiles-mac.dmg](https://github.com/gelenmedya/rustyfiles/releases/latest/download/rustyfiles-mac.dmg)،
وافتحه واسحب rustyfiles إلى Applications. وهو موقّع ومصدّق (notarized) من Apple، فيُفتح كأي
تطبيق Mac آخر.
أو عبر [Homebrew](https://brew.sh)، من [tap](https://github.com/gelenmedya/homebrew-rustyfiles) الخاص به:

</div>

```
brew install --cask gelenmedya/rustyfiles/rustyfiles
```

<details>
<summary dir="rtl"><b>Scoop، والإصدار المحمول، و ARM64، ومدير الملفات الافتراضي، وإلغاء التثبيت</b></summary>

<div dir="rtl">

**عبر [Scoop](https://scoop.sh):**

</div>

```powershell
scoop bucket add rustyfiles https://github.com/gelenmedya/scoop-rustyfiles
scoop install rustyfiles/rustyfiles
```

<div dir="rtl">

**المحمول أو ARM64:** يوجد ملف zip محمول ومثبّت ARM64 (`rustyfiles-win-arm64-Setup.exe`) في
صفحة [Releases](https://github.com/gelenmedya/rustyfiles/releases). يلزم Windows 11
(ولم يُختبر Windows 10). نسخة لنظام Linux قيد الإنجاز على main؛ ولا يوجد تنزيل لنظام Linux بعد.

**المجلدات و <kbd>Win</kbd>+<kbd>E</kbd> في rustyfiles:** فعّل Settings › Advanced › Set as
default file manager. يمكنك إيقافه في أي وقت.

**إلغاء التثبيت** كأي تطبيق، من Windows Settings › Apps. يعود كل ما غيّره rustyfiles إلى
File Explorer.

**مربعات الحوار Open/Save في التطبيقات الأخرى تفشل أو تتعطل** بعد إزالة ملفات rustyfiles دون
إلغاء تثبيت (بسبب برنامج فحص فيروسات أو تحديث تالف)؟ يكفي تشغيل rustyfiles مرة أخرى لإصلاح ذلك. وإن لم يعد
يعمل، فإن أمر PowerShell هذا يعيد لكل تطبيق مربع الحوار الأصلي في Windows:

</div>

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "HKCU:\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"
```

<div dir="rtl">

**لم يعد أي مجلد يُفتح** («Windows cannot access the specified device, path, or file») بعد أن
أزال برنامج فحص فيروسات ملفات rustyfiles؟ ما زال المدخل الذي يرسل المجلدات إلى rustyfiles موجودًا
ويشير إلى برنامج لم يعد موجودًا. افتح PowerShell (Win+R، ثم `powershell`) وأعد المجلدات إلى File
Explorer:

</div>

```powershell
Remove-Item -Recurse "HKCU:\Software\Classes\Folder\shell\open", "HKCU:\Software\Classes\Folder\shell\explore", "HKCU:\Software\Classes\rustyfiles.Archive" -ErrorAction SilentlyContinue
```

</details>

<details>
<summary dir="rtl"><b>البناء من المصدر</b></summary>

<div dir="rtl">

تحتاج إلى [Rust](https://rustup.rs) 1.95 أو أحدث وإلى Visual Studio Build Tools مع
حزمة «Desktop development with C++» (إحدى الاعتماديات، zstd، تُصرَّف فيها شيفرة C).

</div>

```powershell
git clone https://github.com/gelenmedya/rustyfiles
cd rustyfiles
.\scripts\install.ps1            # يبني ثم يثبّت للمستخدم الحالي
.\scripts\install.ps1 -Default   # ويجعله أيضًا مدير الملفات الافتراضي
.\scripts\install.ps1 -Uninstall
```

<div dir="rtl">

يشغّله الأمر `cargo run --release -p rf-app --bin rustyfiles` دون تثبيت. يقع تطبيق macOS في `macos/` و
`crates/rf-mac`، خارج مساحة عمل Windows.

</div>

</details>

<div dir="rtl">

**أسئلة أو أفكار؟** تفضّل بإلقاء التحية على [Discord](https://discord.gg/rustyfiles)، أو زُر
[rustyfiles.com](https://rustyfiles.com).

## تحت الغطاء

<details>
<summary><b>لوحة المفاتيح</b></summary>

| المفاتيح | الإجراء |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>T</kbd> / <kbd>Ctrl</kbd>+<kbd>W</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | علامة تبويب جديدة، وإغلاق علامة التبويب، وإعادة فتح علامة تبويب مغلقة |
| <kbd>Ctrl</kbd>+<kbd>L</kbd> أو <kbd>Alt</kbd>+<kbd>D</kbd> | شريط العنوان |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | بحث (الضغط على <kbd>Enter</kbd> يبحث في المجلدات الفرعية أيضًا) |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> أو <kbd>F1</kbd> | لوحة الأوامر (Command palette) |
| <kbd>Ctrl</kbd>+<kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd> | العثور على مجلد زرته، والعثور على علامة تبويب |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>1</kbd> … <kbd>6</kbd> | التفاصيل، والشبكة، والأعمدة، والبطاقات، والقائمة، والصور |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd>، <kbd>F6</kbd> | لوحة مزدوجة، والتبديل بين اللوحتين |
| <kbd>Shift</kbd>+<kbd>F5</kbd> / <kbd>Shift</kbd>+<kbd>F6</kbd> | نسخ، ونقل إلى اللوحة الأخرى |
| <kbd>Shift</kbd>+<kbd>F2</kbd> | مقارنة اللوحتين |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>D</kbd> | تكرار |
| <kbd>Alt</kbd>+<kbd>P</kbd>، <kbd>Ctrl</kbd>+<kbd>B</kbd> | لوحة المعاينة، والشريط الجانبي |
| <kbd>Space</kbd> | DirectLook |
| <kbd>F2</kbd> | إعادة تسمية (إعادة تسمية مجمعة عند تحديد عدة عناصر) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | تراجع، وإعادة |
| <kbd>Ctrl</kbd>+<kbd>H</kbd> | إظهار العناصر المخفية |

يمكن تغيير كل اختصار من Settings › Actions: انقر أمرًا، ثم اضغط المفاتيح الجديدة.

</details>

<details>
<summary><b>هيكل المشروع</b></summary>

| الحزمة (Crate) | ما تحويه |
|---|---|
| `crates/rf-app` | واجهة Windows، وبرنامجاها: `rustyfiles` و `directlook` (`src/look/`) |
| `crates/rf-win` | التكامل مع Windows وصدفته، ومحرك عمليات الملفات |
| `crates/rf-core` | النموذج المشترك بين المنصتين: المواقع، وسجل التنقل، والعناصر، والتنسيقات |
| `crates/rf-archive` | عمليات الأرشيف: التصفح، والاستخراج، والإنشاء، والتعديل |
| `crates/rf-nearby` | Ferry، مشترك مع تطبيق macOS |
| `crates/rf-convert` | نواة المحوّل: ما يتحول إلى ماذا، والكتابة |
| `crates/rf-launcher` | ملف `rustyfiles.exe` الصغير الذي يضعه المثبّت بجوار التطبيق |
| `crates/rf-linux` | نسخة Linux، قيد الإنجاز |
| `crates/rf-player` | مشغّل الفيديو والصوت في DirectLook |
| `crates/rustdecoder` | محرك الفيديو الخاص بنا، قيد الإنجاز: MP4/MOV و MKV/WebM؛ فك ترميز H.264 و HEVC و VP9 و AV1 على بطاقة الرسوميات عبر D3D11 Video، مطابق بت ببت لـ ffmpeg / dav1d في اختباراته؛ و ProRes و DNxHR على CPU؛ والصوت ومزامنة الصوت والصورة ([التصميم](docs/design/rustdecoder.md)) |
| `macos/`، `crates/rf-mac` | تطبيق macOS (AppKit) وجسره إلى نواة Rust |

بُنيت واجهة Windows باستخدام [GPUI](https://gpui.rs)، الإطار الذي يقف خلف محرر Zed. وطبقته الخاصة بـ
Windows تفرّع (fork) يضيف التبديل بين GPU و CPU:
[gelenmedya/gpui-pre-windows](https://github.com/gelenmedya/gpui-pre-windows).

</details>

<details>
<summary><b>متغيرات البيئة</b></summary>

| المتغير | التأثير |
|---|---|
| `RUSTYFILES_RENDERER` = `gpu` أو `cpu` أو `auto` | فرض مكان رسم النافذة |
| `RUSTYFILES_CONFIG_DIR` = مجلد | حفظ الإعدادات في مجلد آخر (للاستخدام المحمول) |
| `RUSTYFILES_MULTI_INSTANCE=1` | السماح بعدة نسخ في وقت واحد (للاختبارات) |
| `RUSTYFILES_FRAME_LOG=1` | تسجيل أزمنة الإطارات |
| `RUSTYFILES_LOOK_TRACE=1` | تسجيل أزمنة DirectLook في stderr |
| `RUSTYFILES_MUTE=1` | يعمل DirectLook بلا صوت (للاختبارات) |

تُخزَّن الإعدادات في `%APPDATA%\rustyfiles\settings.toml`، وإعدادات DirectLook في `directlook.toml` بجواره.

</details>

<details>
<summary><b>كيف صُنع</b></summary>

كُتب rustyfiles بأدوات برمجة بالذكاء الاصطناعي، وهذا ليس سرًا. مطوّر واحد يقرر ما يُبنى
وكيف ينبغي أن يتصرف، ويجرّب كل تغيير على حاسوب حقيقي (شاشتان، وعمل يومي)
ويرفض ما لا يصمد. يكتب الذكاء الاصطناعي جزءًا كبيرًا من الشيفرة؛ لكنه لا يقرر ما يُطلق.

وما يُبقي ذلك أمينًا:

- **الاختبارات.** يعمل أكثر من 4,000 اختبار آلي قبل دفع أي تغيير.
- **القياسات.** تأتي أرقام السرعة من اختبار مدمج في التطبيق (Settings › Speed test)،
  فيمكن لأي شخص التحقق منها على جهازه.
- **البلاغات.** تأتي الأخطاء ممن يستخدمونه. يُجاب عن كل بلاغ، ويُنفَّذ الإصلاح
  علنًا، ويُطلب ممن أبلغ تجربته قبل إغلاق البلاغ.
- **الشيفرة.** كلها هنا بترخيص MIT، لتُقرأ وتُحكم عليها.

لماذا Rust: يجب أن يبقى مدير الملفات سريعًا مع 100,000 ملف في مجلد، ولا يجوز أن يفقد بيانات أي أحد
أبدًا. تمنح Rust السرعة دون جامع نفايات (garbage collector)، وتستبعد فئات كاملة من الأعطال قبل
الإصدار. rustyfiles تطبيق جديد مكتوب من الصفر، وليس إعادة كتابة لـ Explorer؛ وهو يعمل بجوار
Explorer ولا يغيّر شيئًا من Windows على القرص.

</details>

## الحالة

rustyfiles ما زال فتيًا، ويستخدمه مطوّره كل يوم بدلًا من Explorer. تطبيق macOS هو أول
نسخة تجريبية على النواة نفسها، ونسخة Linux تنمو على main. تقارير الأخطاء وطلبات السحب (pull requests) مرحّب بها.

## في الصحافة

- [Windows File Explorer feels boring after switching to this free, open-source file manager](https://www.howtogeek.com/windows-file-explorer-boring-switching-to-free-open-source-file-manager/)، How-To Geek، ديسمبر 2026
- [RustyFiles for Windows 11: File Explorer Alternative Adds Dual Panes, Fast Previews and Malware Warnings](https://windowsforum.com/news/rustyfiles-for-windows-11-file-explorer-alternative-adds-dual-panes-fast-previews-and-malware-warnings.456774/)، WindowsForum، ديسمبر 2026

## مُدرج في

- [AlternativeTo](https://alternativeto.net/software/rustyfiles/about/)، بوصفه بديلًا لـ File Explorer
- [Awesome GPUI](https://github.com/zed-industries/awesome-gpui#productivity)، في قسم Productivity
- [Awesome Rust](https://github.com/rust-unofficial/awesome-rust#file-manager)، في قسم File manager
- [Scoop](https://scoop.sh)، من bucket الخاص به (انظر [التثبيت](#التثبيت))
- [Homebrew](https://brew.sh)، من tap الخاص به (انظر [التثبيت](#التثبيت))

## المساهمون

أرسل أكثر من مئة شخص شيفرة إلى rustyfiles. وهؤلاء أكثرهم إسهامًا حتى الآن: [oakawol](https://github.com/oakawol)، [denfry](https://github.com/denfry)، [ElectroUndead](https://github.com/ElectroUndead)، [pham-noah](https://github.com/pham-noah)، [MSedgeMC](https://github.com/MSedgeMC)، [NKrN2](https://github.com/NKrN2)، [jokwa135](https://github.com/jokwa135)، [ericplane](https://github.com/ericplane)، [EgeKayseri](https://github.com/EgeKayseri)، [RightFS](https://github.com/RightFS)، [Ruchir317](https://github.com/Ruchir317)، [JosueMeserom](https://github.com/JosueMeserom).

وجدوا مشكلات أمنية وأبلغوا عنها سرًّا، لكي تُصلَح قبل أن يعلم بها أحد غيرهم: [Ruchir317](https://github.com/Ruchir317)، [ericplane](https://github.com/ericplane)، [nqt-mnm](https://github.com/nqt-mnm)، [Liam-G](https://github.com/Liam-G)، [AlvistCruise](https://github.com/AlvistCruise)، [pmrochen](https://github.com/pmrochen).

وكل من فتح بلاغًا أو اختبر نسخة تجريبية أو أجاب أحدًا على Discord هو جزء من هذا أيضًا. القائمة الكاملة على [GitHub](https://github.com/gelenmedya/rustyfiles/graphs/contributors).

## الداعمون

rustyfiles مجاني ويبقى مجانيًا. هؤلاء الأشخاص يدعمون عمله عبر [GitHub Sponsors](https://github.com/sponsors/gelenmedya) و [Buy Me a Coffee](https://buymeacoffee.com/ozerguzel). شكرًا لكم!

- [mul0095](https://github.com/mul0095)
- [nqt-mnm](https://github.com/nqt-mnm)

## شكر وتقدير

يقوم rustyfiles على أعمال الآخرين، واستعار كثيرًا من الأفكار في الطريق.

أظهر [Files](https://github.com/files-community/Files) ما يمكن أن يكون عليه مدير ملفات حديث لنظام Windows.
كانت قائمة ميزاته قائمتنا المرجعية، وشكّلت إعداداته وتخطيطه إعداداتنا وتخطيطنا، وكان نهجه في
استبدال Explorer بوصفه مدير الملفات الافتراضي دليلًا لنهجنا. شكرًا لمجتمع Files.

[GPUI](https://gpui.rs)، إطار واجهة المستخدم الخاص بمحرر [Zed](https://github.com/zed-industries/zed)،
يرسم كل بكسل في rustyfiles على Windows عبر GPU، وهو ما يجعل نافذة بهذه السرعة ممكنة. شكرًا
لفريق Zed على بنائه ومشاركته، ولـ [Longbridge](https://github.com/longbridge/gpui-kit)
على gpui-kit، المكوّنات التي نبني عليها.

يتبع DirectLook فكرة Quick Look في macOS، و [QuickLook](https://github.com/QL-Win/QuickLook)
من Paddy Xu، الذي جلبها إلى Windows أولًا. وتعلّم rarchive تنسيق RAR من شيفرة UnRAR المصدرية
التي كتبها Alexander Roshal.

بُني باستخدام [windows-rs](https://github.com/microsoft/windows-rs)، و [Velopack](https://velopack.io)
(للتثبيت والتحديثات)، وأيقونات [Lucide](https://lucide.dev)، و [zip](https://github.com/zip-rs/zip2)،
و [sevenz-rust2](https://github.com/hasenbanck/sevenz-rust)، و [tar](https://github.com/alexcrichton/tar-rs)،
و [notify](https://github.com/notify-rs/notify) وكثير غيرها من الحزم (crates). تستخدم الصور
الخط [Bricolage Grotesque](https://github.com/ateliertriay/bricolage) من Atelier Triay،
و [Instrument Sans](https://fonts.google.com/specimen/Instrument+Sans) و
[Doto](https://fonts.google.com/specimen/Doto). وخط الواجهة المدمج Inal Sans هو
[Cal Sans UI](https://github.com/calcom/sans-ui) من Mark Davis، بعد إعادة تسميته وإضافة تلميحات العرض (hinting) إليه (SIL OFL 1.1، في
`crates/rf-app/assets/fonts`).

## سياسة توقيع الشيفرة

توقيع شيفرة مجاني توفره [SignPath.io](https://about.signpath.io)، والشهادة من [SignPath Foundation](https://signpath.org).

لا يُوقَّع إلا الملفات المبنية من هذا المستودع بواسطة سير عمل الإصدار في GitHub Actions، ويُعتمد كل إصدار يدويًا قبل
توقيعه. أما البرامج القادمة من مشاريع أخرى والمرفقة مع rustyfiles فلا نوقّعها نحن.

- أصحاب صلاحية الإيداع (Committers) والمراجعون: [gelenmedya](https://github.com/gelenmedya). يراجع هؤلاء طلبات السحب الواردة من مساهمين آخرين
  قبل دمجها.
- المعتمِدون: [gelenmedya](https://github.com/gelenmedya).

الخصوصية: لا يتضمن rustyfiles أي قياس عن بُعد (telemetry). ولن ينقل هذا البرنامج أي معلومات إلى أنظمة أخرى متصلة بالشبكة ما لم
يطلب المستخدم أو الشخص الذي يثبّته أو يشغّله ذلك تحديدًا. الاتصالات التي يمكنه إجراؤها، وطريقة إيقاف كل منها، مدرجة في
[سياسة الخصوصية](PRIVACY.md).

## الترخيص

MIT، انظر [LICENSE](LICENSE). يحتفظ تفرّع GPUI بترخيص Apache-2.0 الخاص بـ Zed في مستودعها الخاص.

</div>
