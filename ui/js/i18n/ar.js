/**
 * Arabic UI dictionary (Modern Standard Arabic) and formatting helpers.
 * Keeping all localized strings in the UI layer guarantees `launcher-core` stays
 * 100% language-neutral.
 */

export const AR = {
  shell: {
    pageTitle: "ميديا هب — MediaHub Launcher",
    navAriaLabel: "التنقل الرئيسي",
    adAriaLabel: "مساحة إعلانية",
    brand: "ميديا هب",
    navSearch: "البحث",
    navQueue: "قائمة التنزيل",
    navLibrary: "المكتبة",
    navSettings: "الإعدادات",
    weakPcOn: "وضع الأداء الخفيف مفعّل",
    weakPcOff: "الوضع القياسي للأداء",
    downloading: (a, t) => `جاري تنزيل ${a} من ${t} عناصر`,
    paused: (c, t) => `التنزيل متوقف مؤقتاً (${c}/${t} مكتمل)`,
    failed: (f, t) => `فشل ${f} من ${t} عناصر`,
    completed: (c, t) => `اكتمل ${c} من ${t} عناصر`,
    adTag: "إعلان",
    adTitle: "مساحة إعلانية اختيارية",
    adBody:
      "تدعم هذه المساحة تطوير مشغّل ميديا هب المجاني. يمكنك إغلاقها في أي وقت من الزر أعلاه، وإعادة إظهارها لاحقاً من الإعدادات.",
    adHide: "إخفاء هذه المساحة",
    adClose: "إغلاق الإعلان",
    bootstrapError: "تعذّر الاتصال بخدمة التطبيق. يرجى المحاولة مرة أخرى.",
    retry: "إعادة المحاولة",
    closeToast: "إغلاق الإشعار",
  },
  formats: {
    video1080p: "فيديو 1080p (MP4)",
    video720p: "فيديو 720p (MP4)",
    video480p: "فيديو 480p (MP4)",
    audio_opus: "صوت عالي الجودة (Opus)",
    audio_mp3: "صوت متوافق (MP3)",
  },
  statuses: {
    queued: "في الانتظار",
    downloading: "جاري التنزيل",
    paused: "متوقف مؤقتاً",
    completed: "مكتمل",
    failed: "فشل",
    canceled: "ملغي",
  },
  errors: {
    empty_query: "يرجى إدخال كلمة بحث أولاً.",
    job_not_found: "تعذّر العثور على مهمة التنزيل المطلوبة.",
    duplicate_job: "هذا العنصر قيد التنزيل أو موجود بالفعل في القائمة بنفس الصيغة.",
    invalid_state_transition: "لا يمكن تنفيذ هذا الإجراء في الحالة الحالية للمهمة.",
    library_item_not_found: "العنصر غير موجود في المكتبة.",
    invalid_settings: "قيمة الإعدادات غير صالحة.",
    engine_failure: "حدث خطأ في محرك التنزيل.",
    io_failure: "تعذّر القراءة أو الكتابة على القرص.",
    serialization_failure: "تعذّر حفظ البيانات محلياً.",
  },
  search: {
    title: "البحث عن الوسائط",
    subtitle: "ابحث في الفهرس وأضف العناصر مباشرة إلى قائمة التنزيل المدارة.",
    placeholder: "ابحث بالعنوان أو القناة (مثال: Rust أو Tauri أو GPUI)...",
    submit: "بحث",
    loading: "جاري البحث...",
    noResults: "لم يتم العثور على نتائج مطابقة لبحثك.",
    formatAriaLabel: "اختيار الصيغة",
    addToQueue: "إضافة للقائمة",
    emptyHint: "اكتب كلمة للبدء، أو جرّب البحث عن Rust أو Tauri.",
    addedToast: "تمت إضافة العنصر إلى قائمة التنزيل.",
  },
  queue: {
    title: "قائمة التنزيل",
    subtitle: "متابعة التقدم الكلي وتقدم كل ملف على حدة مع تحكم فوري.",
    clearFinished: "مسح المكتمل والملغي",
    pause: "إيقاف مؤقت",
    resume: "استئناف",
    cancel: "إلغاء",
    empty: "قائمة التنزيل فارغة حالياً. أضف ملفات من شاشة البحث.",
  },
  library: {
    title: "المكتبة المحلية",
    subtitle: "العناصر المكتملة والمفهرسة على جهازك.",
    filterPlaceholder: "تصفية المكتبة بالعنوان أو القناة...",
    openFolder: "فتح المجلد",
    remove: "حذف من الفهرس",
    empty: "لا توجد ملفات في المكتبة بعد. ستظهر التنزيلات المكتملة هنا تلقائياً.",
    noMatches: "لا توجد عناصر مطابقة لنص التصفية.",
  },
  settings: {
    title: "الإعدادات",
    subtitle: "اضبط الأداء للأجهزة الضعيفة، التزامن، ومسار الحفظ.",
    downloadDir: "مجلد حفظ التنزيلات",
    downloadDirDesc: "المسار الافتراضي لحفظ ملفات الفيديو والصوت المكتملة.",
    weakPcMode: "وضع الجهاز الضعيف (Ryzen 3 3400G / Vega 11)",
    weakPcModeDesc:
      "يحد التزامن إلى ملفين كحد أقصى ويستخدم أجزاء 512 KiB لتقليل الضغط على المعالج والذاكرة.",
    maxConcurrency: "الحد الأقصى للتنزيلات المتزامنة",
    maxConcurrencyDesc: "عدد التنزيلات النشطة في نفس الوقت (يُقفل على 2 عند تفعيل وضع الجهاز الضعيف).",
    avoidAv1: "تجنب ترميز AV1",
    avoidAv1Desc: "يفضّل H.264 / VP9 لتفادي استهلاك المعالج في فك ترميز AV1 البرمجي على Vega 11.",
    defaultFormat: "الصيغة الافتراضية",
    defaultFormatDesc: "الصيغة المختارة تلقائياً في شاشة البحث.",
    showAd: "إظهار مساحة الإعلان الجانبية",
    showAdDesc: "يمكنك إعادة إظهار أو إخفاء المساحة الإعلانية الجانبية في أي وقت.",
    language: "لغة الواجهة",
    languageDesc: "اختر لغة الواجهة واتجاهها.",
    engineUpdate: "تحديث المحرك (mh)",
    engineUpdateDesc: "حدّث محرك التنزيل فقط دون الحاجة لإعادة تثبيت المشغّل.",
    engineCheck: "فحص التحديث",
    engineApply: "تحديث المحرك",
    engineRollback: "الرجوع إلى الإصدار السابق",
    engineChecking: "جاري الفحص...",
    engineApplying: "جاري تنزيل المحرك والتحقق منه...",
    engineRollingBack: "جاري الرجوع...",
    engineInstalled: (v) => (v ? `الإصدار المثبّت: ${v}` : "المحرك غير مثبّت من المشغّل بعد"),
    engineAvailable: (v) => `يتوفر إصدار جديد: ${v}`,
    engineUpToDate: "المحرك محدّث",
    engineApplied: "تم تحديث المحرك بنجاح.",
    engineRolledBack: "تم الرجوع إلى الإصدار السابق بنجاح.",
    save: "حفظ الإعدادات",
    savedToast: "تم حفظ الإعدادات بنجاح.",
  },
};

/** Formats byte counts into compact human-readable strings (isolated as LTR). */
export function formatBytes(bytes) {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  return `${value.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}

/** Formats seconds as MM:SS or H:MM:SS. */
export function formatDuration(totalSecs) {
  const secs = Math.max(0, Math.floor(totalSecs || 0));
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }
  return `${m}:${String(s).padStart(2, "0")}`;
}
