/**
 * Arabic UI dictionary and error-code translations.
 * Keeping all Arabic strings in the UI layer guarantees `launcher-core` stays
 * 100% language-neutral and adheres to mediahub-rs Rust crate hygiene.
 */

export const AR = {
  shell: {
    brand: "ميديا هب", navSearch: "البحث", navQueue: "قائمة التنزيل",
    navLibrary: "المكتبة", navSettings: "الإعدادات",
    weakPcOn: "وضع الأداء الخفيف مفعّل", weakPcOff: "الوضع القياسي للأداء",
    downloading: (a,t)=>`جاري تنزيل ${a} من ${t} عناصر`,
    paused: (c,t)=>`التنزيل متوقف مؤقتاً (${c}/${t} مكتمل)`,
    completed: (c,t)=>`اكتمل ${c} من ${t} عناصر`,
    adTag: "إعلان", adTitle: "مساحة إعلانية اختيارية",
    adBody: "تدعم هذه المساحة تطوير مشغّل ميديا هب المجاني. يمكنك إغلاقها في أي وقت من الزر أعلاه، وإعادة إظهارها لاحقاً من الإعدادات.",
    adHide: "إخفاء هذه المساحة", adClose: "إغلاق الإعلان",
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
    remove: "حذف من الفهرس",
    empty: "لا توجد ملفات في المكتبة بعد. ستظهر التنزيلات المكتملة هنا تلقائياً.",
  },
  settings: {
    title: "الإعدادات",
    subtitle: "اضبط الأداء للأجهزة الضعيفة، التزامن، ومسار الحفظ.",
    downloadDir: "مجلد حفظ التنزيلات",
    downloadDirDesc: "المسار الافتراضي لحفظ ملفات الفيديو والصوت المكتملة.",
    weakPcMode: "وضع الجهاز الضعيف (Ryzen 3 3400G / Vega 11)",
    weakPcModeDesc: "يحد التزامن إلى ملفين كحد أقصى ويستخدم أجزاء 512 KiB لتقليل الضغط على المعالج والذاكرة.",
    maxConcurrency: "الحد الأقصى للتنزيلات المتزامنة",
    maxConcurrencyDesc: "عدد التنزيلات النشطة في نفس الوقت (يُقفل على 2 عند تفعيل وضع الجهاز الضعيف).",
    avoidAv1: "تجنب ترميز AV1",
    avoidAv1Desc: "يفضّل H.264 / VP9 لتفادي استهلاك المعالج في فك ترميز AV1 البرمجي على Vega 11.",
    defaultFormat: "الصيغة الافتراضية",
    defaultFormatDesc: "الصيغة المختارة تلقائياً في شاشة البحث.",
    showAd: "إظهار مساحة الإعلان الجانبية",
    showAdDesc: "يمكنك إعادة إظهار أو إخفاء المساحة الإعلانية الجانبية في أي وقت.",
    language: "لغة الواجهة", languageDesc: "اختر لغة الواجهة واتجاهها.",
    engineUpdate: "تحديث المحرك (mh)",
    engineUpdateDesc: "حدّث محرك التنزيل بس من غير إعادة تثبيت اللانشر.",
    engineCheck: "فحص التحديث", engineApply: "تحديث المحرك", engineRollback: "الرجوع للنسخة السابقة",
    engineChecking: "جاري الفحص...", engineApplying: "جاري تنزيل المحرك والتحقق منه...", engineRollingBack: "جاري الرجوع...",
    engineInstalled: (v)=>v?`النسخة المثبتة: ${v}`:"المحرك غير مثبت من اللانشر بعد",
    engineAvailable: (v)=>`في نسخة جديدة: ${v}`, engineUpToDate: "المحرك محدّث",
    engineApplied: "تم تحديث المحرك", engineRolledBack: "تم الرجوع للمحرك السابق",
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

/** Formats seconds as MM:SS. */
export function formatDuration(totalSecs) {
  const secs = Math.max(0, Math.floor(totalSecs || 0));
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return `${m}:${String(s).padStart(2, "0")}`;
}

/** Maps a backend ErrorPayload (or JS Error) to an Arabic message. */
export function translateError(err) {
  if (err && typeof err === "object" && err.code && AR.errors[err.code]) {
    return AR.errors[err.code];
  }
  return AR.errors.engine_failure;
}
