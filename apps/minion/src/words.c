/* PS4Upload Minion - the app's two messages in the app's 21 languages (English is the source),
 * shown as the PS4's own notification. UTF-8.
 * SPDX-License-Identifier: GPL-3.0-or-later */
#include <string.h>

#include "minion.h"

static const minion_words WORDS[] = {
    {"en",
     "PS4Upload Minion: Minion isn't running on this PS4. Start the PS4Upload helper (send it from the PS4Upload app, or load it at boot), and check that Minion is on in the app: Settings › This PS4 › Minion.",
     "PS4Upload Minion couldn't open the Internet Browser. Open it from the Library and type {url}"},
    {"zh-CN",
     "PS4Upload Minion：这台 PS4 上的 Minion 没有运行。请启动 PS4Upload 助手（从 PS4Upload 应用发送，或在开机时加载），并在应用的 设置 › 这台 PS4 › Minion 中确认 Minion 已开启。",
     "PS4Upload Minion 无法打开互联网浏览器。请从资料库中打开它，并输入 {url}"},
    {"zh-TW",
     "PS4Upload Minion：這台 PS4 上的 Minion 沒有執行。請啟動 PS4Upload 小幫手（從 PS4Upload 應用程式傳送，或在開機時載入），並在應用程式的 設定 › 這台 PS4 › Minion 中確認 Minion 已開啟。",
     "PS4Upload Minion 無法開啟網際網路瀏覽器。請從媒體庫開啟它，並輸入 {url}"},
    {"hi",
     "PS4Upload Minion: इस PS4 पर Minion नहीं चल रहा है। PS4Upload हेल्पर शुरू करें (PS4Upload ऐप से भेजें, या चालू होते समय लोड करें), और ऐप में सेटिंग्स › यह PS4 › Minion में देखें कि Minion चालू है।",
     "PS4Upload Minion Internet Browser नहीं खोल सका। इसे Library से खोलें और {url} टाइप करें"},
    {"es",
     "PS4Upload Minion: Minion no está funcionando en esta PS4. Inicia el asistente de PS4Upload (envíalo desde la app PS4Upload o cárgalo al arrancar) y comprueba que Minion está activado en la app: Ajustes › Esta PS4 › Minion.",
     "PS4Upload Minion no pudo abrir el navegador de internet. Ábrelo desde la Biblioteca y escribe {url}"},
    {"ar",
     "PS4Upload Minion: ‏Minion لا يعمل على جهاز PS4 هذا. شغّل مساعد PS4Upload (أرسله من تطبيق PS4Upload أو حمّله عند التشغيل)، وتأكّد أن Minion مفعّل في التطبيق: الإعدادات › جهاز PS4 هذا › Minion.",
     "تعذّر على PS4Upload Minion فتح متصفح الإنترنت. افتحه من المكتبة واكتب {url}"},
    {"bn",
     "PS4Upload Minion: এই PS4-এ Minion চলছে না। PS4Upload হেল্পার চালু করুন (PS4Upload অ্যাপ থেকে পাঠান, বা চালু হওয়ার সময় লোড করুন), এবং অ্যাপে সেটিংস › এই PS4 › Minion-এ দেখুন Minion চালু আছে কি না।",
     "PS4Upload Minion ইন্টারনেট ব্রাউজার খুলতে পারেনি। লাইব্রেরি থেকে এটি খুলে {url} লিখুন"},
    {"pl",
     "PS4Upload Minion: Minion nie działa na tej PS4. Uruchom pomocnika PS4Upload (wyślij go z aplikacji PS4Upload lub wczytuj przy starcie) i sprawdź, czy Minion jest włączony w aplikacji: Ustawienia › Ta PS4 › Minion.",
     "PS4Upload Minion nie mógł otworzyć przeglądarki internetowej. Otwórz ją z Biblioteki i wpisz {url}"},
    {"pt-BR",
     "PS4Upload Minion: o Minion não está rodando neste PS4. Inicie o assistente do PS4Upload (envie pelo app PS4Upload ou carregue ao ligar) e confira se o Minion está ligado no app: Configurações › Este PS4 › Minion.",
     "O PS4Upload Minion não conseguiu abrir o Navegador de Internet. Abra-o pela Biblioteca e digite {url}"},
    {"ru",
     "PS4Upload Minion: Minion не запущен на этой PS4. Запустите помощника PS4Upload (отправьте его из приложения PS4Upload или загружайте при включении) и проверьте, что Minion включён в приложении: Настройки › Эта PS4 › Minion.",
     "PS4Upload Minion не смог открыть интернет-браузер. Откройте его из Библиотеки и введите {url}"},
    {"ja",
     "PS4Upload Minion: この PS4 で Minion が動いていません。PS4Upload のヘルパーを起動し（PS4Upload アプリから送るか、起動時に読み込む）、アプリの 設定 › この PS4 › Minion で Minion がオンか確認してください。",
     "PS4Upload Minion はインターネットブラウザーを開けませんでした。ライブラリーから開いて {url} を入力してください"},
    {"de",
     "PS4Upload Minion: Minion läuft auf dieser PS4 nicht. Starte den PS4Upload-Helfer (sende ihn aus der PS4Upload-App oder lade ihn beim Einschalten) und prüfe, ob Minion in der App an ist: Einstellungen › Diese PS4 › Minion.",
     "PS4Upload Minion konnte den Internet-Browser nicht öffnen. Öffne ihn über die Bibliothek und gib {url} ein"},
    {"fr",
     "PS4Upload Minion : Minion ne fonctionne pas sur cette PS4. Lancez l'assistant PS4Upload (envoyez-le depuis l'app PS4Upload ou chargez-le au démarrage), puis vérifiez que Minion est activé dans l'app : Réglages › Cette PS4 › Minion.",
     "PS4Upload Minion n'a pas pu ouvrir le navigateur Internet. Ouvrez-le depuis la Bibliothèque et tapez {url}"},
    {"ko",
     "PS4Upload Minion: 이 PS4에서 Minion이 실행 중이 아닙니다. PS4Upload 헬퍼를 시작하고(PS4Upload 앱에서 보내거나 PS4를 켤 때 불러오기), 앱의 설정 › 이 PS4 › Minion에서 Minion이 켜져 있는지 확인하세요.",
     "PS4Upload Minion이 인터넷 브라우저를 열지 못했습니다. 라이브러리에서 열고 {url}을(를) 입력하세요"},
    {"tr",
     "PS4Upload Minion: Minion bu PS4'te çalışmıyor. PS4Upload yardımcısını başlat (PS4Upload uygulamasından gönder ya da açılışta yükle) ve uygulamada Ayarlar › Bu PS4 › Minion bölümünde Minion'un açık olduğunu kontrol et.",
     "PS4Upload Minion İnternet Tarayıcısını açamadı. Onu Kitaplık'tan aç ve {url} yaz"},
    {"vi",
     "PS4Upload Minion: Minion không chạy trên PS4 này. Hãy khởi động trình hỗ trợ PS4Upload (gửi từ ứng dụng PS4Upload, hoặc tải khi bật máy) và kiểm tra Minion đang bật trong ứng dụng: Cài đặt › PS4 này › Minion.",
     "PS4Upload Minion không mở được Trình duyệt Internet. Hãy mở nó từ Thư viện và nhập {url}"},
    {"id",
     "PS4Upload Minion: Minion tidak berjalan di PS4 ini. Jalankan helper PS4Upload (kirim dari aplikasi PS4Upload, atau muat saat PS4 menyala), lalu pastikan Minion menyala di aplikasi: Pengaturan › PS4 ini › Minion.",
     "PS4Upload Minion tidak bisa membuka Internet Browser. Buka dari Perpustakaan lalu ketik {url}"},
    {"it",
     "PS4Upload Minion: Minion non è in funzione su questa PS4. Avvia l'assistente di PS4Upload (invialo dall'app PS4Upload o caricalo all'avvio) e controlla che Minion sia attivo nell'app: Impostazioni › Questa PS4 › Minion.",
     "PS4Upload Minion non è riuscito ad aprire il browser Internet. Aprilo dalla Raccolta e digita {url}"},
    {"th",
     "PS4Upload Minion: Minion ไม่ได้ทำงานบน PS4 เครื่องนี้ ให้เริ่มตัวช่วย PS4Upload (ส่งจากแอป PS4Upload หรือโหลดตอนเปิดเครื่อง) แล้วตรวจว่า Minion เปิดอยู่ในแอป: การตั้งค่า › PS4 เครื่องนี้ › Minion",
     "PS4Upload Minion เปิดอินเทอร์เน็ตเบราว์เซอร์ไม่ได้ ให้เปิดจากคลังแล้วพิมพ์ {url}"},
    {"hu",
     "PS4Upload Minion: a Minion nem fut ezen a PS4-en. Indítsd el a PS4Upload segédet (küldd el a PS4Upload appból, vagy töltsd be bekapcsoláskor), és nézd meg, hogy a Minion be van-e kapcsolva az appban: Beállítások › Ez a PS4 › Minion.",
     "A PS4Upload Minion nem tudta megnyitni az Internet Browsert. Nyisd meg a Könyvtárból, és írd be: {url}"},
    {"fa",
     "PS4Upload Minion: ‏Minion روی این PS4 اجرا نمی‌شود. دستیار PS4Upload را اجرا کنید (از برنامهٔ PS4Upload ارسالش کنید یا هنگام روشن شدن بارگذاری‌اش کنید)، و بررسی کنید که Minion در برنامه روشن باشد: تنظیمات › این PS4 › Minion.",
     "PS4Upload Minion نتوانست مرورگر اینترنت را باز کند. آن را از کتابخانه باز کنید و {url} را بنویسید"},
};

