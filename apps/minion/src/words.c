/* PS4Upload Minion - the app's three messages in the app's 21 languages (English is the source),
 * shown as the PS4's own notification. UTF-8.
 * SPDX-License-Identifier: GPL-3.0-or-later */
#include <string.h>

#include "minion.h"

static const minion_words WORDS[] = {
    {"en",
     "PS4Upload Minion: Minion is off. In the PS4Upload app, open Settings › This PS4 › Minion, turn it on, then open this app again.",
     "PS4Upload Minion: the saved address can't be used. In the PS4Upload app, turn Minion off and on again.",
     "PS4Upload Minion couldn't open the Internet Browser. Open it from the Library and type {url}"},
    {"zh-CN",
     "PS4Upload Minion：Minion 未开启。请在 PS4Upload 应用中打开 设置 › 这台 PS4 › Minion，将其开启，然后再次打开本应用。",
     "PS4Upload Minion：保存的地址无法使用。请在 PS4Upload 应用中关闭 Minion 后再重新开启。",
     "PS4Upload Minion 无法打开互联网浏览器。请从资料库中打开它，并输入 {url}"},
    {"zh-TW",
     "PS4Upload Minion：Minion 未開啟。請在 PS4Upload 應用程式中開啟 設定 › 這台 PS4 › Minion，將其開啟，然後再次開啟本應用程式。",
     "PS4Upload Minion：儲存的網址無法使用。請在 PS4Upload 應用程式中關閉 Minion 後再重新開啟。",
     "PS4Upload Minion 無法開啟網際網路瀏覽器。請從媒體庫開啟它，並輸入 {url}"},
    {"hi",
     "PS4Upload Minion: Minion बंद है। PS4Upload ऐप में सेटिंग्स › यह PS4 › Minion खोलें, इसे चालू करें, फिर यह ऐप दोबारा खोलें।",
     "PS4Upload Minion: सहेजा गया पता इस्तेमाल नहीं हो सकता। PS4Upload ऐप में Minion को बंद करके फिर से चालू करें।",
     "PS4Upload Minion Internet Browser नहीं खोल सका। इसे Library से खोलें और {url} टाइप करें"},
    {"es",
     "PS4Upload Minion: Minion está desactivado. En la app PS4Upload, abre Ajustes › Esta PS4 › Minion, actívalo y vuelve a abrir esta app.",
     "PS4Upload Minion: la dirección guardada no sirve. En la app PS4Upload, desactiva Minion y vuelve a activarlo.",
     "PS4Upload Minion no pudo abrir el navegador de internet. Ábrelo desde la Biblioteca y escribe {url}"},
    {"ar",
     "PS4Upload Minion: ‏Minion متوقف. في تطبيق PS4Upload، افتح الإعدادات › جهاز PS4 هذا › Minion، وشغّله، ثم افتح هذا التطبيق مرة أخرى.",
     "PS4Upload Minion: لا يمكن استخدام العنوان المحفوظ. في تطبيق PS4Upload، أوقف Minion ثم شغّله من جديد.",
     "تعذّر على PS4Upload Minion فتح متصفح الإنترنت. افتحه من المكتبة واكتب {url}"},
    {"bn",
     "PS4Upload Minion: Minion বন্ধ আছে। PS4Upload অ্যাপে সেটিংস › এই PS4 › Minion খুলুন, এটি চালু করুন, তারপর এই অ্যাপটি আবার খুলুন।",
     "PS4Upload Minion: সংরক্ষিত ঠিকানাটি ব্যবহার করা যাচ্ছে না। PS4Upload অ্যাপে Minion বন্ধ করে আবার চালু করুন।",
     "PS4Upload Minion ইন্টারনেট ব্রাউজার খুলতে পারেনি। লাইব্রেরি থেকে এটি খুলে {url} লিখুন"},
    {"pl",
     "PS4Upload Minion: Minion jest wyłączony. W aplikacji PS4Upload otwórz Ustawienia › Ta PS4 › Minion, włącz go i otwórz tę aplikację ponownie.",
     "PS4Upload Minion: zapisanego adresu nie da się użyć. W aplikacji PS4Upload wyłącz Minion i włącz go ponownie.",
     "PS4Upload Minion nie mógł otworzyć przeglądarki internetowej. Otwórz ją z Biblioteki i wpisz {url}"},
    {"pt-BR",
     "PS4Upload Minion: o Minion está desligado. No app PS4Upload, abra Configurações › Este PS4 › Minion, ligue-o e abra este app de novo.",
     "PS4Upload Minion: o endereço salvo não pode ser usado. No app PS4Upload, desligue o Minion e ligue de novo.",
     "O PS4Upload Minion não conseguiu abrir o Navegador de Internet. Abra-o pela Biblioteca e digite {url}"},
    {"ru",
     "PS4Upload Minion: Minion выключен. В приложении PS4Upload откройте Настройки › Эта PS4 › Minion, включите его и снова откройте это приложение.",
     "PS4Upload Minion: сохранённый адрес нельзя использовать. В приложении PS4Upload выключите Minion и включите его снова.",
     "PS4Upload Minion не смог открыть интернет-браузер. Откройте его из Библиотеки и введите {url}"},
    {"ja",
     "PS4Upload Minion: Minion がオフです。PS4Upload アプリで 設定 › この PS4 › Minion を開いてオンにしてから、このアプリをもう一度開いてください。",
     "PS4Upload Minion: 保存されたアドレスを使えません。PS4Upload アプリで Minion をオフにしてから、もう一度オンにしてください。",
     "PS4Upload Minion はインターネットブラウザーを開けませんでした。ライブラリーから開いて {url} を入力してください"},
    {"de",
     "PS4Upload Minion: Minion ist aus. Öffne in der PS4Upload-App Einstellungen › Diese PS4 › Minion, schalte es ein und öffne diese App erneut.",
     "PS4Upload Minion: Die gespeicherte Adresse ist nicht nutzbar. Schalte Minion in der PS4Upload-App aus und wieder ein.",
     "PS4Upload Minion konnte den Internet-Browser nicht öffnen. Öffne ihn über die Bibliothek und gib {url} ein"},
    {"fr",
     "PS4Upload Minion : Minion est désactivé. Dans l'app PS4Upload, ouvrez Réglages › Cette PS4 › Minion, activez-le, puis rouvrez cette app.",
     "PS4Upload Minion : l'adresse enregistrée est inutilisable. Dans l'app PS4Upload, désactivez Minion puis réactivez-le.",
     "PS4Upload Minion n'a pas pu ouvrir le navigateur Internet. Ouvrez-le depuis la Bibliothèque et tapez {url}"},
    {"ko",
     "PS4Upload Minion: Minion이 꺼져 있습니다. PS4Upload 앱에서 설정 › 이 PS4 › Minion을 열어 켠 다음 이 앱을 다시 여세요.",
     "PS4Upload Minion: 저장된 주소를 사용할 수 없습니다. PS4Upload 앱에서 Minion을 껐다가 다시 켜세요.",
     "PS4Upload Minion이 인터넷 브라우저를 열지 못했습니다. 라이브러리에서 열고 {url}을(를) 입력하세요"},
    {"tr",
     "PS4Upload Minion: Minion kapalı. PS4Upload uygulamasında Ayarlar › Bu PS4 › Minion'u aç, onu aç ve bu uygulamayı yeniden başlat.",
     "PS4Upload Minion: kayıtlı adres kullanılamıyor. PS4Upload uygulamasında Minion'u kapatıp yeniden aç.",
     "PS4Upload Minion İnternet Tarayıcısını açamadı. Onu Kitaplık'tan aç ve {url} yaz"},
    {"vi",
     "PS4Upload Minion: Minion đang tắt. Trong ứng dụng PS4Upload, mở Cài đặt › PS4 này › Minion, bật nó lên rồi mở lại ứng dụng này.",
     "PS4Upload Minion: không dùng được địa chỉ đã lưu. Trong ứng dụng PS4Upload, tắt Minion rồi bật lại.",
     "PS4Upload Minion không mở được Trình duyệt Internet. Hãy mở nó từ Thư viện và nhập {url}"},
    {"id",
     "PS4Upload Minion: Minion mati. Di aplikasi PS4Upload, buka Pengaturan › PS4 ini › Minion, nyalakan, lalu buka aplikasi ini lagi.",
     "PS4Upload Minion: alamat yang tersimpan tidak bisa dipakai. Di aplikasi PS4Upload, matikan Minion lalu nyalakan lagi.",
     "PS4Upload Minion tidak bisa membuka Internet Browser. Buka dari Perpustakaan lalu ketik {url}"},
    {"it",
     "PS4Upload Minion: Minion è disattivato. Nell'app PS4Upload apri Impostazioni › Questa PS4 › Minion, attivalo e riapri questa app.",
     "PS4Upload Minion: l'indirizzo salvato non è utilizzabile. Nell'app PS4Upload disattiva Minion e riattivalo.",
     "PS4Upload Minion non è riuscito ad aprire il browser Internet. Aprilo dalla Raccolta e digita {url}"},
    {"th",
     "PS4Upload Minion: Minion ปิดอยู่ ในแอป PS4Upload ให้เปิด การตั้งค่า › PS4 เครื่องนี้ › Minion เปิดใช้งาน แล้วเปิดแอปนี้อีกครั้ง",
     "PS4Upload Minion: ใช้ที่อยู่ที่บันทึกไว้ไม่ได้ ในแอป PS4Upload ให้ปิด Minion แล้วเปิดใหม่",
     "PS4Upload Minion เปิดอินเทอร์เน็ตเบราว์เซอร์ไม่ได้ ให้เปิดจากคลังแล้วพิมพ์ {url}"},
    {"hu",
     "PS4Upload Minion: a Minion ki van kapcsolva. A PS4Upload appban nyisd meg a Beállítások › Ez a PS4 › Minion részt, kapcsold be, majd nyisd meg újra ezt az appot.",
     "PS4Upload Minion: a mentett cím nem használható. A PS4Upload appban kapcsold ki, majd újra be a Miniont.",
     "A PS4Upload Minion nem tudta megnyitni az Internet Browsert. Nyisd meg a Könyvtárból, és írd be: {url}"},
    {"fa",
     "PS4Upload Minion: ‏Minion خاموش است. در برنامهٔ PS4Upload، تنظیمات › این PS4 › Minion را باز کنید، آن را روشن کنید و سپس این برنامه را دوباره باز کنید.",
     "PS4Upload Minion: نشانی ذخیره‌شده قابل استفاده نیست. در برنامهٔ PS4Upload، ‏Minion را خاموش و دوباره روشن کنید.",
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