#define COUNT (sizeof WORDS / sizeof WORDS[0])

const minion_words *minion_words_all(size_t *count) {
    *count = COUNT;
    return WORDS;
}

const minion_words *minion_words_for(int id) {
    /* SCE_SYSTEM_SERVICE_PARAM_ID_LANG, as PS4Upload Play maps it (apps/play/src/ui/i18n.cpp);
     * regional variants share one translation. */
    const char *want;
    size_t i;
    switch (id) {
    case 0: want = "ja"; break;
    case 2: case 22: want = "fr"; break;
    case 3: case 20: want = "es"; break;
    case 4: want = "de"; break;
    case 5: want = "it"; break;
    case 7: case 17: want = "pt-BR"; break;
    case 8: want = "ru"; break;
    case 9: want = "ko"; break;
    case 10: want = "zh-TW"; break;
    case 11: want = "zh-CN"; break;
    case 16: want = "pl"; break;
    case 19: want = "tr"; break;
    case 21: want = "ar"; break;
    case 24: want = "hu"; break;
    case 27: want = "th"; break;
    case 28: want = "vi"; break;
    case 29: want = "id"; break;
    default: want = "en"; break;
    }
    for (i = 0; i < COUNT; i++)
        if (strcmp(WORDS[i].code, want) == 0) return &WORDS[i];
    return &WORDS[0];
}
